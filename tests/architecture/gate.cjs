const fs = require("node:fs");
const path = require("node:path");
const { Snapshot } = require("./snapshot.cjs");
const { observe, lockReach } = require("./observe.cjs");
const { parse } = require("./yaml.cjs");
const vocabulary = require("./vocabulary.cjs");
const glossary = require("./glossary.cjs");
const literals = require("./literals.cjs");
const texts = require("./texts.cjs");
const ownersOf = require("./owners.cjs");

const HERE = __dirname;

function wildcard(pattern) {
  return new RegExp(
    `^${pattern
      .split("*")
      .map((part) => part.replace(/[.+?^${}()|[\]\\]/g, "\\$&"))
      .join(".*")}$`,
  );
}

function matcher(patterns) {
  const regexes = (patterns ?? []).map(wildcard);
  return (id) => regexes.some((regex) => regex.test(id));
}

function topModule(id) {
  const parts = id.replace(/^rs:/, "").split("::");
  return parts.length < 2 ? null : `rs:${parts[0]}::${parts[1]}`;
}

const UNIT = { uses: topModule, imports: (id) => id };

const SEPARATOR = { uses: "::" };

function childCycles(edges, kind) {
  const separator = SEPARATOR[kind];
  if (!separator)
    throw new Error(`No parent and child modules for edge kind ${kind}`);
  const within = (inner, outer) => inner.startsWith(`${outer}${separator}`);
  const childOf = (parent, id) => {
    const rest = id.slice(parent.length + separator.length);
    const end = rest.indexOf(separator);
    return `${parent}${separator}${end < 0 ? rest : rest.slice(0, end)}`;
  };
  const down = new Set();
  const up = new Set();
  for (const edge of edges) {
    if (edge.kind !== kind || edge.from === edge.to) continue;
    if (within(edge.to, edge.from) && edge.from.split(separator).length > 1)
      down.add(`${edge.from}\0${childOf(edge.from, edge.to)}`);
    if (within(edge.from, edge.to) && edge.to.split(separator).length > 1)
      up.add(`${edge.to}\0${childOf(edge.to, edge.from)}`);
  }
  return [...down]
    .filter((pair) => up.has(pair))
    .map((pair) => pair.split("\0"))
    .sort((a, b) => a.join().localeCompare(b.join()));
}

function cycles(edges, kind) {
  const unit = UNIT[kind];
  if (!unit) throw new Error(`No cycle unit for edge kind ${kind}`);
  const graph = new Map();
  for (const edge of edges) {
    if (edge.kind !== kind) continue;
    const from = unit(edge.from);
    const to = unit(edge.to);
    if (!from || !to || from === to) continue;
    if (!graph.has(from)) graph.set(from, new Set());
    graph.get(from).add(to);
    if (!graph.has(to)) graph.set(to, new Set());
  }
  const index = new Map();
  const low = new Map();
  const stack = [];
  const open = new Set();
  const found = [];
  const visit = (node) => {
    index.set(node, index.size);
    low.set(node, index.get(node));
    stack.push(node);
    open.add(node);
    for (const next of [...graph.get(node)].sort()) {
      if (!index.has(next)) {
        visit(next);
        low.set(node, Math.min(low.get(node), low.get(next)));
      } else if (open.has(next))
        low.set(node, Math.min(low.get(node), index.get(next)));
    }
    if (low.get(node) === index.get(node)) {
      const members = [];
      let top;
      do {
        top = stack.pop();
        open.delete(top);
        members.push(top);
      } while (top !== node);
      if (members.length > 1) found.push(members.sort());
    }
  };
  for (const node of [...graph.keys()].sort())
    if (!index.has(node)) visit(node);
  return found.sort((a, b) => a.join().localeCompare(b.join()));
}

function violations(rule, facts) {
  if (rule.check === "forbid_code") {
    const from = matcher(rule.from);
    const to = matcher(rule.to);
    const except = matcher(rule.except);
    return facts.edges
      .filter(
        (edge) =>
          from(edge.from) &&
          to(edge.to) &&
          !except(edge.to) &&
          (!rule.kinds?.length || rule.kinds.includes(edge.kind)),
      )
      .map((edge) => ({
        id: `${rule.id}: ${edge.kind}(${edge.from},${edge.to})`,
        at: `${edge.evidence[0].path}:${edge.evidence[0].line}`,
      }));
  }
  if (rule.check === "forbid_cross") {
    const root = rule.group.replace(/::$/, "");
    const family = (id) =>
      id === root
        ? ""
        : id.startsWith(rule.group)
          ? id.slice(rule.group.length).split("::")[0]
          : null;
    return facts.edges
      .filter(
        (edge) =>
          family(edge.from) !== null &&
          family(edge.to) !== null &&
          family(edge.from) !== family(edge.to) &&
          (!rule.kinds?.length || rule.kinds.includes(edge.kind)),
      )
      .map((edge) => ({
        id: `${rule.id}: ${edge.kind}(${edge.from},${edge.to})`,
        at: `${edge.evidence[0].path}:${edge.evidence[0].line}`,
      }));
  }
  if (rule.check === "forbid_unresolved") {
    return facts.unresolved
      .filter((item) => rule.kinds.includes(item.kind))
      .map((item) => ({
        id: `${rule.id}: ${item.id}`,
        at: item.evidence
          ? `${item.evidence.path}:${item.evidence.line}`
          : null,
      }));
  }
  if (rule.check === "forbid_reach") {
    const to = matcher(rule.to);
    const reached = lockReach(facts.lock, rule.from);
    if (!reached)
      return [
        {
          id: `${rule.id}: ${rule.from} is not in Cargo.lock`,
          at: "Cargo.lock",
        },
      ];
    return reached.filter(to).map((name) => ({
      id: `${rule.id}: ${rule.from} reaches ${name}`,
      at: "Cargo.lock",
    }));
  }
  if (rule.check === "acyclic") {
    const found = rule.children
      ? childCycles(facts.edges, rule.kind)
      : cycles(facts.edges, rule.kind);
    return found.map((members) => ({
      id: `${rule.id}: ${members.join(" <-> ")}`,
      at: null,
    }));
  }
  if (rule.check === "forbid_files") {
    const inside = matcher(rule.roots);
    const outside = matcher(rule.exclude);
    return facts.files
      .filter((file) => inside(file) && !outside(file))
      .map((file) => ({ id: `${rule.id}: ${file}`, at: file, fix: rule.fix }));
  }
  if (rule.check === "max_lines") {
    const inside = matcher(rule.roots);
    const outside = matcher(rule.exclude);
    return Object.entries(facts.sizes)
      .filter(
        ([file, count]) =>
          count > rule.limit &&
          inside(file) &&
          !outside(file) &&
          !(
            file.endsWith(".js") && file.replace(/\.js$/, ".ts") in facts.sizes
          ),
      )
      .map(([file, count]) => ({
        id: `${rule.id}: ${file}`,
        at: file,
        count,
        unit: "lines",
        limit: rule.limit,
      }));
  }
  if (
    rule.check === "forbid_terms" ||
    rule.check === "forbid_literal" ||
    rule.check === "forbid_text"
  ) {
    const hits = [...facts.terms.get(rule.id)].map(([id, found]) => ({
      id: `${rule.id}: ${id}`,
      at: `${found[0].file}:${found[0].line}`,
      count: found.length,
      unit: rule.check === "forbid_literal" ? "literals" : "hits",
      limit: 0,
    }));
    const problems = (facts.problems.get(rule.id) ?? []).map((problem) => ({
      id: `${rule.id}: ${problem}`,
      at: null,
    }));
    return [...hits, ...problems];
  }
  if (rule.check === "one_owner") {
    return ownersOf
      .ownership(facts.contexts, facts.sizes)
      .map((item) => ({ ...item, id: `${rule.id}: ${item.id}` }));
  }
  if (rule.check === "intended_edges") {
    return ownersOf
      .intendedViolations(facts.crossEdges, facts.intended)
      .map((item) => ({ ...item, id: `${rule.id}: ${item.id}` }));
  }
  throw new Error(`Rule ${rule.id} has unknown check ${rule.check}`);
}

function principleIds(text) {
  const ids = [];
  let inside = false;
  for (const line of text.split("\n")) {
    if (line.startsWith("[[")) inside = line.trim() === "[[principle]]";
    else if (inside) {
      const match = /^id = "([^"]+)"$/.exec(line);
      if (match) ids.push(match[1]);
    }
  }
  return ids;
}

function fromDisk({
  rules = path.join(HERE, "rules.yaml"),
  principles = path.join(HERE, "../native/declared-invariants.toml"),
  known = path.join(HERE, "known-violations.yaml"),
  intended = path.join(HERE, "intended.yaml"),
}) {
  const text = (file) => fs.readFileSync(file, "utf8");
  return {
    rules: () => text(rules),
    principles: () => principleIds(text(principles)),
    known: () => text(known),
    intended: () => text(intended),
    table: (name) => text(path.join(path.dirname(rules), name)),
    writeIntended: (body) => fs.writeFileSync(intended, body),
    intendedName: path.basename(intended),
  };
}

function gate({ snapshot, sources, write = false }) {
  const ruleList = parse(sources.rules()).rules;
  const principles = sources.principles();
  for (const rule of ruleList)
    if (!principles.includes(rule.principle))
      throw new Error(
        `Rule ${rule.id} names ${rule.principle === undefined ? "no principle" : `unknown principle ${rule.principle}`}, use one of ${principles.join(", ")}`,
      );
  const vocabularies = new Map(
    ruleList
      .filter((rule) => rule.check === "forbid_terms")
      .map((rule) => {
        const text = sources.table(rule.table);
        return [rule.id, { raw: parse(text), table: vocabulary.load(text) }];
      }),
  );
  const exact = ruleList
    .filter((rule) => rule.check === "forbid_literal")
    .map((rule) => literals.load(rule));
  const patterns = ruleList
    .filter((rule) => rule.check === "forbid_text")
    .map((rule) => texts.load(rule));
  const observation = observe(
    snapshot,
    undefined,
    (snapshot) =>
      new Map([
        ...[...vocabularies].map(([id, { table }]) => [
          id,
          vocabulary.scanSnapshot(table, snapshot),
        ]),
        ...exact.map((table) => [
          table.id,
          literals.scanSnapshot(table, snapshot),
        ]),
        ...patterns.map((table) => [
          table.id,
          texts.scanSnapshot(table, snapshot),
        ]),
      ]),
  );
  const contexts = parse(sources.table("vocabulary.yaml")).contexts;
  const crossEdges = ownersOf.crossEdges(
    contexts,
    observation.observed.nodes,
    observation.observed.edges,
  );
  if (write) {
    sources.writeIntended(ownersOf.intendedText(crossEdges));
    return {
      report: `wrote ${crossEdges.length} cross-owner edges to ${sources.intendedName}\n`,
      ok: true,
    };
  }
  const facts = {
    contexts,
    crossEdges,
    intended: ownersOf.loadIntended(sources.intended()),
    terms: observation.scanned,
    problems: new Map(
      [...vocabularies].map(([id, { raw, table }]) => [
        id,
        glossary.check(raw, snapshot, table.retired),
      ]),
    ),
    edges: observation.observed.edges,
    unresolved: observation.observed.unresolved,
    sizes: observation.sizes,
    files: [...snapshot.blobs.keys()],
    lock: observation.lock,
  };
  const entries = parse(sources.known()).known ?? [];
  for (const entry of entries)
    if (!entry.id || !entry.owner || !entry.reason)
      throw new Error(
        `Known violation needs id, owner and reason: ${JSON.stringify(entry)}`,
      );
  for (const entry of entries)
    for (const id of vocabularies.keys())
      if (entry.id.startsWith(`${id}:`))
        throw new Error(
          `${id} takes no known violations, fix the word instead: ${entry.id}`,
        );
  const found = new Map();
  for (const rule of ruleList)
    for (const item of violations(rule, facts)) found.set(item.id, item);
  const recorded = new Map(entries.map((entry) => [entry.id, entry]));
  const fresh = [];
  const stale = [];
  for (const [id, item] of [...found].sort((a, b) => (a[0] < b[0] ? -1 : 1))) {
    const entry = recorded.get(id);
    const where = item.at ? ` (${item.at})` : "";
    if (!entry) {
      (item.label === "STALE" ? stale : fresh).push(
        item.count === undefined
          ? `${item.label ?? "NEW"} ${id}${where}${item.fix ? `, ${item.fix}` : ""}`
          : `NEW ${id} has ${item.count} ${item.unit}, over the limit of ${item.limit}`,
      );
    } else if (item.count !== undefined) {
      if (typeof entry.limit !== "number")
        throw new Error(`Known size violation needs a numeric limit: ${id}`);
      if (item.count > entry.limit)
        fresh.push(
          `NEW ${id} has ${item.count} ${item.unit}, over its recorded limit of ${entry.limit}`,
        );
      else if (item.count < entry.limit)
        stale.push(
          `STALE ${id} has ${item.count} ${item.unit}, lower its recorded limit from ${entry.limit} to ${item.count} in known-violations.yaml`,
        );
    }
  }
  for (const id of [...recorded.keys()].sort())
    if (!found.has(id))
      stale.push(
        `STALE ${id} (no longer found, remove it from known-violations.yaml)`,
      );
  const lines = [
    `architecture gate: ${ruleList.length} rules, ${found.size} violations, ${[...found.keys()].filter((id) => recorded.has(id)).length} known`,
    ...fresh,
    ...stale,
  ];
  lines.push(fresh.length || stale.length ? "FAIL" : "PASS");
  return {
    report: `${lines.join("\n")}\n`,
    ok: !fresh.length && !stale.length,
  };
}

function attempt(work) {
  try {
    const result = work();
    return { status: result.ok ? 0 : 1, out: result.report, err: "" };
  } catch (error) {
    return { status: 2, out: "", err: `architecture gate: ${error.message}\n` };
  }
}

function main(
  args,
  read = (repository, revision) =>
    revision
      ? Snapshot.at(repository, revision)
      : Snapshot.workingTree(repository),
) {
  const option = (name) =>
    args.includes(name) ? args[args.indexOf(name) + 1] : undefined;
  return attempt(() =>
    gate({
      snapshot: read(
        path.resolve(option("--repository") ?? path.join(HERE, "../..")),
        option("--rev"),
      ),
      sources: fromDisk({
        rules: option("--rules") && path.resolve(option("--rules")),
        known: option("--known") && path.resolve(option("--known")),
        intended: option("--intended") && path.resolve(option("--intended")),
      }),
      write: args.includes("--write-intended"),
    }),
  );
}

if (require.main === module) {
  const result = main(process.argv.slice(2));
  process.stdout.write(result.out);
  process.stderr.write(result.err);
  process.exitCode = result.status;
}

module.exports = { gate, attempt, fromDisk, main, principleIds };

const ROOTS = ["app/", "contract/", "desktop/", "content/"];
const UNIT = /\.(rs|ts)$/;
const SCRIPT_KINDS = new Set(["module", "script", "binary"]);

const folderOf = (entry) => (entry.endsWith("/") ? entry : `${entry}/`);

function claims(entry, file) {
  return (
    file === entry || file === `${entry}.rs` || file.startsWith(folderOf(entry))
  );
}

function owners(contexts, file) {
  return contexts
    .filter((context) => (context.owns ?? []).some((e) => claims(e, file)))
    .map((context) => context.id);
}

function sourceUnits(files) {
  return Object.keys(files)
    .filter(
      (file) =>
        UNIT.test(file) &&
        !file.endsWith(".d.ts") &&
        ROOTS.some((root) => file.startsWith(root)),
    )
    .sort();
}

function ownership(contexts, files) {
  const problems = [];
  for (const file of sourceUnits(files)) {
    const found = owners(contexts, file);
    if (!found.length)
      problems.push({
        id: `${file} is in no context, list its module or folder under one context in vocabulary.yaml`,
        at: file,
      });
    else if (found.length > 1)
      problems.push({
        id: `${file} is claimed by ${found.join(" and ")}, keep it in one context in vocabulary.yaml`,
        at: file,
      });
  }
  return problems;
}

function nested(contexts) {
  const entries = contexts.flatMap((context) =>
    (context.owns ?? []).map((entry) => ({ entry, context: context.id })),
  );
  const problems = [];
  for (const outer of entries)
    for (const inner of entries)
      if (
        outer.context !== inner.context &&
        outer.entry !== inner.entry &&
        inner.entry.startsWith(folderOf(outer.entry))
      )
        problems.push(
          `${inner.entry} of ${inner.context} is inside ${outer.entry} of ${outer.context}`,
        );
  return problems;
}

function direction(contexts, nodes, edges) {
  const byId = new Map(nodes.map((node) => [node.id, node]));
  const allowed = new Map(
    contexts.map((context) => [context.id, context.may_use ?? []]),
  );
  const ownerOf = (id) => {
    const node = byId.get(id);
    return node?.file && SCRIPT_KINDS.has(node.kind)
      ? owners(contexts, node.file)[0]
      : undefined;
  };
  return edges
    .filter((edge) => edge.kind === "uses" || edge.kind === "imports")
    .map((edge) => ({ edge, from: ownerOf(edge.from), to: ownerOf(edge.to) }))
    .filter(
      ({ from, to }) =>
        from && to && from !== to && !allowed.get(from).includes(to),
    )
    .map(({ edge, from, to }) => ({
      id: `${edge.from} -> ${edge.to} (${from} -> ${to})`,
      at: `${edge.evidence[0].path}:${edge.evidence[0].line}`,
      fix: `${from} may use ${allowed.get(from).join(", ") || "no other context"}, so move the shared code into a context both may use or have ${to} call ${from}`,
    }));
}

module.exports = { claims, owners, ownership, nested, direction };

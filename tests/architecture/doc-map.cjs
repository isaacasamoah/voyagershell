const fs = require("node:fs");
const path = require("node:path");
const { parseTables } = require("./toml.cjs");

const DOC_MAP = "tests/native/doc-map.toml";
const GUIDES = /^(README\.md|tests\/native\/README\.md|docs\/[^/]+\.md)$/;
const SOURCE = /^(app|contract|desktop|content|scripts|distribution)\//;
const TEST_PATH =
  /(^|\/)(tests?|__tests__)\/|(^|\/)test_[^/]*$|[_-]tests?\.[a-z]+$|(^|\/)tests\.rs$|(^|\/)proof_[^/]*\.py$/;
const HEADING = /^#{2,3}\s+(.+?)\s*#*\s*$/;
const FENCE = /^\s*(```|~~~)/;
const SECTION_FIELDS = new Set(["doc", "sources"]);
const UNDOCUMENTED_FIELDS = new Set(["path", "reason"]);

function slug(heading) {
  return heading
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/[`*]/g, "")
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}_\- ]/gu, "")
    .replace(/ /g, "-");
}

function sections(text) {
  const out = [];
  const seen = new Map();
  let current = { anchor: "", lines: [] };
  let fence = false;
  for (const line of text.split("\n")) {
    if (FENCE.test(line)) fence = !fence;
    const match = fence ? null : line.match(HEADING);
    if (!match) {
      current.lines.push(line);
      continue;
    }
    out.push(current);
    const base = slug(match[1]);
    const count = seen.get(base) ?? 0;
    seen.set(base, count + 1);
    current = { anchor: count ? `${base}-${count}` : base, lines: [line] };
  }
  out.push(current);
  return out.map(({ anchor, lines }) => ({ anchor, text: lines.join("\n") }));
}

function ref(file, anchor) {
  return anchor ? `${file}#${anchor}` : file;
}

function guides(repository, files) {
  const out = [];
  for (const file of files.filter((file) => GUIDES.test(file))) {
    const text = fs.readFileSync(path.join(repository, file), "utf8");
    if (text.split("\n").slice(0, 4).join("\n").includes("Generated from"))
      continue;
    for (const section of sections(text))
      out.push({ doc: ref(file, section.anchor), text: section.text, file });
  }
  return out;
}

function mentioned(section, files) {
  const found = new Set();
  const tokens = [
    ...section.text.matchAll(/`([^`\s]+)`/g),
    ...section.text.matchAll(/\]\(([^)#\s]+)/g),
  ].map((m) => m[1]);
  for (const token of tokens) {
    const relative = path.posix.normalize(
      path.posix.join(path.posix.dirname(section.file), token),
    );
    for (const candidate of [token, relative])
      if (files.includes(candidate) && !candidate.endsWith(".md"))
        found.add(candidate);
  }
  return [...found].sort();
}

function stub(section, files) {
  const sources = mentioned(section, files)
    .map((file) => JSON.stringify(file))
    .join(", ");
  return `[[section]] doc = "${section.doc}" sources = [${sources}]`;
}

function loadDocMap(repository, text, files, matcher) {
  const entries = parseTables(text, "section", ["undocumented"]);
  const undocumented = parseTables(text, "undocumented", ["section"]);
  const problems = [];
  const matches = (pattern) => {
    const test = matcher(pattern);
    return files.filter((file) => test.test(file));
  };
  const wanted = guides(repository, files);
  const known = new Set(wanted.map((section) => section.doc));
  const mapped = new Map();
  for (const entry of entries) {
    const name = entry.doc ?? "(no doc)";
    for (const field of Object.keys(entry))
      if (!SECTION_FIELDS.has(field))
        problems.push(`${DOC_MAP}: ${name} has unknown field ${field}`);
    if (!Array.isArray(entry.sources))
      problems.push(
        `${DOC_MAP}: ${name} needs sources, use [] for a section that describes no code`,
      );
    if (mapped.has(entry.doc))
      problems.push(`${DOC_MAP}: ${name} is listed twice, keep one entry`);
    if (!known.has(entry.doc))
      problems.push(
        `${DOC_MAP}: ${name} is not a section of README.md, tests/native/README.md or a guide in docs/. Rename it to the section's new anchor, or remove it if the section is gone`,
      );
    for (const pattern of entry.sources ?? []) {
      if (GUIDES.test(pattern))
        problems.push(
          `${DOC_MAP}: ${name} lists ${pattern}, list code, not a guide`,
        );
      else if (!matches(pattern).length)
        problems.push(
          `${DOC_MAP}: ${name} lists ${pattern}, which matches no file`,
        );
    }
    mapped.set(entry.doc, entry.sources ?? []);
  }
  for (const section of wanted)
    if (!mapped.has(section.doc))
      problems.push(
        `${DOC_MAP} has no entry for ${section.doc}. Add one that lists the code the section describes, starting from ${stub(section, files)}`,
      );
  for (const entry of undocumented) {
    const name = entry.path ?? "(no path)";
    for (const field of Object.keys(entry))
      if (!UNDOCUMENTED_FIELDS.has(field))
        problems.push(
          `${DOC_MAP}: undocumented ${name} has unknown field ${field}`,
        );
    if (!entry.reason?.trim())
      problems.push(
        `${DOC_MAP}: undocumented ${name} needs a reason no doc describes it`,
      );
    if (!entry.path || !matches(entry.path).length)
      problems.push(`${DOC_MAP}: undocumented ${name} matches no file`);
  }
  const covered = [
    ...[...mapped.values()].flat(),
    ...undocumented.map((entry) => entry.path ?? ""),
  ].map(matcher);
  for (const file of files)
    if (
      SOURCE.test(file) &&
      !file.endsWith(".md") &&
      !TEST_PATH.test(file) &&
      !covered.some((test) => test.test(file))
    )
      problems.push(
        `${file} is in no doc section. Add it to the sources of the section in ${DOC_MAP} that describes it, or list it under [[undocumented]] with the reason no doc needs to`,
      );
  return {
    sections: wanted.map((section) => ({
      doc: section.doc,
      sources: mapped.get(section.doc) ?? [],
    })),
    undocumented: undocumented.map(({ path: file, reason }) => ({
      path: file,
      reason,
    })),
    problems,
  };
}

function docMapText(docMap) {
  const code = (items) => items.map((item) => `\`${item}\``).join(", ");
  const link = (doc) => {
    const [file, anchor] = doc.split("#");
    const target = path.posix.relative("docs", file) || "README.md";
    return `[${doc}](${target}${anchor ? `#${anchor}` : ""})`;
  };
  const rows = docMap.sections.map(
    (section) => `| ${link(section.doc)} | ${code(section.sources) || "-"} |`,
  );
  const quiet = docMap.undocumented.map(
    (entry) => `| \`${entry.path}\` | ${entry.reason} |`,
  );
  return `## The doc map

\`${DOC_MAP}\` names the code that each section of the README, \`tests/native/README.md\` and the guides in \`docs/\` describes. Generated guides are left out, because their generators keep them true. On a pull request, the review policy's \`docs-drift\` rule names every section whose code the pull request changes. The pull request then changes that section, or its description has a line that says why the section is still true:

\`\`\`
Docs unchanged: docs/voice.md#the-seam, #the-omni-engine The adapter still sends each reply through the same seam.
\`\`\`

One line may name several sections of one doc, with one reason that holds for all of them. "No change" is not a reason. Say what the section claims and why the new code still does it.

\`npm run features:check\` fails when a section has no entry, an entry names a section that is gone, or a glob matches no file. It also fails when a file in \`app/\`, \`contract/\`, \`desktop/\`, \`content/\`, \`scripts/\` or \`distribution/\` is in no section and not listed as undocumented. Test files are left out.

| Section | Sources |
| --- | --- |
${rows.join("\n")}

These paths are described by no doc:

| Path | Why |
| --- | --- |
${quiet.join("\n")}
`;
}

module.exports = { DOC_MAP, loadDocMap, docMapText, sections, slug };

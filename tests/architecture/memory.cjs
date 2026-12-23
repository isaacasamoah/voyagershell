const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const { attempt, gate, principleIds } = require("./gate.cjs");
const { Snapshot } = require("./snapshot.cjs");

const ROOT = path.resolve(__dirname, "../..");
const EMPTY = new Snapshot(ROOT, new Map(), new Map());

const NO_KNOWN = "known: []\n";
const NO_INTENDED = "edges: []\n";
const NO_TABLE = "contexts: []\nterms: []\n";

const real = (name) => fs.readFileSync(path.join(__dirname, name), "utf8");
const PRINCIPLES = principleIds(real("../native/declared-invariants.toml"));

function rulesOf(...ids) {
  const entries = real("rules.yaml").split("\n  - id: ").slice(1);
  const chosen = ids.map((id) => {
    const entry = entries.find((text) => text.startsWith(`${id}\n`));
    assert.ok(entry, `${id} is not in rules.yaml`);
    return entry.trimEnd();
  });
  return `rules:\n  - id: ${chosen.join("\n  - id: ")}\n`;
}

function known(...entries) {
  return `known:\n${entries
    .map(
      ({ id, limit }) =>
        `  - id: '${id}'\n${limit === undefined ? "" : `    limit: ${limit}\n`}    owner: isaac\n    reason: planted\n`,
    )
    .join("")}`;
}

const manifest = (name, extra = "") =>
  `[package]\nname = "${name}"\nversion = "0.1.0"\nedition = "2021"\n${extra}`;

const LOCK = `version = 4

[[package]]
name = "voyager-app"
version = "0.1.0"

[[package]]
name = "voyager-contract"
version = "0.1.0"
dependencies = [
 "serde",
]

[[package]]
name = "voyager-desktop"
version = "0.1.0"
dependencies = [
 "voyager-app",
]

[[package]]
name = "serde"
version = "1.0.0"
`;

const BASE = {
  "Cargo.toml":
    '[workspace]\nmembers = ["app", "contract", "desktop"]\nresolver = "2"\n',
  "Cargo.lock": LOCK,
  "app/Cargo.toml": manifest("voyager-app"),
  "app/src/lib.rs": [
    "pub mod client;",
    "pub mod content;",
    "mod families;",
    "mod front_door;",
    "pub mod panels;",
    "pub mod scope;",
    "pub mod workspace;",
    "",
  ].join("\n"),
  "app/src/client.rs": "pub fn go() {}\n",
  "app/src/content.rs":
    "pub mod package;\nuse crate::content::package::pack;\npub struct Shape;\npub fn all() {\n    pack();\n}\n",
  "app/src/content/package.rs": "pub fn pack() {}\n",
  "app/src/families.rs": "pub(crate) mod voyage_close;\n",
  "app/src/families/voyage_close.rs": "pub(crate) fn close() {}\n",
  "app/src/front_door.rs": "pub fn enter() {}\n",
  "app/src/panels.rs":
    "use crate::scope;\npub fn show() {\n    scope::within();\n}\n",
  "app/src/scope.rs": "pub fn within() {}\n",
  "app/src/workspace.rs":
    "use crate::panels;\npub fn open() {\n    panels::show();\n}\n",
  "contract/Cargo.toml": manifest("voyager-contract"),
  "contract/src/lib.rs": "",
  "contract/src/bin/export.rs": "fn main() {}\n",
  "desktop/Cargo.toml": manifest(
    "voyager-desktop",
    '\n[[bin]]\nname = "voyager-shell"\npath = "src/main.rs"\n',
  ),
  "desktop/src/main.rs": "fn main() {}\n",
  "desktop/src/bin/export-script-types.rs": "fn main() {}\n",
};

function scratch(extra = {}) {
  return { ...BASE, ...extra };
}

function read(tree, file) {
  assert.ok(file in tree, `${file} is not in the tree`);
  return tree[file];
}

function write(tree, file, text) {
  tree[file] = text;
}

function edit(tree, file, change) {
  write(tree, file, change(read(tree, file)));
}

function append(tree, file, text) {
  write(tree, file, `${tree[file] ?? ""}${text}`);
}

function snapshotOf(tree) {
  return EMPTY.with(tree);
}

function sources({ rules, known, intended, table }, written) {
  return {
    rules: () => rules,
    principles: () => PRINCIPLES,
    known: () => known,
    intended: () => intended,
    table: () => table,
    writeIntended: (text) => written.push(text),
    intendedName: "intended.yaml",
  };
}

function runOn(
  snapshot,
  {
    rules,
    known: recorded = NO_KNOWN,
    intended = NO_INTENDED,
    table = NO_TABLE,
    write: writing = false,
  },
) {
  const written = [];
  const result = attempt(() =>
    gate({
      snapshot,
      sources: sources({ rules, known: recorded, intended, table }, written),
      write: writing,
    }),
  );
  return { ...result, written: written[0] };
}

function run(tree, options) {
  return runOn(snapshotOf(tree), options);
}

function expectFailure(result, ...named) {
  assert.strictEqual(result.status, 1, result.out + result.err);
  for (const text of named)
    assert.ok(result.out.includes(text), `${text} missing from\n${result.out}`);
}

function expectPass(result) {
  assert.strictEqual(result.status, 0, result.out + result.err);
}

module.exports = {
  real,
  rulesOf,
  known,
  scratch,
  read,
  write,
  edit,
  append,
  snapshotOf,
  run,
  runOn,
  expectFailure,
  expectPass,
};

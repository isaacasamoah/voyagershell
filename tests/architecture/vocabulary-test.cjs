const assert = require("node:assert");
const { execFileSync, spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { after, test } = require("node:test");
const { ENV, copy, editCopy } = require("./fixture.cjs");
const glossary = require("./glossary.cjs");
const vocabulary = require("./vocabulary.cjs");
const {
  append,
  edit,
  expectFailure,
  expectPass,
  real,
  rulesOf,
  run,
  scratch,
  snapshotOf,
  write,
} = require("./memory.cjs");
const { parse, stringify } = require("./yaml.cjs");

const temporary = [];
after(() => {
  for (const directory of temporary)
    fs.rmSync(directory, { recursive: true, force: true });
});

const OLD_WORD = ["Content", "Id"].join("");

const REAL = parse(real("vocabulary.yaml"));
const WORDS = stringify({
  ...REAL,
  contexts: [
    {
      id: "words",
      name: "Words",
      summary: "The retired words.",
      guide: "docs/words.md",
      owns: ["app/src/lib.rs"],
      uses: [],
    },
  ],
  terms: [...new Set(REAL.retired.map((entry) => entry.term))].map((term) => ({
    term,
    context: "words",
    meaning: "A word.",
  })),
});

function wordsTree(files = {}) {
  const tree = scratch({ "docs/words.md": "# Words\n", ...files });
  for (const [name, text] of glossary.documents(parse(WORDS)))
    write(tree, name, text);
  return tree;
}

const vocabularyRule = (tree) =>
  run(tree, { rules: rulesOf("one-vocabulary"), table: WORDS });

test("a consistent tree passes the vocabulary rule", () => {
  expectPass(vocabularyRule(wordsTree()));
});

test("an old word in new source fails the vocabulary rule", () => {
  const tree = wordsTree();
  append(tree, "app/src/lib.rs", `\npub struct ${OLD_WORD}(pub String);\n`);
  expectFailure(vocabularyRule(tree), "NEW one-vocabulary: vessel-ids has");
});

const PLANTS = [
  [
    "desktop/src/lib.rs",
    `const ${["HEA", "DER"].join("")}: u32 = 1;`,
    "theme-module",
  ],
  [
    "README.md",
    `The Terminal ${["m", "od"].join("")} is a package.`,
    "package-nickname",
  ],
  [
    "docs/content.md",
    `A ${["content", "type"].join(" ")} is a thing.`,
    "content-words",
  ],
  [
    "AGENTS.md",
    `A ${["content", "package"].join(" ")} is a thing.`,
    "content-words",
  ],
  [
    "app/src/lib.rs",
    `fn planted() -> &'static str { "${["Content", "package"].join(" ")} removed" }`,
    "content-words",
  ],
  [
    "contract/src/lib.rs",
    `pub ${["struct", "Content"].join(" ")} { pub id: u32 }`,
    "vessel-ids",
  ],
  [
    "desktop/canvas/chat.ts",
    `import type { ${["Context", "as", "Scope"].join(" ")} } from "x";`,
    "scope-aliases",
  ],
];

for (const [file, line, group] of PLANTS) {
  test(`a planted line in ${file} fails ${group}`, () => {
    const tree = wordsTree();
    append(tree, file, `\n${line}\n`);
    expectFailure(vocabularyRule(tree), `NEW one-vocabulary: ${group} has`);
  });
}

function codemod(directory, stage) {
  const result = spawnSync(
    "node",
    [
      path.join(__dirname, "vocabulary.cjs"),
      "--repository",
      directory,
      "--apply",
      stage,
    ],
    { encoding: "utf8", env: ENV },
  );
  return { status: result.status, out: result.stdout, err: result.stderr };
}

const LINK = `[Herdr](https://github.com/herdrdev/herdr-app/blob/x/defaults/${["mo", "ds"].join("")}/worktree/main.js)`;

test("a link into another repository passes the vocabulary rule", () => {
  const tree = wordsTree({ "docs/workspace.md": "# Workspace\n" });
  append(tree, "docs/workspace.md", `\n${LINK}\n`);
  expectPass(vocabularyRule(tree));
});

test("the codemod leaves a link into another repository", () => {
  const directory = copy();
  editCopy(directory, "docs/workspace.md", (text) => `${text}\n${LINK}\n`);
  execFileSync("git", ["add", "-A"], { cwd: directory });
  for (const stage of ["2", "5"]) codemod(directory, stage);
  assert.ok(
    fs
      .readFileSync(path.join(directory, "docs/workspace.md"), "utf8")
      .includes(LINK),
  );
});

test("the codemod rewrites a planted old word with the table", () => {
  const directory = copy();
  const planted = path.join(directory, "app/src/planted.rs");
  fs.writeFileSync(planted, `pub struct ${OLD_WORD}(pub String);\n`);
  execFileSync("git", ["add", "-A"], { cwd: directory });
  const result = codemod(directory, "3");
  assert.strictEqual(result.status, 0, result.out + result.err);
  assert.strictEqual(
    fs.readFileSync(planted, "utf8"),
    "pub struct VesselId(pub String);\n",
  );
});

const join = (...parts) => parts.join("");
const OLD_UI = join("hea", "der");
const OLD_PKG = join("m", "od");
const OLD_URL = `https://github.com/isaacasamoah/voyagershell/blob/main/desktop/${OLD_PKG}s/${OLD_UI}/main.ts`;

const FORMS = [
  [
    "an upper-case identifier",
    "tests/native/src/journey/scrolling.rs",
    `const ${OLD_UI.toUpperCase()}_REFRESH: u32 = 3;`,
    "canvas-package",
  ],
  [
    "a snake-case identifier",
    "desktop/src/lib.rs",
    `const ${OLD_UI}_renders: u32 = 1;`,
    "canvas-package",
  ],
  [
    "a camel-case identifier",
    "desktop/canvas/main.ts",
    `const ${OLD_UI}Height = 1;`,
    "canvas-package",
  ],
  [
    "a pascal-case identifier",
    "desktop/src/lib.rs",
    `struct ${join("Hea", "der")}Bar;`,
    "canvas-package",
  ],
  [
    "a possessive in prose",
    "docs/workspace.md",
    `The ${OLD_UI}'s colour is set.`,
    "canvas-package",
  ],
  [
    "a snake-case module",
    "app/src/lib.rs",
    `use crate::${join("content", "_type")}::X;`,
    "content-words",
  ],
  [
    "a camel-case phrase",
    "desktop/canvas/main.ts",
    `const ${join("content", "Type")} = 1;`,
    "content-words",
  ],
  [
    "a title-case phrase",
    "docs/content.md",
    `A ${join("Content", " Type")} is a thing.`,
    "content-words",
  ],
  [
    "an upper-case phrase",
    "docs/content.md",
    `A ${join("CONTENT", " TYPE")} is a thing.`,
    "content-words",
  ],
  [
    "a hyphenated phrase",
    "tests/native/proof_workspace.py",
    `op = "x-${join("content", "-package")}"`,
    "content-words",
  ],
  [
    "a phrase split across lines",
    "docs/content.md",
    `A ${join("content", "")}\n${join("type", " is a thing.")}`,
    "content-words",
  ],
  [
    "a phrase split across comment lines",
    "app/src/lib.rs",
    `// the ${join("content", "")}\n// ${join("package", " is")}`,
    "content-words",
  ],
  [
    "an identifier id form",
    "docs/content.md",
    `The ${join("content", " ID")} is stable.`,
    "vessel-ids",
  ],
  [
    "a path in this repository's own URL",
    "docs/content.md",
    `See ${OLD_URL}.`,
    "canvas-package",
  ],
  [
    "a word in an svg",
    "desktop/canvas/home.svg",
    `<text>${OLD_UI}_renders</text>`,
    "canvas-package",
  ],
  [
    "a word in a file with no extension",
    "LICENSE",
    `the ${OLD_UI} draws of the license`,
    "canvas-package",
  ],
  [
    "a package phrase",
    "docs/workspace.md",
    `The ${OLD_UI} package is drawn.`,
    "canvas-package",
  ],
  [
    "a script phrase split across lines",
    "docs/workspace.md",
    `The ${OLD_UI}\nscript is drawn.`,
    "canvas-package",
  ],
  [
    "a nickname phrase",
    "docs/workspace.md",
    `The ${OLD_UI} ${OLD_PKG} is drawn.`,
    "canvas-package",
  ],
  [
    "the old surface in prose",
    "docs/workspace.md",
    `The ${OLD_UI} region is drawn.`,
    "canvas-package",
  ],
  [
    "a pascal-case bar",
    "desktop/src/lib.rs",
    `struct ${join("Hea", "der")}Bar;`,
    "canvas-package",
  ],
  [
    "a nickname identifier",
    "tests/native/proof_workspace.py",
    `${OLD_PKG}_host = 1`,
    "package-nickname",
  ],
  [
    "a nickname camel-case identifier",
    "desktop/canvas/main.ts",
    `const demo${join("M", "od")} = 1;`,
    "package-nickname",
  ],
  [
    "a legacy name identifier",
    "desktop/canvas/main.ts",
    `const ${join("real", "m")}Id = 1;`,
    "legacy-names",
  ],
];

const TABLE = vocabulary.load(fs.readFileSync(vocabulary.TABLE, "utf8"));
const groups = (file, text) =>
  new Set(vocabulary.scan(TABLE, [file], () => text).keys());

for (const [form, file, line, group] of FORMS)
  test(`the vocabulary scan names ${form} in ${file}`, () => {
    assert.ok(groups(file, `${line}\n`).has(group), `${group} missing`);
  });

test("a file listed twice, as a conflicted file is, counts once", () => {
  const [form, file, line, group] = FORMS[0];
  const once = vocabulary.scan(TABLE, [file], () => `${line}\n`);
  const twice = vocabulary.scan(TABLE, [file, file], () => `${line}\n`);
  assert.strictEqual(twice.get(group).length, once.get(group).length, form);
});

const ALLOWED = [
  ["a Rust module declaration", "app/src/lib.rs", `pub ${OLD_PKG} planted;`],
  [
    "a Rust module declaration quoted in prose",
    "docs/content.md",
    `Declare it with \`${OLD_PKG} planted;\` in the library.`,
  ],
  [
    "a nested Rust module",
    "app/src/lib.rs",
    `#[cfg(test)]\n${OLD_PKG} planted {\n}`,
  ],
  [
    "the English word content",
    "docs/content.md",
    "The content of a note stays when its type changes.",
  ],
  ["words that contain the old word", "docs/content.md", "A modal model."],
  ["a mod.rs path", "docs/content.md", `See app/src/${OLD_PKG}.rs for it.`],
  [
    "an HTTP Content-Type string",
    "app/src/x.rs",
    `let h = "${join("Content", "-Type")}: text/plain";`,
  ],
  [
    "the word content, a blank line and the word Type",
    "docs/content.md",
    `A note holds ${join("content", "\n\n", "Type")} data.`,
  ],
  [
    "a named exception",
    "README.md",
    `The Herdr worktree ${OLD_PKG} runs its own scripts.`,
  ],
  [
    "an HTTP header in prose",
    "docs/x.md",
    `The provider sends an HTTP ${OLD_UI}.`,
  ],
  [
    "an Authorization header comment",
    "app/src/chat.rs",
    `// set the Authorization ${OLD_UI}`,
  ],
  [
    "a request header call",
    "app/src/voyager_agent/codex_run.rs",
    `let r = c.post(u).${OLD_UI}(AUTHORIZATION, token);`,
  ],
  [
    "a header module path",
    "app/src/chat.rs",
    `use reqwest::${OLD_UI}::AUTHORIZATION;`,
  ],
  [
    "a frame header binding",
    "app/src/core_frame.rs",
    `let mut ${OLD_UI} = [0; 9];`,
  ],
  [
    "a frame header function",
    "tests/native/src/frames.rs",
    `let ${OLD_UI} = frame_${OLD_UI}(&bytes);`,
  ],
  [
    "a nine-byte header in prose",
    "docs/terminal.md",
    `Each Core frame starts with a nine-byte ${OLD_UI}.`,
  ],
  [
    "a column header",
    "docs/x.md",
    `The first column ${OLD_UI} names the term.`,
  ],
  [
    "a C header file",
    "docs/terminal.md",
    `The libghostty C ${OLD_UI} declares it.`,
  ],
  [
    "a single-quoted content-type key",
    "tests/native/x.py",
    `h = {'${join("content", "-type")}': 'a'}`,
  ],
  [
    "an unquoted content-type in prose",
    "docs/x.md",
    `It reads the ${join("content", "-type")} value.`,
  ],
  [
    "the content-type constant in a call",
    "app/src/x.rs",
    `r.${OLD_UI}(${join("CONTENT", "_TYPE")}, "a");`,
  ],
  [
    "a quoted content-type",
    "app/src/x.rs",
    `let h = "${join("content", "-type")}";`,
  ],
  [
    "the wire frame word",
    "app/src/wire.rs",
    `const FRAME_${OLD_UI.toUpperCase()}: usize = 4;`,
  ],
  [
    "another repository's URL",
    "docs/content.md",
    `See https://github.com/herdrdev/herdr-app/blob/x/defaults/${OLD_PKG}s/${OLD_UI}/main.js.`,
  ],
  [
    "this repository's current path",
    "docs/content.md",
    "See https://github.com/isaacasamoah/voyagershell/blob/main/desktop/canvas/main.ts.",
  ],
];

for (const [form, file, line] of ALLOWED)
  test(`the vocabulary scan passes ${form} in ${file}`, () => {
    assert.deepStrictEqual([...groups(file, `${line}\n`)], []);
  });

test("the gate names a planted retired form end to end", () => {
  const tree = wordsTree();
  append(
    tree,
    "docs/content.md",
    `\nA ${join("Content", " Type")} is a thing.\n`,
  );
  const result = vocabularyRule(tree);
  expectFailure(result, "NEW one-vocabulary: content-words has");
  assert.doesNotMatch(result.out, /NaN/);
});

test("the codemod swaps an identifier form and keeps its case", () => {
  const directory = copy();
  const planted = path.join(directory, "desktop/src/planted.rs");
  fs.writeFileSync(
    planted,
    `const ${OLD_UI.toUpperCase()}_REFRESH: u32 = 1;\nfn ${OLD_UI}_renders() {}\nstruct ${join("Hea", "der")}Bar;\n`,
  );
  execFileSync("git", ["add", "-A"], { cwd: directory });
  const result = codemod(directory, "6");
  assert.strictEqual(result.status, 0, result.out + result.err);
  assert.strictEqual(
    fs.readFileSync(planted, "utf8"),
    "const CANVAS_REFRESH: u32 = 1;\nfn canvas_renders() {}\nstruct CanvasBar;\n",
  );
});

test("the codemod rewrites a Python get of an old stored key", () => {
  const directory = copy();
  const planted = path.join(directory, "tests/native/planted.py");
  fs.writeFileSync(
    planted,
    'a = layout.get("contents")\nb = p.get("content")\n',
  );
  execFileSync("git", ["add", "-A"], { cwd: directory });
  assert.strictEqual(codemod(directory, "3").status, 0);
  assert.strictEqual(
    fs.readFileSync(planted, "utf8"),
    'a = layout.get("vessels")\nb = p.get("vessel")\n',
  );
});

const TABLE_TEXT = `settings:
  skip: ['docs/glossary.md']
contexts:
  - id: placement
    name: Placement
    summary: 'Decides where each Vessel sits.'
    guide: docs/workspace.md
    owns: [app/src/workspace.rs]
    uses: []
  - id: content
    name: Content
    summary: 'Owns Vessel types.'
    guide: docs/content.md
    owns: [app/src/content/]
    uses: [Voyage]
terms:
  - term: Voyage
    context: placement
    meaning: 'A space containing Fleets.'
    code: [VoyageId]
  - term: Fleet
    context: placement
    meaning: 'A tab in a Voyage.'
    code: [FleetId]
retired:
  - id: retired-${OLD_UI}-package
    group: canvas-package
    words: ${OLD_UI} package
    term: Fleet
`;

const STALE = (name) => `${name} is stale, run npm run vocabulary:generate`;

function consistent(table = TABLE_TEXT) {
  const tree = {
    "docs/workspace.md": "# Workspace\n",
    "docs/content.md": "# Content\n",
    "app/src/workspace.rs": "pub struct VoyageId;\npub struct FleetId;\n",
    "app/src/content/package.rs": "",
  };
  for (const [name, text] of glossary.documents(parse(table)))
    tree[name] = text;
  return tree;
}

function problems(table = TABLE_TEXT, tree = consistent(table)) {
  return glossary.check(
    parse(table),
    snapshotOf(tree),
    vocabulary.load(table).retired,
  );
}

test("the vocabulary check passes a consistent table and tree", () => {
  assert.deepStrictEqual(problems(), []);
});

test("the vocabulary check names a stale glossary", () => {
  const tree = consistent();
  tree["docs/glossary.md"] += "\nextra\n";
  assert.deepStrictEqual(problems(TABLE_TEXT, tree), [
    STALE("docs/glossary.md"),
  ]);
});

test("the vocabulary check names a word with two owners or no meaning", () => {
  const table = TABLE_TEXT.replace(
    "  - term: Fleet\n",
    "  - term: Voyage\n    context: placement\n    meaning: 'Again.'\n  - term: Fleet\n",
  );
  assert.deepStrictEqual(problems(table), ["term Voyage is defined twice"]);
});

test("the vocabulary check names a retired word in a definition", () => {
  const table = TABLE_TEXT.replace(
    "A tab in a Voyage.",
    `A ${OLD_UI} package in a Voyage.`,
  );
  assert.deepStrictEqual(problems(table), [
    `term Fleet uses the retired word "${OLD_UI} package" in its meaning`,
  ]);
});

test("the vocabulary check names a context that owns a missing file", () => {
  const table = TABLE_TEXT.replace(
    "owns: [app/src/workspace.rs]",
    "owns: [app/src/gone.rs]",
  );
  assert.deepStrictEqual(problems(table), [
    "context placement owns app/src/gone.rs, which has no file",
  ]);
});

const GONE = join("FleetId", "ThatIsGone");

test("the vocabulary check names a code name that is gone", () => {
  const table = TABLE_TEXT.replace("code: [FleetId]", `code: [${GONE}]`);
  assert.deepStrictEqual(problems(table), [
    `term Fleet names code ${GONE}, which is gone`,
  ]);
});

test("renaming a glossary code name out of the product makes the check fail", () => {
  const tree = consistent();
  for (const name of Object.keys(tree))
    if (!name.startsWith("docs/"))
      tree[name] = tree[name].replace(/\bFleetId\b/g, "FleetKey");
  assert.deepStrictEqual(problems(TABLE_TEXT, tree), [
    "term Fleet names code FleetId, which is gone",
  ]);
});

test("the vocabulary check names a deleted document as stale", () => {
  const tree = consistent();
  delete tree["docs/context-map.md"];
  assert.deepStrictEqual(problems(TABLE_TEXT, tree), [
    STALE("docs/context-map.md"),
  ]);
});

test("the gate names a stale glossary and a gone code name", () => {
  const tree = consistent();
  tree["docs/glossary.md"] += "\nextra\n";
  tree["app/src/workspace.rs"] = "pub struct VoyageId;\n";
  const result = run(tree, {
    rules: rulesOf("one-vocabulary"),
    table: TABLE_TEXT,
  });
  expectFailure(
    result,
    `NEW one-vocabulary: ${STALE("docs/glossary.md")}`,
    "NEW one-vocabulary: term Fleet names code FleetId, which is gone",
  );
});

test("the command passes a clean repository and fails a planted retired word", () => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "vocabulary-run-"));
  temporary.push(directory);
  const table = path.join(directory, "table.yaml");
  fs.writeFileSync(table, TABLE_TEXT);
  const repository = path.join(directory, "repository");
  for (const [name, text] of Object.entries(consistent())) {
    fs.mkdirSync(path.dirname(path.join(repository, name)), {
      recursive: true,
    });
    fs.writeFileSync(path.join(repository, name), text);
  }
  execFileSync("git", ["init", "-q"], { cwd: repository });
  const command = () => {
    const result = spawnSync(
      "node",
      [
        path.join(__dirname, "vocabulary.cjs"),
        "--repository",
        repository,
        "--table",
        table,
      ],
      { encoding: "utf8", env: ENV },
    );
    return { status: result.status, out: result.stdout, err: result.stderr };
  };
  const clean = command();
  assert.strictEqual(clean.status, 0, clean.out + clean.err);
  assert.match(clean.out, /^\nPASS\n$/);
  fs.appendFileSync(
    path.join(repository, "app/src/workspace.rs"),
    `// the ${OLD_UI} package\n`,
  );
  const planted = command();
  assert.strictEqual(planted.status, 1, planted.out + planted.err);
  assert.match(planted.out, /canvas-package\n/);
  assert.match(planted.out, /FAIL\n$/);
});

test("the codemod writes Vessel ID with the glossary case", () => {
  const directory = copy();
  const planted = path.join(directory, "docs/planted.md");
  fs.writeFileSync(planted, `The ${join("content", " ID")} is stable.\n`);
  execFileSync("git", ["add", "-A"], { cwd: directory });
  const result = codemod(directory, "6");
  assert.strictEqual(result.status, 0, result.out + result.err);
  assert.strictEqual(
    fs.readFileSync(planted, "utf8"),
    "The Vessel ID is stable.\n",
  );
});

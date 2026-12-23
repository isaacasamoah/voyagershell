const assert = require("node:assert");
const { execFileSync, spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { after, test } = require("node:test");
const glossary = require("./glossary.cjs");
const vocabulary = require("./vocabulary.cjs");
const {
  append,
  expectFailure,
  expectPass,
  known,
  real,
  rulesOf,
  run,
  scratch,
  snapshotOf,
  write,
} = require("./memory.cjs");
const { parse, stringify } = require("./yaml.cjs");

const ENV = Object.fromEntries(
  Object.entries(process.env).filter(([key]) => !key.startsWith("HC_")),
);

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

test("a known violation cannot excuse an old word", () => {
  const tree = wordsTree();
  append(tree, "app/src/lib.rs", `\npub struct ${OLD_WORD}(pub String);\n`);
  const result = run(tree, {
    rules: rulesOf("one-vocabulary"),
    table: WORDS,
    known: known({ id: "one-vocabulary: vessel-ids" }),
  });
  assert.strictEqual(result.status, 2);
  assert.match(result.err, /one-vocabulary takes no known violations/);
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

const LINK = `[Herdr](https://github.com/herdrdev/herdr-app/blob/x/defaults/${["mo", "ds"].join("")}/worktree/main.js)`;

test("a link into another repository passes the vocabulary rule", () => {
  const tree = wordsTree({ "docs/workspace.md": "# Workspace\n" });
  append(tree, "docs/workspace.md", `\n${LINK}\n`);
  expectPass(vocabularyRule(tree));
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
  [
    "a pascal-case Vessel id type",
    "app/src/lib.rs",
    `pub struct ${OLD_WORD}(pub String);`,
    "vessel-ids",
  ],
  [
    "a snake-case Vessel id field",
    "app/src/lib.rs",
    `pub ${join("content", "_id")}: String,`,
    "vessel-ids",
  ],
  [
    "a camel-case Vessel id key",
    "desktop/canvas/main.ts",
    `const ${join("content", "Id")} = 1;`,
    "vessel-ids",
  ],
  [
    "a package phrase in prose",
    "docs/content.md",
    `A ${join("content", " package")} is a thing.`,
    "content-words",
  ],
  [
    "a plural type phrase in prose",
    "docs/content.md",
    `Both ${join("content", " types")} are things.`,
    "content-words",
  ],
  [
    "an instance phrase in prose",
    "docs/content.md",
    `A ${join("content", " instance")} is a thing.`,
    "content-words",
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

const BARE = vocabulary.load(stringify({ ...REAL, exceptions: [] }));
const bareGroups = (file, text) =>
  new Set(vocabulary.scan(BARE, [file], () => text).keys());
const concrete = (glob) => glob.replace("**/", "").replace(/\*+/g, "x");

for (const ban of REAL.bans)
  test(`the ban ${ban.id} names its example under ${ban.group}`, () => {
    const file = ban.files ? concrete(ban.files[0]) : "app/src/probe.rs";
    assert.ok(
      bareGroups(file, `${ban.example}\n`).has(ban.group),
      `${ban.group} missing for ${ban.example} in ${file}`,
    );
  });

test("a ban skips the files its skip list names", () => {
  const ban = REAL.bans.find((entry) => entry.skip);
  assert.ok(ban, "no ban has a skip list");
  const skipped = concrete(ban.skip[0]);
  assert.ok(!bareGroups(skipped, `${ban.example}\n`).has(ban.group));
  assert.ok(bareGroups("app/src/probe.rs", `${ban.example}\n`).has(ban.group));
});

test("a ban applies only to the files its files list names", () => {
  const ban = REAL.bans.find((entry) => entry.files);
  assert.ok(ban, "no ban has a files list");
  assert.ok(!bareGroups("docs/probe.md", `${ban.example}\n`).has(ban.group));
});

test("a ban without its example is refused", () => {
  const { example, ...incomplete } = REAL.bans[0];
  assert.ok(example);
  assert.throws(
    () => vocabulary.load(stringify({ bans: [incomplete] })),
    /Vocabulary ban needs example/,
  );
});

test("two rules with one id are refused", () => {
  assert.throws(
    () => vocabulary.load(stringify({ bans: [REAL.bans[0], REAL.bans[0]] })),
    /Duplicate vocabulary rule/,
  );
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

const TABLE_PROBLEMS = [
  [
    "a context without a name",
    (text) => text.replace("    name: Placement\n", ""),
    "context placement needs name",
  ],
  [
    "a context defined twice",
    (text) =>
      text.replace(
        "terms:\n",
        "  - id: content\n    name: Again\n    summary: 'Twice.'\n    guide: docs/content.md\n    owns: [app/src/workspace.rs]\nterms:\n",
      ),
    "context content is defined twice",
  ],
  [
    "a context that owns no files",
    (text) => text.replace("owns: [app/src/content/]", "owns: []"),
    "context content owns no files",
  ],
  [
    "a context whose guide is missing",
    (text) => text.replace("guide: docs/content.md", "guide: docs/gone.md"),
    "context content guide docs/gone.md is missing",
  ],
  [
    "a term without a meaning",
    (text) => text.replace("    meaning: 'A space containing Fleets.'\n", ""),
    "term Voyage needs meaning",
  ],
  [
    "a term in an unknown context",
    (text) =>
      text.replace(
        "  - term: Fleet\n    context: placement",
        "  - term: Fleet\n    context: nowhere",
      ),
    "term Fleet names unknown context nowhere",
  ],
  [
    "a meaning that does not end with a period",
    (text) => text.replace("A tab in a Voyage.", "A tab in a Voyage"),
    "term Fleet meaning must end with a period",
  ],
  [
    "a context that uses an unknown term",
    (text) => text.replace("uses: [Voyage]", "uses: [Nothing]"),
    "context content uses unknown term Nothing",
  ],
  [
    "a context that lists its own term",
    (text) => text.replace("    uses: []\n", "    uses: [Voyage]\n"),
    "context placement lists its own term Voyage",
  ],
  [
    "a retired word whose term is unknown",
    (text) =>
      text.replace(
        `words: ${OLD_UI} package\n    term: Fleet`,
        `words: ${OLD_UI} package\n    term: Gone`,
      ),
    `retired retired-${OLD_UI}-package names unknown term Gone`,
  ],
];

for (const [name, change, message] of TABLE_PROBLEMS)
  test(`the vocabulary check names ${name}`, () => {
    assert.ok(
      problems(change(TABLE_TEXT)).includes(message),
      `${message} missing from ${JSON.stringify(problems(change(TABLE_TEXT)))}`,
    );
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

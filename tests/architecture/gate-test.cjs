const assert = require("node:assert");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { after, test } = require("node:test");
const { main, principleIds } = require("./gate.cjs");
const { parse } = require("./yaml.cjs");
const {
  append,
  edit,
  expectFailure,
  expectPass,
  known,
  read,
  rulesOf,
  run,
  runOn,
  scratch,
  snapshotOf,
  write,
} = require("./memory.cjs");
const { Snapshot } = require("./snapshot.cjs");

const temporary = [];
after(() => {
  for (const directory of temporary)
    fs.rmSync(directory, { recursive: true, force: true });
});

function folder(prefix) {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), prefix));
  temporary.push(directory);
  return directory;
}

const EXPERIMENTS = rulesOf("no-experiment-includes");
const PROBE =
  "includes(rs:voyager_app,source:experiments/performance/frame-work/probe.rs)";
const PLANTED_PATH = `\n#[path = "../../experiments/performance/frame-work/probe.rs"]\nmod planted;\n`;

test("the report is identical across runs and checkout locations", () => {
  const rules = rulesOf("no-experiment-includes", "file-size");
  const tree = scratch();
  append(tree, "app/src/lib.rs", PLANTED_PATH);
  const first = run(tree, { rules });
  assert.ok(first.out.includes(`NEW no-experiment-includes: ${PROBE}`));
  assert.strictEqual(run(tree, { rules }).out, first.out);
  assert.strictEqual(run({ ...tree }, { rules }).out, first.out);
  for (const place of ["architecture-place-a-", "architecture-place-b-"]) {
    const directory = folder(place);
    for (const [file, text] of Object.entries(tree)) {
      fs.mkdirSync(path.dirname(path.join(directory, file)), {
        recursive: true,
      });
      fs.writeFileSync(path.join(directory, file), text);
    }
    execFileSync("git", ["init", "-q"], { cwd: directory });
    assert.strictEqual(
      runOn(Snapshot.workingTree(directory), { rules }).out,
      first.out,
    );
  }
});

test("the working tree snapshot keeps untracked files and leaves out links, files under a linked folder, ignored, deleted and replaced files", () => {
  const directory = folder("architecture-tree-");
  const git = (...args) =>
    execFileSync(
      "git",
      ["-c", "user.name=t", "-c", "user.email=t@t", ...args],
      { cwd: directory, stdio: "pipe" },
    );
  git("init", "-q");
  fs.writeFileSync(path.join(directory, ".gitignore"), "ignored.md\n");
  fs.writeFileSync(path.join(directory, "kept.md"), "kept\n");
  fs.writeFileSync(path.join(directory, "gone.md"), "gone\n");
  fs.writeFileSync(path.join(directory, "tracked-ignored.md"), "tracked\n");
  fs.symlinkSync("kept.md", path.join(directory, "link.md"));
  fs.mkdirSync(path.join(directory, "notes"));
  fs.writeFileSync(path.join(directory, "notes", "x.md"), "note\n");
  fs.mkdirSync(path.join(directory, "linked"));
  fs.writeFileSync(path.join(directory, "linked", "y.md"), "inside\n");
  git("add", "-A");
  git("commit", "-q", "-m", "first");
  fs.appendFileSync(path.join(directory, ".gitignore"), "tracked-ignored.md\n");
  fs.rmSync(path.join(directory, "gone.md"));
  fs.writeFileSync(path.join(directory, "untracked.md"), "new\n");
  fs.writeFileSync(path.join(directory, "ignored.md"), "ignored\n");
  fs.rmSync(path.join(directory, "notes"), { recursive: true });
  fs.writeFileSync(path.join(directory, "notes"), "now a file\n");
  const outside = folder("architecture-outside-");
  fs.writeFileSync(path.join(outside, "y.md"), "outside\n");
  fs.rmSync(path.join(directory, "linked"), { recursive: true });
  fs.symlinkSync(outside, path.join(directory, "linked"));
  const snapshot = Snapshot.workingTree(directory);
  assert.deepStrictEqual([...snapshot.blobs.keys()].sort(), [
    ".gitignore",
    "kept.md",
    "notes",
    "untracked.md",
  ]);
  assert.strictEqual(snapshot.read("untracked.md"), "new\n");
  assert.strictEqual(
    snapshot.blobs.get("kept.md"),
    git("hash-object", "kept.md").toString().trim(),
  );
  const committed = Snapshot.at(directory, "HEAD");
  assert.deepStrictEqual([...committed.blobs.keys()].sort(), [
    ".gitignore",
    "gone.md",
    "kept.md",
    "linked/y.md",
    "notes/x.md",
    "tracked-ignored.md",
  ]);
  assert.strictEqual(committed.read("gone.md"), "gone\n");
});

test("a new #[path] include of experiments source fails", () => {
  const tree = scratch();
  append(tree, "app/src/lib.rs", PLANTED_PATH);
  expectFailure(
    run(tree, { rules: EXPERIMENTS }),
    `NEW no-experiment-includes: ${PROBE}`,
  );
});

const LIBRARY = ["app/src/lib.rs", "rs:voyager_app"];
const BINARY_ROOTS = [
  ["desktop/src/main.rs", "bin:voyager-shell"],
  ["contract/src/bin/export.rs", "bin:export"],
  ["desktop/src/bin/export-script-types.rs", "bin:export-script-types"],
];
const BRACKETS = [
  ["(", ")"],
  ["[", "]"],
  ["{", "}"],
];
const EMBEDS = [
  ["include_str!", "AGENTS.md", "# planted\n"],
  ["include_bytes!", "data.bin", "bytes"],
];

function reaching(file, planted) {
  return path.posix.join(
    path.posix.relative(path.posix.dirname(file), "."),
    "experiments/planted",
    planted,
  );
}

function plant(tree, file, planted, text, line) {
  if (planted) write(tree, `experiments/planted/${planted}`, text);
  edit(tree, file, (source) => `${source}\n${line}\n`);
}

for (const [file, owner] of [LIBRARY, ...BINARY_ROOTS]) {
  for (const [open, close] of file === LIBRARY[0]
    ? BRACKETS
    : BRACKETS.slice(0, 1)) {
    for (const [macro, planted, text] of EMBEDS)
      test(`${macro}${open}${close} of experiments source in ${file} fails`, () => {
        const tree = scratch();
        plant(
          tree,
          file,
          planted,
          text,
          `const PLANTED: &[u8] = ${macro}${open}"${reaching(file, planted)}"${close};`,
        );
        expectFailure(
          run(tree, { rules: EXPERIMENTS }),
          `NEW no-experiment-includes: embeds(${owner},files:experiments/planted)`,
        );
      });
    test(`include!${open}${close} of experiments source in ${file} fails`, () => {
      const tree = scratch();
      plant(
        tree,
        file,
        "part.rs",
        "pub fn planted() {}\n",
        `include!${open}"${reaching(file, "part.rs")}"${close};`,
      );
      expectFailure(
        run(tree, { rules: EXPERIMENTS }),
        `NEW no-experiment-includes: includes(${owner},source:experiments/planted/part.rs)`,
      );
    });
  }
}

for (const [file, owner] of BINARY_ROOTS)
  test(`a #[path] module of experiments source in ${file} fails`, () => {
    const tree = scratch();
    plant(
      tree,
      file,
      "part.rs",
      "pub fn planted() {}\n",
      `#[path = "${reaching(file, "part.rs")}"]\nmod planted;`,
    );
    expectFailure(
      run(tree, { rules: EXPERIMENTS }),
      `NEW no-experiment-includes: includes(${owner},source:experiments/planted/part.rs)`,
    );
  });

test("include_str! and include! of a product file still pass", () => {
  const tree = scratch();
  write(tree, "app/planted.md", "# planted\n");
  write(tree, "app/src/content/planted.rs", "fn planted() {}\n");
  edit(
    tree,
    "app/src/lib.rs",
    (source) =>
      `${source}\nconst PLANTED: &str = include_str!("../planted.md");\ninclude!("content/planted.rs");\n`,
  );
  expectPass(
    run(tree, {
      rules: rulesOf("no-experiment-includes", "no-unresolved-includes"),
    }),
  );
});

const UNRESOLVED = [
  [
    "a computed path",
    (tree) => {
      write(tree, "experiments/planted/AGENTS.md", "# planted\n");
      return 'include_str!(concat!("../../experiments/", "planted/AGENTS.md"))';
    },
  ],
];

for (const [name, prepare] of UNRESOLVED)
  for (const macro of ["include_str!", "include_bytes!", "include!"]) {
    test(`${macro} of ${name} fails the gate`, () => {
      const tree = scratch();
      const expression = prepare(tree).replace("include_str!", macro);
      edit(tree, "app/src/lib.rs", (source) => `${source}\n${expression};\n`);
      const token =
        macro === "include!" ? "include!(" : "include_str!/include_bytes!(";
      expectFailure(
        run(tree, { rules: rulesOf("no-unresolved-includes") }),
        `NEW no-unresolved-includes: ${token}@rs:voyager_app(`,
      );
    });
  }

const LOW = rulesOf("contract-stays-low");

for (const reached of ["gpui-base", "voyager-app"])
  test(`the contract crate reaching ${reached} fails`, () => {
    const tree = scratch();
    edit(tree, "Cargo.lock", (text) =>
      text.replace(
        /(name = "voyager-contract"\nversion = "0.1.0"\ndependencies = \[\n)/,
        `$1 "${reached}",\n`,
      ),
    );
    expectFailure(
      run(tree, { rules: LOW }),
      `NEW contract-stays-low: voyager-contract reaches ${reached}`,
    );
  });

test("a contract crate that reaches only serde passes", () => {
  expectPass(run(scratch(), { rules: LOW }));
});

test("the Voyage close family using client fails", () => {
  const tree = scratch();
  edit(
    tree,
    "app/src/families/voyage_close.rs",
    (text) => `use crate::client as _planted;\n${text}`,
  );
  expectFailure(
    run(tree, { rules: rulesOf("voyage-close-not-on-client") }),
    "NEW voyage-close-not-on-client: uses(rs:voyager_app::families::voyage_close,rs:voyager_app::client)",
  );
});

const CYCLES = rulesOf("no-module-cycles");

test("a new module cycle fails", () => {
  const tree = scratch();
  expectPass(run(tree, { rules: CYCLES }));
  edit(
    tree,
    "app/src/scope.rs",
    (text) => `use crate::workspace as _planted;\n${text}`,
  );
  expectFailure(
    run(tree, { rules: CYCLES }),
    "NEW no-module-cycles: rs:voyager_app::panels <-> rs:voyager_app::scope <-> rs:voyager_app::workspace",
  );
});

const SCRIPTS = rulesOf("no-script-cycles");
const CYCLE = [
  "desktop/canvas/main.ts",
  "desktop/canvas/navigation-view.ts",
  "desktop/canvas/panel-view.ts",
];

function scriptCycle(tree, files) {
  files.forEach((file, index) => {
    const next = path.posix.basename(files[(index + 1) % files.length]);
    write(
      tree,
      file,
      `import { next } from "./${next.replace(/\.ts$/, ".js")}";\nexport const value = next;\n`,
    );
  });
}

test("a new TypeScript import cycle fails", () => {
  const tree = scratch();
  scriptCycle(tree, [
    "desktop/canvas/planted-a.ts",
    "desktop/canvas/planted-b.ts",
  ]);
  expectFailure(
    run(tree, { rules: SCRIPTS }),
    "NEW no-script-cycles: ts:desktop/canvas/planted-a.ts <-> ts:desktop/canvas/planted-b.ts",
  );
});

const RECORDED = `no-script-cycles: ${CYCLE.map((file) => `ts:${file}`).join(" <-> ")}`;

test("an existing cycle that is not recorded fails", () => {
  const tree = scratch();
  scriptCycle(tree, CYCLE);
  expectFailure(run(tree, { rules: SCRIPTS }), `NEW ${RECORDED}`);
});

test("a recorded script cycle passes while recorded and fails once its entry is gone", () => {
  const tree = scratch();
  scriptCycle(tree, CYCLE);
  expectPass(run(tree, { rules: SCRIPTS, known: known({ id: RECORDED }) }));
  expectFailure(run(tree, { rules: SCRIPTS }), `NEW ${RECORDED}`);
});

test("fixing a known violation without removing its entry fails as stale", () => {
  const recorded = known({ id: `no-experiment-includes: ${PROBE}` });
  const tree = scratch();
  append(tree, "app/src/lib.rs", PLANTED_PATH);
  expectPass(run(tree, { rules: EXPERIMENTS, known: recorded }));
  const fixed = scratch();
  expectFailure(
    run(fixed, { rules: EXPERIMENTS, known: recorded }),
    `STALE no-experiment-includes: ${PROBE}`,
  );
});

for (const [check, extra] of [
  ["forbid_text", "    pattern: 'planted'\n"],
  [
    "forbid_literal",
    "    literals: [planted]\n    owner: app/src/client.rs\n    tests: skip\n",
  ],
]) {
  test(`a ${check} root that skips subfolders is refused`, () => {
    const result = run(scratch(), {
      rules: `rules:\n  - id: shallow\n    principle: one-source-for-each-fact\n    check: ${check}\n${extra}    roots: ['app/src/*']\n`,
    });
    assert.strictEqual(result.status, 2, result.out + result.err);
    assert.match(result.err, /root app\/src\/\* skips subfolders/);
  });
}

test("a known entry without an owner is refused", () => {
  const result = run(scratch(), {
    rules: EXPERIMENTS,
    known: "known:\n  - id: x\n    reason: y\n",
  });
  assert.notStrictEqual(result.status, 0);
  assert.match(result.err, /needs id, owner and reason/);
});

const SIZE = rulesOf("file-size");
const LARGE = "fn planted() {}\n".repeat(1100);

function lines(tree, file) {
  return read(tree, file).split("\n").length - 1;
}

function large() {
  const tree = scratch({ "app/src/tests.rs": LARGE });
  return { tree, before: lines(tree, "app/src/tests.rs") };
}

test("a known large file at its limit passes", () => {
  const { tree, before } = large();
  expectPass(
    run(tree, {
      rules: SIZE,
      known: known({ id: "file-size: app/src/tests.rs", limit: before }),
    }),
  );
});

test("growing a known large file by one line fails", () => {
  const { tree, before } = large();
  edit(tree, "app/src/tests.rs", (text) => `${text}\n`);
  expectFailure(
    run(tree, {
      rules: SIZE,
      known: known({ id: "file-size: app/src/tests.rs", limit: before }),
    }),
    `NEW file-size: app/src/tests.rs has ${before + 1} lines, over its recorded limit of ${before}`,
  );
});

test("a new file over the limit fails", () => {
  const tree = scratch();
  write(tree, "app/src/planted.rs", "fn planted() {}\n".repeat(1001));
  expectFailure(
    run(tree, { rules: SIZE }),
    "NEW file-size: app/src/planted.rs has 1001 lines, over the limit of 1000",
  );
});

test("a new architecture tool file over the limit fails", () => {
  const tree = scratch();
  write(
    tree,
    "tests/architecture/planted.cjs",
    "const planted = 1;\n".repeat(1001),
  );
  expectFailure(
    run(tree, { rules: SIZE }),
    "NEW file-size: tests/architecture/planted.cjs has 1001 lines, over the limit of 1000",
  );
});

test("a file at the limit passes", () => {
  const tree = scratch();
  write(tree, "app/src/content/planted.rs", "fn planted() {}\n".repeat(1000));
  expectPass(run(tree, { rules: SIZE }));
});

test("shrinking a known large file tells you to lower its recorded limit", () => {
  const { tree, before } = large();
  edit(tree, "app/src/tests.rs", (text) => text.replace(/\n[^\n]*\n$/, "\n"));
  expectFailure(
    run(tree, {
      rules: SIZE,
      known: known({ id: "file-size: app/src/tests.rs", limit: before }),
    }),
    `STALE file-size: app/src/tests.rs has ${before - 1} lines, lower its recorded limit from ${before} to ${before - 1} in known-violations.yaml`,
  );
});

test("a large file that is not recorded fails", () => {
  const { tree } = large();
  expectFailure(
    run(tree, { rules: SIZE }),
    "NEW file-size: app/src/tests.rs has",
  );
});

const CHILDREN = rulesOf("no-child-cycles");
const CHILD_CYCLE =
  "rs:voyager_app::content <-> rs:voyager_app::content::package";
const CORE_CALLS =
  "rs:voyager_app::client <-> rs:voyager_app::client::core_calls";

function mutual() {
  return scratch({
    "app/src/client.rs":
      "pub mod core_calls;\nuse crate::client::core_calls::dial;\npub fn go() {\n    dial();\n}\n",
    "app/src/client/core_calls.rs":
      "use crate::client::go;\npub fn dial() {\n    go();\n}\n",
  });
}

test("a parent and child that use each other fail when not recorded, as #151 did", () => {
  const tree = mutual();
  expectFailure(
    run(tree, { rules: CHILDREN }),
    `NEW no-child-cycles: ${CORE_CALLS}`,
  );
  expectPass(
    run(tree, {
      rules: CHILDREN,
      known: known({ id: `no-child-cycles: ${CORE_CALLS}` }),
    }),
  );
});

test("a child that starts using its parent fails", () => {
  const tree = scratch();
  expectPass(run(tree, { rules: CHILDREN }));
  edit(
    tree,
    "app/src/content/package.rs",
    (text) => `${text}\nuse super::Shape as _planted;\n`,
  );
  expectFailure(
    run(tree, { rules: CHILDREN }),
    `NEW no-child-cycles: ${CHILD_CYCLE}`,
  );
});

test("a recorded child cycle that is gone fails as stale", () => {
  expectFailure(
    run(scratch(), {
      rules: CHILDREN,
      known: known({ id: `no-child-cycles: ${CHILD_CYCLE}` }),
    }),
    `STALE no-child-cycles: ${CHILD_CYCLE}`,
  );
});

test("child mode on an edge kind without parents is refused", () => {
  const rules = rulesOf("no-child-cycles").replace(
    "check: acyclic\n    kind: uses\n    children: true",
    "check: acyclic\n    kind: imports\n    children: true",
  );
  const result = run(scratch(), { rules });
  assert.notStrictEqual(result.status, 0);
  assert.match(result.err, /No parent and child modules for edge kind imports/);
});

const PLANTED = "planted-literal-has-one-home";
const MARKER = "planted_marker";
const FAILING = `NEW ${PLANTED}: "${MARKER}" in`;
const PLANTED_FUNCTION = `\nfn planted_type() -> &'static str {\n    "${MARKER}"\n}\n`;

function plantedRule(tests) {
  return `rules:
  - id: ${PLANTED}
    principle: one-source-for-each-fact
    check: forbid_literal
    literals: [${MARKER}]
    owner: app/src/lib.rs
    roots: ['app/src/**']
${tests}`;
}

const SKIPPING = plantedRule("    tests: skip\n");
const SCANNING = plantedRule("    tests: scan\n");

test("a literal scattered across files fails", () => {
  const tree = scratch();
  for (const file of ["app/src/panels.rs", "app/src/context.rs"])
    append(tree, file, PLANTED_FUNCTION);
  expectFailure(
    run(tree, { rules: SKIPPING }),
    `${FAILING} app/src/panels.rs has 1 literals, over the limit of 0`,
    `${FAILING} app/src/context.rs has 1 literals, over the limit of 0`,
  );
});

test("a recorded file that gains another literal fails", () => {
  const recorded = known({
    id: `${PLANTED}: "${MARKER}" in app/src/panels.rs`,
    limit: 2,
  });
  const tree = scratch();
  append(
    tree,
    "app/src/panels.rs",
    `${PLANTED_FUNCTION}${PLANTED_FUNCTION.replace("planted_type", "planted_again")}`,
  );
  expectPass(run(tree, { rules: SKIPPING, known: recorded }));
  append(
    tree,
    "app/src/panels.rs",
    PLANTED_FUNCTION.replace("planted_type", "planted_third"),
  );
  expectFailure(
    run(tree, { rules: SKIPPING, known: recorded }),
    `${FAILING} app/src/panels.rs has 3 literals, over its recorded limit of 2`,
  );
});

test("the literal in its owner, in comments and inside longer strings passes", () => {
  const tree = scratch();
  append(tree, "app/src/lib.rs", `\npub const PLANTED: &str = "${MARKER}";\n`);
  append(
    tree,
    "app/src/panels.rs",
    `\n// "${MARKER}"\nfn planted_text() -> &'static str {\n    "${MARKER}.md"\n}\n`,
  );
  expectPass(run(tree, { rules: SKIPPING }));
});

test("rule scope skips the literal in test files and test modules", () => {
  const tree = scratch();
  append(tree, "app/src/core_slot_tests.rs", PLANTED_FUNCTION);
  append(
    tree,
    "app/src/panels.rs",
    `\n#[cfg(test)]\nmod planted {\n    fn planted_type() -> &'static str {\n        "${MARKER}"\n    }\n}\n`,
  );
  expectPass(run(tree, { rules: SKIPPING }));
});

test("rule scope that scans tests fails on the literal in a test file", () => {
  const tree = scratch();
  append(tree, "app/src/tests.rs", PLANTED_FUNCTION);
  expectFailure(
    run(tree, { rules: SCANNING }),
    `${FAILING} app/src/tests.rs has`,
  );
});

test("a literal rule without a stated test scope is refused", () => {
  const result = run(scratch(), { rules: plantedRule("") });
  assert.notStrictEqual(result.status, 0);
  assert.match(
    result.err,
    new RegExp(`${PLANTED}: forbid_literal needs tests set to skip or scan`),
  );
});

test("the literal in a nested module of a root fails", () => {
  const tree = scratch();
  append(tree, "app/src/content/requests.rs", PLANTED_FUNCTION);
  expectFailure(
    run(tree, { rules: SKIPPING }),
    `${FAILING} app/src/content/requests.rs has 1 literals, over the limit of 0`,
  );
});

test("a missing rules file names the file and exits without a stack trace", () => {
  const result = main(["--rules", "/nonexistent/rules.yaml"], () =>
    snapshotOf(scratch()),
  );
  assert.strictEqual(result.status, 2);
  assert.match(result.err, /^architecture gate: .*\/nonexistent\/rules\.yaml/);
  assert.doesNotMatch(result.err, /\n\s+at /);
});

const LEAK = "agent-names-stay-in-adapters";
const NAMES = rulesOf(LEAK);
const PLANTS = [
  [
    "a quoted name",
    "app/src/lib.rs",
    '\nfn planted(name: &str) -> bool {\n    name == "claude"\n}\n',
    `${LEAK}: claude in app/src/lib.rs has 1 literals, over the limit of 0`,
  ],
  [
    "an enum variant",
    "app/src/lib.rs",
    "\nenum PlantedKind {\n    Claude,\n}\n",
    `${LEAK}: claude in app/src/lib.rs has 1 literals, over the limit of 0`,
  ],
  [
    "an identifier",
    "app/src/lib.rs",
    "\nfn codex_output() {}\n",
    `${LEAK}: codex in app/src/lib.rs has 1 literals, over the limit of 0`,
  ],
  [
    "a branch in the launch catalog",
    "app/src/launch.rs",
    '\nfn planted(name: &str) -> bool {\n    name == "claude"\n}\n',
    `${LEAK}: claude in app/src/launch.rs has 1 literals, over the limit of 0`,
  ],
  [
    "a name in the canvas",
    "desktop/canvas/regions.ts",
    '\nexport const planted = (name: string) => name === "claude";\n',
    `${LEAK}: claude in desktop/canvas/regions.ts has 1 literals, over the limit of 0`,
  ],
];

for (const [form, file, text, message] of PLANTS) {
  test(`${form} outside an adapter fails the agent-name rule`, () => {
    const tree = scratch();
    append(tree, file, text);
    expectFailure(run(tree, { rules: NAMES }), message);
  });
}

test("an agent name inside its adapter passes", () => {
  const tree = scratch();
  append(
    tree,
    "app/src/voyager_agent/codex.rs",
    `\nfn planted(name: &str) -> bool {\n    name == "claude"\n}\n`,
  );
  expectPass(run(tree, { rules: NAMES }));
});

test("a new Python proving script fails and names the native environment", () => {
  const tree = scratch();
  write(tree, "tests/native/proof_planted.py", "print('planted')\n");
  write(tree, "experiments/planted/run.py", "print('planted')\n");
  const result = run(tree, { rules: rulesOf("no-new-python-proving") });
  expectFailure(
    result,
    "NEW no-new-python-proving: tests/native/proof_planted.py (tests/native/proof_planted.py), extend the native environment in tests/native instead of adding a Python script",
  );
  assert.ok(!result.out.includes("experiments/planted/run.py"), result.out);
});

const PRINCIPLES = principleIds(
  fs.readFileSync(
    path.join(__dirname, "../native/declared-invariants.toml"),
    "utf8",
  ),
);

test("every committed rule names a principle that the declared invariants hold", () => {
  assert.strictEqual(PRINCIPLES.length, 11);
  const rules = parse(
    fs.readFileSync(path.join(__dirname, "rules.yaml"), "utf8"),
  ).rules;
  assert.ok(rules.length > 0);
  for (const rule of rules)
    assert.ok(
      PRINCIPLES.includes(rule.principle),
      `${rule.id} names ${rule.principle}`,
    );
});

test("a rule that names no principle is refused", () => {
  const rules = rulesOf("no-experiment-includes").replace(
    /\n    principle: [^\n]*/,
    "",
  );
  assert.ok(!rules.includes("principle:"), rules);
  const result = run(scratch(), { rules });
  assert.strictEqual(result.status, 2, result.out + result.err);
  assert.match(result.err, /Rule no-experiment-includes names no principle/);
});

test("a rule that names a misspelt principle is refused with the real ones", () => {
  const rules = rulesOf("no-experiment-includes").replace(
    "one-source-for-each-fact",
    "one-source-for-each-fac",
  );
  const result = run(scratch(), { rules });
  assert.strictEqual(result.status, 2, result.out + result.err);
  assert.match(
    result.err,
    /names unknown principle one-source-for-each-fac, use one of programs-outlive-views, .*checks-tell-the-truth/,
  );
});

test("principle ids come from the principle entries only", () => {
  const toml = [
    '[[principle]]\nid = "first"\nsays = "x"\n',
    '[[principle.clause]]\nsays = "y"\n',
    '[[invariant]]\nid = "not-this"\n',
    '[[principle]]\nsays = "z"\nid = "second"\n',
    '[[envelope]]\nid = "nor-this"\n',
  ].join("\n");
  assert.deepStrictEqual(principleIds(toml), ["first", "second"]);
});

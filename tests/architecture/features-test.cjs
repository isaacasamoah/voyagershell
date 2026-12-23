const assert = require("node:assert");
const { execFileSync, spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { after, test } = require("node:test");
const { build, main, mapText, pageText, verify } = require("./features.cjs");
const { parse } = require("./yaml.cjs");

const temporary = [];
after(() => {
  for (const directory of temporary)
    fs.rmSync(directory, { recursive: true, force: true });
});

const row = (id, name, sources, journeys) => `[[feature]]
id = "${id}"
name = "${name}"
path = "The ${name} feature."
sources = [${sources.map((source) => `"${source}"`).join(", ")}]
journeys = [${journeys.map((journey) => `"${journey}"`).join(", ")}]
platforms = ["linux"]
behavior = "covered"
performance = "none"
visual = "none"
debug = "covered"
`;

const INPUTS = {
  "tests/native/features.toml": [
    row("portals", "Portals", ["app/src/scope.rs"], ["portals"]),
    row("clipboard", "Clipboard", ["app/src/panels.rs"], ["workspace"]),
    row("chat", "Chat", ["app/src/chat.rs"], ["workspace"]),
    row(
      "verification-environment",
      "Verification environment",
      ["tests/native/src/lib.rs"],
      [],
    ),
  ].join("\n"),
  "architecture/atlas-features.yaml": `groups:
  - id: core-adapter
    name: Core adapter
    plain: 'Where the app meets Core.'
    features: [portals]
  - id: platform
    name: Platform
    plain: 'What the app needs from the machine.'
    features: [clipboard, chat, verification-environment]
checks:
  - feature: verification-environment
    run: cargo test --locked --manifest-path tests/native/Cargo.toml
`,
  "tests/architecture/vocabulary.yaml": `settings:
  generated:
    - 'contract/generated/**'
contexts:
  - id: placement
    guide: docs/voice.md
    owns: [app/src/scope.rs, app/src/panels.rs]
  - id: conversation-provider
    guide: docs/voice.md
    owns: [app/src/chat.rs, app/src/omni.rs]
  - id: verification
    guide: README.md
    owns: [tests/native/]
`,
  ".github/workflows/checks.yml": `jobs:
  checks:
    steps:
      - run: npm test
      - run: cargo test --locked --manifest-path tests/native/Cargo.toml
`,
  "tests/native/src/journey.rs": `Journey::Portals => "portals" in "portals.rs",
Journey::Workspace => "workspace" in "workspace.rs",
`,
  "tests/native/declared-invariants.toml": "",
  "tests/native/doc-map.toml": `[[section]]
doc = "README.md"
sources = []

[[section]]
doc = "README.md#first-steps"
sources = ["app/src/panels.rs"]

[[section]]
doc = "docs/voice.md"
sources = []

[[section]]
doc = "docs/voice.md#where-the-files-are-found"
sources = ["app/src/chat.rs", "app/src/omni.rs", "app/src/scope.rs"]
`,
  "README.md": "# Voyager\n\n## First steps\n\nInstall it.\n",
  "docs/voice.md":
    "# Voice\n\n## Where the files are found\n\nSee `app/src/chat.rs`.\n",
  "docs/glossary.md":
    "# Glossary\n\nGenerated from `table.yaml` by a script.\n",
  "app/src/scope.rs": "",
  "app/src/panels.rs": "",
  "app/src/chat.rs": "",
  "app/src/omni.rs": "",
  "tests/native/src/lib.rs": "",
};

function treeOf(files) {
  return {
    files: Object.keys(files).sort(),
    read: (file) => files[file],
  };
}

function generated(files) {
  const model = build(treeOf(files));
  return {
    ...files,
    "architecture/features.yaml": mapText(model),
    "docs/features.md": pageText(model),
  };
}

const scratch = () => generated(INPUTS);

function edit(files, file, change) {
  assert.ok(file in files, `${file} is not in the tree`);
  files[file] = change(files[file]);
}

function check(files) {
  const lines = [];
  const status = verify(treeOf(files), (line) => lines.push(`${line}\n`));
  return { status, out: lines.join("") };
}

function fails(result, ...named) {
  assert.strictEqual(result.status, 1, result.out);
  for (const text of named)
    assert.ok(result.out.includes(text), `${text} missing from\n${result.out}`);
}

const ADDED = `
[[feature]]
id = "planted-feature"
name = "Planted feature"
path = "A feature added without regenerating."
sources = ["app/src/scope.rs"]
journeys = ["workspace"]
platforms = ["linux"]
behavior = "covered"
performance = "none"
visual = "none"
debug = "covered"
`;

test("committed outputs that match their inputs pass", () => {
  const result = check(scratch());
  assert.strictEqual(result.status, 0, result.out);
  assert.strictEqual(result.out, "PASS 4 features, 1 proven by its tests\n");
});

test("an unknown option fails and names the valid ones", () => {
  for (const extra of [
    ["--base", "origin/main"],
    ["--ran", "workspace"],
  ]) {
    const lines = [];
    assert.strictEqual(
      main(extra, (line) => lines.push(line)),
      1,
    );
    assert.deepStrictEqual(lines, [
      `FAIL Unknown option ${extra[0]}, the valid options are --write and --repository DIR`,
    ]);
  }
});

test("a feature row added without regenerating fails and names it", () => {
  const files = scratch();
  edit(files, "tests/native/features.toml", (text) => text + ADDED);
  edit(files, "architecture/atlas-features.yaml", (text) =>
    text.replace("[clipboard,", "[planted-feature, clipboard,"),
  );
  fails(
    check(files),
    "FAIL architecture/features.yaml differs from its inputs for planted-feature",
  );
});

test("a missing generated page is named", () => {
  const files = scratch();
  delete files["docs/features.md"];
  fails(
    check(files),
    "FAIL docs/features.md is missing, run npm run features:generate",
  );
});

test("a registry row without a field fails and names it", () => {
  const files = scratch();
  edit(files, "tests/native/features.toml", (text) =>
    text.replace('debug = "covered"\n', ""),
  );
  fails(check(files), "portals: tests/native/features.toml lacks debug");
});

test("a registry row with an unknown field fails and names it", () => {
  const files = scratch();
  edit(files, "tests/native/features.toml", (text) =>
    text.replace('debug = "covered"\n', 'debug = "covered"\nextra = "x"\n'),
  );
  fails(
    check(files),
    "portals: tests/native/features.toml has unknown field extra",
  );
});

test("a feature id used twice fails and names it", () => {
  const files = scratch();
  edit(
    files,
    "tests/native/features.toml",
    (text) => text + ADDED.replace("planted-feature", "portals"),
  );
  fails(check(files), "portals: duplicate feature id");
});

test("a tier that is neither covered nor none fails and names it", () => {
  const files = scratch();
  edit(files, "tests/native/features.toml", (text) =>
    text.replace('behavior = "covered"', 'behavior = "maybe"'),
  );
  fails(check(files), "portals: behavior is maybe, use covered or none");
});

test("a group id used twice fails and names it", () => {
  const files = scratch();
  edit(files, "architecture/atlas-features.yaml", (text) =>
    text.replace("id: platform", "id: core-adapter"),
  );
  fails(
    check(files),
    "architecture/atlas-features.yaml: duplicate group core-adapter",
  );
});

test("a guide that does not exist fails and names it", () => {
  const files = scratch();
  delete files["docs/voice.md"];
  fails(check(files), "portals: doc docs/voice.md does not exist");
});

test("a feature with no journey fails and names it", () => {
  const files = scratch();
  edit(files, "tests/native/features.toml", (text) =>
    text.replace('journeys = ["portals"]', "journeys = []"),
  );
  fails(check(files), "FAIL portals has no journey");
});

test("a feature naming a journey that does not exist fails", () => {
  const files = scratch();
  edit(files, "tests/native/features.toml", (text) =>
    text.replace('journeys = ["portals"]', 'journeys = ["portalz"]'),
  );
  fails(check(files), "FAIL portals: native journey portalz does not exist");
});

test("a feature whose files are in no context has no owner", () => {
  const files = scratch();
  edit(
    files,
    "tests/native/features.toml",
    (text) => text + ADDED.replace("app/src/scope.rs", "docs/glossary.md"),
  );
  edit(files, "architecture/atlas-features.yaml", (text) =>
    text.replace("[clipboard,", "[planted-feature, clipboard,"),
  );
  fails(check(files), "FAIL planted-feature has no owner");
});

test("a feature in no group fails and names it", () => {
  const files = scratch();
  edit(files, "tests/native/features.toml", (text) => text + ADDED);
  fails(check(files), "FAIL planted-feature is in no group");
});

test("a feature in two groups fails", () => {
  const files = scratch();
  edit(files, "architecture/atlas-features.yaml", (text) =>
    text.replace("features: [portals]", "features: [portals, clipboard]"),
  );
  fails(check(files), "clipboard is in groups core-adapter and platform");
});

test("a source glob that matches nothing fails", () => {
  const files = scratch();
  edit(files, "tests/native/features.toml", (text) =>
    text.replace('"app/src/chat.rs"', '"app/src/chatt*.rs"'),
  );
  fails(check(files), "FAIL chat: app/src/chatt*.rs matches no file");
});

test("a missing input is named without a stack trace", () => {
  const files = scratch();
  delete files["tests/native/features.toml"];
  const result = check(files);
  fails(result, "FAIL Missing input tests/native/features.toml");
  assert.ok(!/\n\s+at /.test(result.out), result.out);
});

test("an empty registry fails with a clear result", () => {
  const files = scratch();
  files["tests/native/features.toml"] = "";
  fails(check(files), "is not in tests/native/features.toml");
});

test("a malformed registry names the line", () => {
  const files = scratch();
  edit(files, "tests/native/features.toml", (text) =>
    text.replace('behavior = "covered"', "behavior = covered"),
  );
  fails(check(files), "line 8: only strings and string lists");
});

test("running twice gives identical output", () => {
  const files = scratch();
  assert.deepStrictEqual(check(files), check(files));
});

test("a feature with every tier none and no check no longer passes", () => {
  const files = scratch();
  edit(files, "architecture/atlas-features.yaml", (text) =>
    text.replace(/\nchecks:[\s\S]*$/, "\n"),
  );
  fails(
    check(files),
    "FAIL verification-environment has no journey, name one in tests/native/features.toml or a CI check in architecture/atlas-features.yaml",
  );
});

test("a named check that CI does not run fails", () => {
  const files = scratch();
  edit(files, "architecture/atlas-features.yaml", (text) =>
    text.replace("cargo test --locked", "cargo test"),
  );
  fails(
    check(files),
    'verification-environment: check "cargo test --manifest-path tests/native/Cargo.toml" is not a run step',
  );
});

test("an empty atlas file reports its groups cleanly", () => {
  const files = scratch();
  files["architecture/atlas-features.yaml"] = "";
  const result = check(files);
  fails(result, "is in no group");
  assert.ok(!result.out.includes("Cannot read properties"), result.out);
});

test("a CI check on a feature that names a journey fails", () => {
  const files = scratch();
  edit(files, "architecture/atlas-features.yaml", (text) =>
    text.replace(
      "checks:\n",
      "checks:\n  - feature: portals\n    run: npm test\n",
    ),
  );
  fails(
    check(files),
    "FAIL portals names a journey, so it cannot take a CI check in architecture/atlas-features.yaml",
  );
});

const INVARIANT = `
[[invariant]]
id = "planted-invariant"
says = "A planted rule."
kind = "user"
owner = "placement"
source = "a test"
features = ["portals"]
guard = ["gate:file-size"]
check = ["journey:portals/close-portal", "test:app/x.rs#y"]
formal = ["core-viewers:SlotsWithinLimit"]
formal_why = "A planted defect."
confidence = "inferred"
`;

function invariantsOf(files, feature) {
  const map = parse(mapText(build(treeOf(files))));
  return map.features.find((entry) => entry.id === feature).invariants;
}

test("a feature shows each declared invariant that names it, with its guards, checks and journeys", () => {
  const files = scratch();
  edit(
    files,
    "tests/native/declared-invariants.toml",
    (text) => text + INVARIANT,
  );
  const planted = invariantsOf(files, "portals").find(
    (entry) => entry.id === "planted-invariant",
  );
  assert.deepStrictEqual(planted, {
    id: "planted-invariant",
    kind: "user",
    says: "A planted rule.",
    owner: "placement",
    guards: ["gate:file-size"],
    checks: ["journey:portals/close-portal", "test:app/x.rs#y"],
    formal: ["core-viewers:SlotsWithinLimit"],
    journeys: ["portals"],
  });
  assert.ok(
    !invariantsOf(files, "clipboard").some(
      (entry) => entry.id === "planted-invariant",
    ),
  );
});

test("a declared invariant naming an unknown feature fails and names it", () => {
  const files = scratch();
  edit(
    files,
    "tests/native/declared-invariants.toml",
    (text) => text + INVARIANT.replace('["portals"]', '["portalz"]'),
  );
  fails(
    check(files),
    "FAIL tests/native/declared-invariants.toml: invariant planted-invariant names feature portalz, which is not in tests/native/features.toml; use a feature id from it",
  );
});

test("a new guide section with no doc map entry fails and offers a stub from the code it names", () => {
  const files = scratch();
  edit(
    files,
    "docs/voice.md",
    (text) =>
      `${text}\n## Cold start\n\nThe engine starts in \`app/src/omni.rs\`.\n`,
  );
  fails(
    check(files),
    'tests/native/doc-map.toml has no entry for docs/voice.md#cold-start. Add one that lists the code the section describes, starting from [[section]] doc = "docs/voice.md#cold-start" sources = ["app/src/omni.rs"]',
  );
});

test("a doc map entry for a renamed section fails and says to rename it", () => {
  const files = scratch();
  edit(files, "README.md", (text) =>
    text.replace("## First steps", "## Get started"),
  );
  fails(
    check(files),
    "README.md#first-steps is not a section of README.md",
    "has no entry for README.md#get-started",
  );
});

test("a doc map source that matches nothing fails", () => {
  const files = scratch();
  edit(files, "tests/native/doc-map.toml", (text) =>
    text.replace(
      'doc = "docs/voice.md#where-the-files-are-found"\nsources = [',
      'doc = "docs/voice.md#where-the-files-are-found"\nsources = ["app/src/gone.rs", ',
    ),
  );
  fails(check(files), "lists app/src/gone.rs, which matches no file");
});

test("a new source file in no doc section fails until a section or the undocumented list names it", () => {
  const files = scratch();
  files["app/src/planted_home.rs"] = "";
  fails(
    check(files),
    "FAIL app/src/planted_home.rs is in no doc section. Add it to the sources of the section in tests/native/doc-map.toml that describes it, or list it under [[undocumented]] with the reason no doc needs to",
  );
  edit(
    files,
    "tests/native/doc-map.toml",
    (text) =>
      `${text}\n[[undocumented]]\npath = "app/src/planted_home.rs"\nreason = ""\n`,
  );
  fails(check(files), "undocumented app/src/planted_home.rs needs a reason");
  edit(files, "tests/native/doc-map.toml", (text) =>
    text.replace('reason = ""', 'reason = "A planted file for this test."'),
  );
  assert.strictEqual(check(generated(files)).status, 0);
});

test("a new test file needs no doc section", () => {
  const files = scratch();
  files["app/src/planted_tests.rs"] = "";
  const result = check(files);
  assert.strictEqual(result.status, 0, result.out);
});

test("repeated headings get numbered anchors and fenced lines are not headings", () => {
  const { sections, slug } = require("./doc-map.cjs");
  const found = sections(
    "Intro\n## Step 1. Build the `app`\n```sh\n## not a heading\n```\n### Checks\n## Checks\n",
  ).map((section) => section.anchor);
  assert.deepStrictEqual(found, [
    "",
    "step-1-build-the-app",
    "checks",
    "checks-1",
  ]);
  assert.strictEqual(slug("Choose Voyager's agent"), "choose-voyagers-agent");
});

test("the command checks, writes and rechecks a repository on disk", () => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "features-run-"));
  temporary.push(directory);
  for (const [file, text] of Object.entries(INPUTS)) {
    fs.mkdirSync(path.dirname(path.join(directory, file)), {
      recursive: true,
    });
    fs.writeFileSync(path.join(directory, file), text);
  }
  execFileSync("git", ["init", "-q"], { cwd: directory });
  const command = (...extra) => {
    const result = spawnSync(
      "node",
      [
        path.join(__dirname, "features.cjs"),
        "--repository",
        directory,
        ...extra,
      ],
      { encoding: "utf8" },
    );
    return { status: result.status, out: result.stdout, err: result.stderr };
  };
  const missing = command();
  assert.strictEqual(missing.status, 1, missing.out + missing.err);
  assert.match(missing.out, /FAIL architecture\/features.yaml is missing/);
  const written = command("--write");
  assert.strictEqual(written.status, 0, written.out + written.err);
  assert.match(
    written.out,
    /^wrote architecture\/features.yaml and docs\/features.md for 4 features\n$/,
  );
  const rechecked = command();
  assert.strictEqual(rechecked.status, 0, rechecked.out + rechecked.err);
  assert.strictEqual(rechecked.out, "PASS 4 features, 1 proven by its tests\n");
  assert.strictEqual(rechecked.err, "");
});

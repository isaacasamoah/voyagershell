const assert = require("node:assert");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");
const { test } = require("node:test");
const { ROOT, ENV, copy: scratch, editCopy: edit } = require("./fixture.cjs");
const { parse } = require("./yaml.cjs");

const SCRIPT = path.join(__dirname, "features.cjs");

function check(directory, extra = [], env = {}) {
  const result = spawnSync(
    "node",
    [SCRIPT, "--repository", directory, ...extra],
    { encoding: "utf8", env: { ...ENV, ...env } },
  );
  return { status: result.status, out: result.stdout, err: result.stderr };
}

function generate(directory) {
  const result = check(directory, ["--write"]);
  assert.strictEqual(result.status, 0, result.out + result.err);
}

function fails(result, ...named) {
  assert.strictEqual(result.status, 1, result.out + result.err);
  assert.strictEqual(result.err, "");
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
python = []
behavior = "covered"
performance = "none"
visual = "none"
debug = "covered"
`;

test("the committed map and page match their inputs", () => {
  const result = check(ROOT);
  assert.strictEqual(result.status, 0, result.out + result.err);
  assert.match(result.out, /^PASS 33 features, 1 proven by its tests\n$/);
});

test("an unknown option fails and names the valid ones", () => {
  for (const extra of [
    ["--base", "origin/main"],
    ["--ran", "workspace"],
  ])
    fails(
      check(ROOT, extra),
      `Unknown option ${extra[0]}, the valid options are --write and --repository DIR`,
    );
});

test("a feature row added without regenerating fails and names it", () => {
  const directory = scratch();
  edit(directory, "tests/native/features.toml", (text) => text + ADDED);
  edit(directory, "architecture/atlas-features.yaml", (text) =>
    text.replace("[clipboard]", "[clipboard, planted-feature]"),
  );
  fails(
    check(directory),
    "FAIL architecture/features.yaml differs from its inputs for planted-feature",
  );
});

test("a feature with no journey fails and names it", () => {
  const directory = scratch();
  edit(directory, "tests/native/features.toml", (text) => text.replace());
  edit(directory, "tests/native/features.toml", (text) =>
    text
      .replace('journeys = ["portals"]', "journeys = []")
      .replace('python = ["portal-terminal"]', "python = []"),
  );
  fails(check(directory), "FAIL portals has no journey");
});

test("a feature naming a journey that does not exist fails", () => {
  const directory = scratch();
  edit(directory, "tests/native/features.toml", (text) =>
    text.replace('journeys = ["portals"]', 'journeys = ["portalz"]'),
  );
  fails(
    check(directory),
    "FAIL portals: native journey portalz does not exist",
  );
});

test("a feature whose files are in no context has no owner", () => {
  const directory = scratch();
  edit(
    directory,
    "tests/native/features.toml",
    (text) => text + ADDED.replace("app/src/scope.rs", "docs/glossary.md"),
  );
  edit(directory, "architecture/atlas-features.yaml", (text) =>
    text.replace("[clipboard]", "[clipboard, planted-feature]"),
  );
  fails(check(directory), "FAIL planted-feature has no owner");
});

test("a feature in no group fails and names it", () => {
  const directory = scratch();
  edit(directory, "tests/native/features.toml", (text) => text + ADDED);
  fails(check(directory), "FAIL planted-feature is in no group");
});

test("a feature in two groups fails", () => {
  const directory = scratch();
  edit(directory, "architecture/atlas-features.yaml", (text) =>
    text.replace("[core-reports]", "[core-reports, clipboard]"),
  );
  fails(check(directory), "clipboard is in groups core-adapter and platform");
});

test("a source glob that matches nothing fails", () => {
  const directory = scratch();
  edit(directory, "tests/native/features.toml", (text) =>
    text.replace('"app/src/chat.rs"', '"app/src/chatt*.rs"'),
  );
  fails(check(directory), "FAIL chat: app/src/chatt*.rs matches no file");
});

test("a missing input is named without a stack trace", () => {
  const directory = scratch();
  fs.rmSync(path.join(directory, "tests/native/features.toml"));
  fails(check(directory), "FAIL Missing input tests/native/features.toml");
});

test("an empty registry fails with a clear result", () => {
  const directory = scratch();
  fs.writeFileSync(path.join(directory, "tests/native/features.toml"), "");
  fails(check(directory), "is not in tests/native/features.toml");
});

test("a malformed registry names the line", () => {
  const directory = scratch();
  edit(directory, "tests/native/features.toml", (text) =>
    text.replace('behavior = "covered"', "behavior = covered"),
  );
  fails(check(directory), "line 9: only strings and string lists");
});

test("running twice gives identical output and writes nothing", () => {
  const first = check(ROOT);
  const second = check(ROOT);
  assert.deepStrictEqual(second, first);
});

test("a feature with every tier none and no check no longer passes", () => {
  const directory = scratch();
  edit(directory, "architecture/atlas-features.yaml", (text) =>
    text.replace(/\nchecks:[\s\S]*$/, "\n"),
  );
  fails(
    check(directory),
    "FAIL verification-environment has no journey, name one in tests/native/features.toml or a CI check in architecture/atlas-features.yaml",
  );
});

test("a named check that CI does not run fails", () => {
  const directory = scratch();
  edit(directory, "architecture/atlas-features.yaml", (text) =>
    text.replace("cargo test --locked", "cargo test"),
  );
  fails(
    check(directory),
    'verification-environment: check "cargo test --manifest-path tests/native/Cargo.toml" is not a run step',
  );
});

test("an empty atlas file reports its groups cleanly", () => {
  const directory = scratch();
  fs.writeFileSync(
    path.join(directory, "architecture/atlas-features.yaml"),
    "",
  );
  const result = check(directory);
  fails(result, "is in no group");
  assert.ok(!result.out.includes("Cannot read properties"), result.out);
});

test("a CI check on a feature that names a journey fails", () => {
  const directory = scratch();
  edit(directory, "architecture/atlas-features.yaml", (text) =>
    text.replace(
      "checks:\n",
      "checks:\n  - feature: portals\n    run: npm test\n",
    ),
  );
  fails(
    check(directory),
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

function invariantsOf(directory, feature) {
  const map = parse(
    fs.readFileSync(path.join(directory, "architecture/features.yaml"), "utf8"),
  );
  return map.features.find((entry) => entry.id === feature).invariants;
}

test("a feature shows each declared invariant that names it, with its guards, checks and journeys", () => {
  const directory = scratch();
  edit(
    directory,
    "tests/native/declared-invariants.toml",
    (text) => text + INVARIANT,
  );
  generate(directory);
  const planted = invariantsOf(directory, "portals").find(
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
    !invariantsOf(directory, "clipboard").some(
      (entry) => entry.id === "planted-invariant",
    ),
  );
});

test("a declared invariant naming an unknown feature fails and names it", () => {
  const directory = scratch();
  edit(
    directory,
    "tests/native/declared-invariants.toml",
    (text) => text + INVARIANT.replace('["portals"]', '["portalz"]'),
  );
  fails(
    check(directory),
    "FAIL tests/native/declared-invariants.toml: invariant planted-invariant names feature portalz, which is not in tests/native/features.toml; use a feature id from it",
  );
});

test("a new guide section with no doc map entry fails and offers a stub from the code it names", () => {
  const directory = scratch();
  edit(
    directory,
    "docs/voice.md",
    (text) =>
      `${text}\n## Cold start\n\nThe engine starts in \`app/src/omni.rs\`.\n`,
  );
  fails(
    check(directory),
    'tests/native/doc-map.toml has no entry for docs/voice.md#cold-start. Add one that lists the code the section describes, starting from [[section]] doc = "docs/voice.md#cold-start" sources = ["app/src/omni.rs"]',
  );
});

test("a doc map entry for a renamed section fails and says to rename it", () => {
  const directory = scratch();
  edit(directory, "README.md", (text) =>
    text.replace("## First steps", "## Get started"),
  );
  fails(
    check(directory),
    "README.md#first-steps is not a section of README.md",
    "has no entry for README.md#get-started",
  );
});

test("a doc map source that matches nothing fails", () => {
  const directory = scratch();
  edit(directory, "tests/native/doc-map.toml", (text) =>
    text.replace(
      'doc = "docs/voice.md#where-the-files-are-found"\nsources = [',
      'doc = "docs/voice.md#where-the-files-are-found"\nsources = ["app/src/gone.rs", ',
    ),
  );
  fails(check(directory), "lists app/src/gone.rs, which matches no file");
});

test("a new source file in no doc section fails until a section or the undocumented list names it", () => {
  const directory = scratch();
  fs.writeFileSync(path.join(directory, "app/src/planted_home.rs"), "");
  fails(
    check(directory),
    "FAIL app/src/planted_home.rs is in no doc section. Add it to the sources of the section in tests/native/doc-map.toml that describes it, or list it under [[undocumented]] with the reason no doc needs to",
  );
  edit(
    directory,
    "tests/native/doc-map.toml",
    (text) =>
      `${text}\n[[undocumented]]\npath = "app/src/planted_home.rs"\nreason = ""\n`,
  );
  fails(
    check(directory),
    "undocumented app/src/planted_home.rs needs a reason",
  );
  edit(directory, "tests/native/doc-map.toml", (text) =>
    text.replace('reason = ""', 'reason = "A planted file for this test."'),
  );
  generate(directory);
  assert.strictEqual(check(directory).status, 0);
});

test("a new test file needs no doc section", () => {
  const directory = scratch();
  fs.writeFileSync(path.join(directory, "app/src/planted_tests.rs"), "");
  assert.strictEqual(check(directory).status, 0, check(directory).out);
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

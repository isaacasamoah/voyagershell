const assert = require("node:assert");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");
const {
  NOTICES,
  PINNED,
  RAN,
  ROOT,
  SKIPPED,
  compare,
  cratesIn,
  firstDifference,
  generate,
  inputs,
  inventorySection,
  mustFail,
  packageDirs,
  read,
  render,
  staleInputs,
  tool,
  toolProblem,
  uncarried,
} = require("./notices.cjs");

const SCRIPT = path.join(__dirname, "notices.cjs");
const CHECKS = fs.readFileSync(
  path.join(ROOT, ".github", "workflows", "checks.yml"),
  "utf8",
);

function scratch(prefix) {
  return fs.mkdtempSync(path.join(os.tmpdir(), prefix));
}

function copyInputs(into) {
  for (const file of inputs(ROOT)) {
    fs.mkdirSync(path.dirname(path.join(into, file)), { recursive: true });
    fs.copyFileSync(path.join(ROOT, file), path.join(into, file));
  }
}

function runScript(args, env = {}) {
  return spawnSync("node", [SCRIPT, ...args], {
    encoding: "utf8",
    env: { ...process.env, ...env },
  });
}

let run = null;
function regenerated() {
  if (!run) {
    const raw = generate(tool());
    const dirs = packageDirs();
    run = { raw, dirs, text: render(ROOT, raw, inventorySection(ROOT, dirs)) };
  }
  return run;
}

function gated(t, body) {
  const problem = toolProblem(tool());
  if (problem !== null) {
    if (mustFail(problem)) {
      assert.fail(`CI must run the regeneration: ${problem}`);
    }
    t.diagnostic(SKIPPED);
    t.skip(SKIPPED);
    return;
  }
  body();
}

test("the committed notices match the locked inputs", () => {
  assert.deepStrictEqual(staleInputs(ROOT, read(ROOT, NOTICES)), []);
});

test("control: a package added to the lock makes the inputs stale, a workspace version bump does not", () => {
  const dir = scratch("notices-control-lock-");
  try {
    copyInputs(dir);
    const lock = path.join(dir, "Cargo.lock");
    const original = fs.readFileSync(lock, "utf8");
    fs.writeFileSync(path.join(dir, NOTICES), render(dir, ""));
    assert.deepStrictEqual(staleInputs(dir, read(dir, NOTICES)), []);

    fs.writeFileSync(
      lock,
      original.replace(
        /(name = "voyager-app"\nversion = )"[^"]+"/,
        '$1"9.9.9"',
      ),
    );
    assert.deepStrictEqual(staleInputs(dir, read(dir, NOTICES)), []);

    fs.writeFileSync(
      lock,
      `${original}\n[[package]]\nname = "added-for-the-control"\nversion = "1.0.0"\nsource = "registry+https://github.com/rust-lang/crates.io-index"\nchecksum = "0000"\n`,
    );
    assert.deepStrictEqual(staleInputs(dir, read(dir, NOTICES)), [
      "Cargo.lock",
    ]);
    const result = runScript(["--inputs-only", "--root", dir]);
    assert.strictEqual(result.status, 1);
    assert.match(result.stderr, /its inputs changed: Cargo\.lock/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("an edited licence template or accepted list makes the inputs stale", () => {
  const dir = scratch("notices-control-inputs-");
  try {
    copyInputs(dir);
    fs.writeFileSync(path.join(dir, NOTICES), render(dir, ""));
    for (const file of ["about.toml", "scripts/notices.hbs"]) {
      const target = path.join(dir, file);
      const original = fs.readFileSync(target, "utf8");
      fs.writeFileSync(target, `${original}\n`);
      assert.deepStrictEqual(
        staleInputs(dir, read(dir, NOTICES)),
        [file],
        file,
      );
      fs.writeFileSync(target, original);
    }
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("a cargo-about of another version is refused", () => {
  const dir = scratch("notices-stub-");
  try {
    const stub = path.join(dir, "cargo-about");
    fs.writeFileSync(stub, '#!/bin/sh\necho "cargo-about 0.9.2"\n', {
      mode: 0o755,
    });
    assert.match(
      toolProblem(stub),
      /reports "cargo-about 0\.9\.2", not "cargo-about 0\.9\.3"/,
    );
    for (const mode of [["--check"], []]) {
      const result = runScript([...mode, "--root", dir], {
        CARGO_ABOUT: stub,
      });
      assert.strictEqual(result.status, 1, mode.join(" "));
      assert.match(result.stderr, /not "cargo-about 0\.9\.3"/);
    }
    assert.match(
      toolProblem(path.join(dir, "missing")),
      /is not installed.*--features cli/,
    );
    assert.strictEqual(
      toolProblem(
        (() => {
          const right = path.join(dir, "right");
          fs.writeFileSync(right, `#!/bin/sh\necho "${PINNED}"\n`, {
            mode: 0o755,
          });
          return right;
        })(),
      ),
      null,
    );
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("a missing or wrong tool fails in CI and may skip elsewhere", () => {
  assert.strictEqual(mustFail("not installed", { CI: "true" }), true);
  assert.strictEqual(mustFail("not installed", {}), false);
  assert.strictEqual(mustFail(null, { CI: "true" }), false);
});

test("the checks workflow installs the pinned cargo-about before npm test", () => {
  const install =
    "cargo install --locked --version 0.9.3 --features cli cargo-about";
  assert.ok(PINNED.endsWith(" 0.9.3"));
  const at = CHECKS.indexOf(install);
  assert.notStrictEqual(at, -1, "the install step");
  assert.ok(
    at < CHECKS.indexOf("- run: npm test\n"),
    "installed before npm test",
  );
});

test("the committed notices equal the regenerated text and a cargo-about is never skipped in CI", (t) => {
  const problem = toolProblem(tool());
  if (problem !== null) {
    if (mustFail(problem)) {
      assert.fail(`CI must run the regeneration: ${problem}`);
    }
    t.diagnostic(SKIPPED);
    t.skip(SKIPPED);
    return;
  }
  assert.strictEqual(
    firstDifference(regenerated().text, read(ROOT, NOTICES)),
    null,
    `${NOTICES} differs from the regenerated text; run npm run notices:generate`,
  );
  t.diagnostic(RAN);
});

test("control: one edited licence line in a copy of the notices fails the comparison", (t) => {
  const problem = toolProblem(tool());
  if (problem !== null) {
    if (mustFail(problem)) {
      assert.fail(`CI must run the regeneration: ${problem}`);
    }
    t.skip(SKIPPED);
    return;
  }
  const dir = scratch("notices-control-text-");
  try {
    copyInputs(dir);
    const copy = path.join(dir, NOTICES);
    fs.copyFileSync(path.join(ROOT, NOTICES), copy);
    const original = fs.readFileSync(copy, "utf8");
    const phrase = "Permission is hereby granted";
    assert.ok(original.includes(phrase), "a licence text to edit");
    fs.writeFileSync(
      copy,
      original.replace(phrase, "Permission is not hereby granted"),
    );
    assert.notStrictEqual(
      firstDifference(regenerated().text, read(dir, NOTICES)),
      null,
    );
    const result = compare(dir, regenerated().text);
    assert.strictEqual(result.status, 1);
    assert.match(
      result.message,
      /differs from the regenerated text at line \d+/,
    );
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

function fakeCrate(dir, files) {
  for (const [name, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(dir, name)), { recursive: true });
    fs.writeFileSync(path.join(dir, name), text);
  }
}

test("control: a notice file that the output does not carry is reported, whatever its name or depth", () => {
  const dir = scratch("notices-control-guard-");
  try {
    const crates = new Map();
    const add = (name, files) => {
      const crateDir = path.join(dir, name);
      fakeCrate(crateDir, files);
      crates.set(`${name} 1.0.0`, crateDir);
    };
    add("plain", { NOTICE: "Copyright Example Corp. Not carried." });
    add("deep", {
      "vendor/x/third-party-notices.TXT": "Deep third party text",
    });
    add("underscore", { THIRD_PARTY: "Underscore text" });
    add("joined", { THIRDPARTYNOTICES: "Joined text" });
    add("licence", { "LICENSE-THIRD-PARTY": "Licence third party text" });
    add("carried", { NOTICES: "Already   carried\ntext" });
    add("statement", { COPYRIGHT: "Only restates the dual licence" });
    add("empty", { NOTICE: "  \n" });
    const found = uncarried(
      [...crates.keys()],
      crates,
      "xx Already carried text yy",
    );
    assert.deepStrictEqual(found.sort(), [
      "deep 1.0.0 vendor/x/third-party-notices.TXT",
      "joined 1.0.0 THIRDPARTYNOTICES",
      "licence 1.0.0 LICENSE-THIRD-PARTY",
      "plain 1.0.0 NOTICE",
      "underscore 1.0.0 THIRD_PARTY",
    ]);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("an inventory entry for a crate that is not in the locked graph is refused", () => {
  assert.throws(
    () => inventorySection(ROOT, new Map()),
    /is not in the locked graph/,
  );
});

test("every notice file of the resolved graph is carried, and a new one is caught", (t) => {
  gated(t, () => {
    const { raw, dirs, text } = regenerated();
    const crates = cratesIn(raw);
    assert.ok(crates.length > 800, `${crates.length} crates read`);
    assert.deepStrictEqual(uncarried(crates, dirs, text), []);
    const dir = scratch("notices-control-crate-");
    try {
      const planted = path.join(dir, "planted");
      fakeCrate(planted, { NOTICE: "A notice that no generated text holds." });
      const withPlanted = new Map(dirs).set("planted 1.0.0", planted);
      assert.deepStrictEqual(
        uncarried([...crates, "planted 1.0.0"], withPlanted, text),
        ["planted 1.0.0 NOTICE"],
      );
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
});

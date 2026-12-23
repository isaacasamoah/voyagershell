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
  compare,
  inputs,
  inventorySection,
  read,
  render,
  staleInputs,
  toolProblem,
  uncarried,
} = require("./notices.cjs");

const SCRIPT = path.join(__dirname, "notices.cjs");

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
    const manifest = path.join(dir, "Cargo.toml");
    fs.writeFileSync(
      manifest,
      fs
        .readFileSync(manifest, "utf8")
        .replace(/(\[workspace\.package\]\nversion = )"[^"]+"/, '$1"9.9.9"'),
    );
    assert.match(fs.readFileSync(manifest, "utf8"), /version = "9\.9\.9"/);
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

test("control: one edited licence line in a copy of the notices fails the comparison", () => {
  const dir = scratch("notices-control-text-");
  try {
    const original = read(ROOT, NOTICES);
    const phrase = "Permission is hereby granted";
    assert.ok(original.includes(phrase), "a licence text to edit");
    fs.writeFileSync(path.join(dir, NOTICES), original);
    assert.deepStrictEqual(compare(dir, original), { status: 0, message: RAN });
    fs.writeFileSync(
      path.join(dir, NOTICES),
      original.replace(phrase, "Permission is not hereby granted"),
    );
    const result = compare(dir, original);
    assert.strictEqual(result.status, 1);
    assert.match(
      result.message,
      /differs from the regenerated text at line \d+/,
    );
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("--base skips the regeneration only when no input changed since that revision", () => {
  const dir = scratch("notices-control-base-");
  try {
    copyInputs(dir);
    fs.mkdirSync(path.join(dir, "scripts"), { recursive: true });
    fs.copyFileSync(SCRIPT, path.join(dir, "scripts", "notices.cjs"));
    fs.writeFileSync(path.join(dir, NOTICES), render(dir, ""));
    const git = (...args) =>
      spawnSync("git", args, { cwd: dir, encoding: "utf8" });
    git("init", "-q");
    git("add", "-A");
    git("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "base");
    const stub = path.join(dir, "old-cargo-about");
    fs.writeFileSync(stub, '#!/bin/sh\necho "cargo-about 0.9.2"\n', {
      mode: 0o755,
    });
    const check = () =>
      runScript(["--check", "--base", "HEAD", "--root", dir], {
        CARGO_ABOUT: stub,
      });
    const unchanged = check();
    assert.strictEqual(unchanged.status, 0, unchanged.stderr);
    assert.match(unchanged.stdout, /no input changed since HEAD/);
    fs.appendFileSync(path.join(dir, "README.md"), "not an input\n");
    assert.strictEqual(check().status, 0);
    fs.appendFileSync(path.join(dir, "about.toml"), "\n");
    const changed = check();
    assert.strictEqual(changed.status, 1);
    assert.match(changed.stderr, /not "cargo-about 0\.9\.3"/);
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

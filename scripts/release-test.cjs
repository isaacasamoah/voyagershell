const assert = require("node:assert");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");

const SCRIPTS = __dirname;
const CRATES = ["app", "contract", "desktop"];
const CHANGELOG = `# Changelog

## [0.2.0] - 2026-12-01

- Second

## [0.1.0] - 2026-11-30

- First
`;
const WORKSPACE = `[workspace]
members = ["app", "contract", "desktop"]

[workspace.package]
version = "0.1.0"

[workspace.dependencies]
serde = { version = "1" }
`;
const CRATE = `[package]
name = "crate"
version.workspace = true
`;
const GH = `#!/bin/sh
echo "gh $*" >> "$FAKE_LOG"
exit 0
`;
const NPM = `#!/bin/sh
echo "npm $*" >> "$FAKE_LOG"
[ "$2" = "$FAKE_NPM_FAIL" ] && exit 1
exit 0
`;
const CARGO = `#!/bin/sh
echo "cargo $*" >> "$FAKE_LOG"
exit 0
`;

function run(command, args, options) {
  const result = spawnSync(command, args, { encoding: "utf8", ...options });
  assert.strictEqual(
    result.error,
    undefined,
    `${command} ${args.join(" ")}: ${result.error}`,
  );
  return result;
}

function git(directory, ...args) {
  const result = run("git", args, { cwd: directory, env: gitEnv() });
  assert.strictEqual(
    result.status,
    0,
    `git ${args.join(" ")}: ${result.stderr}`,
  );
  return result.stdout.trim();
}

function gitEnv(extra = {}) {
  return {
    PATH: process.env.PATH,
    HOME: os.tmpdir(),
    GIT_CONFIG_GLOBAL: "/dev/null",
    GIT_CONFIG_NOSYSTEM: "1",
    GIT_AUTHOR_NAME: "t",
    GIT_AUTHOR_EMAIL: "t@example.test",
    GIT_COMMITTER_NAME: "t",
    GIT_COMMITTER_EMAIL: "t@example.test",
    ...extra,
  };
}

function write(file, text) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text);
}

function fixture() {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "release-test-"));
  const origin = path.join(root, "origin.git");
  const work = path.join(root, "work");
  const bin = path.join(root, "bin");
  const log = path.join(root, "calls.log");
  fs.mkdirSync(bin);
  for (const [name, text] of [
    ["gh", GH],
    ["npm", NPM],
    ["cargo", CARGO],
  ]) {
    write(path.join(bin, name), text);
    fs.chmodSync(path.join(bin, name), 0o755);
  }
  fs.writeFileSync(log, "");
  run("git", ["init", "--bare", "--initial-branch=main", origin]);
  run("git", ["init", "--initial-branch=main", work]);
  fs.copyFileSync(
    path.join(SCRIPTS, "release"),
    path.join(work, "scripts-release"),
  );
  fs.mkdirSync(path.join(work, "scripts"));
  fs.renameSync(
    path.join(work, "scripts-release"),
    path.join(work, "scripts", "release"),
  );
  fs.chmodSync(path.join(work, "scripts", "release"), 0o755);
  fs.copyFileSync(
    path.join(SCRIPTS, "release-data.cjs"),
    path.join(work, "scripts", "release-data.cjs"),
  );
  write(path.join(work, "CHANGELOG.md"), CHANGELOG);
  write(path.join(work, "distribution", "core-version"), "0.1.18\n");
  write(path.join(work, "Cargo.toml"), WORKSPACE);
  for (const crate of CRATES) {
    write(path.join(work, crate, "Cargo.toml"), CRATE);
  }
  git(work, "add", "-A");
  git(work, "commit", "-q", "-m", "Start");
  git(work, "remote", "add", "origin", origin);
  git(work, "push", "-q", "origin", "main");
  return {
    root,
    origin,
    work,
    log,
    calls: () => fs.readFileSync(log, "utf8"),
    release(args, env = {}) {
      return run(path.join(work, "scripts", "release"), args, {
        cwd: work,
        env: gitEnv({
          PATH: `${bin}:${process.env.PATH}`,
          FAKE_LOG: log,
          RELEASE_TODAY: "2026-12-01",
          ...env,
        }),
      });
    },
    originTags: () => git(origin, "tag", "--list"),
    originBranches: () => git(origin, "branch", "--list"),
    cleanup: () => fs.rmSync(root, { recursive: true, force: true }),
  };
}

function withFixture(body) {
  const f = fixture();
  try {
    body(f);
  } finally {
    f.cleanup();
  }
}

function version(f) {
  return fs
    .readFileSync(path.join(f.work, "Cargo.toml"), "utf8")
    .match(/^\[workspace\.package\]\nversion = "(.*)"/m)[1];
}

function refuses(f, args, pattern, env) {
  const result = f.release(args, env);
  assert.strictEqual(result.status, 1, result.stdout + result.stderr);
  assert.match(result.stderr, pattern);
  assert.strictEqual(f.originTags(), "", "no tag reached origin");
  assert.strictEqual(git(f.work, "tag", "--list"), "", "no local tag");
  assert.doesNotMatch(f.calls(), /pr create/);
  return result;
}

test("release refuses what it must before it touches the tree", () => {
  withFixture((f) => {
    refuses(f, ["v0.2.0"], /not a plain version/);
    refuses(f, ["0.3.0"], /no "## \[0.3.0\] - YYYY-MM-DD" entry/);
    write(path.join(f.work, "dirty.txt"), "x");
    refuses(f, ["0.2.0"], /working tree must be clean/);
    fs.rmSync(path.join(f.work, "dirty.txt"));
    git(f.work, "commit", "-q", "--allow-empty", "-m", "Ahead");
    refuses(f, ["0.2.0"], /not at origin\/main/);
    git(f.work, "reset", "-q", "--hard", "origin/main");
    assert.strictEqual(git(f.work, "branch", "--list", "release/*"), "");
  });
});

test("release refuses an entry dated after today and accepts one dated today", () => {
  withFixture((f) => {
    refuses(
      f,
      ["0.2.0"],
      /dated 2026-12-01, which is after today \(2026-11-30\)/,
      {
        RELEASE_TODAY: "2026-11-30",
      },
    );
    assert.strictEqual(git(f.work, "branch", "--list", "release/*"), "");
    const result = f.release(["0.2.0"], { RELEASE_TODAY: "2026-12-01" });
    assert.strictEqual(result.status, 0, result.stdout + result.stderr);
  });
});

test("release reads today from the clock when it is not told", () => {
  withFixture((f) => {
    write(
      path.join(f.work, "CHANGELOG.md"),
      `## [0.3.0] - 2999-01-01\n\n- Far away\n\n${CHANGELOG}`,
    );
    git(f.work, "commit", "-q", "-am", "Dated far ahead");
    git(f.work, "push", "-q", "origin", "main");
    refuses(f, ["0.3.0"], /which is after today/, { RELEASE_TODAY: "" });
    const result = f.release(["0.2.0"], { RELEASE_TODAY: "" });
    assert.strictEqual(result.status, 0, result.stdout + result.stderr);
  });
});

test("release refuses a tag that already exists", () => {
  withFixture((f) => {
    git(f.work, "tag", "v0.2.0");
    const result = f.release(["0.2.0"]);
    assert.strictEqual(result.status, 1);
    assert.match(result.stderr, /v0.2.0 already exists/);
    assert.strictEqual(git(f.work, "branch", "--list", "release/*"), "");
  });
});

test("release refuses the version the workspace already reads", () => {
  withFixture((f) => {
    const result = f.release(["0.1.0"]);
    assert.strictEqual(result.status, 1);
    assert.match(
      result.stderr,
      /already read 0.1.0, so there is nothing to bump/,
    );
    assert.strictEqual(git(f.work, "branch", "--list", "release/*"), "");
    assert.strictEqual(f.calls(), "");
  });
});

test("release takes exactly one version", () => {
  withFixture((f) => {
    refuses(f, [], /usage: scripts\/release VERSION/);
    refuses(f, ["prepare", "0.2.0"], /usage: scripts\/release VERSION/);
  });
});

test("release sets the version, refreshes the generated files, commits on a release branch and opens a PR, never a tag", () => {
  withFixture((f) => {
    const result = f.release(["0.2.0"]);
    assert.strictEqual(result.status, 0, result.stdout + result.stderr);
    assert.strictEqual(
      git(f.work, "branch", "--show-current"),
      "release/0.2.0",
    );
    assert.strictEqual(
      git(f.work, "log", "-1", "--format=%s"),
      "Release 0.2.0",
    );
    assert.strictEqual(version(f), "0.2.0");
    assert.match(
      fs.readFileSync(path.join(f.work, "Cargo.toml"), "utf8"),
      /serde = \{ version = "1" \}/,
    );
    for (const crate of CRATES)
      assert.strictEqual(
        fs.readFileSync(path.join(f.work, crate, "Cargo.toml"), "utf8"),
        CRATE,
      );
    const calls = f.calls();
    assert.match(calls, /cargo update --workspace --offline/);
    assert.match(calls, /npm run contract:generate/);
    assert.match(calls, /npm run scripts:generate/);
    assert.doesNotMatch(calls, /ci:local/);
    assert.match(
      calls,
      /gh pr create --base main --head release\/0.2.0 --title Release 0.2.0/,
    );
    assert.match(calls, /journeys\/full is posted on this head/);
    assert.match(f.originBranches(), /release\/0.2.0/);
    assert.strictEqual(f.originTags(), "");
    assert.strictEqual(git(f.work, "tag", "--list"), "");
    assert.match(result.stdout, /No earlier release tag/);
  });
});

test("release lists what is new since the last tag", () => {
  withFixture((f) => {
    git(f.work, "tag", "v0.1.0");
    git(f.work, "commit", "-q", "--allow-empty", "-m", "Later change");
    git(f.work, "push", "-q", "origin", "main");
    const result = f.release(["0.2.0"]);
    assert.strictEqual(result.status, 0, result.stdout + result.stderr);
    assert.match(result.stdout, /Since v0.1.0:\n.* Later change/);
  });
});

test("a failing generate step opens no PR and pushes nothing", () => {
  withFixture((f) => {
    const result = f.release(["0.2.0"], { FAKE_NPM_FAIL: "contract:generate" });
    assert.notStrictEqual(result.status, 0);
    assert.doesNotMatch(f.calls(), /pr create/);
    assert.strictEqual(f.originBranches().includes("release/0.2.0"), false);
    assert.strictEqual(f.originTags(), "");
  });
});

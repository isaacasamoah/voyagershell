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
const REPO = "o/r";
const NPM = `#!/bin/sh
echo "npm $*" >> "$FAKE_LOG"
[ "$2" = "$FAKE_NPM_FAIL" ] && exit 1
exit 0
`;
const CARGO = `#!/bin/sh
echo "cargo $*" >> "$FAKE_LOG"
exit 0
`;

function fakeGh() {
  const fs = require("node:fs");
  const path = require("node:path");
  const { spawnSync } = require("node:child_process");
  const args = process.argv.slice(2);
  fs.appendFileSync(process.env.FAKE_LOG, `gh ${args.join(" ")}\n`);
  if (args[0] !== "api") process.exit(0);
  const fail = (message) => {
    process.stderr.write(`gh: ${message}\n`);
    process.exit(1);
  };
  const target = args[1];
  const fields = {};
  let filter = null;
  for (let i = 2; i < args.length; i += 1) {
    if (args[i] === "--jq") {
      i += 1;
      filter = args[i];
    } else if (args[i] === "-f") {
      i += 1;
      const [name, ...value] = args[i].split("=");
      fields[name] = value.join("=");
    }
  }
  const origin = ["-C", process.env.FAKE_ORIGIN];
  const ref = (name) =>
    spawnSync("git", [...origin, "rev-parse", "-q", "--verify", name]);
  const existing = /\/git\/ref\/(tags\/.+)$/.exec(target);
  let body;
  if (existing) {
    if (ref(`refs/${existing[1]}`).status !== 0) fail("Not Found (HTTP 404)");
    body = { ref: `refs/${existing[1]}` };
  } else if (target.endsWith("/git/refs")) {
    if (ref(fields.ref).status === 0)
      fail("Reference already exists (HTTP 422)");
    const made = spawnSync(
      "git",
      [...origin, "update-ref", fields.ref, fields.sha],
      { encoding: "utf8" },
    );
    if (made.status !== 0) fail(made.stderr);
    body = { ref: fields.ref };
  } else {
    const file = path.join(
      process.env.FAKE_API,
      `${target.replace(/[^A-Za-z0-9.-]/g, "_")}.json`,
    );
    if (!fs.existsSync(file)) fail("Not Found (HTTP 404)");
    body = JSON.parse(fs.readFileSync(file, "utf8"));
    if (body.sequence) {
      const [first, ...rest] = body.sequence;
      if (rest.length) {
        fs.writeFileSync(file, JSON.stringify({ sequence: rest }));
      }
      body = first;
    }
  }
  if (filter === null) {
    process.stdout.write(JSON.stringify(body));
    process.exit(0);
  }
  const out = spawnSync("jq", ["-r", filter], {
    input: JSON.stringify(body),
    encoding: "utf8",
  });
  process.stdout.write(out.stdout);
  process.stderr.write(out.stderr);
  process.exit(out.status);
}
const GH = `#!/usr/bin/env node\n(${fakeGh})();\n`;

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
  const api = path.join(root, "api");
  const output = path.join(root, "output");
  fs.mkdirSync(bin);
  fs.mkdirSync(api);
  for (const [name, text] of [
    ["gh", GH],
    ["npm", NPM],
    ["cargo", CARGO],
  ]) {
    write(path.join(bin, name), text);
    fs.chmodSync(path.join(bin, name), 0o755);
  }
  fs.writeFileSync(log, "");
  fs.writeFileSync(output, "");
  run("git", ["init", "--bare", "--initial-branch=main", origin]);
  run("git", ["init", "--initial-branch=main", work]);
  for (const name of ["release", "release-ci", "release-data.cjs"]) {
    write(
      path.join(work, "scripts", name),
      fs.readFileSync(path.join(SCRIPTS, name)),
    );
    fs.chmodSync(path.join(work, "scripts", name), 0o755);
  }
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
    api,
    calls: () => fs.readFileSync(log, "utf8"),
    output: () => fs.readFileSync(output, "utf8"),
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
    ci(args, env = {}) {
      return run(path.join(work, "scripts", "release-ci"), args, {
        cwd: work,
        timeout: 20000,
        env: gitEnv({
          PATH: `${bin}:${process.env.PATH}`,
          FAKE_LOG: log,
          FAKE_API: api,
          FAKE_ORIGIN: origin,
          GITHUB_REPOSITORY: REPO,
          GITHUB_OUTPUT: output,
          RELEASE_POLL_SECONDS: "0",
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

function serve(f, target, body) {
  write(
    path.join(f.api, `${target.replace(/[^A-Za-z0-9.-]/g, "_")}.json`),
    JSON.stringify(body),
  );
}

function bump(f, next) {
  const before = git(f.work, "rev-parse", "HEAD");
  const file = path.join(f.work, "Cargo.toml");
  write(
    file,
    fs
      .readFileSync(file, "utf8")
      .replace(/^version = ".*"$/m, `version = "${next}"`),
  );
  git(f.work, "commit", "-q", "-am", `Release ${next}`);
  git(f.work, "push", "-q", "origin", "main");
  return { before, sha: git(f.work, "rev-parse", "HEAD") };
}

function status(f, sha, state) {
  const merge = { context: "journeys/merge", state: "success" };
  serve(f, `repos/${REPO}/commits/${sha}/status`, {
    statuses: state ? [merge, { context: "journeys/full", state }] : [merge],
  });
}

function checks(f, sha, ...runs) {
  const body = (entry) => ({
    workflow_runs: entry ? [{ id: 7, ...entry }] : [],
  });
  serve(
    f,
    `repos/${REPO}/actions/workflows/checks.yml/runs?head_sha=${sha}&event=push&per_page=1`,
    runs.length === 1 ? body(runs[0]) : { sequence: runs.map(body) },
  );
}

function merged(f, sha, head, trees = {}) {
  serve(
    f,
    `repos/${REPO}/commits/${sha}/pulls`,
    head ? [{ head: { sha: head } }] : [],
  );
  serve(f, `repos/${REPO}/git/commits/${sha}`, {
    tree: { sha: trees.merge ?? "t1" },
  });
  if (head) {
    serve(f, `repos/${REPO}/git/commits/${head}`, {
      tree: { sha: trees.head ?? "t1" },
    });
  }
}

const GREEN = { status: "completed", conclusion: "success" };

function ready(f, sha) {
  status(f, sha, "success");
  merged(f, sha);
  checks(f, sha, GREEN);
}

function ciRefuses(f, args, pattern, env) {
  const result = f.ci(args, env);
  assert.strictEqual(result.status, 1, result.stdout + result.stderr);
  assert.match(result.stderr, pattern);
  assert.strictEqual(f.originTags(), "", "no tag reached origin");
  assert.strictEqual(f.output(), "", "nothing was handed to the release");
  assert.doesNotMatch(f.calls(), /git\/refs/);
  return result;
}

test("release-ci takes verify or tag with its argument and nothing else", () => {
  withFixture((f) => {
    ciRefuses(f, [], /usage: scripts\/release-ci/);
    ciRefuses(f, ["publish"], /usage: scripts\/release-ci/);
    ciRefuses(f, ["verify", "extra"], /usage: scripts\/release-ci/);
    ciRefuses(f, ["tag"], /usage: scripts\/release-ci/);
  });
});

test("verify passes when journeys/full and the checks both passed on the commit", () => {
  withFixture((f) => {
    const sha = git(f.work, "rev-parse", "HEAD");
    ready(f, sha);
    const result = f.ci(["verify"]);
    assert.strictEqual(result.status, 0, result.stdout + result.stderr);
    assert.match(
      result.stdout,
      new RegExp(`checks for ${sha}: completed success 7`),
    );
  });
});

test("verify refuses a commit with no journeys/full status, whatever else is posted", () => {
  withFixture((f) => {
    const sha = git(f.work, "rev-parse", "HEAD");
    status(f, sha);
    merged(f, sha);
    checks(f, sha, GREEN);
    ciRefuses(f, ["verify"], /journeys\/full is not successful on/);
    serve(f, `repos/${REPO}/commits/${sha}/status`, { statuses: [] });
    ciRefuses(f, ["verify"], /journeys\/full is not successful on/);
  });
});

test("verify refuses a journeys/full status that is not a success", () => {
  withFixture((f) => {
    const sha = git(f.work, "rev-parse", "HEAD");
    merged(f, sha);
    checks(f, sha, GREEN);
    for (const state of ["failure", "pending", "error"]) {
      status(f, sha, state);
      ciRefuses(f, ["verify"], /journeys\/full is not successful on/);
    }
  });
});

test("verify looks for journeys/full before it waits for the checks", () => {
  withFixture((f) => {
    const sha = git(f.work, "rev-parse", "HEAD");
    status(f, sha);
    merged(f, sha);
    checks(f, sha, { status: "in_progress", conclusion: null });
    ciRefuses(f, ["verify"], /journeys\/full is not successful on/);
    assert.doesNotMatch(f.calls(), /actions\/workflows/);
  });
});

test("verify accepts journeys/full on the head of the pull request that merged the same files", () => {
  withFixture((f) => {
    const sha = git(f.work, "rev-parse", "HEAD");
    const head = "b".repeat(40);
    status(f, sha);
    status(f, head, "success");
    merged(f, sha, head, { merge: "same", head: "same" });
    checks(f, sha, GREEN);
    const result = f.ci(["verify"]);
    assert.strictEqual(result.status, 0, result.stdout + result.stderr);
  });
});

test("verify refuses a pull request head whose files differ from the commit", () => {
  withFixture((f) => {
    const sha = git(f.work, "rev-parse", "HEAD");
    const head = "b".repeat(40);
    status(f, sha);
    status(f, head, "success");
    merged(f, sha, head, { merge: "main moved on", head: "tested" });
    checks(f, sha, GREEN);
    ciRefuses(
      f,
      ["verify"],
      /nor on the head of a pull request that merged it with the same files/,
    );
  });
});

test("verify refuses a pull request head whose journeys/full did not pass", () => {
  withFixture((f) => {
    const sha = git(f.work, "rev-parse", "HEAD");
    const head = "b".repeat(40);
    status(f, sha);
    status(f, head, "failure");
    merged(f, sha, head, { merge: "same", head: "same" });
    checks(f, sha, GREEN);
    ciRefuses(f, ["verify"], /journeys\/full is not successful on/);
  });
});

test("verify refuses a commit whose checks did not pass", () => {
  withFixture((f) => {
    const sha = git(f.work, "rev-parse", "HEAD");
    for (const conclusion of ["failure", "timed_out", "skipped"]) {
      ready(f, sha);
      checks(f, sha, { status: "completed", conclusion });
      ciRefuses(f, ["verify"], /checks did not pass on/);
    }
  });
});

test("verify keeps waiting while the checks have not run, are running or were cancelled", () => {
  withFixture((f) => {
    const sha = git(f.work, "rev-parse", "HEAD");
    ready(f, sha);
    checks(
      f,
      sha,
      null,
      { status: "queued", conclusion: null },
      { status: "in_progress", conclusion: null },
      { status: "completed", conclusion: "cancelled" },
      GREEN,
    );
    const result = f.ci(["verify"]);
    assert.strictEqual(result.status, 0, result.stdout + result.stderr);
    assert.match(result.stdout, /completed cancelled/);
    assert.match(result.stdout, /this keeps waiting for a rerun/);
    assert.strictEqual(result.stdout.match(/^checks for /gm).length, 5);
  });
});

test("tag does nothing when the push left the workspace version alone", () => {
  withFixture((f) => {
    const before = git(f.work, "rev-parse", "HEAD");
    fs.appendFileSync(path.join(f.work, "Cargo.toml"), 'anyhow = "1"\n');
    git(f.work, "commit", "-q", "-am", "Add a dependency");
    git(f.work, "push", "-q", "origin", "main");
    const result = f.ci(["tag", before]);
    assert.strictEqual(result.status, 0, result.stdout + result.stderr);
    assert.match(result.stdout, /still 0.1.0, so there is nothing to tag/);
    assert.strictEqual(f.originTags(), "");
    assert.strictEqual(f.output(), "");
    assert.strictEqual(f.calls(), "");
  });
});

test("tag does nothing when the tag for the new version exists", () => {
  withFixture((f) => {
    const { before, sha } = bump(f, "0.2.0");
    git(f.origin, "tag", "v0.2.0", sha);
    ready(f, sha);
    const result = f.ci(["tag", before]);
    assert.strictEqual(result.status, 0, result.stdout + result.stderr);
    assert.match(
      result.stdout,
      /v0.2.0 already exists, so there is nothing to tag/,
    );
    assert.doesNotMatch(f.calls(), /git\/refs|status|actions/);
    assert.strictEqual(f.output(), "");
  });
});

test("tag refuses a new version that has no CHANGELOG entry", () => {
  withFixture((f) => {
    const { before, sha } = bump(f, "0.3.0");
    ready(f, sha);
    ciRefuses(f, ["tag", before], /no "## \[0.3.0\] - YYYY-MM-DD" entry/);
  });
});

test("tag refuses without journeys/full and tags nothing", () => {
  withFixture((f) => {
    const { before, sha } = bump(f, "0.2.0");
    status(f, sha);
    merged(f, sha);
    checks(f, sha, GREEN);
    ciRefuses(f, ["tag", before], /journeys\/full is not successful on/);
  });
});

test("tag refuses a commit whose checks failed and tags nothing", () => {
  withFixture((f) => {
    const { before, sha } = bump(f, "0.2.0");
    ready(f, sha);
    checks(f, sha, { status: "completed", conclusion: "failure" });
    ciRefuses(f, ["tag", before], /checks did not pass on/);
  });
});

test("tag creates the tag at the pushed commit once the checks passed, and a second run does nothing", () => {
  withFixture((f) => {
    const { before, sha } = bump(f, "0.2.0");
    status(f, sha, "success");
    merged(f, sha);
    checks(f, sha, { status: "in_progress", conclusion: null }, GREEN);
    const result = f.ci(["tag", before]);
    assert.strictEqual(result.status, 0, result.stdout + result.stderr);
    assert.strictEqual(f.originTags(), "v0.2.0");
    assert.strictEqual(git(f.origin, "rev-parse", "v0.2.0^{commit}"), sha);
    assert.strictEqual(f.output(), "tag=v0.2.0\n");
    const calls = f.calls();
    assert.ok(
      calls.indexOf("actions/workflows") < calls.indexOf("git/refs"),
      "the tag follows the checks",
    );
    assert.ok(
      calls.indexOf("/status") < calls.indexOf("actions/workflows"),
      "journeys/full is read before the checks are awaited",
    );
    assert.strictEqual(git(f.work, "tag", "--list"), "");
    const again = f.ci(["tag", before]);
    assert.strictEqual(again.status, 0, again.stdout + again.stderr);
    assert.strictEqual(f.output(), "tag=v0.2.0\n");
    assert.strictEqual(f.calls().match(/git\/refs/g).length, 1);
  });
});

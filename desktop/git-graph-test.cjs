const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");

const load = () => import("../content/vessels/git-graph/commits.js");

function fixture(t) {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "voyager-git-graph-"));
  t.after(() => fs.rmSync(folder, { recursive: true, force: true }));
  let minute = 0;
  const git = (...args) => {
    const date = `${1700000000 + 60 * minute} +0000`;
    return execFileSync("git", args, {
      cwd: folder,
      encoding: "utf8",
      env: {
        PATH: process.env.PATH,
        GIT_CONFIG_NOSYSTEM: "1",
        GIT_CONFIG_GLOBAL: "/dev/null",
        GIT_AUTHOR_NAME: "Fixture Author",
        GIT_AUTHOR_EMAIL: "author@example.invalid",
        GIT_AUTHOR_DATE: date,
        GIT_COMMITTER_NAME: "Fixture Author",
        GIT_COMMITTER_EMAIL: "author@example.invalid",
        GIT_COMMITTER_DATE: date,
      },
    });
  };
  const later = (...args) => {
    minute += 1;
    git(...args);
  };
  const commit = (subject) =>
    later("commit", "--quiet", "--allow-empty", "-m", subject);
  git("init", "--quiet", "--initial-branch=main");
  return { git, later, commit };
}

test("an empty repository and empty text list no commits", async (t) => {
  const { LOG, commits } = await load();
  const { git } = fixture(t);
  assert.equal(git(...LOG), "");
  assert.deepEqual(commits(""), []);
});

test("Git's answer lists every branch with its parents, newest first", async (t) => {
  const { LOG, commits } = await load();
  const { git, later, commit } = fixture(t);
  commit("root");
  git("switch", "--quiet", "--create", "side");
  commit('-a "quoted" | barred | subject');
  git("switch", "--quiet", "main");
  commit("on main");
  git("switch", "--quiet", "--create", "other");
  commit("unmerged");
  git("switch", "--quiet", "main");
  later("merge", "--quiet", "--no-ff", "-m", "merge side", "side");

  const found = commits(git(...LOG));

  assert.deepEqual(
    found.map((commit) => [commit.subject, commit.parents.length]),
    [
      ["merge side", 2],
      ["unmerged", 1],
      ["on main", 1],
      ['-a "quoted" | barred | subject', 1],
      ["root", 0],
    ],
  );
  const [merge, , main, side, root] = found;
  assert.deepEqual(merge.parents, [main.hash, side.hash]);
  assert.deepEqual(side.parents, [root.hash]);
  assert.equal(root.hash, git("rev-list", "--max-parents=0", "HEAD").trim());
  assert.equal(root.author, "Fixture Author");
  assert.equal(root.time, 1700000060);
});

test("an age is now, minutes, hours, days, then the month and day", async () => {
  const { age } = await load();
  const then = Date.UTC(2024, 2, 4, 12) / 1000;
  const after = (seconds) => age(then, then + seconds);
  assert.deepEqual(
    [0, 59, 60, 3599, 3600, 86399, 86400, 30 * 86400 - 1, 30 * 86400].map(
      after,
    ),
    ["now", "now", "1m", "59m", "1h", "23h", "1d", "29d", "Mar 4"],
  );
});

test("a commit of another year shows the month and year", async () => {
  const { age } = await load();
  const then = Date.UTC(2024, 2, 4, 12) / 1000;
  assert.deepEqual(
    [Date.UTC(2024, 11, 4, 12), Date.UTC(2025, 2, 4, 12)].map((now) =>
      age(then, now / 1000),
    ),
    ["Mar 4", "Mar 2024"],
  );
});

"use strict";

const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const path = require("node:path");
const test = require("node:test");

const ROOT = path.join(__dirname, "../..");
const [guard] = require("../settings.json").hooks.PreToolUse[0].hooks;
const stop = (session) =>
  `env -u HC_SOCKET -u HC_TERMINAL_ID HC_SESSION=${session} hc server stop`;

function hook(input) {
  return spawnSync("sh", ["-c", guard.command], {
    input,
    encoding: "utf8",
    env: { ...process.env, CLAUDE_PROJECT_DIR: ROOT },
  });
}

function decision(command) {
  const run = hook(
    JSON.stringify({ tool_name: "Bash", tool_input: { command } }),
  );
  assert.equal(run.status, 0, run.stderr);
  if (!run.stdout) return "allow";
  return JSON.parse(run.stdout).hookSpecificOutput.permissionDecision;
}

test("an upgrade or a stop of the live session is denied", () => {
  for (const command of [
    "hc update --json",
    "git status; /home/x/.local/bin/hc update",
    "hc server stop",
    "cd /tmp && hc server  restart --json",
    "bash -c 'hc server stop'",
    "HC_SESSION=voyager-mine hc server stop",
    "env -u HC_SOCKET hc server stop",
    stop("voyager-trial"),
    stop("'voyager-trial'"),
    `${stop("voyager-mine")}; ${stop("voyager-trial")}`,
  ])
    assert.equal(decision(command), "deny", command);
});

test("stopping an own session and everything else is allowed", () => {
  for (const command of [
    stop("voyager-mine"),
    stop("voyager-trial-copy"),
    "hc ls",
    "hc server status",
    "npm test",
    "grep -c 'hcupdate' notes.txt",
    "ls /usr/share/hc-tools/update",
  ])
    assert.equal(decision(command), "allow", command);
});

test("a guard that cannot read its input fails, and a failure blocks the call", () => {
  assert.notEqual(hook("not json").status, 0);
  assert.equal(guard.onFailure, "block");
});

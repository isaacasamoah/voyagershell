"use strict";

const fs = require("node:fs");

const HC = String.raw`(?:^|[^\w./-])(?:[\w./-]*/)?hc\s+`;
const UPDATE = new RegExp(String.raw`${HC}update\b`);
const SERVER = new RegExp(String.raw`${HC}server\s+(?:stop|restart)\b`);
const OWN = /\bHC_SESSION=['"]?voyager-[a-z0-9-]+/;
const TRIAL = /\bHC_SESSION=['"]?voyager-trial(?![a-z0-9-])/;
const SOCKET_CLEARED = /(?:-u|--unset)[\s=]HC_SOCKET\b/;

function refusal(command) {
  if (UPDATE.test(command))
    return "Agents never run `hc update`. It upgrades Core and restarts the user's live session. Ask the user.";
  if (!SERVER.test(command)) return null;
  if (TRIAL.test(command))
    return "`voyager-trial` is the user's live session. Stop only a session you created.";
  if (OWN.test(command) && SOCKET_CLEARED.test(command)) return null;
  return (
    "`hc server stop|restart` would stop the user's live Core session. Stop only a session you created: " +
    "`env -u HC_SOCKET -u HC_TERMINAL_ID HC_SESSION=voyager-<yours> hc server stop`."
  );
}

const call = JSON.parse(fs.readFileSync(0, "utf8"));
const reason =
  call.tool_name === "Bash" ? refusal(call.tool_input.command) : null;
if (reason)
  process.stdout.write(
    JSON.stringify({
      hookSpecificOutput: {
        hookEventName: "PreToolUse",
        permissionDecision: "deny",
        permissionDecisionReason: reason,
      },
    }),
  );

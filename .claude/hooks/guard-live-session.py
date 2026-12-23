import json
import re
import sys

HC = r"(?:^|[^\w./-])(?:[\w./-]*/)?hc\s+"
UPDATE = re.compile(HC + r"update\b")
SERVER = re.compile(HC + r"server\s+(?:stop|restart)\b")
OWN = re.compile(r"\bHC_SESSION=['\"]?voyager-[a-z0-9-]+")
SOCKET_CLEARED = re.compile(r"(?:-u|--unset)[\s=]HC_SOCKET\b")


def check(command):
    if UPDATE.search(command):
        return "Agents never run `hc update`. It upgrades Core and restarts Isaac's live session. Ask Isaac."
    if SERVER.search(command) and not (OWN.search(command) and SOCKET_CLEARED.search(command)):
        return (
            "`hc server stop|restart` would stop Isaac's live Core session. Stop only a session you created: "
            "`env -u HC_SOCKET -u HC_TERMINAL_ID HC_SESSION=voyager-<yours> hc server stop`."
        )
    return None


def main():
    payload = json.load(sys.stdin)
    if payload.get("tool_name") != "Bash":
        return
    reason = check(payload.get("tool_input", {}).get("command", ""))
    if reason:
        json.dump(
            {
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": "deny",
                    "permissionDecisionReason": reason,
                }
            },
            sys.stdout,
        )


if __name__ == "__main__":
    main()

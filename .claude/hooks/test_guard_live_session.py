import importlib.util
import json
import subprocess
import sys
import unittest
from pathlib import Path

HOOK = Path(__file__).with_name("guard-live-session.py")
spec = importlib.util.spec_from_file_location("guard", HOOK)
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)

OWN = "env -u HC_SOCKET -u HC_TERMINAL_ID HC_SESSION=voyager-trial"


class Guard(unittest.TestCase):
    def refused(self, command):
        self.assertIsNotNone(guard.check(command), command)

    def allowed(self, command):
        self.assertIsNone(guard.check(command), command)

    def test_the_13_november_upgrade(self):
        self.refused("hc update --json")
        self.refused("hc update --help")
        self.refused("/home/x/.local/bin/hc update")

    def test_stopping_the_live_session(self):
        self.refused("hc server stop")
        self.refused("hc server restart")
        self.refused("cd /tmp && hc server  restart --json")
        self.refused("bash -c 'hc server stop'")
        self.refused("HC_SESSION=voyager-trial hc server stop")
        self.refused("env -u HC_SOCKET hc server stop")

    def test_a_wrapper_cannot_hide_the_call(self):
        self.refused("git status; hc update")
        self.refused("gh pr list && hc server stop")
        self.refused("env -u HC_SOCKET -u HC_SESSION hc update")

    def test_stopping_an_own_session(self):
        self.allowed(f"{OWN} hc server stop")
        self.allowed(f"{OWN} hc server restart")

    def test_everything_else_runs(self):
        self.allowed("hc ls")
        self.allowed("cargo test --workspace --locked")
        self.allowed("npm test")
        self.allowed("./target/release/voyager-shell --profile /p --session voyager-x")
        self.allowed("hc server status")
        self.allowed("grep -c 'hcupdate' notes.txt")
        self.allowed("ls /usr/share/hc-tools/update")


class Hook(unittest.TestCase):
    def run_hook(self, payload):
        return subprocess.run(
            [sys.executable, str(HOOK)],
            input=json.dumps(payload),
            capture_output=True,
            text=True,
            check=True,
        ).stdout

    def test_a_refusal_is_a_deny_decision(self):
        out = json.loads(self.run_hook({"tool_name": "Bash", "tool_input": {"command": "hc update"}}))
        self.assertEqual(out["hookSpecificOutput"]["permissionDecision"], "deny")

    def test_other_tools_and_safe_commands_pass_silently(self):
        self.assertEqual(self.run_hook({"tool_name": "Read", "tool_input": {}}), "")
        self.assertEqual(self.run_hook({"tool_name": "Bash", "tool_input": {"command": "hc ls"}}), "")


if __name__ == "__main__":
    unittest.main()

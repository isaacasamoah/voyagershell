# Create a worker Vessel

A worker Vessel is a terminal or a coding agent that you add to a Fleet. The
content chooser opens when you split a panel or choose content for an empty
Fleet.

The native `workspace` journey chooses Terminal in the chooser, and the
`adopted-terminals` journey chooses a `launches.json` entry.

## Personal defaults

The app never overwrites your profile's `launches.json` and never changes an
agent's own configuration. Edit the file to set entries, models, effort and
permissions, then reopen the chooser to read it again.

For example, a Codex entry can contain:

```json
{
  "id": "codex",
  "name": "Codex",
  "launch": {
    "kind": "codex",
    "model": "gpt-6.1-sol",
    "effort": "high",
    "permissions": "yolo"
  }
}
```

The default entry never makes inspecting, creating a Fleet or reopening start an
agent. Claude's row has no model, effort or permission settings, so add any
flags you want with a `program` launch instead. Codex permission names are not
translated into Claude's. Settings apply to Vessels you create later. They never
change a running program or Voyager's own launch.

## Voyager's entry

An entry with the id `voyager` and a program launch sets the command Voyager
starts with. A program launch of `codex` is refused there, and the app asks for
`{"kind":"codex"}` instead. [Voyager's start](workspace.md#voyagers-start) says which agent
Voyager runs and describes the rest. This entry still gives the launch details
for the agent it names.

The skills hook, `voyager skills --hook claude`, finds the installed pstack
through Claude Code's record of installed plugins,
`plugins/installed_plugins.json` under `CLAUDE_CONFIG_DIR` or `~/.claude`. It
takes the first plugin whose name starts with `pstack@`. That record is Claude
Code's own file and not a documented contract. The copy built into the
`voyager` command can fall behind the installed pstack between releases. The
printed text is about 6,300 characters, and Claude Code holds hook context to
10,000.

An entry `{"kind":"codex", ...}` makes Voyager a Codex Voyager. In stand-in runs
with Codex 0.167.0, Codex's sandbox blocked a command's connection to the app's
socket in `workspace-write` without network access, and allowed it with network
access on. No app test proves that. So the app refuses `read-only`, and
`workspace-write` without network, and never widens the setting itself.

The model's commands run on Codex's app server, so Voyager's binding names the
server's terminal too, and its own `voyager` commands keep Voyager's authority.
The app never types into Codex's screen. Everything it sends goes through the
server. A message steered into a running turn counts as delivered once the
server accepts the steer. If that turn ends before Codex takes the steer in, the
app has said "Sent." without knowing the message arrived. A restart still waits
for the message's echo.

A dock note that the server does not answer stays uncertain and is not sent
again. A read cannot settle it, because Codex 0.167.0's `thread/read` does not
list items added by `thread/inject_items`, as a proof with a stand-in model
showed.

## One application and process owner

Native canvas creation and authorized scoped creation both record their exact
confirmed new terminal. Inspecting, reopening and a saved launch description
grant no new permission to run it.

The Client queue reads configuration away from render callbacks. Executable
basenames are resolved to absolute paths with `which`, avoiding a Core template
with the same name. There is no concatenated shell command, keyboard-driven
launcher or second agent service. Codex uses `--no-daemon` so its worker
remains within Core's process ownership. Core's `keep` replacement option stays
off.

## Checks

`app/tests/launch.rs` and the unit tests in `app/src/launch.rs` and
`app/src/agent_programs.rs` hold this guide's checks.

## Agent program table

Adding an agent is one row in `content/agent-programs.json`, plus an icon file
that `desktop/src/shipped.rs` lists when the row names one. A profile's
`launches.json` is never rewritten, so a new row appears in the chooser only
when the user adds an entry for it.

The update keeps a canvas file the user edited, as [First-party profile
files](content.md#first-party-profile-files) describes. So an edited
`process-icons.js` next to an updated `agents.js` lacks the lookup the new view
imports.

## Returning from an agent

The app launches a recognized agent inside an interactive Bash session, so you
return to a Bash prompt when the agent exits. Recognition uses the selected
command name before installed symlinks resolve, so a Claude launcher that points
to `claude.exe` or another entry script still returns to Bash. This does not
resume any previous agent conversation.

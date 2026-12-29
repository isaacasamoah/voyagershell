# Use VoyagerShell

VoyagerShell is a canvas that you and the person share. `voyager` arranges the canvas. `hc` runs the programs on it (`hc --skill`).

- A Voyage is a space.
- A Fleet is a tab in a Voyage.
- A Vessel is one piece of content, such as a terminal, an agent or a custom view.
- A Portal is a Vessel that stays in view across every Fleet of a Voyage.

## Find where you are

```sh
voyager status
```

`picture` lists every Voyage, Fleet and Vessel with its id, and marks yours with `you`. `status` holds your Fleet id, your placement id and the `version` that a change needs. A placement is a Vessel's spot on the canvas. `profile` is the folder that holds the person's settings and Vessel types.

## Everyday jobs

Start a program or an agent beside a Vessel. The side is `left`, `right`, `top` or `bottom`.

```sh
hc run --bg --name shell --label voyager.place=fleet:<fleet id>:right:<placement id> bash
hc run --bg --name fix --label voyager.place=fleet:<fleet id>:bottom:<placement id> claude "Fix the test in x.rs."
```

A program ends when yours does, unless you add `--outlive-parent`.

Make a Fleet, then put a program in it. The new Fleet opens, so the person sees it. `voyager status` shows its id.

```sh
voyager do workspace '{"requestId":"fleet-1","expectedVersion":"<version>","action":{"operation":"create-fleet","voyage":"<voyage id>","name":"Review"}}'
hc run --bg --name logs --label voyager.place=fleet:<fleet id> bash
```

Take a Vessel off the canvas. Its program keeps running, and `voyager status` still lists it, without `on screen`.

```sh
voyager do workspace '{"requestId":"remove-1","expectedVersion":"<version>","action":{"operation":"remove-placement","id":"<placement id>"}}'
```

Stop a program. `picture` shows its terminal id, such as `t7`.

```sh
hc kill <terminal id>
```

`voyager do --help` shows every other change, with examples and who may make it.

## Make a Vessel type

A Vessel type is a folder in `vessels` in the profile folder. It needs no build and no restart. It holds a script, which can draw anything, or a manifest.

### With a script

1. In `vessels`, make a folder named `tally`. The folder's name is the type's id.
2. In that folder, save this as `vessel.json`. `data` is optional, and `data()` gives it to the script as an object:

```json
{tally-package}```

3. Save this as `main.js`. It is plain JavaScript:

```js
{tally-script}```

4. Place one as step 3 below shows, with `"typeId":"tally"`.

A saved edit appears by itself, and the script starts again. If the new version can't start, the last good one stays and the Vessel says why. A call that hasn't finished after a second is stopped.

A script runs programs through the `vessel` module. `read(program, args, folder)` is for a quick read: `await output(id)` gives what it printed, and it ends with the script. A program that has to keep running when the Vessel or the app closes is started instead:

- `await start(program, args, folder)` runs it in a terminal and answers `{ id, program, args, folder, life }`. `life.state` is `running`, `not-started` with `why`, or `unknown` with `why`. An `unknown` start may be running, so look for it in `programs()` before you start it again.
- `await programs()` lists what this Vessel started, also after the app opens again.
- `await finished(id)` answers its `life` when it ends.
- `await text(id)` gives the text of its terminal.
- `await forget(id)` leaves it out of `programs()` once it has ended.
- `await show(id)` puts the terminal of a running program beside the Vessel and answers its `life`. When that isn't `running`, draw `text(id)`.
- `await openTerminal(folder, command)` opens a terminal in `folder` beside the Vessel and runs `command`, such as `["git", "log"]`. An empty list opens a shell.

### With a manifest

Today a Vessel with a manifest draws only its data, and a button for each action that takes no parameters. Only the person and Voyager can use the buttons, so ask the person to try a new type.

1. In `vessels`, make a folder with the same name as the type's `id`.
2. In that folder, save an empty file named `view.vx`, and save this as `manifest.json`:

```json
{flag-manifest}```

3. Place one beside a Vessel in a Fleet:

```sh
voyager do workspace '{"requestId":"flag-1","expectedVersion":"<version>","action":{"operation":"create-vessel","typeId":"flag","destination":{"kind":"placement","owner":{"kind":"fleet","id":"<fleet id>"},"insertion":{"kind":"beside","id":"<placement id>","side":"right"}}}}'
```

If the manifest has problems, the change is refused and the message lists them all. Fix the file and send the change again with a new `requestId`. After a later edit, create a new Vessel to see it. If that edit has a problem, the new Vessel shows the last good version, and the reply does not say so.

## Change a setting

`settings.json` in the profile folder holds the person's settings, such as the agent Voyager runs on and how voice works. `settings.schema.json` beside it describes each setting and says when a change applies. Create or edit `settings.json` when the person asks.

Beside it, `voyager.md` (who Voyager is and how it talks, at most 6000 characters) and `voice.md` (how it answers out loud, at most 2000) are the person's own. Edit them when asked, and the next message from the app uses the edit. A deleted one comes back as shipped. For an empty, unreadable or longer one, Voyager keeps the last good text and Settings says why. `voyager.prompt` and `voyager.voicePrompt` in `settings.json` can name other files.

## Rules

- Give each change a new `requestId`, and each retry after a refusal too. A repeated id changes nothing.
- Read `expectedVersion` from `voyager status` just before each change. A change is refused if something it touches has changed since that version.
- Exit code 0 means that the change is done.
- Exit code 1 means that it was refused and nothing changed. `message`, at the end of the reply on standard output, says why. If the version is out of date, read the new one and try again.
- Exit code 2 means that the result is unknown. Read `voyager status` before you repeat anything.
- `hc run` succeeds even when its label is wrong, so check `voyager status` for the new Vessel.
- Some changes are only for the person, or for Voyager, their assistant. Ask the person when you need one, and do not work round a refusal.

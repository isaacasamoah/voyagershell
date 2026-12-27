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

`voyager do --help` shows every other change, with an example of each and who may make it.

## Make a Vessel type

A Vessel type is one JSON file. It needs no build and no restart. Today a custom Vessel draws its data, and a button for each action that takes no parameters. It draws nothing else. The person presses the buttons, and you cannot, so ask them to try a new type.

1. In `vessels` in the profile folder, make a folder with the same name as the type's `id`.
2. In that folder, save an empty file named `view.vx`, and save this as `manifest.json`:

```json
{flag-manifest}```

3. Place one beside a Vessel in a Fleet:

```sh
voyager do workspace '{"requestId":"flag-1","expectedVersion":"<version>","action":{"operation":"create-vessel","typeId":"flag","destination":{"kind":"placement","owner":{"kind":"fleet","id":"<fleet id>"},"insertion":{"kind":"beside","id":"<placement id>","side":"right"}}}}'
```

If the manifest has problems, the change is refused and the message lists them all. Fix the file and send the change again with a new `requestId`. After a later edit, create a new Vessel to see it. If that edit has a problem, the new Vessel shows the last good version, and the reply does not say so.

## Change a setting

`settings.json` in the profile folder holds one setting today, the agent that Voyager runs on from its next start. `settings.schema.json` beside it describes the setting. Create or edit `settings.json` when the person asks.

## Rules

- Give each change a new `requestId`. A repeated id returns the first result and changes nothing.
- Read `expectedVersion` from `voyager status` just before each change. A change is refused if something it touches has changed since that version.
- Exit code 0 means that the change is done.
- Exit code 1 means that it was refused and nothing changed. `message`, at the end of the reply on standard output, says why. If the version is out of date, read the new one and send the change again with a new `requestId`.
- Exit code 2 means that the result is unknown. Read `voyager status` before you repeat anything.
- `hc run` succeeds even when its label is wrong, so check `voyager status` for the new Vessel.
- Some changes are only for the person, or for Voyager, their assistant. Ask the person when you need one, and do not work round a refusal.

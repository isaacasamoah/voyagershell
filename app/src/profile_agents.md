<!-- VoyagerShell writes this file each time it starts, so edits here are lost. Put your own notes in AGENTS.local.md, which it never writes. -->

# VoyagerShell's profile folder

VoyagerShell is a canvas that a person and their agents share. This folder holds its settings, look and Vessel types.

- Run `voyager --skill` before you change anything here or on the canvas. It is one short guide to the canvas, Vessel types and settings.
- If `AGENTS.local.md` is here, read it too. It holds the person's own notes.

You may edit these when the person asks:

- `vessels/`: one folder for each Vessel type. `voyager --skill` shows how to add one.
- `settings.json`: the settings, described by `settings.schema.json`. Create it if it is missing.
- `launches.json`: the programs that the new Vessel menu offers, and how Voyager starts.
- `themes/voyager.json`: the colours. The window follows an edit.
- `canvas/`: the canvas's own code. Read `canvas/AGENTS.md` first.

Leave the other files to the app.

# Portals

## Sub-features

A Portal is a terminal placed across a Voyage in a column beside its Fleets.
Show Portals opens the column, and an empty column offers the content chooser.
The avatar docks to a Portal, and a Portal can be renamed. A Portal stays shown
on every Fleet of its Voyage and is absent from other Voyages. A click on its
Voyage returns to it. Ctrl+Alt+P hides the column, and the avatar then waits small beside the
Portal toggle. Closing a Portal keeps its program running, and Hidden Portals
reopens it. A relaunch draws it again with the avatar docked on it.

## How to get to it (user POV)

Open the isolated fixture app with the sidebar open and a window of at least
1800 by 1000. Show Portals and choose a terminal. Drag the avatar onto the
Portal's title, then rename the Portal. Make a second Fleet and switch between
the Fleets. Make a second Voyage, then click the first Voyage. Hide and show the column,
close the Portal, reopen it from Hidden Portals, then quit and open the app
again.

## Driving it with the maintained fixture

Follow the exact doctor and run commands in ../SKILL.md with
`--journey portals`. The Rust journey in tests/native/src/journey/portals.rs
owns the recipe. Portal placement and its column belong to
app/src/workspace.rs and app/src/panels.rs, and the toggle, the chooser and the
Hidden Portals list to desktop/canvas/main.ts, panels.ts and
panel-view.ts.

- `the-portals-button-opens-a-terminal-portal-without-changing-the-fleet` creates a terminal Portal through `toggle-portals` and the
  chooser. Only the new placement is added, it belongs to the Voyage, the
  Fleet is unchanged, and the column shows only it.
- `dragging-the-avatar-onto-a-portal-docks-it-at-full-size` drags the avatar onto the Portal's title. The saved context and
  the drawn dock are the Portal, and the 94-pixel avatar sits on it.
- `renaming-a-portal-saves-the-name-and-keeps-its-terminal` renames the Portal by double-click. A click on its terminal
  saves the name and gives that terminal the keyboard.
- `a-portal-stays-shown-with-the-same-shell-on-every-fleet` (the control case) makes a second Fleet with
  Ctrl+Shift+T and switches Fleets three times. The column stays shown, the
  Portal and the dock stay, and its shell is the same program.
- `a-portal-is-hidden-in-other-voyages-and-keeps-the-dock` makes a second Voyage. The Portal and its
  column are not drawn there, the context stays the Portal, and the avatar is parked small. A click on
  the parked avatar changes nothing and the new Voyage stays selected. A click on
  the Portal's Voyage selects it and draws the Portal with the avatar docked
  on it.
- `ctrl-alt-p-hides-the-portal-column-and-keeps-its-shell-running` presses Ctrl+Alt+P in the first Vessel's terminal. The column
  hides, and the avatar is 38 pixels wide beside the toggle.
- `avatar-click-beside-hidden-portals-changes-nothing` clicks the avatar beside
  the toggle and waits 750 ms. The column stays hidden, the Portal is not drawn,
  and the Voyage, the Fleet, the dock and the saved layout are unchanged.
- `the-portals-button-shows-the-hidden-portal-again` shows the same Portal again, with no chooser.
- `closing-a-portal-hides-it-and-keeps-its-shell-running` closes the Portal. It stays in its Voyage with the same
  content and backend, and the column hides.
- `reopening-a-closed-portal-shows-the-same-running-shell` dismisses the chooser with Escape, then reopens the Portal
  from Hidden Portals. Core still holds its earlier output.
- `relaunch-restores-the-portal-with-its-dock-and-shell` quits and launches. The document, its version,
  the column, the dock, Core and both shells are the same.

## Gotchas

Aims dodge the Portal column, because it overlays the right of the Fleet. The
make-room presentation, splits inside the column and Portal maximize are not
driven. No case compares pixels. The Python `portal-terminal` journey keeps
its checks that are not about Portals. They are a Fleet created in a missing folder, a
shell's exit code, and a live edit of the canvas script. Linux evidence does
not establish another platform.

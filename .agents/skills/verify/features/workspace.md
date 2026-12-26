# Voyages, Fleets and Vessels

## Sub-features

A Vessel splits side by side through the content chooser. The new Vessel is
saved and drawn to the right of the first, and its terminal runs a shell. The avatar docks to a Vessel when you drag it there, and the dock
stays on that Vessel while you change Fleet or Voyage. The Fleet strip's plus
creates a Fleet through the same chooser and selects it. The sidebar's plus
creates a Voyage in the folder of the focused terminal, names it after that
folder and selects it. A new Fleet's tab and a new Voyage's row show their
saved names. A click on a Fleet or Voyage name selects it. A name is
renamed by a double-click or by F2 on the focused name, and Tab and Shift+Tab
move the keyboard from one name to the next. Enter or a click elsewhere saves
the name, Escape cancels the edit, and an empty name is refused. The name
control then shows the saved name. Closing and reopening the viewer restores
the same layout document on the same Core and shells, and draws the same
Voyage rows, Fleet tabs, Vessels and names.

The journey does not arrange the Vessels of a Fleet and does not launch an
agent Vessel. `features.toml` lists those as `Fleet arrangement` and `Agent
Vessels`, which only the Python fixture covers.

## How to get to it (user POV)

Open the isolated fixture app with the sidebar open. Hover the first Vessel,
click its split-right button and choose the terminal entry. Drag the avatar
onto the new Vessel's title. Click the plus after the Fleet tabs and choose
the terminal entry, then click each Fleet tab. Click the plus beside Voyages,
then click each Voyage row. Double-click a name, type and press Enter. Close
the viewer with Ctrl+Q and open the same profile again.

## Driving it with the maintained fixture

Follow the doctor command in ../SKILL.md, then run the journey:

```sh
tests/native/target/debug/voyager-verification run --journey workspace --binary "$candidate" --sha256 "$expected" --hc-sha256 "$core" --assets "$PWD/desktop/assets" --evidence "$run_parent/workspace"
```

The Rust journey in tests/native/src/journey/workspace.rs owns the recipe. Its
cases run in this order on one workspace, and each case leaves the state that
the next case needs.

| Case | Input | Passes when |
| --- | --- | --- |
| `splitting-a-vessel-right-runs-a-new-shell-beside-it` | Hover the Vessel's name, click `split-right`, click `create-worker` `terminal`, type `echo SPLIT-$((6*7))` into the new terminal | Exactly one Vessel is new, and the Fleet holds the first Vessel unchanged and the new Vessel. The Fleet's saved arrangement is one horizontal split with the first Vessel first and the new Vessel second. The frame draws the new Vessel's terminal to the right of the first Vessel's terminal, in the same row. The new Vessel's shell prints `SPLIT-42` |
| `a-new-vessel-shows-its-folder-and-branch-within-1-s` | Before `splitting-a-vessel-right-runs-a-new-shell-beside-it`, the journey makes the project folder a Git repository on branch `folder-check` and waits until the `status-row` label is `folder-check`. `splitting-a-vessel-right-runs-a-new-shell-beside-it` records the drawn `vessel-name` and `status-row` labels for 4 s from its click. This case then clicks the first Vessel's terminal and the new Vessel's terminal, then maximizes and restores the new Vessel with its `maximize-panel` button, and records the same labels for 3 s after each click | Within 1 s of the split's click, the new Vessel's `vessel-name` label ends in the folder name and the `status-row` label is `folder-check`, and both stay that way for the rest of the 4 s. No `vessel-name` or `status-row` label says unavailable while the Vessel opens. Each click saves its Vessel as the Fleet's last used one, which is a layout change. After each terminal click every `status-row` label is `folder-check`, because both Vessels were read before, so the switch shows no `Reading branch` and no label says unavailable. The maximize and the restore each save the Fleet's maximized Vessel, and after them every `status-row` label is `folder-check` and no label says unavailable, so the footer never shows `Reading branch` for a Vessel that stays active |
| `dragging-the-avatar-onto-a-vessel-docks-it-there` | Drag `avatar` onto the new Vessel's name | The document's context and the frame's `dock` are the new Vessel, and the frame draws the avatar wholly inside that Vessel's terminal |
| `the-docked-avatar-is-drawn-sharp-at-its-device-size` | Move the pointer off the avatar, wait until the avatar's pixels hold still, capture the avatar's region | The opaque interior of the drawn 94 pixel avatar is within the case's tolerance of the shipped artwork reduced to its device size with Lanczos3 in premultiplied alpha, and nearer that reference than a bilinear reduction of the same artwork. The case takes the best fit over a few device pixels around the nominal position |
| `an-avatar-docked-on-a-fleet-floats-and-stays-sharp` | Drag `avatar` onto the first Fleet's name, then capture five frames at 90 ms intervals | The dock is the Fleet. Each frame's opaque interior is within the tolerance of the 38 pixel Lanczos reference and nearer it than a bilinear reduction, at a vertical offset within the float's reach. The offset is not the same in every frame, which shows that the float was running |
| `the-compact-avatar-is-sharp-and-docks-back-on-the-vessel` | Move the pointer off the avatar, wait until it holds still, capture, then drag `avatar` back onto the Vessel's name | The same two checks for the drawn 38 pixel avatar, and the avatar is back on the Vessel dock as in `dragging-the-avatar-onto-a-vessel-docks-it-there` |
| `a-docked-avatar-holds-still-at-rest-and-after-tab-bar-drops` | Wait until the docked avatar holds still, wait 3 s, then drag it onto an empty part of the Fleet tab bar | Over the 3 s its bounds and pixels stay the same, and after the drop it is still docked on the Vessel at the same bounds and pixels, with no window request and the window bounds unchanged |
| `creating-a-fleet-selects-a-new-fleet-2-with-one-vessel` | Click `create-fleet`, click `create-worker` `terminal` | Exactly one Fleet is new, it is named `Fleet 2`, it holds one Vessel, it is selected, its tab and its Vessel's title and terminal are drawn, its tab shows `Fleet 2`, and the dock is unchanged, with the avatar drawn as in `switching-fleets-keeps-the-avatar-docked-on-the-vessel` |
| `switching-fleets-keeps-the-avatar-docked-on-the-vessel` | Click the first Fleet's name, the new Fleet's name, then the first again | Each click selects that Fleet. At every step the dock is unchanged and the avatar is drawn inside the docked Vessel's terminal, or, while another Fleet is shown, in a slot that overlaps no drawn terminal |
| `a-fleet-tab-click-sends-keys-to-its-last-focused-vessel` | Click the new Fleet's name and type `echo FLEET-$((6*7))` and Return with no click in a Vessel, then click the first Fleet's name and type `echo BACK-$((6*7))` the same way | The new Fleet has no remembered Vessel, and its only Vessel's shell prints `FLEET-42`. The first Fleet remembers its second Vessel, which prints `BACK-42`. No other shell prints either line. The document's context and the frame's `dock` are the same before and after each click |
| `creating-a-voyage-opens-it-in-the-focused-terminals-folder` | Type `cd /voyager/home/second-project` into the new Vessel's terminal, wait until Core reports that folder for its shell, click `create-voyage` | Exactly one Voyage is new, it is open in `/voyager/home/second-project` and named `second-project`, it holds one Fleet with one Vessel, it is selected, it is drawn with its Fleet tab and its Vessel, its row shows `second-project`, its Fleet's tab shows that Fleet's saved name, and the dock is unchanged, with the avatar drawn as in `switching-fleets-keeps-the-avatar-docked-on-the-vessel` |
| `switching-voyages-keeps-the-avatar-docked-on-the-vessel` | Click the first Voyage's name, the new Voyage's name, then the first again | Each click selects that Voyage, the dock is unchanged with the avatar drawn as in `switching-fleets-keeps-the-avatar-docked-on-the-vessel`, and the first Voyage shows the Fleet last used in it again |
| `a-voyage-click-sends-keys-to-its-fleets-last-focused-vessel` | Click the new Voyage's name and type `echo VOYAGE-$((6*7))` and Return with no click in a Vessel, then click the first Voyage's name and type `echo RETURN-$((6*7))` the same way | The new Voyage opens on a Fleet with no remembered Vessel, and its only Vessel's shell prints `VOYAGE-42`. The first Voyage opens on its first Fleet, whose remembered second Vessel prints `RETURN-42`. No other shell prints either line, and the dock is the same before and after each click |
| `other-views-park-the-avatar-and-return-it-to-its-vessel-unchanged` | With the avatar docked on the first Vessel, click the second Fleet, Home, the second Voyage, then the first Voyage and its first Fleet | Each view leaves the dock on the Vessel. While the second Fleet is shown, the avatar is drawn at the parked 38 px size with its centre inside the `status-row` bounds. Back on its Fleet the avatar is drawn at the same bounds and pixels as before |
| `returning-to-a-voyage-opens-its-last-used-fleet-and-vessel` | Click the new Fleet's name, the new Voyage's name, then the first Voyage's name | The first Voyage opens on the new Fleet, which was last used in it, not on its first Fleet. The new Fleet's Vessel, the one last focused there, is drawn as `focused-vessel`. The dock is unchanged. After the case the journey clicks the first Fleet's name so that the next case starts where it expects |
| `renaming-a-fleet-by-double-click-and-enter-saves-the-name` | Double-click the Fleet's name, type, press Return | The editor holds the typed text before Return, the saved name is the typed text, and the drawn name is the saved name |
| `renaming-a-voyage-saves-the-name-when-the-editor-loses-focus` | Double-click the Voyage's name, type, click the first terminal | The same three, with the click as the finishing input |
| `renaming-a-vessel-with-f2-saves-the-name` | Click the Vessel's name, press F2, type `+`, press Return | The same three. The saved name is `+` and the title ends in `+` |
| `tab-and-shift-tab-move-between-voyage-names-for-renaming` | Click the first Voyage's name, press Tab and F2, press Escape, press Shift+Tab and F2, type, press Return | F2 after Tab opens the editor of the next Voyage's name and no other. F2 after Shift+Tab opens the editor of the first Voyage's name and no other. Then the same three |
| `escape-in-a-fleet-rename-keeps-the-old-name` | Double-click the Fleet's name, type, press Escape | The editor holds the typed text before Escape, the saved name is unchanged, and the drawn name is the saved name |
| `renaming-a-vessel-to-an-empty-name-keeps-the-old-name` | Double-click the Vessel's name, press BackSpace, press Return | The editor is empty before Return, the saved name is unchanged, and the drawn name is the saved name |
| `relaunch-reopens-the-same-voyage-fleet-and-focused-vessel` | Click the second Vessel's terminal in the first Fleet, press Ctrl+Q, launch the same profile | Before Ctrl+Q, that Vessel is drawn as `focused-vessel` and the document's `navigation` entry for the selected Voyage and Fleet names it. After the relaunch, the same Voyage and Fleet are selected and the same Vessel is drawn as `focused-vessel` |
| `a-maximized-vessel-stays-focused-after-relaunch` | Hover the first Vessel's name and click its `maximize-panel` while the second Vessel is focused, press Ctrl+Q, launch the same profile | The maximize draws the first Vessel as `focused-vessel`, and before Ctrl+Q the document's `navigation` entry names it. After the relaunch, the first Fleet is selected and the maximized Vessel is drawn as `focused-vessel`. The case leaves the Fleet maximized, and the next case restores it, so this case does not compare the model |
| `the-vessel-a-fleet-tab-focuses-stays-focused-after-relaunch` | Click the new Fleet's name, type `echo TAB-$((6*7))` into its Vessel's terminal, press Ctrl+Q, launch the same profile, then click the first Fleet's name and its Vessel's `maximize-panel` to restore it | The tab click draws the new Fleet's Vessel as `focused-vessel`, and its shell prints `TAB-42`. After the relaunch, the new Fleet is selected and the same Vessel is drawn as `focused-vessel`, though no Vessel click saved it |
| `relaunch-restores-every-voyage-fleet-vessel-name-and-the-dock` | Press Ctrl+Q, launch the same profile | Before Ctrl+Q, the saved and drawn workspace match the journey's model. The candidate quits with a success status. The layout document and its version are equal before and after. Core and the shells of all four Vessels are the same processes. The Fleet, the Voyage and the Vessel that the journey renamed are saved as `Native Fleet`, `Keyboard Voyage` and `+`. The avatar is docked where the document says. The window draws every Voyage row, every Fleet tab of the selected Voyage, and the name and the terminal of every Vessel of the selected Fleet. Every Voyage row, every Fleet tab and the renamed Vessel's title shows its saved name. After the relaunch the saved and drawn workspace again match the journey's model |
| `dragging-the-empty-top-bar-moves-the-window` | Relaunch under `--decorations client`, select the first Voyage, hold on the empty top bar after the Fleet tabs and move the pointer across it | The empty bar starts less than 10 logical pixels after the create Fleet button. Every window request that the observer records for the window is a move, and there is at least one |
| `dragging-a-fleet-tab-reorders-it-without-moving-the-window` | Hold the second Fleet tab, move it onto the left half of the first tab until the insertion bar shows, carry it across the empty top bar, back onto the first tab until the insertion bar shows again, release | The saved order puts the second Fleet first. The observer records no window request |
| `double-click-bar-maximises-window` | Double-click the empty top bar | The observer records exactly one toggle of the window's maximized state, and no other request |
| `dragging-the-sidebars-empty-top-row-moves-the-window` | Hold on the empty part of the sidebar's top row and move the pointer across it | Every window request that the observer records for the window is a move, and there is at least one |
| `dragging-a-voyage-across-the-sidebar-top-leaves-the-window-put` | Hold the Voyage's row, move it onto the empty part of the sidebar's top row, release | The observer records no window request |
| `selecting-terminal-text-across-the-top-bar-leaves-the-window-put` | Hold in the Vessel's terminal, move up onto the empty top bar, release | The observer records no window request |
| `opening-a-fleet-with-only-an-agents-vessel-sends-keys-nowhere` | Click the first Voyage's and the first Fleet's names, click `create-fleet` and `create-agents`, click the first Fleet's name, click the new Fleet's name and type `echo NONE-$((6*7))` and Return, then click the first Fleet's name again | The new Fleet holds only an Agents Vessel. No shell prints `NONE-42` within 12 s. The `workspace-status` text is the same before the click and after the typing, and the dock is the same before and after the click |
| `a-fleet-tab-click-leaves-keys-in-the-open-chat` | Click the first Voyage's and the first Fleet's names, click `chat-toggle`, click the new Fleet's name, type `KEPT-42` with no click, then clear it in the composer, click `chat-toggle` again and click the first Fleet's name | The `chat-composer` draft is `KEPT-42`, no shell shows `KEPT-42`, and the dock is the same before and after the click |

Every case up to `the-vessel-a-fleet-tab-focuses-stays-focused-after-relaunch`, except `a-maximized-vessel-stays-focused-after-relaunch`,
also ends with the expectation `the saved and drawn workspace match the journey's
model`, once the case has made
its inputs. The journey keeps a model of the whole workspace. It holds the Home Voyage
as it was at the start, and each Voyage, Fleet and Vessel with its name, in
order, each Fleet's split arrangement, the selected Voyage and Fleet, and the
dock. It changes the model only by what each case did, so a later case
compares every earlier result again. The comparison waits up to 12 s for one
held frame and document, then lists every difference, and the first one names
the element that differs:

- the saved document. The Home Voyage, the Voyage, Fleet and Vessel ids in
  order, their names, each Fleet's split axes and child order, no closed
  Voyage or Fleet and no hidden Vessel, the selection and the dock.
- the drawn frame. No control is drawn twice. The Voyage rows from top to
  bottom and the selected Voyage's Fleet tabs from left to right carry exactly
  the model's ids and names. Every Vessel of the shown Fleet has a title and a
  terminal with an area, and no other title or terminal is drawn. A title
  that the journey gave a name ends in that name. Each split draws its second
  part right of or below its first part, overlapping it in the other
  direction. The frame's dock is the model's dock. The avatar lies inside the
  docked Vessel's terminal, or covers no drawn terminal while that Vessel is
  hidden.

A rename that never reached its finishing input records only the draft
expectation, so a case is never failed on a name or a model that it did not
read.

The app saves a change before it draws it, so a frame from before an input
can stand beside the document from after it. `splitting-a-vessel-right-runs-a-new-shell-beside-it`, `creating-a-fleet-selects-a-new-fleet-2-with-one-vessel`
and `creating-a-voyage-opens-it-in-the-focused-terminals-folder` therefore wait for a frame that draws what the input
creates. A frame from before the input cannot draw a control with the new id.
`splitting-a-vessel-right-runs-a-new-shell-beside-it` waits until one frame draws both terminals with the new one to
the right. A creation case waits until one frame draws the new tab, row and
Vessel under their saved names, and it reads the dock from that frame.

Each of these is still a separate expectation. If the frame never draws the
result, the wait ends at its 12 s deadline with the value that held, and the
case fails by name. A Fleet that is created but not selected fails on `the
new Fleet is selected`, and a tab that shows another name fails on `the new
Fleet's tab shows its saved name`.

`creating-a-voyage-opens-it-in-the-focused-terminals-folder` moves the shell of the second Vessel, so three folders
differ when the Voyage is created. The focused terminal is in
`/voyager/home/second-project`. The first Vessel's shell, the folder that
each terminal started in and the first Voyage's folder are all
`/voyager/home/project`. The canvas takes the folder from the shell of the
focused Vessel (`directorySource` in `desktop/canvas/main.ts`).

Every rename case waits for `name-editor` to replace the name control. After
it types, it reads the editor's draft from the frame until the draft is the
typed text. A draft that never matches fails the case on `the editor held the
typed draft before the finishing input`, and the case sends no finishing
input. A lost keystroke therefore cannot pass `escape-in-a-fleet-rename-keeps-the-old-name` or
`renaming-a-vessel-to-an-empty-name-keeps-the-old-name`. Typing replaces the old name because the editor
selects its whole value when it opens.

The drawn name is the `label` of the name control in the frame. A Vessel's
title shows its program and folder before its name, as in `bash ·
second-project · +`, so the journey compares the last part of a Vessel's title
with the saved name. A Fleet tab and a Voyage row show the name alone, so the
journey compares the whole label with the saved name, and a tab labelled
`Fleet 1 · Fleet 2` does not count as `Fleet 2`. A draft or a label counts
only after prepared frames have shown it unchanged for 150 ms. If the editor
or the name leaves the frame
before that, the case ends as an error that names the control, and the
journey is `failed`.

A frame does not report keyboard focus, so `tab-and-shift-tab-move-between-voyage-names-for-renaming` reads focus from
the editor that F2 opens. The first Voyage's name and the next Voyage's name
are neighbours in the Tab order. The case presses Escape between its two
halves, because Escape closes the editor and returns the keyboard to the name
that the editor belonged to. The case sends Tab and F2 straight after its
click on the first Voyage's name. That click selects a Voyage that is already
selected, so it draws nothing that a wait could name.

`relaunch-restores-every-voyage-fleet-vessel-name-and-the-dock` compares the three renamed names with the text that the
journey typed, and not with the document that it read before Ctrl+Q. A name
that a late save changed after `escape-in-a-fleet-rename-keeps-the-old-name` passed therefore fails
here. It also compares the label of every Voyage row and every Fleet tab with
the saved name, so a created Fleet or Voyage that is drawn under another name
fails here as well as in its creation case.

The frame's `dock` is where the app says it docked. Every dock check also
needs the avatar element drawn there. With the dock on a Vessel that is drawn,
the avatar's bounds must lie wholly inside that Vessel's terminal. With the
dock on a Vessel in another Fleet or Voyage, the avatar must be drawn and
overlap no drawn terminal. The avatar animates between landings, so each
step is read until the value holds for 150 ms and the avatar is on its dock.

The journey keeps its own model of what it created. It holds the first Voyage, Fleet and
Vessel, the split Vessel, the created Fleet and its Vessel, and the created
Voyage with its Fleet and Vessel. Before Ctrl+Q and again after the relaunch
it compares the saved document with the model, and the keys of the drawn
`voyage-name`, `fleet-name`, `vessel-name` and `terminal` elements with the
keys that the model and the document's selection predict. Both lists go into
the evidence. The comparison sorts ids, so it ignores order. A Vessel, Fleet or
Voyage that appears late fails here even though its creation case passed.

The journey binds the shell of every Vessel that it creates, so cleanup waits
for all four shells to exit. A creation case binds the new shell only after
its expectations held, so a failed creation ends as that named expectation
and not as a wait for a terminal that was never bound.

The journey needs the sidebar open, because the Voyage rows are drawn only
there. `run` refuses `--sidebar collapsed`. The journey also needs a window of
at least 1180 by 1000 device pixels, and `run` refuses a smaller `--window`.
At 1180 by 820 the sidebar has room for one Voyage row, so the second Voyage's
name is never drawn.

## Negative control

A run with `workspace.patch` must show `firstFailingCheck.observed.rename.after`
as `NATIVE FLEET`.

`views-leave-avatar-put.patch` moves the dock when the Home button is clicked.
`switching-fleets-keeps-the-avatar-docked-on-the-vessel` and `switching-voyages-keeps-the-avatar-docked-on-the-vessel` already fail when a Fleet or Voyage switch
moves the dock, so opening Home is the one view change that only
`other-views-park-the-avatar-and-return-it-to-its-vessel-unchanged` makes.

## Gaps

Three checks are not driven.

- The refusal of a stale layout version is not driven here, because the
  verifier never writes to Core. `app/tests/maximize.rs` asserts
  `Outcome::Refused` for a stale expected version.
- A rename during a pending selection is not driven, because the old check
  patched the profile's script to delay the selection.
- The empty top bar of the Home view and of a window with no Voyage is not driven.
  The window cases drag the bar of a Voyage's Fleet strip and the sidebar's top
  row. A Home bar without its drag area, or a real window manager that moves or
  maximises the window, would pass them.

The Python `workspace` and `placement` journeys are deleted. The native
`portals` journey covers the Portal checks that `placement` kept. These are creating a
Portal, docking to it, renaming it and keeping it across a new Fleet. The
native `quit-and-restore` journey covers Quit, a warm relaunch, a cold restart and
the reopen of the saved workspace. The native `close-and-reopen-voyages` journey covers
closing and reopening a Voyage.

The four window cases run after `relaunch-restores-every-voyage-fleet-vessel-name-and-the-dock` and need `--decorations client`.
They judge the requests that the app sends to the window manager. The verifier
runs no window manager, so no window moves and no case checks that a real
window manager moves or maximises the window. The cases do not model the
workspace, because the tab drag changes the saved Fleet order.

These deleted checks are out of date.

- Lookups of a Fleet named `Workbench` and a Voyage named `Voyager`. The
  native runs observe a first Fleet named `Fleet 1`.
- The app's Quit ends Core. Quit shows "Programs keep running", and the
  app deliberately leaves Core running.
- Refresh after a refused stale layout. It depends on the stale-layout
  refusal, which the verifier does not drive because it never writes to Core.

These deleted checks are current behavior that no journey drives yet.

- Docking to a Vessel by a click. The avatar journey is to cover it. The
  native journey docks by a drag only.
- Docking from the keyboard with Shift+Enter. The avatar journey is to
  cover it with the frame's `dockFocus` field. No native journey presses
  Shift+Enter yet.
- The Ctrl+Shift+O split shortcut. The splits-and-arrangements journey is to cover it.
  The native journey splits through the chooser.

No journey covers these yet.

- A `label` is the string that the canvas gives a name control. The journey
  does not read the pixels back. A candidate that draws other text than the
  label, or a narrow control that cuts the text short, passes. Reading the
  drawn pixels belongs to the visual tier.
- The journey keeps captures but compares no pixels, so the visual tier of
  Voyages, Fleets and Vessels is `none`. The Python `demo-feedback`
  journey also keeps captures and compares none.
- `tab-and-shift-tab-move-between-voyage-names-for-renaming` proves one Tab step and one Shift+Tab step, between two
  Voyage names. It does not walk the Fleet tabs or the Vessel titles.
- While the docked Vessel is in a Fleet or Voyage that is not shown, the app
  draws the avatar in a sidebar slot that the frame does not report. The
  journey then proves only that the avatar is drawn and covers no drawn
  terminal. An avatar drawn elsewhere outside every terminal passes.
- A Vessel title is compared by its last part, so a title whose program or
  folder part is wrong passes. A title that the journey did not name is
  checked only for being drawn.
- The Vessels of a Fleet that is not shown are compared in the saved
  document only.
- `creating-a-voyage-opens-it-in-the-focused-terminals-folder` focuses the last Vessel of the Fleet, which is also the
  docked one. A candidate that takes the new Voyage's folder from the last
  Vessel instead of the focused one passes.
- The model of what the journey created includes the Home Voyage as it was
  when the journey started. The sidebar does not draw Home, so nothing checks
  how Home is drawn.

## Gotchas

A Fleet or Voyage name selects on a single click and opens its editor on a
double-click, so two clicks on one name must not follow each other closely.
A docked avatar covers part of its Vessel at two thirds of the Vessel's
height. The driver aims beside it. The canvas drops a workspace action that
arrives while a workspace request is in progress, so every wait for an outcome
also waits for `prepared` in the frame before the next input.

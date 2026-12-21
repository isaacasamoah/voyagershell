# Inspection endpoint

The inspection endpoint tells a verifier, a test program that drives the real
app, where controls are. Start the app with `--inspect ABS_FILE`, and the app
writes one JSON frame to that file each time the drawn workspace window
changes.

The endpoint only reports. It accepts no command, opens no socket, reads no
file and changes no workspace state. A marker is a statement that a script
makes about its own control. It grants no authority.

## Start the app with inspection

Give each launch its own file. The app does not remove the file when it quits,
and `sequence` starts again at 1 on the next launch.

## The frame

```json
{
  "sequence": 12,
  "window": { "width": 1450.0, "height": 940.0, "scale": 2.0 },
  "dock": { "kind": "vessel", "id": "placement-2" },
  "dockFocus": { "kind": "fleet", "id": "fleet-1" },
  "prepared": true,
  "elements": [
    {
      "role": "voyage-name",
      "key": "voyage-1",
      "label": "Voyager",
      "bounds": { "x": 71.0, "y": 96.0, "width": 180.0, "height": 38.0 }
    },
    {
      "role": "fleet-name",
      "key": "fleet-1",
      "label": "Fleet 1",
      "bounds": { "x": 326.0, "y": 0.0, "width": 78.0, "height": 45.0 }
    },
    {
      "role": "vessel-name",
      "key": "placement-2",
      "label": "bash · voyager · Terminal 2",
      "bounds": { "x": 885.0, "y": 54.0, "width": 470.0, "height": 35.0 }
    },
    {
      "role": "split-right",
      "key": "placement-1",
      "bounds": { "x": 795.0, "y": 60.0, "width": 22.0, "height": 22.0 }
    },
    {
      "role": "sidebar-toggle",
      "key": "",
      "bounds": { "x": 12.0, "y": 6.0, "width": 32.0, "height": 32.0 }
    },
    {
      "role": "avatar",
      "key": "",
      "bounds": { "x": 1073.0, "y": 300.0, "width": 94.0, "height": 94.0 }
    }
  ],
  "ambiguous": []
}
```

`dockFocus` names the dock target that holds keyboard focus. That is where
Shift+Enter would dock the avatar, not where it is docked. `prepared` is
`true` while the canvas script has no workspace request in progress, and
`false` until the script first draws.

Read a frame by these rules:

- A control is identified by `role` and `key` together. `key` names what the
  control acts on, as [Roles](#roles) gives for each role. A control that
  exists once has an empty key. A key is never a display label.
- `label` is the text that the control shows. A name control reports the text
  that the canvas gives its title, and a narrow control can cut that text
  short when it draws it. The rename editor and `chat-composer` report their
  current draft, which is an empty string after the user deletes the text.
  Any other control reports a `label` only where [Roles](#roles) says so.
- Wait for `prepared` before an input that starts a workspace action. The
  canvas defers an action that arrives earlier, or answers it with "Workspace
  preparation is pending. This action was not sent."
- `bounds` are logical pixels from the top left of the window's drawable area.
  Multiply by `window.scale` for device pixels, then add the window's position
  on the screen.
- `bounds` is the part of the control that the frame draws after a scroll area
  or a hidden overflow clips it, so the centre of `bounds` is inside the
  control. A control that is fully clipped is absent.
- A control that is absent from `elements` and from `ambiguous`, which lists
  controls that share one pair, was not part of the latest drawn frame.
  Absence is an answer.
- `bounds` describe geometry only. A frame does not say whether another
  element covers the control.
- After an input, wait for the element or the absence you expect. A change in
  `sequence` alone shows only that some later frame was written.
- A menu's entries appear one frame after the menu opens, because the popup
  measures its trigger first.

## Roles

| Role | Key | Control |
| --- | --- | --- |
| `voyage-name` | Voyage id | The Voyage's row in the sidebar |
| `fleet-name` | Fleet id | The Fleet's tab |
| `vessel-name` | Placement id | The Vessel's title |
| `portal-name` | Placement id | The Portal's title |
| `terminal` | Placement id of the Vessel or Portal | The terminal view, once it is attached and accepts input |
| `split-right`, `split-bottom` | Placement id of the Vessel or Portal to split | The split buttons |
| `sidebar-toggle` | Empty | The sidebar toggle |
| `create-agents` | Empty | The Agents entry of the creation menu |
| `create-manifest` | Vessel type id | The creation menu entry for a type that a manifest declares |
| `manifest-state` | Vessel id | The state of a manifest Vessel. Its `label` is `revision N` and the state as JSON |
| `manifest-action` | Vessel id, a colon and the action name | The button for one declared action that takes no arguments |
| `create-worker` | Launch entry id | A terminal or agent entry of the creation menu |
| `create-voyage` | Empty | The Create Voyage button in the sidebar heading, or in the rail |
| `create-fleet` | Voyage id | The Create Fleet button after the Voyage's Fleet tabs |
| `name-editor` | Id of the Voyage, Fleet or placement being renamed | The rename editor that replaces a name control |
| `avatar` | Empty | The avatar in the workspace window |
| `close-voyage` | Voyage id | The Close entry of the Voyage row's context menu |
| `recent-voyages` | Empty | The Recent voyages button |
| `reopen-voyage` | Voyage id | An entry of the Recent voyages list |
| `save-layout` | Owner id, which is the Fleet id, or the Voyage id for its Portals | The Save layout entry of the Fleet tab's or a Portal's context menu |
| `load-layout` | Owner id, a colon and the saved layout's name | A Load entry of the same menu |
| `voyage-close-entry` | Vessel id | One row of the close dialog's inventory |
| `voyage-close-cancel` | Voyage id | The Cancel or Dismiss button of the close dialog |
| `voyage-close-confirm` | Voyage id | The Close Voyage button of the close dialog |
| `voyage-close-status` | Voyage id | The message line of the close dialog. Its `label` is the text |
| `home-navigation` | Empty | The Home button |
| `stop-session` | Empty | The Stop session entry of the Home button's context menu |
| `stop-session-confirm` | Empty | The Stop session button of the stop dialog |
| `settings` | Empty, or `dialog` | The Settings entry of the Home button's context menu, and with `dialog` the Settings dialog |
| `settings-section` | Section name | One section in the dialog's section list |
| `settings-agent` | `claude` or `codex` | One agent choice. Its `label` is `chosen` on the choice in force |
| `settings-status` | Empty | The line that says what Voyager runs on now. Its `label` is the text |
| `settings-restart` | Empty | The Restart Voyager button. Its `label` is the restart's phase, and is empty when no restart is pending |
| `settings-restart-line` | Empty | The line under the Restart Voyager button. Its `label` is the text |
| `settings-restart-cancel` | Empty | The Cancel restart button |
| `settings-path` | Empty | The path of `settings.json`. Its `label` is the path |
| `settings-error` | Empty | The file's error or the last refusal. Its `label` is the text |
| `toggle-portals` | Voyage id | The button that shows or hides the Portals |
| `close-panel` | Placement id | The close button of a Vessel or Portal |
| `hidden-panels` | Empty | The Hidden Vessels or Hidden Portals entry of the creation menu |
| `reopen-placement` | Placement id | A hidden Vessel or Portal that the creation menu lists |
| `workspace-dock` | Empty | The avatar's workspace dock, which wraps the brand |
| `portal-area` | Voyage id | The area that holds the Voyage's Portals |
| `chat-toggle` | Empty | The button that opens and closes the chat |
| `chat-composer` | Empty | The chat's message editor. Its `label` is the current draft |
| `chat-send` | Empty | The Send button. Its `label` is `Send` |
| `chat-messages` | Empty | The chat's message viewport |
| `chat-message` | Message id | One message. Its `label` is the message text |
| `chat-status` | Empty | The Thinking line. Its `label` is the string that it draws |
| `chat-error` | Empty | The chat's error line. Its `label` is the error text |
| `voice-control` | Empty | The avatar's voice button. Its `label` says what it does now |
| `workspace-status` | Empty | The workspace status line. Its `label` is the text |
| `status-row` | Empty | The row at the foot of the workspace that shows the branch and the context path. Its `label` is the branch text it draws |
| `workspace-refresh` | Empty | The Refresh button beside the workspace status line |
| `split-divider` | The split's id, a JSON array `[session, owner, path]` | The resize handle of one branch of a Fleet's or a Portal column's split tree |
| `maximize-panel` | Placement id | The maximize or restore button of a Vessel or Portal |
| `focused-vessel` | Placement id | The content area of the Vessel or Portal that the canvas draws as focused |
| `move-preview` | Placement id of the destination | The highlighted half of the destination while a Vessel is dragged. Its bounds give the side |
| `profile-update` | Profile path of the file | One line of the notice that a newer first-party version of an edited or unrecorded profile file is available |
| `restart-offer` | Empty | The card that says a newer release is staged, with its text |
| `restart-now` | Empty | The card's Restart button |
| `restart-later` | Empty | The card's Later button |
| `host-status` | Empty | The host's error line over the canvas. Its `label` is the text |
| `window-minimize`, `window-maximize`, `window-close` | Empty | The window buttons at the right end of the top strip |
| `window-drag` | `home`, `fleets` or `sidebar` | The empty filler that moves the window, in the Home strip, after the Fleet tabs or in the sidebar's top row |
| `fleet-drop` | Fleet id of the tab under the pointer | The insertion bar on a Fleet tab while another Fleet tab is dragged over it |
| `agents-group` | Voyage id | The button that opens or closes the Agents group in an Agents Vessel. Its `label` names the Voyage and the number of agents |
| `agents-row` | Placement id | One row of an Agents Vessel. Its `label` is the row's name, program and detail |
| `new-worktree`, `remove-worktree` | Voyage id | The New worktree and Remove worktree entries of the Voyage row's context menu |
| `worktree-confirm` | Voyage id | The Create or Remove worktree button of the worktree dialog, drawn only while it can be pressed |
| `worktree-cancel` | Voyage id | The Cancel button of the worktree dialog |
| `worktree-status` | Voyage id | The message line of the worktree dialog. Its `label` is the text |

A name control leaves the frame while its rename editor replaces it, and
`name-editor` with the same key takes its place. A frame reports keyboard
focus only for dock targets, through `dockFocus`. The sidebar button and the
rail button share the `create-voyage` role, because the app draws only one of
them at a time.

## Mark a control

1. If the control needs a new role, add one line to `roles!` in
   `contract/src/inspection.rs` and one row to the table above.
2. In the TypeScript source, add the marker as a child of the control, as in
   `.child(Marker.new("split-right", panel.id))`.
3. If the control shows a name, pass the text that it draws as the third
   argument. Build the drawn text and the marker from the same value.

Put the marker in the helper that builds the control, so that every caller of
the helper is marked.

## Mechanism and invariants

Parse a frame with `voyager_contract::inspection::Frame`, the type that the
app writes.

**Markers never change the layout.** A marker is the same element with or
without the flag. It is positioned absolutely, takes no space, paints nothing
and handles no input, so the flag cannot change the layout.

**A control is reported while GPUI holds its marker's element state.** A marker
records its bounds during prepaint and keeps a slot through
`Window::with_element_state`. GPUI keeps that state while the element is part
of each drawn frame, and carries it forward when it reuses a cached view. The
Canvas and its script view are cached, and the avatar redraws often, so most
frames reuse every canvas marker without running it. GPUI drops the state
inside the draw in which the control is no longer drawn, and the slot's `Drop`
removes the control. A counter that marks what was prepainted in a frame would
be wrong here. That counter would remove every canvas control on a frame in
which only the avatar changed.

**One slot for each drawn marker.** A slot belongs to one marker element, not
to a `role` and `key` pair, so two drawn markers with one pair both go to
`ambiguous`.

**Preparation is a drawn fact.** `prepared` is true while the canvas draws
with its `busy` flag false. The canvas sets `busy` for the whole of a workspace
request, including the preparation of the contents that the request creates,
and it redraws each time `busy` changes.

**A draft is read in every draw.** The rename editor's and the chat
composer's text changes without a new canvas draw, because the canvas's view
is reused. `inspect::stage` therefore reads each drawn marker's draft again in
every draw of the workspace window. The marker holds the draft weakly, so
inspection does not keep a released editor alive.

**A frame matches one draw.** Markers write during a draw and slots are removed
at the end of that draw. `AvatarView::render` calls `inspect::stage` in every
draw of the workspace window, so the window size, the scale and the dock
context come from the same draw. The publisher is a foreground task, and GPUI
never runs a foreground task inside a draw. Each frame is therefore a copy of
what one completed draw left. If two draws finish before the publisher runs,
the first draw is not written.

**Dock focus is read in every draw.** `AvatarView::render` passes the focused
dock to `inspect::stage` in every draw. GPUI redraws the window when focus moves
or is cleared, and the avatar is an uncached overlay, so a Tab between dock
targets changes `dockFocus` in the next frame. A focused control inside a
target, such as a terminal, does not make the target focused.

**The workspace window only.** The avatar's floating window is not reported.

**Whole files at a bounded rate.** The publisher writes `ABS_FILE.partial` and
renames it over `ABS_FILE`, so a reader opens the previous frame or the new
frame, never a part of one. The publisher waits 16 ms after each write, so a
burst of changes becomes at most about 60 writes a second and the last state
is always written. If a write fails, the app prints `Inspection stopped` once
and stops writing. The workspace is not affected.

## Checks

The in-process tests draw a small script through the real `Marker` component
on the headless platform. They do not run the workspace script against Core.
A journey in the [native verification environment](../tests/native/README.md)
is the check of the real controls.

No in-process test draws `AvatarView`, and no journey reads `dockFocus`. So no
check fails when `AvatarView::render` stops passing the focused dock to
`inspect::stage`.

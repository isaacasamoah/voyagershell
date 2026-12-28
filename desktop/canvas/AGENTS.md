# Voyager workspace composition

`main.ts` controls the native workspace view, retained content preparation and
versioned action dispatch. `main.js` is its emitted profile entry. Keep the
existing Terminal, divider, avatar and conversation identities when
changing presentation. Rust owns placement, content, context and persistence.

`main.ts` keeps the request queue and the drawing. State that belongs to one job
has its own owner. `arrangement-drag.ts` owns a drag and `naming.ts` the name
editors. `readings.ts` owns what is read about directories, context, processes
and activity. `creating.ts` owns the content chooser and splits,
`terminal-views.ts` the terminal viewers and `shortcut-actions.ts` the keyboard
shortcuts. `voyage-menus.ts`
builds the reopen and Fleet menus and the sidebar toggle.

`canvas-surface.d.ts` declares what the canvas offers, and each view and owner
declares the part it uses with `Pick`. `canvas-names.ts` keeps each member that
moved to an owner under its old name on the canvas. A person's edited profile
copy is kept while the other files are updated, so keep those names and every
export, and do not make a file import a new export from an existing file. Put a
new export in a new file.

`panel-view.ts` renders one Terminal or Vessel panel and its common controls.
`navigation-view.ts` renders the sidebar, Fleet tabs and bottom context.
`panels.ts` selects the current groups and visible members from the owner's
projection. It does not own another layout or repeat Rust placement policy.
`regions.ts` composes the saved outer regions of the canvas definition. The
controller binds each group's split tree to the native divider. `creation.ts`
retains the content menu's captured destination and workspace version.

`settings.ts` draws the Settings dialog, opened from the Home menu or with
Ctrl+comma. It reads the owner's `settings()` view on every draw and writes only
through `settings_change(revision, key, value)` with the revision it last drew.
It keeps no copy of the choice, shows a refusal as the owner worded it and
redraws from a fresh read, so a hand edit of `settings.json` shows in the open
dialog. Choosing an agent stops no program. The restart button calls
`restart_voyager()` and Cancel restart calls `cancel_restart()`. The dialog
draws the button's words, the line under it and the Cancel button from the
view's `restart` field and holds none of those words itself. The owner decides
when Voyager stops and starts.

## Panel interaction

Humans arrange panels through edge/corner gestures, keyboard shortcuts and
context menus. A split selects its owner, anchor and direction before opening
the available content menu. Only choosing a type dispatches `create-vessel`;
cancelling creates nothing. Keep one visible plus for Voyage creation. There is
no separate Vessel plus or human Workspace layout JSON editor. Authorized
agents use the generated typed JSON actions through the same Rust owner.

Vessels and Portals share split, resize, move, rename, maximize/restore,
hide/show, remove-entry and saved-arrangement controls. Hide retains the leaf;
remove-entry retains the placement, content and backend. A click on the avatar
parked away from its Vessel reveals that Vessel in its original owner. Stop, package removal and Quit remain
separate operations. Never resubmit an uncertain effect automatically.

Home uses the same retained panel layout and content controls. The Rust owner
keeps its internal Voyage/Fleet and Portal column outside the ordinary Voyage
list. Entering Home preserves the selected ordinary Voyage/Fleet and explicit
dock context. A newly created Home starts with one ordinary Agents Vessel. Existing Home arrangements, including empty ones, remain unchanged. Agents is also available through the normal content chooser. It is a read-only list over the existing process owner, not a process registry or launch surface.
Do not restore the former special overview or add a status/usage dashboard here.

## Portal column and dock context

Portals occupy the right column beside the full-height Fleet canvas. The native
`Column` in `desktop/src/split.rs` resizes its pixel width. `PortalArea.new(id, {})`
from `voyager_avatar` occludes and measures the actual column, including empty
space. Use it for both overlay and make-room presentation. Overlay covers the
underlying canvas; make-room gives the column ordinary flow space. Rust persists
visibility, mode and width per Voyage, including Home's own column. Do not infer
these preferences from the global legacy canvas fields or add another store.

PortalArea's native inner element owns its full-size flex layout and occlusion.
Use an ordinary script div around it for the theme background. The pinned host
does not apply chained script styles to this native module component. Keep the
painted background and measured occluder the same size.

Individual Portal targets remain separate from the opaque column. Avatar hit
testing, landing and fallback visibility use measured native geometry.
`dock_target_visible` supplies the footer's visibility decision. Keep explicit
dock context separate from keyboard focus and sidebar collapse. Overwatch is the
human name for the whole-workspace context; the protocol kind remains workspace.

Use `Occluding.new()` from `voyager_native` for other overlays such as compact
Chat. It accepts children and styles without owning durable state. It does not
accept `.id()`, even after style calls. Keep the same Chat state in expanded and
compact placement; do not mute terminals to prevent overlay click-through.

## Authoring and compatibility

Run `npm run scripts:generate` and `npm test` after repository TypeScript or
native registration changes. Declarations come from the actual registrations.
Personal profile JavaScript remains live-editable. Source is seeded once and is
not silently replaced by a repository update. Keep personal edits and instance
data during an explicit compatible update. Source reload retains the last usable
package on error and grants no canvas, process or private-conversation authority
to a Vessel package.

The canvas manifest `canvas.json` declares the `contentConfiguration` version it
reads. Together with the matching Vessel type declaration, this enables
configuration discovery and actions. Preserve optional Vessel.configuration when
validating or composing the workspace. Rust validates and writes. An older
strict canvas may reject newer saved data; preserve both and explicitly update or
restore compatible source.


## Viewer controls

Each panel title bar has hover/focus controls for splitting side by side or above and below, maximize/restore and close. A split opens the content chooser for that exact destination. Close uses `remove-placement`. It removes the visible slot and retains the identified content, name, data and backend. It does not stop a process. Stop through the terminal or agent command; do not add a UI Stop here.

The chooser's Hidden vessels section reads the existing typed process list. Reopening uses `reopen-placement` with the retained placement and chosen destination. Rust checks revision, scope, name and live backend again before saving. Vessels may reopen into another Fleet in the same Voyage. Portals stay in their Voyage column. Ordinary Agents remain recoverable without a backend. Never restart an ended process implicitly.

`processes(version)` is a fixed read-only canvas binding returning the generated ProcessResponse. It runs off the UI executor. The Home Agents view uses the same snapshot and program-reported activity. Silence is not success, and an ordinary shell is not an agent.

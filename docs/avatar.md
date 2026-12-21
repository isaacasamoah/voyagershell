# Native avatar ownership

The avatar is the astronaut figure that stands for Voyager on the canvas. You
dock it on a Vessel, a Portal, a Fleet, a Voyage or Overwatch, the whole
workspace, to choose what Voyager works
on. This guide explains how the native app draws, moves and docks it, and how a
pose pack changes its look. Voyager reads the dock when it starts on a request,
so a request that is still waiting its turn uses the dock as it is when Voyager
gets to it.

The workspace chrome places the original Voyager avatar through the bound
`voyager_avatar` module. `Layer` supplies placement and context, and `Target`
describes a visible scope and measures its real layout bounds. The original
astronaut frames and brand live in `desktop/assets/`. The tagline image is the
retained native experiment's export of the original interface text.

`desktop/src/avatar.rs` owns one GPUI avatar entity. Workspace and floating
presentation views hold handles to that entity, rather than copies of its motion
state. Its finite pose sequence, assets and active pointer gesture
survive window changes. Each presentation view owns its own focus handle and
observation subscriptions. Deferred window construction starts after the
controller's entity borrow ends, because GPUI may render a new window immediately.

The application client remains the context owner. A pointer release, recall or
keyboard docking gesture sends the existing typed `Dock` request through that
client. Only its response confirms the change. A validated applied receipt also
reconciles native window presentation when a script control requested the dock.
Navigation does not synthesize a dock. No avatar action grants authority.

Native pointer events supply the source window and real pointer coordinates.
The controller converts them to screen coordinates and compares them with the
workspace's currently presented targets. Composition changes retire omitted
target records. A drag in progress continues through them, and its drop is
judged at release against the targets presented then, so it never docks on a
retired target. The same native avatar view
mounts in the outer ShellRoot's native-overlay slot, outside cached workspace
content and beneath sheets, dialogs and tooltips. The native-overlay patch in
`desktop/patches/` supplies that slot without avatar policy or another controller.
Targets retain
their last measured clipped bounds across cached frames. A changed measurement
schedules a weak, deferred avatar and script refresh; unchanged bounds do not
schedule one. Retiring a target also invalidates the view. Its mouse capture
listeners register during paint, including frames where the source image is
hidden. A hidden focused Vessel retains its context and uses the reference's
compact out-of-view presentation, where the avatar is parked in the status row
and a click on it reveals the Vessel in its original Fleet.
Temporary drag previews do not change application context.

Window intentions carry a monotonically advancing local epoch. A late float
creation cannot replace a newer dock or float intention. Failed creation uses the
existing visible status path. Confirmed application snapshots are
accepted only at the newest displayed revision. Refused and unconfirmed outcomes
remain visible even when their layout snapshot is older. When the dock's wait
for the app ends without an answer, the dock asks the app about the same
request id once, as
[settling an uncertain result](workspace.md#settling-an-uncertain-result)
describes.

Floating gestures move that same owned popup through X11 ConfigureWindow. The
controller retains one latest requested device-space point and its actual native
window, local intention epoch and cancellation permit. Logical coordinates use
the source window's actual scale. Background workers serialize configure sends
and replies through one controller-owned connection; the UI never takes that
lock. A cancelled synchronous request finishes before a later position request
can write. Stale requests check their permit before writing and their identity and
epoch before updating the model. A final release retains its final point until
acknowledged. Escape ends the gesture, retaining its last requested desktop
position as the reference's drag-end path does. Dock or a newer window intention
invalidates remaining position work. A request already sent cannot be recalled.

The moving popup supplies the travelling avatar outside the workspace. Over the
workspace, its image gives way to the native target preview. Workspace-origin
drags clamp their preview to the viewport as the reference does. Context changes
still require the typed Dock response; OS window movement does not establish a
dock. No window is created for each motion or release.

Once a drag has moved, the avatar's capture-phase move listener stops each
pointer move from propagating. The canvas's bubble-phase move handlers, which
serve only the canvas's own reordering drags, then do not run during an avatar
drag. Dock targets are found by the avatar's own listener before the stop, so a
drag that ends on a target still docks.

A moved drag owns a terminal hold (`Hold` in `desktop/src/avatar/drag.rs`). The
hold starts on the first move after the drag passes its 7 px threshold. Each
later move refreshes it. It ends 120 ms after the last move, or when the drag
ends, is cancelled or is reset by a window restore, because dropping the drag
drops the hold. Ending the hold closes a channel that every waiting terminal pane
awaits, so no pane polls for the end. While a hold lives, panes keep parsing
their output and returning Core's credit, but defer their redraw to the hold's
end (`RedrawAtRest`). A terminal therefore keeps its last drawn screen while the
avatar moves and draws its current screen once the pointer rests or the drag
ends. Redrawing a pane rebuilds the whole canvas, and that rebuild is what the
hold keeps out of a drag's frames.

On Linux/X11, one connection subscribes to the owned window's `_NET_WM_STATE` changes
and destruction before its first read. The already-nonblocking connection's
duplicated descriptor supplies readiness only; x11rb remains the only protocol
reader. Buffered events are drained before waits and after replies. Connection
and reply work run off the UI thread. Dropping an awaited readiness task cancels
that wait, but cannot interrupt a synchronous reply already executing on a worker.

The atom list must contain `_NET_WM_STATE_HIDDEN` before floating is considered.
Mutter also publishes ICCCM Iconic state for windows on another desktop, so
Iconic alone does not establish minimize. Mutter's hidden atom excludes that
ordinary desktop switch, but also covers Show Desktop and minimized ancestors.
It is not proof that a human explicitly requested minimize. GPUI's coarse visibility
also includes complete occlusion, so it is neither the trigger nor a prerequisite.
This covers minimisation after the window was already occluded. The reply must
match the actual native window and current window intention. A changed visibility
epoch schedules a fresh actual-state read before acting. Destruction or disconnect
ends the watcher. There is no frame-driven window-manager polling. Other window
systems have an explicit unavailable result rather than an inferred equivalent.

The workspace view retains its last painted avatar center and native window
bounds. Avatar activation, native minimize and workspace close use that measured
center, rather than a fixed offset from the workspace origin. A compact dock grows
to the existing full-size floating presentation about the same screen center.
The popup uses the source display and the existing guarded positioning path to
apply its requested origin after creation. The same Avatar entity retains pose,
artwork, animation and the existing undock sound.

Hide records the native workspace identity, windowed/maximized/fullscreen bounds
and scale. A floating click starts one guarded restore in the current controller.
A windowed workspace receives one bounded native bounds request off the UI thread
before activation. Maximized and fullscreen workspaces retain their native mode
without an ordinary resize request. The popup remains until the same window's
hidden atom is absent. Only then does presentation return to the existing dock,
without a Dock operation or a new docking sound. A later explicit Dock still uses
the existing application request, epoch guards and original sound.
Identity validation happens before a restore becomes pending. A same-intent,
confirmed refusal clears the pending request and retains its error for another
human click. Connection failure after a bounds request remains uncertain and is
not automatically submitted again. A stale state read requests a fresh read through
the same observer, even if the old read consumed the last change notification.

The existing Popup kind remains override-redirect on X11. Mutter presents that
kind across virtual desktops. The narrowed minimize observer stops an ordinary
desktop switch from creating it, but deliberately floating behavior across desktop
switches still needs the native journey and owner assessment. Linux/X11 source and
checks do not establish macOS restoration or placement support.

The native avatar is a named button with Enter, Space and an accessibility click
action. Each visible target has a named group and a focused Shift+Enter action.
Target keyboard handlers do not intercept a child editor's focus. The brand and
tagline have one combined image name.

The avatar is still at rest and runs finite animations on deliberate triggers.
Hover starts one stretch on entry. Staying over the hit area does not repeat it.
An applied dock replaces any active clip with a pronounced two-second float.
Hover is ignored while a clip runs and is never queued. Clicking the floating avatar restores the workspace. While the
avatar is home, a click sends the existing Home request and the window stays up. While the avatar is parked,
because no target for its dock is drawn, a click sends the request that shows
that place again. A Fleet sends `select-fleet`, a Voyage sends `select-voyage`
and a Vessel sends `reveal-placement`. The avatar is parked in the status row
when its dock is off screen. A click while it is docked on a Portal changes
nothing, including beside the Portals button when the column is hidden, because
opening the column is that button's job. `Click::of` in
`desktop/src/avatar/click.rs` is the one table for these choices, and the click
reads the parked state from the drawn targets when it is made, so it adds no
request beyond the one it sends. While the avatar is docked on a place that is
on screen, a click changes nothing, so that click stays free for a later docking
menu. A dock on the home dock leaves the view, the Voyage and the Fleet where
they were, and only a click on the avatar at home opens the home Voyage. A dock
on a Vessel or a Voyage inside Home still shows Home. A click made while a
request is still waiting for its reply is kept, and only the latest such click
is kept. It acts when the reply returns, by where the avatar is docked then.
Dragging keeps its placement behavior and sound.
Shift-click and focused S also play the hover binding. Focused F5 reloads the
profile's animation files. S and F5 use local press/release latches because the
pinned X11 backend does not mark repeated keys as held. Blur clears those latches.
Reduced-motion preference or `VOYAGER_REDUCED_MOTION` suppresses clips, preserving
all application actions.

`desktop/src/avatar_pack.rs` compiles typed profile data and decoded PNGs into one
immutable candidate. `avatar_motion.rs` owns monotonic finite playback. The native
painter in `avatar/paint.rs` applies the compiled image, crop, anchor and scale.
It retains the prior native base-image/front-opacity crossfade; equivalence with
the authoring proposal's weighted blends is not established. GPUI's public image
painter rounds visible bounds to device pixels. The default float uses 120
translated aliases of the same decoded idle image, zero fade and 16/17 ms holds,
for exactly 2,000 ms. It has no alternate docking renderer. Changing frames request
animation frames; long holds use one cancellable view wake, invalidated by the
motion generation on replacement. Settled or hidden views request neither.

## Sharp drawing

The decoded PNG is the source and stays unchanged on disk and in memory. A
source is 512 pixels square and is drawn at 66.24 or 25.92 logical pixels. That
is a reduction of 4.6 to 19.8 times, on the laptop display at 1.667 times scale
and on external displays at 1. GPUI uploads one mip level and samples it with
bilinear filtering. That reads two by two texels per device pixel, and skips the
rest of a source that is reduced by more than two times. Thin
lines then alias and shimmer under the idle float.

`desktop/src/avatar_sharp.rs` derives a copy of each source for each device size
that the painter asks for. The painter computes that size from the pose's drawn
width and height in logical pixels and the window's scale factor, rounded to whole
pixels. A request for a size that is not smaller than the source in both
dimensions draws the source. The copy is resampled with `image::imageops::resize`
and `FilterType::Lanczos3` in premultiplied alpha, then returned to straight alpha,
because the GPUI sprite shader premultiplies when it blends. Resampling straight
alpha would pull the colour of transparent pixels into the edge.

`Compiled` owns one `Sharp` cache. Its key is the source image, the device size
and the scale factor that the size was built for. Poses that share an image, such
as the 120 float poses, share one copy. The count of copies is therefore the number
of distinct images times the sizes that presentations draw, at the scales in use.
The first paint of a size resamples on the UI thread, once for each distinct image.

The cache remembers the scale factor of each window that paints. When a window
reports a different scale from its last paint, the cache retires every copy built
for a scale that no window reports now. A second window that still draws at the
old scale keeps those copies. The painter hands the retired images to
`Window::on_next_frame`, which calls `App::drop_image` after the current frame is
presented, so the frame that retired them can still draw any copy it already
painted. An animation reload drains the cache with the old pack's sources and drops
every copy through the same call. A copy is never edited after creation, and the
pack's source images never reach the atlas at a reduced size.

The shipped PNGs are not resized. Smaller files would fork the artwork and still be
wrong at the next scale.

The profile's `avatar/` folder contains `configuration.json`, its named pack JSON,
PNG assets and generated schemas. Configuration selects `restPose` and nullable
`hover`, `click`, `dock` and `undock` clip bindings. Defaults enable hover stretch
and dock float, leaving click and undock animation disabled. Files seed once;
existing personal files are preserved. A user or agent can edit these files and
focus the avatar, then press F5. Reload compiles away from the UI thread and swaps
bindings, poses and images together after validation. The previous pack returns
from the swap so its unique image IDs can be retired through GPUI App::drop_image
for all windows. One window refresh invalidates retained sprite replay after
retirement. Failed candidates never reach the atlas. Failure retains the usable
pack. A successful reload clears only its own preceding visible error. The native
Status component renders that same message with its accessibility label; the
script SDK does not expose labels on its plain text containers.

Documents are limited to 1 MiB each, PNG dimensions to 4096 per axis, and decoded
RGBA storage to 64 MiB across distinct images. The loader checks RGBA size before
decoding/conversion. Derived full-image geometry must remain finite with a 256-fold
transform margin covering the current native avatar size. Asset names are flat
basenames. Missing references, invalid rectangles, unsupported versions and
nonempty effects are refused. Version 1 supports PNG poses and finite steps with
easing and crossfades. It does not support native plasma effects or adding an
authoring guide automatically.

Application responses still refresh context through the existing owner path.
Navigation and terminal output do not themselves start avatar animation. Only a
validated applied dock receipt starts its dock clip. Animation files cannot run
code or invoke application operations. The avatar has no continuous idle
motion. Only these triggers start a clip. Actual native motion, alpha, input and
resource evidence must accompany the release; source checks alone prove none of
those outcomes.

The Linux sound adapter plays the original 48 kHz sine sweeps through `paplay`.
One worker and a four-item mailbox bound playback work. Failure is reported;
queued samples or an audio process exit do not establish audible parity. Actual
audible output still needs the native evidence and owner assessment.

The implementation uses the workspace's single GPUI pre/platform 0.3.10 family
and GPUI Shell revision `944803984cf0ba3111861d6e1aa9d6265c109ff9`.
It does not embed the old 0.2.2 demo. Native cross-window input, window-manager
behavior, exact material matching and another operating system require their own
real-surface evidence. The retained experiment's failed parity and proof-size
results remain historical limits. This integration does not establish terminal,
conversation, full foundation or performance acceptance.

The candidate restores the previous native demo's unchanged brand bitmap and
two-stop Home and non-Home circle gradients. The current
GPUI public element API does not supply the Electron reference's live backdrop
blur and saturation. The restored gradient does not establish that material
parity. The travelling popup completed the bounded native cross-window docking
and release-geometry journey in the working terminal app. Full material, motion
and audible-sound parity remain unaccepted. Assets currently resolve from the build checkout; relocation or a
packaged artifact is not established here. The independently accepted P3 provider
supplies actual Voyage-owned Portals and the shared content renderer. Portal
targets and the parked avatar's click now use that owner data and passed the integrated native
journey. Name focus handles grow only in application-result tasks
or a rename event, never while processing a native context result during render.
An avatar reply is accepted in render, as the canvas always did, so the layout,
the dock receipt and the avatar's projection change together with the reply. A
layout change does not end a press on the avatar. A grab made right before a
Fleet switch lands keeps following the pointer, and its drop is judged against
the layout shown at release. The one focus call that accepting can make, for a
focused Vessel the new layout no longer shows, may not run while the canvas
draws. It runs in a spawned task after one await, and only if the focus is still
where the accept left it and no chat, rename or dialog has opened since. The
avatar is the person, and the owner raises a change notice only for requests
that carry an agent or program scope, so an avatar reply raises none. The accept
therefore has to be followed by the notice inspect, because nothing else will
ask the canvas to open the terminals of what the reply shows. A reply that opens
Home is prepared by that inspect. The inspect runs in a spawned task after its
first await, through one function, `inspectOutsideRender`, because the request
it starts ends with a redraw request that the toolkit refuses while the canvas
draws. The follow that a dock starts, `followDock`, starts its inspect the same
way, from a task after one await. If a request has started by then, it puts the
seen dock back so the next draw follows it. The other callers that still start
a request while the canvas draws are left to the general fix, which moves them
onto `inspectOutsideRender`. That inspect skips only when its revision is
already accepted and every shown terminal Vessel has an opening. When the canvas
is busy the reply leaves the refresh wanted, and the one place busy ends reads
it, so a click during launch work prepares once when that work ends.

## Working-core integration

The same controller runs with the working-core workspace, terminal and chat
hosts. The combined release completed the bounded native docking,
floating, restoration and Portal journey. The Home overview preserves the
captured context. When its target is outside the visible Home view, it reuses
the existing compact out-of-view target, and a click on the parked avatar there
goes back to it.
No Dock or terminal start follows from selecting Home.

The earlier unexpected floating startups remain unexplained. The retained P4
material and live-underlay difference, audible sound and motion comparison,
proof-size gate and exhausted corrective-build ledger remain open. The single
successful unprepared journey does not establish a startup fix or complete P4.


## Voice control placement

The feedback candidate retains one native Speech entity and audio lease. Full-size
Home, panel and floating avatars render that control on their lower-left edge,
opposite the unchanged status dot. Compact Voyage/Fleet docks and the bottom
fallback use the primary controls beside Chat. The avatar publishes this routing
through its existing presentation update, independently of explicit context.
Listening uses the existing status green. Routine Listening/Speaking captions are
absent; connection and capability failures remain in the control's accessible
description and bounded hover hint. This placement does not establish working
provider audio or another platform's microphone behavior.

Only the 38-pixel Voyage/Fleet avatar omits its fixed green dot. Canvas places that
same decorative indicator beside its existing primary voice/chat controls. The
full-size dot and other fallback presentations retain their existing behavior;
the dot does not establish service readiness.

The Speech Button blocks underlying mouse hit targets over its own measured
rectangle, including while disabled. Its ordinary Button focus, keyboard and
accessibility activation remain in use. Stopping only mouse-up would be too late
because the avatar handles release during the window capture phase.

Name and Composer retain the native single-line editor. They project the theme's
selection token and foreground caret onto that editor, without painting a selected
background over the entire input. Name focus still selects the actual full value.
The Composer has a 32-pixel frame with an 18-pixel line and horizontal padding.
Source formatting and inspection do not establish visible selection, caret geometry
or native speech isolation; the integrated release journey remains required.


## Archived pixel-identical idle redraw experiment

`VOYAGER_EXPERIMENT_PIXEL_MOTION` was an unselected performance control. Its active view hook is removed under the deliberate-motion policy. The original source remains in the performance experiment archive and immutable measured source. The following describes that earlier experiment. The original wall-clock float, motion transitions and external state notifications remain unchanged. One pending next-frame callback checks settled idle without advancing its state. Due poses, unfinished transitions, dragging, missing measurements or changed position, diameter or scale invalidate normally.

A prepaint canvas measures the existing square image wrapper. Pinned Taffy rounds its authored absolute top before painting, so predicted movement uses the difference between snapped new and recorded authored top. Both measured vertical image edges must remain identical after the painter's own device-pixel snapping before notification can be skipped. Raw float-delta translation is incorrect near fractional-layout thresholds. The callback still follows the original display cadence; this does not cap animation or defer input. Exact native pixels and measured response remain acceptance requirements.

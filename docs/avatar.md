# Native avatar ownership

The avatar is the astronaut that stands for Voyager. You dock it on a Vessel, a
Portal, a Fleet, a Voyage or Overwatch to choose what Voyager works on. Voyager
reads the dock when it starts on a request, so a request that is still waiting
its turn uses the dock as it is when Voyager gets to it.

`desktop/src/avatar.rs` owns one GPUI avatar entity. Workspace and floating
views hold handles to that entity, not copies of its motion state, so its pose
sequence, assets and pointer gesture survive window changes. Deferred window
construction starts after the controller's entity borrow ends, because GPUI may
render a new window immediately.

A pointer release, recall or keyboard docking gesture sends the typed `Dock`
request through the application client. Only its response changes context.
Moving an OS window is not a dock, and no window is created for each motion or
release.

The avatar view mounts in the outer ShellRoot's native-overlay slot, outside
cached workspace content and beneath sheets, dialogs and tooltips. The
native-overlay patch in `desktop/patches/` supplies that slot. Targets keep
their last measured clipped bounds across cached frames. A changed measurement
schedules a weak, deferred avatar and script refresh, and unchanged bounds do
not schedule one. Retiring a target also invalidates the view. Its mouse capture
listeners register during paint, including frames where the source image is
hidden.

Window intentions carry a monotonically advancing local epoch, so a late float
creation cannot replace a newer dock or float intention. Confirmed application
snapshots are accepted only at the newest displayed revision. Refused and
unconfirmed outcomes remain visible even when their layout snapshot is older.

For floating gestures, the controller keeps only the latest requested point.
Background workers serialize X11 configure sends and replies through one
controller-owned connection, and the UI never takes that lock. A cancelled
synchronous request finishes before a later position request can write. Stale
requests check their permit before writing and their identity and epoch before
updating the model. A final release keeps its final point until acknowledged.
Escape ends the gesture at its last requested desktop position, as the
reference's drag-end path does. A dock or a newer window intention invalidates
remaining position work, but a request already sent cannot be recalled.

Once a drag has moved, the avatar's capture-phase move listener stops each
pointer move from propagating, so the canvas's own reordering handlers do not
run during an avatar drag. Dock targets are found by the avatar's listener
before the stop, so a drag that ends on a target still docks.

A moved drag owns a terminal hold (`Hold` in `desktop/src/avatar/drag.rs`),
which defers pane redraws until the pointer rests or the drag ends. Ending the
hold closes a channel that every waiting terminal pane awaits, so no pane polls
for the end. Redrawing a pane rebuilds the whole canvas, and that rebuild is
what the hold keeps out of a drag's frames.

On Linux with X11, one connection watches the owned window's `_NET_WM_STATE`
changes. Its duplicated descriptor supplies readiness only, and x11rb remains
the only protocol reader. Buffered events are drained before waits and after
replies. Connection and reply work run off the UI thread. Dropping an awaited
readiness task cancels that wait, but cannot interrupt a synchronous reply
already running on a worker.

Floating is considered only when the state list holds `_NET_WM_STATE_HIDDEN`.
Mutter also publishes ICCCM Iconic state for windows on another desktop, so
Iconic alone does not mean minimize. Mutter's hidden atom excludes that ordinary
desktop switch, but also covers Show Desktop and minimized ancestors, so it is
not proof that a person asked to minimize. GPUI's coarse visibility also
includes complete occlusion, so it is neither the trigger nor a prerequisite.
Reading the hidden atom covers minimizing a window that was already
occluded. The reply must match
the actual native window and current window intention. A changed visibility
epoch schedules a fresh actual-state read before acting. There is no
frame-driven window-manager polling.

A click on the floating avatar restores the workspace. A windowed workspace
receives one bounded native bounds request off the UI thread before activation.
Maximized and fullscreen workspaces keep their native mode without an ordinary
resize request. The popup remains until the same window's hidden atom is absent.
Only then does presentation return to the existing dock, without a Dock
operation or a new docking sound. A later explicit Dock still uses the
application request, epoch guards and sound. A stale state read requests a fresh
read through the same observer, even if the old read consumed the last change
notification.

The Popup window kind remains override-redirect on X11, and Mutter presents that
kind across virtual desktops. The narrowed minimize observer stops an ordinary
desktop switch from creating it, but deliberate floating across desktop switches
still needs a native journey.

Target keyboard handlers do not intercept a child editor's focus.

`Click::of` in `desktop/src/avatar/click.rs` is the one table for avatar clicks.
The click reads the parked state from the drawn targets when it is made, so it
adds no request beyond the one it sends. A dock on a Vessel or a Voyage inside
Home still shows Home. Focused S and F5 use local press and release latches
because the pinned X11 backend does not mark repeated keys as held. Blur clears
those latches.

The painter in `desktop/src/avatar/paint.rs` keeps the earlier native base-image
and front-opacity crossfade. Equivalence with the authoring proposal's weighted
blends is not established. Changing frames request animation frames, and long
holds use one cancellable view wake. Settled or hidden views request neither.

## Sharp drawing

A source PNG is 512 pixels square and is drawn reduced by more than two times.
GPUI uploads one mip level and samples it with bilinear filtering. That reads
two by two texels per device pixel, and skips the rest of a source that is
reduced by more than two times. Thin lines then alias and shimmer under the idle
float. GPUI's public image painter rounds visible bounds to device pixels.

`desktop/src/avatar_sharp.rs` derives a copy of each source for each device
size that the painter asks for. The copy is resampled in premultiplied alpha,
then returned to straight alpha, because the GPUI sprite shader premultiplies
when it blends. Resampling straight alpha would pull the colour of transparent
pixels into the edge. The first paint of a size resamples on the UI thread, once
for each distinct image.

The painter hands retired copies to `Window::on_next_frame`, which calls
`App::drop_image` after the current frame is presented, so the frame that
retired them can still draw any copy it already painted. The decoded source
stays unchanged on disk and in memory. A copy is never edited after creation,
and the pack's source images never reach the atlas at a reduced size.

The shipped PNGs are not resized. Smaller files would fork the artwork and still
be wrong at the next scale.

A user or agent can edit the files in the profile's `avatar/` folder, focus the
avatar, then press F5. Reload compiles away from the UI thread and swaps
bindings, poses and images together after validation. The previous pack's
images are then retired through `App::drop_image` for all windows. A failed
candidate never reaches the atlas. The native Status component renders a reload
error with its accessibility label. The script SDK does not expose labels on its
plain text containers.

Version 1 of the pack format does not support native plasma effects or add an
authoring guide. Animation files cannot run code or invoke application
operations.

GPUI's public element API does not supply the Electron reference's live backdrop
blur and saturation, so the avatar's gradient circle does not establish that
material parity.

Name focus handles grow only in application-result tasks or a rename event,
never while processing a native context result during render. An avatar reply
is accepted in render, as the canvas always did, so the layout, the dock receipt
and the avatar's projection change together with the reply. The one focus call
that accepting can make may not run while the canvas draws. It runs in a
spawned task after one await, and only if the focus is still where the accept
left it and no chat, rename or dialog has opened since. The avatar is the
person, and the owner raises a change notice only for requests that carry an
agent or program scope, so an avatar reply raises none. The accept therefore has
to be followed by the notice inspect, because nothing else will ask the canvas
to open the terminals of what the reply shows. The inspect runs in a spawned
task after its first await, through `inspectOutsideRender`, because the request
it starts ends with a redraw request that the toolkit refuses while the canvas
draws. The other callers that still start a request while the canvas draws are
left to the general fix, which moves them onto `inspectOutsideRender`.

## Working-core integration

The earlier unexpected floating startups remain unexplained. The retained P4
material and live-underlay difference, audible sound and motion comparison,
proof-size gate and exhausted corrective-build ledger remain open.

## Voice control placement

The avatar publishes the voice control's placement through its presentation
update, independently of explicit context. The status dot does not establish
service readiness.

The Speech Button blocks underlying mouse hit targets over its own measured
rectangle, including while disabled. Its focus, keyboard and accessibility
activation still work. Blocking only mouse-up would be too late,
because the avatar handles release during the window capture phase.

## Archived pixel-identical idle redraw experiment

`experiments/performance/pixel-motion/` holds this experiment's notes and patch.

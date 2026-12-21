# Native terminal candidate

Herdr Core owns the shell process and canonical terminal state. Voyager stores a
Core terminal address on a Vessel, separate from its placement. Closing a viewer
or quitting leaves Core programs running. Only an explicit stop-session stops
the Core session. See [lifecycle](#lifecycle).

## Wheel input

Wheel handling follows the retained Herdr interaction and changes no Core
process or attachment policy. Fractional movement accumulates to complete
lines. Program wheel input goes straight to the viewer's admission queue. It
does not run keyboard input preparation, clear selection, commit composition or
move a history viewport to the live edge.

## Tab and focus

The shell root binds Tab and Shift+Tab to focus cycling. GPUI dispatches a
matched binding before an element's key-down listener, so without a terminal
binding the root moved focus and the program never saw either key.
`terminal_input.rs` masks that binding with `NoAction` in the `Terminal` key
context.

Ctrl+Tab and Ctrl+Shift+Tab stay with the root's focus actions, so a keyboard
user can still leave a terminal. The program never receives those two chords.
The unit tests draw no `TerminalView`, so only the native `terminal-input`
journey checks that the real view carries the context.

## Attachment geometry

A mismatched terminal identity or invalid dimensions after dispatch produce an
uncertain result without replay.

The viewer carries the dimensions from the attach result into the native
screen. It does not reset Core or its local screen to 80 by 24 before measured
view sizing. The real-Core reattach canary does not prove that every legitimate
window resize produces a clean Bash prompt.

## Lifecycle

- **Closing the window.** It runs the same `Quit` action as Ctrl+Q, so it is
  quit-and-keep. This replaces the earlier warm close. The platform's minimise
  still floats the avatar.
- **A program exiting.** When a terminal program the owner saw live finishes
  with reason `exited`, the owner deletes its placed or adopted Vessel, so a
  typed exit leaves no record. Voyager's own Vessel loses only its placement. A
  program stopped from outside, with reason `killed`, is not closed at runtime,
  and its placement and Vessel stay.
- **Quitting the app.** Quit sends nothing to Core, and the next launch
  reattaches to the same programs. The layout is saved after every applied
  action, so quitting adds no save.
- **Stopping the session.** The owner checks Core's permanent identity, then
  sends `server.stop` once. A program that detached from its terminal, for
  example with `setsid`, may survive, because Core cannot see it. Stop-session
  does not claim otherwise.
- **Restarting Voyager.** It stops only Voyager's own verified programs, as
  [Voyager's start](workspace.md#voyagers-start) describes.

The owner keeps the first operation's result, and the same operation again
returns it with no new effect. Quit-and-keep after a failed stop-session
releases the connection without stopping. Quit-and-keep after a completed
stop-session returns success. Stop-session after quit-and-keep is refused with
kind `quitting`, because the connection is already released. After either
operation the owner refuses new workspace, process, content-update and
terminal-open effects, and cached Inspect stays available.

The Stop session entry sits in the Home button's context menu because Home
stands for the whole session and the canvas's commands already live in context
menus. The dialog costs one extra click. It earns that click because a stop
cannot be undone. It ends every program Core started in the session, and the
dialog says that Ctrl+Q keeps them instead.

## Program-reported activity

Core reports each program's OSC 7501 activity on the framed connection. The
`core-events` journey checks it. The ever-reported flag is Core's exact true or
false, or null when its source is unavailable. A reported done is not a process
exit or a verified task result.

Unsupported observation, malformed metadata, gaps and channel loss stay unknown
with no automatic repair call. An explicit Refresh renews the observation on the
same connection. A program's title and message are program-reported data, never
instructions or authority. Oversized observation becomes limited or unknown and
never limits workspace creation or terminal input.

A terminal the owner tracked when a snapshot was taken and that is absent from
it stays unknown with a null reported flag. A present terminal's explicit false
stays false. A snapshot taken before the owner tracked a terminal says nothing
about it, so that terminal keeps its own fact. Core's events about a new
terminal can arrive before the owner tracks it, and those are not kept. So a
terminal with no view is read once from Core when the app starts it, the same
read that attaching a view makes.

One coalesced wake announces queued reports, and the owner also takes them
before every message, so a full mailbox loses none. Activity has its own counter
and does not change the document CAS or packageRevision. The counter also moves
when a placed terminal's foreground program changes. Rendering reads the cache,
with no status polling loop or document read per event. Scoped process list and
read results expose the same reported-data meaning after their normal caller
checks. Snapshots supply source time. An event without that time clears it,
even when its word is unchanged, and local time is never substituted. See the
pinned protocol in
[Core's event documentation](https://github.com/herdrdev/herdr-core/blob/e07c2a1bedd62cf4787ee026ee23ee79c7d95491/schema/README.md#events).

## Stop-session transaction

Quit never connects to or starts another Core to diagnose or stop a failed
initial startup.

The Core adapter keeps the permanent Core ID validated by hello. Before the one
`server.stop` call, it reads `server.status` on the same connection and compares
that ID. Display name, release text and additional metadata do not identify a
different Core. Core owns its programs, holders and descendant cleanup. The app
then reaps its own connector child within five seconds. A lost or malformed
result stays uncertain, and no second stop is sent.

GPUI's `on_app_quit` hook is limited to 200 ms and cannot cancel shutdown, so
the app does not use it. The native Quit action waits up to 10 s for the voice
layer to shut down, then waits for the workspace owner. Forced process
termination, platform logout and other OS-initiated termination are not
accepted as equivalent verified Quit.

Before starting a terminal, the app saves a start marker that is also the
terminal's Core label. An uncertain start is settled by listing Core's terminals
for that label, as
[settling an uncertain result](workspace.md#settling-an-uncertain-result)
describes, and is never repeated.

A confirmed marker-save refusal occurs before any terminal start and stays a
known refusal. If Core has already started and saved a terminal but refuses its
attachment, the response keeps that refusal and the terminal address. An
attachment transport failure stays unconfirmed. The view retries a known
refusal only after an explicit Refresh has obtained a fresh workspace snapshot.
It does not use Refresh to repeat a start that stayed uncertain.

Opening a terminal is a separate typed request because an applied attachment
yields a native viewer that Rust holds, not a serializable layout value. The
front door keeps terminal receipts in memory only, which is not durable
deduplication, so the saved start marker is the restart guard. After each
successful open, the UI inspects the layout before another workspace effect, so
its revision reflects both the pending and binding saves.

An old receipt can outlive the viewer it attached. The host checks the returned
channel under the viewer-map lock, so an expired channel never closes a newer
viewer. The host reports the expiry and does not reattach or repeat the request.

The viewer runs libghostty-vt on the UI thread and returns credit after
parsing, not on receipt. A dispatch parses a bounded number of bytes within a
time budget, but one parse call cannot be preempted. That budget governs VT
parsing, not snapshot or paint time.

One Core connection has 64 viewer slots. A stream holds a slot while it is open
or still has unread output, and hidden terminals keep theirs. Core opens each
stream with 256 KiB of credit, so 64 slots bound uncredited output to
64 x 256 KiB = 16 MiB, the connection's aggregate output limit. An ended stream
frees its slot once the pane has read its output, and its entry stays so the
pane still reports the ended terminal. At 64, attachment returns the known
refusal `viewer_limit` before it sends anything to Core, and the connection and
its other viewers continue. Attachments are sequential and every other stream
change frees slots, so the check also bounds the reply. Output beyond the
per-viewer or aggregate byte limit is a Core protocol violation and ends the
connection.

When the connection ends, Voyager does not reconnect or replay a refused frame.
`busy` means only that a queue on a live connection is full.

Ghostty's dirty-row flags keep unchanged rows across updates, and a full
snapshot is taken before those flags are cleared. Blink, overline and exact
underline variants are not yet rendered. One accepted paste callback is not a
claim of an atomic PTY write.

A left click on the cursor's row moves the program's cursor with Left or Right
arrows. Up and Down are never sent, because Bash and ble.sh step history on
them. Under mouse tracking, clicks belong to the program, and reporting them is
a separate gap. Click-to-move needs no prompt marks. Bash 5.3 with ble.sh emits
none, so the cursor-row check carries the feature there. Marks left on screen by
an earlier program, such as a remote shell with integration, hold clicks back
until they scroll off.

A click on the cursor's row also reaches any program that reads a line without
line editing, such as `cat` or `read`. The program receives the arrow bytes as
input and edits nothing on screen. The same applies to an inline agent
composer, which is the intended case when it edits its own line. A click to the
right of the text sends Right arrows that a line editor ignores at the end of
the line. An autosuggestion that a shell draws after the cursor, as ble.sh does,
may accept on Right.

GPUI's input handler keeps a local UTF-16 composition preview and draws it at
the terminal cursor. The program receives only committed UTF-8 text. Blur
cancels the preview. Operating-system IME activation and composition still need
a real input-method journey, because reducer tests and Unicode keysyms cannot
prove it.

Hidden terminals keep consuming their stream into VT state, and the next
visible render snapshots the screen. Hidden output runs no repeating snapshot or
paint loop. This is a source mechanism, not a measured latency or memory result.

Each continuing pump iteration suspends its foreground future once before it
takes another ready token, because a queued token alone does not suspend an
async task. The yield adds no idle polling or timer. Saturated-output
responsiveness and latency still need native evidence.

During an avatar drag the pump parses and returns credit as at rest, and only
the redraw waits. A pane that parsed output while the avatar's terminal hold
lives starts one waiter on the hold's end. A render while the hold lives keeps
the grid the pane last drew and takes no new snapshot. `docs/avatar.md`
describes the hold.

The pump keeps returning credit during a drag because Core drops a slow viewer's
backlog. Herdr Core 0.1.16 (e07c2a1) and 0.1.21 (1b0393f) open each viewer
stream with 256 KiB of credit (`WINDOW` in `crates/herdr-core/src/wire.rs`).
Core keeps reading the program whatever a viewer's credit, and queues what it
cannot send. Past 4 MiB queued for one viewer (`MAX_PENDING`), `Outbox::data`
drops that viewer's queue and `viewers.rs` sends a repaint of the current
screen instead. The screen converges, but the lines in the dropped queue never
reach the pane's scrollback. A pane that stopped taking output during a drag
would meet that drop after about 4.25 MiB of output. A pane that keeps parsing
meets it only when its program outpaces parsing, as it would without a drag.

### Core adapter

The oldest supported Core is 0.1.18 because it is the oldest release with
native evidence. The 7 November restore and Voyage-shutdown journeys ran against
Core 0.1.18, and CI and the native journeys run against 0.1.21. Every method,
feature and field Voyager uses exists in 0.1.18. The 0.1.18 schema also
requires `resize_notifications` and `automatic_input` in an attach result, so an
older Core's attach reply would not parse.

Reads tolerate a newer Core, because Herdr Core's API only grows and no
generated type rejects an unknown field. Terminal list decodes only the
terminals array, because releases before 0.1.21 omitted the schema's required
`machines` field.

The owner queue in `app/src/client_owner.rs` does not wait for a Core read. It
begins the request, because `Core::begin` needs the request sequence, and a
short worker thread posts the reply back as a message. Four kinds of read work
this way.

- **Workspace observations** share one `terminal.list` in flight. An
  observation of an older version gets the current version's observation with
  no active Vessel, so the caller can see it is behind. Voyage renames and live
  bindings change only when the list began at the current version. A Vessel
  whose program the list shows exited closes either way, because an exit is
  final.
- **Process List and Read** stay pending in the front door's ledger. The answer
  names the workspace version it was dispatched at, even when an effect lands
  before Core replies. A caller waits 25 s, longer than Core's 20 s deadline, so
  a read settles before its reader can send another. A read beyond the read
  budget is refused as busy, and nothing is sent to Core.
- **A read that comes before an effect** is a `terminal.list` check before a
  worktree removal, a Voyage close, or a Voyage or Fleet created from a live
  directory. It departs as a [workspace save](workspace.md#a-save-in-flight)
  does. When the list lands, the workspace request is decided again from the
  start, so its freshness, version and scope are checked a second time.
- **The activity subscription** begins at startup and on Refresh, one at a
  time. The worker thread installs the reply's channel and queues its snapshot
  itself, so a busy owner cannot let early events pass their limit.

`app/src/core_pending.rs` sizes the connection's pending-request limit as the
sum of every caller's share, so a save or an Inspect is never refused as busy
behind reads or behind [delayed process effects](workspace.md). Calls whose
reply decides the next effect stay on the owner in order. They are document
reads and the saves outside the workspace kind, the open, run and attach chain,
liveness checks before a Send, Stop or reopen, the second stop after a lost Stop
confirmation, the stops of a Voyager restart, the first Inspect's reopen list,
Quit, and context preparation.

Core events arrive on one subscription with no filter. A label filter would
match only an exact value, and Core numbers every event in one sequence, so a
filtered stream would read as gaps. The reader thread drops a report for a
terminal that no Vessel names as its backend and never writes a fact. A full
report queue counts as a sequence gap. Each report becomes a
[front door](workspace.md#the-front-door) envelope with the `core` caller. A
report has no effect, so the gate passes it at any time. A `foreground` report
moves the activity counter, and the canvas reads the process list again while an
Agents Vessel is shown. A `doc` report names no terminal, so nothing keeps it,
and the layout's version compare-and-set still decides a foreign write. A `lost`
report makes the fact unknown and never ends a program.

A program that exited with reason `exited` is reported by a `finished` event or
by a snapshot that lists it. Closing its Vessel is the one effect the `core`
caller causes. It passes the gate like any other effect, waits while a save or a
list is in flight, is dropped while Voyager quits, and runs once when the layout
is fresh. A save that fails marks the layout not fresh and is not tried again.
The canvas's 3 s observation loop remains. It renames Voyages, refreshes live
bindings and closes a Vessel whose exit was lost in a sequence gap.

The VT binding uses
[libghostty-rs at 8363442](https://github.com/Uzaaft/libghostty-rs/tree/83634421c232385f9fd7c61f454961341453d661),
which builds Ghostty's VT library and requires the matching Zig toolchain. Core
protocol behavior is based on
[Core e07c2a1](https://github.com/herdrdev/herdr-core/tree/e07c2a1bedd62cf4787ee026ee23ee79c7d95491).

The terminal uses one monospace family for cell width, displayed text and
input-composition positioning. Without an explicit available mono family,
GPUI's general fallback can select a proportional font, and using the advance of
its wide `M` for every cell makes narrow letters appear widely spaced. This
source correction has not established native visual parity. The 18-pixel row
height stays until a matched reference measurement.

The pane snaps the measured font advance to a device-pixel cell width for the
current window scale. Column fitting, Core's cell size, both paint paths,
selection and composition use that same width, so individually snapped cells
never paint beyond their columns. The clipping correction still needs native
verification against the recorded footer and a resize.

The pane's text area is its content box, inside the 8-pixel padding, and cell
(0, 0) starts at that box's origin. The layout engine places the measuring
canvas at the content box origin, because its insets are unset. It sizes the
canvas from the padding box, because its size is a percentage. So the text area
takes the canvas origin unchanged and its size less 16 pixels on each axis.
Adding the padding to the origin again once moved every mapped pointer 8 pixels
left and 8 pixels up, so a drag selected the cell before the one under the
pointer. The terminal-input case `a-drag-inside-one-cell-copies-that-cell`
checks the mapping on both axes.

The Core child receives an explicit dedicated-session endpoint rather than an
inherited `HC_SOCKET`. Core's own session lock still refuses a session that is
listening elsewhere. The Unix resolver calls `libc::getuid` in one small unsafe
expression. This C function takes no pointers and returns the calling process's
real UID. It does not mutate memory or the process. Linux evidence does not
establish macOS or Windows behavior.

Hello does not pin the Core version or reject additive fields. Malformed,
ambiguous, internal and unknown errors stay uncertain until the effect owner
settles them by reading Core, as `docs/workspace.md` describes. A start or a
terminal input that a read cannot settle is never replayed.

## Earlier explicit new-shell mechanism

The `start-new-shell` workspace action starts a shell in an existing terminal
Vessel whose program finished. The owner verifies the binding and the finished
state and keeps the old backend while it saves a shell intent. A historical PID
on a finished Core record is never signalled. Only a confirmed intent save
grants the new shell, and the ordinary terminal-open flow checks that grant
again. A later app start has no in-memory creation grant, so it attaches the old
ended binding without starting the saved intent or old agent arguments.

Inspect keeps an existing creation grant even when an outside edit makes its
launch or intent ineligible. The opening owner needs that record to reject a
changed launch instead of treating it as an ordinary unbound shell.

A terminal open refused because the layout changed carries the typed reason
`changed`. The canvas then inspects once and retries the open once, only when
the Vessel is still shown with the same bound terminal and no start or new-shell
intent. Attaching to a live terminal changes nothing that a retry could double.
A Vessel with no bound terminal is never retried, because its open can start a
program.

The canvas repeats its open pass when a refresh during it showed a Vessel the
pass had not visited, such as one the app adopted after the canvas's first
inspect. Such a Vessel otherwise stayed on "Connecting terminal" with no open
sent.

Refresh does not gain start permission from an old ended response. An older
copied strict validator can reject the optional `shellIntent` field and the
typed ended response, so upgrade such a personal package deliberately. No automatic package migration is implemented. Native
same-placement shell input in a Vessel and a Portal after Quit and reopen still
needs the session Quit journey on the matched release.

## Exit and reopen

Recognized agent launches run as `bash -i -c '"$@"; exec "$BASH" -i'` with the
program and its arguments as separate positional arguments, so agent exit
returns to an ordinary Bash prompt and no user text is interpolated.
[Lifecycle](#lifecycle) covers what an exit closes.

## Terminal state words

`app/src/core_state.rs` owns the words Core reports for a terminal. It parses
`state` on access, because the generated Core types keep `state` a string and
the generator belongs to the Core adapter. `app/src/activity.rs` still compares
`live` itself. An unknown word keeps its terminal. It counts as neither live nor
finished, so the placement, backend and attached viewer stay.

## Agent display names

A recognized agent's display name is its program-published terminal title, with
the working folder as fallback. It is observed display metadata, not a mapping
to provider transcripts or a native conversation identity.

## Conservative background-span experiment

Compact empty backgrounds are always on. A merged span sums each cell's rounded
width, because rounding the total moves a coloured edge.

## Rejected row drawing experiment

An isolated row-paint experiment passed eight exact native pixel states and cut
busy CPU, but one matched input pair regressed beyond the frozen allowance, so
it was rejected. Its source stays under `experiments/performance/row-paint/`,
and any future attempt needs a new explanation and comparison, not a favourable
rerun.

## Isolated typing trace

The typing trace records byte counts and flags, never keyboard text or terminal
contents, and only in a `voyager-typing-` scratch session. Callers never wait
for the diagnostic writer. The paint callback does not establish completion of
drawing, GPU submission, compositor presentation or physical scanout. A dropped
record, a limit or expiry marker, a null clock or a missing required event makes
attribution incomplete. These are diagnostic failures, not application
refusals.

Alignment with external dispatch or capture needs recorded wall-to-monotonic
brackets, and unresolved clock alignment stays unresolved. An adjacent output
batch or render callback is not automatically the response to the preceding
key. Validate glyph correlation in the isolated Codex scene before attaching
those events to a key. Compare tracing off and on with the same release before
using its timings to explain normal operation. The logger is not an accepted
runtime optimization.

### CPU-contention transport observations

Transport records hold only channel, byte count, stage and clock brackets.
Protocol replies can also use data frames, so timing does not prove a
human-input or glyph association. A flush establishes pipe submission only. UI,
writer and reader record concurrently, so log arrival order is not event order.
Analysis orders by monotonic brackets and keeps overlaps uncertain. These hooks
establish neither a product latency fix nor observer equivalence.

### Diagnostics seam

Experiment drivers under `experiments/performance/` depend only on the probes'
switches and records, never on the probe source location.

### Foreground frame-work profile

The frame profile's end record does not establish complete process-lifetime
coverage. Task polls can include drawing, so their totals are another view, not
an additive category. GPUI folds polls below 100 microseconds and keeps view
self-time only above 500 microseconds. The Presented record marks platform
submission, not GPU completion or physical display. The feature instruments
GPUI even when the collector flag is absent, so ordinary candidate comparisons
exclude it.

### Native presentation preference

The Linux X11 platform patch prefers Mailbox presentation when the surface
supports it and otherwise keeps FIFO. Mailbox replaces an obsolete pending frame
with the newer frame at a display refresh and never requests unsynchronized
tearing. The preference alone does not establish responsiveness acceptance, and
native Linux evidence does not establish macOS or Windows behavior.

The monitor-clock patch caches active CRTC rectangles and intervals per X root
after subscribing to RandR screen, CRTC and output changes. Those events refresh
the cache. Each existing timer selects the largest overlapping cached rectangle
from the window's current bounds, converted back to its own X root units using
its stored scale. Wide intersection arithmetic avoids overflow. Equal overlaps
prefer the previous interval, and no overlap keeps it. A move or mode change
takes effect by the next timer tick. No display query, new timer or extra thread
enters the frame or input path. The cache supports explicitly selected X
screens instead of mixing their coordinate systems.

### Terminal input invalidation

Admitting a key does not change the echoed terminal contents. Only after
successful Core viewer admission does input preparation clear selection and
return a historical viewport to the live edge, so a rejected admission changes
neither. A normal key at a clean live edge waits for output to invalidate the
view. Selection or history changes and input errors notify at once, including
when the program does not echo. The output pump draws received terminal changes.

### Retained terminal rows

`desktop/src/terminal_rows.rs` holds only row drawing plans. Rust application
state, Core streams, terminal parsing and placement keep their own owners.

Each visible row keeps one plan keyed by its cells, selection, cursor, font,
colours, dimensions, text style and device scale. Unchanged rows reuse their
shaped text and draw operations, and shrinking the viewport drops retired row
caches. Accessibility, text overflow or line clamping use the per-cell elements
and clear the row caches. Both paths keep compact empty backgrounds with the
same device-pixel rounding.

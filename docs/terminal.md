# Native terminal candidate

This guide explains how a terminal Vessel works in the native candidate, the
Rust and GPUI app that is not yet an accepted replacement for the retained
Electron reference. It covers
input, focus, sizing, what happens when a program starts and ends, how the app
talks to Core, and how terminal behaviour is checked.

Herdr Core owns the shell process and canonical terminal state. Voyager stores a
Core terminal address on a Vessel, separate from its placement. Its
single framed Core connection carries RPC, viewer data, input, focus and credit.
Closing a viewer sends CLOSE. It does not stop the terminal. Quitting closes
viewers and private assistant resources while Core programs remain running.
Only an explicit stop-session stops the Core session. Confirmed Close Voyage is
the separate operation that stops that Voyage's verified programs. See
[lifecycle](#lifecycle).

## Wheel input

The native terminal keeps normal-screen history navigation local. When a program
requests mouse tracking, wheel movement is encoded by the pinned terminal library
using that program's active mouse protocol and the current cell/display geometry.
An alternate-screen program without mouse tracking receives encoded up/down arrow
keys, including its active cursor-key mode. This follows the retained Herdr
interaction without changing the Core process or attachment policy.

Fractional movement accumulates to complete lines in the existing pane. Program
wheel input uses the current viewer's admission queue directly. It does not run
keyboard input preparation, clear selection, commit composition or force a history
viewport to the live edge. Received output still owns display invalidation.
Normal keyboard/paste input retains its existing return-to-live behavior. Oversized
encoded wheel input refuses before viewer admission rather than truncating or
replaying input.

## Tab and focus

The shell root binds Tab and Shift+Tab to focus cycling. GPUI dispatches a
matched binding before an element's key-down listener, so without a terminal
binding the root moved focus and the program never saw either key. The
terminal element carries the `Terminal` key context. In that context,
`terminal_input.rs` binds Tab and Shift+Tab to `NoAction`, which masks the
root's binding of equal precedence. The keystroke then reaches the terminal's
key-down listener, and the encoder sends `0x09` and `ESC [ Z`.

Ctrl+Tab and Ctrl+Shift+Tab are reserved in the terminal for the root's focus
actions, so a keyboard user can still leave a terminal, and the root's focus
trap still applies. The program never receives those two chords. Outside a
terminal, Tab and Shift+Tab move focus as before.

`a_focused_terminal_receives_tab_and_shift_tab_and_keeps_focus` and
`ctrl_tab_leaves_the_terminal_and_tab_still_moves_focus_elsewhere` mount the
real `ShellRoot` with the app's terminal bindings over a terminal pane and
another focusable pane. They do not draw a `TerminalView`. The native
`terminal-input` journey is the check that the real view carries the
context and that the program receives the bytes.

## Attachment geometry

The adapter attaches using a current generated Terminal record. A newly started
program reuses the common terminal metadata from its run response. An existing
binding gets a fresh typed observation. Run-only output/wait fields are unused
by these narrow helpers; output inspection remains an explicit operation.
Zero dimensions refuse before attachment. A mismatched terminal identity or
invalid dimensions after dispatch produce an uncertain result without replay.

The retained Viewer carries the dimensions from that exact AttachResult into
the native Screen. It does not reset Core or its local screen to 80 by 24 before
measured view sizing. Actual subsequent geometry changes use the existing
resize path. The real-Core canary sets 123 by 37 and verifies reattachment
preserves it. This does not by itself prove that every legitimate window resize
produces a clean Bash prompt. Native comparison owns that remaining observation.

## Lifecycle

`app/src/families/terminal/lifecycle.rs` defines two named lifecycle
operations, `Lifecycle::QuitAndKeep` and `Lifecycle::StopSession`. Both arrive
as one owner message and end the owner's session hold. Only stop-session calls
Core's `server.stop`.

These definitions describe what each user action does.

- **Closing the window.** The workspace window's close request runs the same
  native `Quit` action as Ctrl+Q, so it is quit-and-keep. `desktop/src/lib.rs`
  registers the window's single should-close handler, which dispatches `Quit`
  and refuses the immediate close; `desktop/src/quit.rs` then exits the app.
  This replaces the earlier warm close, where the close button minimised the
  workspace and floated the avatar. The platform's minimise still floats it.
  Clicking the avatar while it is home opens the home Voyage and the window
  stays up. Clicking it while it is docked anywhere else changes nothing. A click
  made while a dock is still waiting for its reply waits for that reply and then
  does what a click does where the avatar lands, which is to open home or to do
  nothing.
- **Closing a Vessel or Portal.** The panel's close button hides the placement
  and keeps its backend program running in Core. It never stops a program.
  This is unchanged.
- **A Vessel's or Portal's program exiting.** A terminal program that this owner
  saw live may finish with reason `exited`. The owner then deletes its
  placement, its Vessel and its leaf in saved layouts
  (`families::terminal::close_exited`), so a typed exit leaves no record. A
  program stopped from outside, with reason
  `killed`, is not closed at runtime, and its placement and Vessel stay. Closing
  the panel by hand is different. It hides the placement and keeps the Vessel
  for reopening. A program that ended
  while the app was closed, for example after a computer restart, leaves a
  Vessel the user opened with its placement, and the next launch opens a plain
  shell there (`families::terminal::prepare_reopen`). An adopted Vessel whose
  program Core reports ended, or no longer lists, is deleted instead, whether it
  is on the canvas or was closed earlier. Only terminal-backed Vessels are
  deleted. A Core that cannot answer, or an answer that is not a definite
  ended or absent, keeps the record.
  A Vessel the app adopted from a `voyager.place` label carries `adopted`; when its
  program ended, the next launch removes its placement and starts no shell.
  Agents are not resumed.
- **Quitting the app.** Ctrl+Q and closing the window are quit-and-keep. The
  owner closes terminal input admission, marks reported activity unavailable,
  releases its own Core connection (the `hc connect` child) and waits up to
  five seconds for it to exit. It sends nothing to Core. The private
  conversation shuts down at the same time. Core, its programs and the saved
  layout stay as they were, and the next launch reattaches to the same
  programs. The layout is saved after every applied action, so quitting adds
  no save.
- **Stopping the session.** Stop session… in the Home button's context menu
  opens a confirmation dialog, and only its Stop session button sends
  stop-session. It has no key chord, so a stray key press cannot end
  programs. The owner fences input as for quit, reads `server.status` and
  compares Core's permanent identity, then sends `server.stop` once. Core ends
  the programs it started in the session. A program that detached from its
  terminal, for example with `setsid`, may survive, because Core cannot see it;
  stop-session does not claim otherwise. The app then exits.
- **Restarting Voyager.** Restart Voyager after this turn, in Settings, stops
  Voyager's own verified programs once its turn ends and starts Voyager again.
  It stops no other program and never calls `server.stop`.
  [Voyager's start](workspace.md#voyagers-start) describes it.

When Core never connected, quit-and-keep has no connection to release and
succeeds, so the app can always close. Stop-session reports the connection
error instead.

The owner keeps the first operation's result. The same operation again returns
that result without another effect. Quit-and-keep after a failed stop-session
runs and releases the connection without stopping. Quit-and-keep after a
completed stop-session returns success. Stop-session after quit-and-keep is
refused with kind `quitting`, because the connection is already released. After
either operation the owner refuses new workspace, process, content-update and
terminal-open effects, and cached Inspect remains available.

The Stop session entry sits in the Home button's context menu because Home stands for the whole
session and the canvas's commands already live in context menus. The dialog
costs one extra click. It earns that click because a stop cannot be undone. It
ends every program Core started in the session, and the dialog says that
Ctrl+Q keeps them instead.

The entry and dialog are in the canvas package. A newer build replaces a
canvas file the person has not edited and keeps an edited one, as
[First-party profile files](content.md#first-party-profile-files) describes.

## Program-reported activity

The source candidate adds optional OSC 7501 observation on the existing framed
Core connection. Its native protocol journey is pending. Existing Vessel and
Portal title bars show the program's reported working, blocked, idle, done or error
word. Unknown has an explicit reason. The ever-reported flag is the exact Core
true/false when observed, and null when its source is unavailable. Reported done
is not process exit or a verified task result. Private conversation progress remains separate.

The owner applies subscription snapshots, ordered events and Core's missed
replacement snapshots, which the Core reader queues for it as reports. It does not classify output or infer activity from
silence. Unsupported observation, malformed metadata, gaps and channel loss
remain unknown without an automatic repair RPC. Explicit Refresh can renew the
observation on the same connection. Input, workspace effects and Quit keep their
existing owners and admission rules.

Retained observation payload is capped at 1 MiB of partial line, 256 KiB of early
bytes and 1 MiB of root metadata across at most 256 bound addresses. Only root
word, optional app/kind/progress and source/observation times are retained in the
live cache. Scoped process inspection also exposes root title up to 192 bytes and
message up to 2,048 bytes as program-reported data, never instructions or authority.
Oversized auxiliary text is omitted with an explicit limited flag while preserving
the valid word and progress. Title/message and child history stay out of the live
cache and inline chrome. Addresses are capped at 128 bytes, app
at 32, and kinds/progress use the pinned supported values. Object overhead,
transient parsing, script/result copies and the existing 16 MiB frame are
separate from that 2.25 MiB retained observation budget. Oversized observation
becomes limited/unknown and does not limit workspace creation or terminal input.
The projection carries a cache-limit reason when bound addresses exceed the
cache allowance. Uncovered Portal title bars show unknown with a limit label. A terminal
the owner tracked when a snapshot was taken and that is absent from it remains
unknown with a null reported flag; a present terminal's explicit false remains
false. A snapshot taken before the owner tracked a terminal says nothing about
it, so that terminal keeps its own fact. Core's events about a new terminal can
arrive before the owner tracks it, and those are not kept. So a terminal with no
view is read once from Core when the app starts it, the same read that attaching
a view makes.

One coalesced owner wake announces queued reports, and the owner also takes
them before every message, so a full mailbox loses none.
Activity has its own counter and does not change document CAS or packageRevision.
The counter also moves when a placed terminal's foreground program changes.
Rendering reads cached data without a status polling loop or document read per
event. Existing scoped process list/read results expose the same reported-data
meaning after their normal caller/backend checks. Snapshots supply source time;
an event without that time clears it, even when its word is unchanged. Local
observed-at time is not substituted for Core's source timestamp. See the pinned protocol in
[Core's event documentation](https://github.com/herdrdev/herdr-core/blob/e07c2a1bedd62cf4787ee026ee23ee79c7d95491/schema/README.md#events).

## Stop-session transaction

`desktop/src/quit.rs` runs both lifecycle operations. One request remains
pending, and its final result is retained. Repeating the same operation does
not issue another stop. Errors remain visible in the native canvas.

The workspace queue stops accepting new workspace, process, content-update and
terminal-open effects after either lifecycle operation. Existing receipts retain their
outcomes. Cached Inspect remains available. Other reads retain their existing
identity/version checks and may refuse when Core or freshness is unavailable. Quit never
connects to or starts another Core to diagnose or stop a failed initial startup.

The Core adapter retains the permanent Core ID validated by hello. Before the
one typed server.stop call, it reads server.status on the same dedicated physical
connection and compares that ID. Display name, release text and compatible
additional metadata do not identify a different Core. Core owns its programs,
holders and descendant cleanup. The app then stops and reaps its own connector
child, allowing five seconds for confirmed exit. A lost or malformed result
remains uncertain, and no second session stop is sent automatically.

The private conversation receives shutdown on its existing bounded queue. It
rejects later requests and discards undispatched callbacks. Already dispatched
application work keeps its original owner result. It cancels the current native
audio generation and closes its actual app-server child. Provider and connector
exit checks each allow five seconds. The audio owner allows six seconds for the
existing worker's completion flag. That worker writes completion after closing
and waiting for its actual helper, before sending Finished to the conversation
queue. Shutdown therefore does not wait for an event that only its blocked
queue could process. Audio stop alone is not treated as confirmed helper exit.
The private owner retains a provider child when exit confirmation fails.

The private queue keeps its existing eight-slot bound. It uses the already
available asynchronous channel so Quit can wait for queue admission without
blocking GPUI or falsely treating a full queue as completed shutdown. Ordinary
conversation calls retain their existing nonblocking admission behavior.

GPUI's final on_app_quit hook is limited to 200 ms and cannot cancel shutdown,
so it does not perform this transaction. The existing native Quit action waits
for both owners first. Forced process termination, platform logout and other
OS-initiated termination paths are not accepted as equivalent verified Quit.

Viewer close and minimise do not run this stop transaction. A later cold start
loads the same saved spaces/content/backend bindings. It does not regain the
in-memory permission for a saved agent launch or start a replacement. Ended
programs remain ended. This adds no implicit draft save or agent-session restore.

Focused owned-child and private-Core tests are preparation. Full acceptance
still requires real viewer restoration, actual Quit with provider/helper/Core
and program exits, a running unrelated survivor and cold reopen with no agent
restart. The original avatar and other corrective histories remain binding.

Before requesting a new terminal, the application saves an operation identity
in the versioned workspace document and supplies the same identity as a Core
terminal label. A known refusal clears the marker through a confirmed document
write. An uncertain start is settled by listing Core's terminals for the label,
as [settling an uncertain result](workspace.md#settling-an-uncertain-result)
describes. One terminal is adopted. Otherwise the start, like a failed
subsequent layout save, retains the marker and reports the label for
inspection. The app does not repeat the start, including after reopening the
profile, because a list cannot prove that a start did not happen.

A confirmed marker-save refusal occurs before any terminal start and remains a
known refusal. If Core has already started and saved a terminal but refuses its
attachment, the response retains that refusal and the actual terminal address.
An attachment transport failure remains unconfirmed. The view retries a known
refusal only after an explicit Refresh has obtained a fresh workspace snapshot;
it does not use Refresh to repeat a start that stayed uncertain.

The generated terminal request carries a request ID, Vessel ID and expected
workspace revision. The response returns both identities and a typed applied,
rejected or uncertain outcome. This separate request is needed because an
applied attachment yields a native viewer retained by Rust, not a serializable
layout value. The application retains the latest 32 terminal requests and their
outcomes in memory. An identical request returns its retained outcome; the same
identity with changed fields is refused. That bounded memory is not durable
deduplication; the saved pending-start marker is the restart guard. After each
successful open, the UI inspects the current layout before another workspace
effect so that both pending and binding saves are reflected in its revision.

An old successful receipt can outlive the viewer it originally attached. Before
replacing a native viewer, the host checks the returned channel while holding
the viewer-map lock. An expired channel cannot close a newer viewer. The host
reports that the original attachment applied but subsequently expired; it does
not reattach or repeat that request. Repeating a receipt for the still-current
open channel keeps the viewer in place.

The viewer uses libghostty-vt on the UI thread to interpret Core's VT stream.
It returns credit after parsing, not on receipt. The connection bounds buffered
output to 1 MiB per viewer and 16 MiB in aggregate, separately from the Core
frame limit. A dispatch parses at most 64 KiB in chunks of 4 KiB while checking
the 2 ms budget between chunks. One parse call cannot be preempted. Replies to
forwarded terminal queries are bounded and sent through the same viewer. The
current view does not render Kitty graphics and does not acknowledge them as
displayed. Core owns focus reports; Voyager sends the FOCUS frame once per
focus transition.

One Core connection has 64 viewer slots. A stream holds a slot while it is
open or still has unread output. Core opens each stream with 256 KiB of credit,
so 64 slots bound uncredited output to 64 x 256 KiB = 16 MiB, the aggregate
limit. When Core closes a stream for an ended program and the pane has read its
output, the slot is free. The ended entry remains so that the pane still
reports the ended terminal. Hidden terminals keep their slots. Attachment checks
the occupied slots before it sends anything to Core. At 64 it returns the known
refusal `viewer_limit`, and the connection and its other viewers continue.
Attachments are sequential and every other stream change frees slots, so the
check also bounds the reply. Output beyond either byte limit is a Core protocol
violation and still ends the connection.

When the connection ends, its reader or writer names the reason, such as
`read failed: UnexpectedEof` or `Core attached an invalid channel`. It prints the
reason once to standard error as `Core bridge disconnected: <reason>`. Voyager's
own
close or quit records its reason and prints nothing. Every later viewer frame
and Core request returns the known refusal `disconnected` with that reason, and
nothing is queued. A viewer checks the connection before it queues a frame, so
no frame is accepted once the connection is known to have ended. `busy` means
only that a queue on a live connection is full. Voyager does not reconnect or
replay the refused frame.

The grid candidate retains Ghostty's cell graphemes, colors, styles and cursor
state. Its measured monospace cell size and painted pane bounds determine the
local grid. A deferred resize queues Core RESIZE and display FACTS on the same
viewer; queue pressure retains the latest size for a nonblocking retry. The
existing 64 KiB and 2 ms limits govern VT parsing, not complete snapshot or
paint time. Ghostty's dirty-row flags and row identities retain unchanged cell
arrays and shared text across updates. A full snapshot is prepared before dirty
flags are cleared; presentation then reads the retained data. Blink, overline
and exact underline variants are not yet rendered.

Initial terminal colors and the eight named ANSI colors follow the existing
Electron reference. Faint text blends its foreground at the reference renderer's
50 percent opacity while preserving the cell background. Ghostty's cell color
queries resolve the stored foreground and background independently; Voyager
applies the inverse attribute after those queries. The cursor uses its reported
color, including the reference default.

The initial release demonstrated a shell's colored wide Unicode glyph in the
alternate screen, native window resize from 101 by 41 to 88 by 35, and the same
terminal address and numeric PID. That result remains bounded. It did not prove
all full-screen applications, a coding agent, selection, clipboard, IME, hidden
output, compositor timing, another platform or the complete terminal module.
Its proof-size gate remains held.

The continuation separates native stream/focus/resize mechanics in terminal.rs,
the VT screen and cache in terminal_screen.rs, presentation and pointer routing
in terminal_view.rs, click-to-move planning in terminal_click.rs, and operating-system text composition in terminal_input.rs.
These are private native implementation modules behind the same registration
boundary. No application contract, process owner or terminal parser was added.

Selection uses Ghostty's tracked grid references and gesture operations. A
selection change updates the selected column ranges separately from the retained
cell arrays. The native background uses the reference selection color
`#53506a88`. Copy formats the selected terminal text with wrapping removed; paste
uses Ghostty's current bracketed-paste mode and sanitization. Linux uses
Ctrl+Shift+C and Ctrl+Shift+V, while macOS uses its Command key. Clipboard text
whose encoded form exceeds the existing 64 KiB terminal input limit is refused
before invoking the input callback. Bracketed-paste markers count toward that
limit.

A left release that leaves a non-empty selection copies it to CLIPBOARD and, on
Linux, to PRIMARY, so Ctrl+Shift+V and a middle click both paste it. A press
replaces the selection, so a click without a drag leaves both unchanged. An
empty selection writes nothing. A middle click focuses the terminal and pastes
PRIMARY through the same paste path as Ctrl+Shift+V, with the same bracketed-paste
handling and 64 KiB refusal. Without PRIMARY, which only Linux and FreeBSD offer,
a middle click does nothing. One accepted callback is not a claim of an atomic PTY write. Ctrl+C continues to be terminal input. Wheel input preserves fractional
scroll movement; typing returns the viewport to the current screen.

A left click on the cursor's row moves the program's cursor there. The press and
the release hit the same cell, the press has `click_count` 1, and the release
leaves no selection. The app sends Left or Right arrows through the key encoder
that the wheel uses, so they follow the program's cursor-key mode. The count is
characters, not cells. A wide character and its spacer tail count once, and a
click on a spacer tail counts as a click on its wide character. A cursor with a
pending wrap counts as one cell past the last column. The click may land on any
row of the cursor's soft-wrapped line, and the count runs through every wrapped
row between. Up and Down are never sent, because Bash and ble.sh step history on
them.

Nothing is sent when any of these holds, and each has a desktop unit test in
`desktop/src/terminal_click.rs`.

- The alternate screen is active.
- The program tracks the mouse. Those clicks belong to the program, and
  reporting them is a separate gap.
- The viewport is scrolled away from the live edge.
- The press was a double or triple click, the release was on another cell, or a
  selection exists.
- An input-method composition is active.
- The clicked row is not the cursor's row or on its soft-wrapped line, so the
  path to it crosses a hard newline.
- Prompt marks are on screen and show a running command. The cursor is not at a
  prompt or input area, and a row at or above the cursor carries an OSC 133 mark.

The gates need no prompt marks. Bash 5.3 with ble.sh emits none, so the
cursor-row gate carries the feature there. Marks add the last gate only when a
shell emits them. Marks left on screen by an earlier program, such as
a remote shell with integration, hold clicks back until they scroll off.

A click on the cursor's row also reaches any program that reads a line without
line editing, such as `cat` or `read`. The program receives the arrow bytes as
input and edits nothing on screen. The same applies to an inline
agent composer, which is the intended case when it edits its own line. A click to
the right of the text on the cursor's row sends Right arrows that a line editor
ignores at the end of the line. An autosuggestion that a shell draws after the
cursor, as ble.sh does, may accept on Right.

GPUI's native input handler retains a local UTF-16 composition preview and draws
it at the actual terminal cursor. The running program receives only committed UTF-8
text. Composition is limited to 64 KiB and one preview line, and candidate-window
positioning uses the same font shaping as the preview. Terminal output is not
an editable document. Native replacement ranges refer to the active preview,
and committed text goes to the existing terminal input path. Blur cancels the
local preview. Operating-system IME activation and composition still require a
real input-method journey; reducer tests and Unicode keysyms cannot prove it.

Hidden terminal entities keep consuming the same bounded stream into their VT
state. Output no longer constructs cell arrays in the stream callback. The next
visible render snapshots the current screen, retaining unchanged rows. A pending
geometry change can finish its one resize snapshot, but hidden output does not
run a repeating snapshot or paint loop. Input and control retain their existing
separate bounded queues. This is a source mechanism, not a measured latency or
memory result.

Each continuing pump iteration explicitly suspends its foreground future once
before consuming another ready token. A queued token alone does not suspend an
async task. The one-shot yield wakes its continuation and returns Pending once;
it adds no idle polling or timer. Disconnect and completion return directly.
This gives the event loop an opportunity to handle input and frames, but actual
saturated-output responsiveness and latency still require native evidence.

During an avatar drag the pump runs as at rest. It parses, sends replies and
returns credit after parsing. Only the redraw waits. A pane that parsed output
while the avatar's terminal hold lives marks itself dirty and starts one waiter
on the hold's end, which then notifies the pane. Later output during the same
hold adds no waiter. Frames drawn for other views can still render the pane
during a drag, so a render while the hold lives keeps the grid the pane last
drew and takes no new snapshot. `docs/avatar.md` describes the hold.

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

The native `terminal-input` journey in `tests/native` covers:

- typed commands, keys as bytes and keys under application cursor mode;
- output drawn without input;
- drag selection and the copy on release to CLIPBOARD and PRIMARY;
- copy with Ctrl+Shift+C, and paste with and without bracketed paste;
- a middle click that pastes PRIMARY, and the refusal of 70 KiB in PRIMARY;
- a click that moves the cursor of a shell's input line and of a line-reading
  program;
- the clicks that send nothing, on another row, under mouse tracking and on the
  alternate screen;
- input to one split while another floods.

Its recipe, `.agents/skills/verify/features/terminal-input.md`, lists what it
does not cover. The retained Python terminal-grid journey still covers shell grid resize, split
sizing, IBus/XIM composition and input during a hidden Fleet's output.
Performance, native agent behavior, additional terminal styles, complete
lifecycle and platform acceptance remain open.

### Core adapter

Every Core call goes through `app/src/core.rs`. Its types come from the
released schema of the oldest supported Core, 0.1.18. `app/core-schema.cjs`
reads that release's `schema/hc.openrpc.json` (or `hc schema --json` from an
installed 0.1.18), refuses any other release or a changed canonical SHA-256, and
extracts the used hello, document, terminal, event and server message types.
Cargo generates the Rust types from that checked schema. Named Core adapter
methods own the wire conversions; document values remain arbitrary JSON.

The minimum is 0.1.18 because it is the oldest release with native evidence.
The 7 November restore and Voyage-shutdown journeys ran against Core 0.1.18, and
CI and the native journeys run against 0.1.21. Every method, feature and field
Voyager uses exists in 0.1.18. The 0.1.18 schema also requires
`resize_notifications` and `automatic_input` in an attach result, so an older
Core's attach reply would not parse.

Reads tolerate a newer Core. Herdr Core's API only grows, and the generator
and a unit test refuse a schema object that closes its fields, so no generated
type rejects an unknown field. A field that a newer release adds is ignored; one that the
minimum release lacks is never required. Terminal list decodes only the
terminals array, because releases before 0.1.21 omitted the schema's required
`machines` field.

Hello checks the Core before any other call. `app/src/core_hello.rs` returns
the typed `Incompatible` when Core speaks another protocol generation, reports a
release older than 0.1.18 or a version Voyager cannot read, or lacks a required
method or feature. The connection then fails with the refusal kind
`unsupported_core` and a message naming Core's release and the minimum. Every
later request repeats that refusal; nothing reconnects or retries.

The owner queue in `app/src/client_owner.rs` does not wait for a Core read. It begins
the request, because `Core::begin` needs the request sequence, and a short
worker thread waits for the reply and posts it back as a message. Four kinds of
read work this way.

- **Workspace observations** share one `terminal.list`. At most one is in
  flight, and observations that arrive meanwhile wait for it. The owner answers
  each observation against the current workspace version. An observation of
  an older version gets the current version's observation with no active
  Vessel, so the caller can see it is behind. An observation of a version newer
  than the list waits for the next list. Voyage renames and live bindings change only
  when the list began at the current version. A Vessel whose program the list
  shows exited closes either way, because an exit is final.
- **Process List and Read**, from the administrator, the Agents list and the
  content chooser (`app/src/families/terminal.rs`). List begins `terminal.list`. Read
  begins `terminal.get` and `terminal.read` together. The request stays
  pending in the front door's ledger, and the answer is recorded when the
  reply arrives. The answer names the workspace version it was dispatched at,
  which is the version of the layout it was built from, even when an effect
  lands before Core replies. Send, Interrupt and Stop name the version when
  they finish. At most three reads are pending at once, beside the eight
  process effects. Each reader that waits for its answer before it reads again
  accounts for one. A caller waits 25 s, longer than Core's 20 s deadline, so a
  read settles before its reader can send another. The administrator runs one
  tool call at a time. The Agents list reads again only after its last read
  returns. The content chooser reads once when it opens, and a canvas read at
  the version of a pending one shares it. A fourth read is refused as busy and
  nothing is sent to Core.
- **A read that comes before an effect.** These are the `terminal.list` checks
  before a worktree removal, before a Voyage close, and before a Voyage or
  Fleet is created from a live directory. The request departs as a
  [workspace save](workspace.md#a-save-in-flight) does, so effects wait in
  order and requests with no effect are answered. When the list lands, a
  workspace request is decided again from the start with the list in hand, so
  its freshness, version and scope are checked a second time.
- **The activity subscription.** `events.subscribe` begins at startup and on
  Refresh. One is in flight at a time, and a Refresh that arrives meanwhile
  waits for the same reply. The worker thread installs the reply's channel and
  queues its snapshot itself, so a busy owner cannot let early events pass
  their 256 KiB limit.

The connection allows eighteen pending requests, and `app/src/core_pending.rs`
adds them up as eight process effects, three process reads at two calls each, the
observation list, one save or list in flight, the subscription and one ordinary
owner call. So a save or an Inspect is never refused as busy behind reads or
behind [delayed process effects](workspace.md). Calls whose reply
decides the next effect stay on the owner in order. They are document reads and the
saves outside the workspace kind, the open/run/attach chain, liveness checks
before a Send, Stop or reopen, the second stop after a lost Stop confirmation,
the stops of a Voyager restart, the first Inspect's reopen list, Quit, and
context preparation.

Core events arrive on one subscription with no filter. A label filter would
match only an exact value, and Core numbers every event in one sequence, so a
filtered stream would read as gaps. The reader thread parses each line into a
report and queues it for the owner. It keeps Core's sequence, drops a report
for a terminal that no Vessel names as its backend, and never writes a fact.
The reports are Core's `created`, `restarted`, `status`, `foreground`, `lost`,
`finished`, `removed` and `doc` events, the subscription's snapshot and Core's
`missed` snapshot. The queue holds 1,024 reports. A newer `status` or
`foreground` for the same terminal replaces the one at the back of the queue,
and a full queue counts as a sequence gap.

Before each message the owner takes the queued reports in order. Each one
becomes a [front door](workspace.md#the-front-door) envelope with the `core`
caller and the terminal's address as its target. A report has no effect, so the
gate passes it at any time. The owner then keeps it only when a Vessel's
backend still names the terminal, and updates the reported facts. A
`foreground` report changes no fact. It moves the activity counter, and the
canvas reads the process list again while an Agents Vessel is shown, so a new
foreground program shows there without the 3 s loop. A change that arrives
during such a read is read once more, 250 ms after that read ends. A `doc` report names no
terminal, so nothing keeps it, and the layout's version compare-and-set still
decides a foreign write. A `lost` report makes the fact unknown and never ends
a program.

A program that exited with reason `exited` is reported by a `finished` event,
or by a snapshot that lists it. Closing its Vessel is the one effect the `core`
caller causes, and it needs no `terminal.list`. It passes the gate like any
other effect. It waits while a save or a list is in flight, and it is dropped
while Voyager quits. It runs once when the layout is fresh. The owner closes
each retained panel whose terminal was bound as live, saves the layout and
notifies the canvas. A save that fails marks the layout not fresh and is not
tried again. A foreign program in the same session produces reports that match
no backend and change nothing. The canvas's 3 s observation remains. It renames
Voyages, refreshes live bindings and closes a Vessel whose exit was lost in a
sequence gap. The VT
binding uses [libghostty-rs at 8363442](https://github.com/Uzaaft/libghostty-rs/tree/83634421c232385f9fd7c61f454961341453d661),
which builds Ghostty's VT library and requires the matching Zig toolchain.
Core protocol behavior is based on
[Core e07c2a1](https://github.com/herdrdev/herdr-core/tree/e07c2a1bedd62cf4787ee026ee23ee79c7d95491).

The terminal chooses its font once when the pane is created. It prefers the
reference's DejaVu Sans Mono, then an available monospace family, and uses the
same family for cell width, displayed text and input-composition positioning.
On the observed Linux host DejaVu Sans Mono is absent and the reference's
monospace fallback is Noto Sans Mono. Without an explicit available mono family,
GPUI's general fallback can select a proportional font; using the advance of its
wide `M` for every cell makes narrow letters appear widely spaced. If no named
mono family is available, the earlier DejaVu request remains the last resort.
This source correction has not established native visual parity. The existing
18-pixel row height remains unchanged until a matched reference measurement.

The pane retains the measured font advance and snaps it to a device-pixel cell
width for the current window scale. Column fitting, Core's cell size, both paint
paths, selection and composition use that same width. Row positions use the
column index, including wide-cell slots. A scale change recomputes the width
from the original font measurement. This prevents individually snapped cells
from painting beyond the space allocated to their columns without changing the
font, padding or row height. The clipping correction still requires native
verification against the recorded footer and a resize.

The pane's text area is its content box, inside the 8-pixel padding. Cell
(0, 0) starts at that box's origin. The pane measures it with an absolutely
positioned canvas. The layout engine places that canvas at the content box
origin, because its insets are unset. It sizes the canvas from the padding
box, because its size is a percentage. So the text area takes the canvas
origin unchanged and its size less 16 pixels on each axis. Selection, wheel
reports to mouse-mode programs and the input method's cursor rectangle each
subtract that origin from a pointer or add it to a cell. A pointer at that
origin is in cell (0, 0). Adding the padding to the origin again moved every
mapped pointer 8 pixels left and 8 pixels up. At the default font that is one
column and about half a row, so a drag selected the cell before the one under
the pointer. The terminal-input case
`a-drag-inside-one-cell-copies-that-cell` checks the mapping on both axes.

The Core child receives an explicit dedicated-session endpoint rather than an
inherited `HC_SOCKET` or shared fixed-socket setting. On Unix this follows the
pinned Core's runtime-directory and session-state fallback; on Windows it uses
the pinned named-pipe naming rule. The existing session and its Core state are
not renamed. Core's own existing-session lock check still refuses a session
that is listening elsewhere. The Unix resolver calls `libc::getuid` in one small
unsafe expression. This C function takes no pointers and returns the calling
process's real UID; it does not mutate memory or the process. Linux evidence
does not establish macOS or Windows behavior.

Hello validates the advertised generation, framed mode, Core identity, and the
methods and features this adapter uses, without pinning the Core version or
rejecting additive fields. Dispatched replies must have the expected JSON-RPC
version and identity and exactly one valid result or structured error. A known
refusal retains its Core kind. Malformed, ambiguous, internal and unknown errors
remain uncertain until the effect owner settles them by reading Core, as
`docs/workspace.md` describes. A start or a terminal input that a read cannot
settle is never replayed.

## Earlier explicit new-shell mechanism

The current source adds a deliberate `start-new-shell` workspace action for an
existing terminal Vessel ID and expected old backend. It uses the ordinary
request revision, captured caller scope, single Client queue and receipt. The
owner refreshes the document, verifies the binding and canonical finished state,
and retains the old backend while saving a shell intent. A historical PID on a
finished Core record is valid metadata and is never signalled by this action.

Only a confirmed intent save grants the exact shell/old-backend/intent identity
through the existing creation-permission path. The ordinary native terminal-open
flow checks it again and uses the existing start marker, Core run and binding
save. Confirmation clears the intent and publishes the new backend. The old Core
terminal record remains available. Uncertain dispatch keeps its marker and is
not replayed. Quit still refuses new work. A later app start has no retained
in-memory creation grant, so it attaches the old ended binding without starting
the saved intent or old agent arguments.

Inspect retains an existing immutable creation grant even when an outside edit
makes its launch or intent ineligible. The opening owner needs that record to
reject a changed launch instead of treating it as an ordinary unbound shell.
Advertising eligibility still requires the exact current tuple to match.

A terminal open refused because the layout changed carries the typed reason
`changed`. The canvas then inspects once and retries the open once, only when
the Vessel is still shown with the same bound terminal and no start or new-shell
intent. Attaching to a live terminal changes nothing that a retry could double.
Otherwise the Vessel shows the refusal. A Vessel with no bound terminal is never
retried, because its open can start a program.

The canvas opens a terminal for every shown Vessel that has none. It repeats the
pass when a refresh during it showed a Vessel the pass had not visited, such as
one the app adopted after the canvas's first inspect. A Vessel that appeared
that way otherwise stayed on "Connecting terminal" with no open sent.

The updated canvas treats the typed ended reason as a neutral condition and
offers one Start new shell button inside that content placement. Placement ID,
Vessel ID, name, tree and avatar context stay unchanged. The new program always
uses the ordinary shell launch. A fresh intent can replace the old opening;
an automatic owner notice cannot retry a refusal for the same intent. Refresh
does not gain start permission merely from an old ended response. Existing
explicit repair of a known refused opening retains its separate behavior.

Personal canvas source and validators are not overwritten. Existing workspace
documents omit the new optional `shellIntent` field and continue to load. The
new button and typed ended response require the updated canvas/generated API;
an older copied strict validator can reject new fields rather than understand
the new operation. Upgrade such a personal package deliberately. No automatic
package migration or source merge is implemented here.

These are source and pure-control claims. Native same-placement shell input in
both Vessel and Portal after Quit/reopen still requires the maintained session
Quit journey on the matched release. Already-attached terminal end presentation
and its original correction history are unchanged by this cold-attachment path.

## Exit and reopen

In the native candidate, recognized agent launches run as children of an
interactive Bash process. The executable and its arguments remain separate
positional arguments; the command does not interpolate user text. Agent exit
returns to an ordinary Bash prompt. Normal shell exit is confirmed by Core's
`finished` state and `exited` reason before the application removes its
placement from the panel tree. Losing a viewer or Core connection does not
establish shell exit. The application owner publishes the resulting layout
change.

At application startup, a successful Core terminal roster can prepare retained placements whose old program is confirmed finished or absent. Only ordinary shells are eligible, and their original content IDs/directories are retained. Closed Voyage/Fleet layouts can be prepared without starting programs; the existing visible-content path starts a shell when the user opens the view. A placement removed from its tree is not prepared, except that an adopted one whose program ended is deleted. Live backends, pending starts and unresolved shell intents stay unchanged. The existing pending-start marker and binding save still fence uncertain effects; no agent launch or instruction is replayed.

`app/src/families/terminal/lifecycle.rs` holds these small layout decisions. `app/src/client_structure.rs` owns their Core observations, versioned saves and creation grants. The desktop remains a viewer rather than another supervisor. Existing explicit new-shell operations remain available for deliberate repair; they are no longer the intended default after a confirmed cold restart. The real-Core owner test verifies new plain-shell preparation and a new binding after shutdown, alongside an unchanged unrelated session. The complete native UI journey remains a separate check.

## Terminal state words

`app/src/core_state.rs` owns the words Core reports for a terminal. `TerminalState` has `Live`, `Finished` and `Unknown(String)`. It is parsed from the `state` string on access, because the generated Core types keep `state` a string and the generator belongs to the Core adapter. `Terminal::is_live`, `has_ended` (finished with a confirmed start) and `has_exited` (ended with the `exited` reason) are the only places a state or end-reason word is compared. `ProcessInfo.state` stays Core's word unchanged, so the process wire, its schema and the seeded validators do not change.

An unknown word keeps its terminal. Comparisons treat it as neither live nor finished, so the placement, backend and attached viewer stay, and the existing known-refusal and uncertain-result paths apply. Each new word is written once to standard error. Core's event types and error kinds that are also spelled `finished` are separate vocabularies and stay in `core.rs` and `activity.rs`.

## Agent display names

Process inspection exposes an informative program-published terminal title for
recognized agents as their display name, with the working folder as fallback.
Two named sessions in one directory can therefore have different names. Generic
program titles and path-like titles are excluded. This is observed display
metadata, not an automatic mapping to provider transcripts or a native
conversation identity. OSC activity titles describe current activity and are
not used as session names. Explicit placement names remain separate.

## Conservative background-span experiment

The performance candidate preserves the existing native text, selection, cursor and input paths. It joins only equal-background, equally selected empty narrow cells after the last printed, decorated, wide or cursor cell in a row. Printed cells and their following coverage remain ordered as before. The private `terminal_background` module produces ranges without allocating a second vector.

GPUI rounds each original cell width to device pixels. A merged range must sum those individually rounded widths; rounding the total logical width changes the edge of a coloured tail. Single and wide cells retain their original layout path. The experiment uses `VOYAGER_EXPERIMENT_COMPACT_BACKGROUNDS=1`; `0` retains the baseline. It introduces no application contract, process owner, content cache or global activity filter. It remains a performance candidate until the recorded native comparisons and review support adoption.

## Rejected row drawing experiment

The isolated row-paint experiment retained one draw plan per current viewport row under the existing Pane. A plan holds the existing immutable cells, resolved per-cell text shaping and ordered background, glyph and cursor draws. Its key includes cell content, selection, that row's cursor, font, text decorations, cell size, device scale and used default colours. Unchanged rows reuse their plan. Shrinking the viewport drops retired entries; dropping Pane drops every plan. Screen and Core remain the terminal data and process owners.

The Canvas path preserves the original left-to-right paint order, including backgrounds that cover glyph overhang. Cell widths and line height follow the original device-pixel snapping. It shapes each existing cell separately and retains the same wide-cell and cursor-tail rules. Active accessibility and inherited overflow/clamp use the existing element path. The archived candidate used `VOYAGER_EXPERIMENT_ROW_PAINT` to select its path. That path is not part of the selected product build. A bounded diagnostic counter records actual Canvas row construction when proving is enabled. This is retained CPU-side preparation, not a claim that GPUI skips scene replay or GPU painting. It passed eight exact native pixel states and cut busy CPU substantially, but one matched input pair regressed beyond the frozen allowance. It was rejected for adoption. Source and its integration patch remain under `experiments/performance/row-paint/`; the selected app keeps the checked compact-background renderer. Any future attempt needs a new explanation and comparison, rather than a favorable rerun.

## Isolated typing trace

The typing investigation adds disabled diagnostic hooks at terminal key receipt, input admission, output-pump entry/completion, snapshot completion, render construction entry and the native input Canvas paint callback. The paint callback does not establish completion of all drawing, GPU submission, compositor presentation or physical scanout. Core/Codex transport remains one combined interval until separately instrumented. Values are byte counts or flags, never keyboard text or terminal contents.

`VOYAGER_TYPING_TRACE=1` activates recording only when `VOYAGER_WORKSPACE_SESSION` starts with `voyager-typing-`. The helper lives in `app/src/diagnostics.rs`. The application crate keeps `transport` private and exports one narrow `record` function, which the desktop reaches through `desktop/src/diagnostics.rs`. No application operation, authority or provider/Core protocol changes. The owner preview does not enable it.

Callers take monotonic elapsed-time brackets around a wall-clock sample and try to enqueue a small record. They do no file I/O and never wait for the diagnostic writer. One scratch-only writer serializes records outside the render thread. Its queue holds at most 4,096 records, emits a limit marker after 20,000 event records, publishes attempted/dropped counters, and stops after 120 seconds. A dropped record, limit/expiry marker, null clock or missing required event makes attribution incomplete. These are diagnostic failures, not application refusals.

Internal event intervals use the common process monotonic clock. Alignment with external dispatch/capture requires recorded wall-to-monotonic brackets and checks for clock changes. Unresolved clock alignment stays unresolved. An adjacent output batch or render callback is not automatically the response to the preceding key. Validate actual glyph correlation in the isolated Codex scene before attaching those events to a key. Compare tracing off/on with the same release before using its timings to explain normal operation. The logger is experimental support and counts in authored proving inventory; it is not an accepted runtime optimization.

### CPU-contention transport observations

The private experimental trace is compiled once in the application crate. The desktop uses its narrow record function through its own diagnostics module. Both existing writer paths record terminal-data frame write/flush start and completion or failure. The reader records a complete data frame after channel classification and before stream buffering; that point includes the membership-check lock interval. Metadata contains only channel, byte count, stage and clock brackets. Protocol replies can also use data frames, so timing does not prove a human-input or glyph association. Flush establishes pipe submission only.

UI, writer and reader are concurrent producers. Attempt sequences identify records and loss; log arrival order is not monotonic event order. Analysis checks unique complete sequence sets and orders by monotonic brackets, preserving overlaps as uncertain. It adds no UI lock or transport scheduling change. The scratch guard and finite queue/event/time bounds remain. These diagnostic hooks establish neither a product latency fix nor observer equivalence.

### Diagnostics seam

Measurement probes live in one module per crate. `app/src/diagnostics.rs` holds the typing trace. `desktop/src/diagnostics.rs` re-exports it as `trace` and declares the redraw probe (`redraw`), and the glyph probe (`glyph`) and frame-work profile (`frame`) behind the frame-profiler feature. No product file compiles a source file from `experiments/`. The architecture gate rule `no-experiment-includes` holds with no known violations, and a reintroduced include fails it.

Each probe keeps its switches and records. The redraw probe is enabled by any value of `VOYAGER_REDRAW_PROBE` and prints `voyager_redraw_probe` records on stderr. The glyph probe shares the typing trace's switch and writes through it. With a probe off, each call site makes one early return on a cached flag and does no other work. Experiment drivers under `experiments/performance/` depend only on these switches and records, never on the probe source location.

### Foreground frame-work profile

The nondefault desktop feature frame-profiler enables the pinned GPUI foreground journal. The collector requires VOYAGER_FRAME_PROFILE=1, a voyager-typing- scratch session and an absolute, absent VOYAGER_FRAME_PROFILE_STOP path. A background thread creates a new JSONL file at that stop path with a jsonl extension. Creating the stop file ends collection; 120 seconds and 20,000 records remain independent limits. The end record states the requested stop, truncation, expiry, journal loss and observed-prefix boundary. It does not establish complete process-lifetime coverage.

Draw phase durations separate request/layout, prepaint and scene paint. View
self-durations attribute that work without adding nested spans twice. Task polls
can include drawing; their totals are another view, not an additive category.
GPUI folds polls below 100 microseconds and retains view self-time only above
500 microseconds. SmallPolls records total and count, not only the elapsed span.
The normal completed-platform-submission record comes from the journal's
Presented boundary and retains its associated draw identity and WindowId.
Platform submission is not GPU completion or physical display.

All event ages are sampled within explicit wall-clock brackets before JSON formatting or file output. Original durations remain independent of collector delay. Analysis must retain scheduling overlaps, loss and unavailable intervals. The feature itself instruments GPUI even when the collector flag is absent. It is a diagnostic artifact; ordinary candidate comparisons exclude the feature. The collector does not enable unused legacy timing buffers or change application work, authority or Core behavior.

### Native presentation preference

The Linux X11 platform patch prefers Mailbox presentation, matching the pinned GPUI Wayland implementation. The renderer selects it only when the surface supports it and otherwise retains FIFO. This changes frame queueing at the platform boundary, without changing terminal cells, application state, avatar motion or input. Mailbox replaces an obsolete pending frame with the newer frame at a display refresh; it does not request unsynchronized tearing. Native Linux evidence does not establish macOS or Windows behavior.

`desktop/prepare-sdk.py` prepares the pinned gpui-pre-linux 0.3.10 crate from its checksum-verified crates.io archive, applies the small platform patch in a temporary directory, and checks every prepared source file against that result. The source cache includes the patch digest. Existing registry files and other SDK caches are not edited. Only the exact earlier generated Cargo configuration can migrate automatically; unrelated configuration or modified prepared source is refused. The lockfile records the local patch. The performance investigation owns measured effects and any resource tradeoff; the preference alone does not establish responsiveness acceptance.

The monitor-clock patch caches active CRTC rectangles and intervals per X root after subscribing to RandR screen, CRTC and output changes. Those events refresh the cache. Each existing timer selects the largest overlapping cached rectangle from the window's current bounds, converted back to its own X root units using its stored scale. Wide intersection arithmetic avoids overflow. Equal overlaps prefer the previous interval; no overlap retains it. A move or mode change takes effect by the next timer tick. No display query, new timer or extra thread enters the frame/input path. The existing resize-origin rule and hidden-window lifecycle remain unchanged. The cache supports explicitly selected X screens instead of mixing their coordinate systems.

### Terminal input invalidation

Admitting a key does not change the echoed terminal contents. After successful Core viewer admission, input preparation clears selection, resets the selection gesture and returns a historical viewport to the live edge. It reports whether selection or viewport changed. The pane combines that result with its existing dirty state, preserving pending output. A normal key at a clean live edge waits for output to invalidate the view; selection/history changes and input errors notify immediately, including when the program does not echo. Rejected admission leaves selection and viewport unchanged. Clipboard copy and IME composition retain their existing paths; composition still updates when its visible preview changes. The output pump remains responsible for drawing received terminal changes.

### Retained terminal rows

The provisional ordinary performance candidate keeps native row drawing in
`desktop/src/terminal_rows.rs`. The row module owns only drawing plans. Rust
application state, Core streams, terminal parsing and placement keep their
existing owners. No browser renderer or additional process is introduced.

Each visible row retains one plan keyed by immutable cells, selection, cursor,
font, colours, dimensions, text style and device scale. Unchanged rows reuse
their shaped text and draw operations. Changing a key replaces that plan.
Shrinking the viewport drops retired row caches. Accessibility, text overflow
or line clamping use the existing per-cell elements and clear the row caches.
Both paths retain compact empty backgrounds with the same device-pixel rounding.
Input methods and selection continue through the existing native handlers.

The original row experiment failed its earlier input regression rule. That
result remains rejected. The current candidate combines independently measured
presentation and input repairs, and requires a fresh repeated comparison plus
native fidelity checks before selection. Source location is not acceptance.

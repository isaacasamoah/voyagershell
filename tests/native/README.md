# Native verification environment

This is the Rust native verification environment. It runs the journeys in its
registry on an owned Linux X11 display. See Journeys below.
The app marks controls for `--inspect` and reads switches that the verifier sets
at launch, such as `VOYAGER_TRACE_TOOLS`, `VOYAGER_FRAME_PROFILE` and
`VOYAGER_VOICE_TRACE`. `Native::launch_env` in `src/native.rs` sets them.

## How a change is verified

A change passes one chain of six links. Each link names the one before it, so a
reviewer can follow a user promise down to the code that keeps it and the runs
that prove it.

1. **Declared invariants.** A declared invariant is one plain promise the app
   keeps, written as one `[[invariant]]` entry in
   `tests/native/declared-invariants.toml`. When your change adds a promise,
   add an entry. Never reword an existing entry's `says` to make a change pass.
   [Declared invariants](#declared-invariants) says where the rules live.
2. **Types.** The strongest guard is a type that cannot hold the bad state.
   When you change state, prefer such a type, then link it as a `type:` guard.
3. **Unit tests.** A unit test checks one owner without the app on screen.
   Run the app's Rust tests with `cargo test --workspace --locked`, the
   verifier's with `cargo test --locked --manifest-path tests/native/Cargo.toml`,
   and the script tests with `npm test`.
4. **Native journeys.** A native journey drives the real app on an owned X11
   display with real input and records what it observed. The journeys live in
   `tests/native/src/journey/`. [Build and inspect](#build-and-inspect) shows
   how to build `voyager-verification`. `voyager-verification journeys` lists
   every journey and its cases, and `voyager-verification run --journey <name>`
   runs one.
5. **The feature map.** `tests/native/features.toml` ties each feature to its
   sources, journeys and declared invariants. `npm run features:generate`
   writes `architecture/features.yaml` and the table in
   [docs/features.md](../../docs/features.md). A pull request that changes any
   file the app is built or tested from needs a `journeys/merge` status on its
   head commit. [Feature registry](#feature-registry) has the steps.
6. **Architecture checks.** `npm run architecture:check` and
   `npm run vocabulary:check` keep the code's shape. [The architecture
   gate](../../docs/architecture-gate.md) explains how to read the result.

Run `npm run ci:local` before you call a change ready. It starts cargo builds,
so wrap it in your own load control.

## Environment scope and maintenance

The environment is a maintained development product. It is not yet accepted as
a complete implementation of its design. Plan new coverage together with that
design before adding journeys, and build it in small complete slices, not
private rigs.

These capabilities are not established:

- A versioned request and result contract. Pilot receipts are evidence, not a
  certified acceptance validator, and no CI gate certifies every acceptance
  receipt.
- Parity with the retained Python journeys. Portals, chat, content and
  authority have native journeys in `portals`, `chat`, `manifest-vessel`,
  `profile-updates`, `canvas-stack`, `agent-split` and `socket-dock`, but the
  Rust migration is incomplete.
- Window-manager behavior, IME, other operating systems and performance.
  Coordinate existing repair and input ownership.

Instructions and the legacy refusal gate do not prevent arbitrary shell
execution. ETC, ORTH and DRY are required independent review criteria, not an
automatic architecture score. The verifier must use the app's existing Core,
API and authority boundaries. Reuse resource coordination and the desktop
queue. Do not import pstack agent-launch or autonomous-merge authority.

### Feature registry

`tests/native/features.toml` holds one record per user feature.
`voyager-verification --help` gives the `features`, `manifest` and `status`
options and says what `status` refuses. `tests/native/src/features.rs` and
`desktop/build.rs` hold the rest.

To post `journeys/merge` on a branch that changes an app file:

1. Run `voyager-verification features --changed BASE..HEAD --journeys`, with
   BASE the merge base with `origin/main`. It prints a `journeys:` line and one
   `case:` line for each case that is new at HEAD or whose needs changed.
2. Run the listed journeys, for example with `battery --journeys`. Run each
   `case:` case alone with `run --case`. A full run gives every case the state
   of all the cases before it, so it cannot prove a case's declared needs.
3. Write `verdict.json` with `voyager-verification manifest`.
4. Run `voyager-verification status --folder VERDICT_FOLDER`.

The core set in `AFTER_MERGE_CORE` is chosen by the declared invariants each
journey covers per second of run time. CI posts the status for a branch of this
repository that needs no journey. For a pull request from a fork, a maintainer
runs `status --no-app-change`.

The status proves which verifier ran the journeys on an app built from which
commit. Only the candidate's `sourceCommit` stamp counts, because the second
build is often the base build. `desktop/build.rs` takes the stamp when the build
starts, so an app file edited during a build and reverted before `status` is not
caught. Do not edit app files while a build runs.

### Declared invariants

`tests/native/src/declared_invariants.rs` defines the fields and link kinds of
`tests/native/declared-invariants.toml`, and each failure names the entry and
the fix. A `[[principle.clause]]` holds one sentence that no check holds yet,
with a `why` saying why none can. The `policy:` ids mirror the rules that the
Workshop's `bin/review-policy` reports, so a renamed rule there needs the same
rename in `Policy`.

### Journeys

`journeys!` in `src/journey.rs` is the one list of native journeys. The
`workspace` journey needs a window of at least 1180 by 1000 device pixels. At
1180 by 820 the sidebar has room for one Voyage row, so the name of a second
Voyage is never drawn.

`observations.json` lists every declared case with one status:

| Status | Meaning |
| --- | --- |
| `passed` | Every expectation held. |
| `failed` | An expectation did not hold. |
| `interrupted` | The case ended in an error. `diagnose` blames the product or the fixture. |
| `skipped` | The case did not run, because an earlier case failed or was interrupted. |
| `left-out` | A `--case` run did not pick the case, and no picked case needs it. |

A failed or interrupted case ends the journey, because later cases would start
from a state it left unknown.

The verifier starts a Core itself only to seed a Core document, as
`--core-document` below describes, or for the install layout of `daily-start`
and `release-update`. Two presses at one point in quick succession make a double or triple
click. Six drags in a row that started at the same point each selected the whole
word, and drags that started at different points did not.

`Native::set_runtime_folder_writable` sets `/voyager/runtime` to mode 0500 or
back to 0700, so the app cannot create the folder it writes the shipped canvas
into. Core stays reachable, because its socket lives in the `herdr-core` folder
inside it, which keeps its own mode.

The frame carries no tooltip text, so a hover popover is seen in pixels.
`Native::hover_popover` compares strips of the window outside the target before
and after the hover. It takes the strips twice, `STRIPS_AT_REST` apart, and
refuses to answer when they differ, so a redraw cannot pass for a popover. A
case records the counts, so a negative result has a positive control beside it.

`RequestRelay` in `src/request_relay.rs` adds its own hops, so a call timed
through it is not the call's real time.

`Native::with_core_paused` stops Core, so a request that the app sends then is
held and runs after Core resumes. The Core reply relay below lets Core do the
work on time and holds only the reply. The closure must read only the drawn
frame, with `Native::drawn_label` or `Native::screen_status`, because a driver
request to a paused Core fails after five seconds.

An app can install its drag handling only on the draw after the press, and that
draw need not change the frame. `Held::until` therefore nudges the held pointer
by one pixel and back until the expected state is drawn. It never sleeps for a
fixed time.

In `core-events`, `silent-program-is-unknown` and `report-stays-until-replaced`
start the stand-in `claude` with `STAND_IN_REPORTS=none` and
`STAND_IN_REPORTS=working`. The Agents group starts collapsed, so both cases
click the `agents-group` button open first. Hovering the working row draws its
hover text, which is the positive control for the silent row's pixel check.

The `picture` that `voyager status` prints is covered by unit tests and replays.
No case of `adopt-by-label` or `agent-split` judges it. `focus-hook-time` passes
when every hook run exits 0 and the slowest takes under 200 ms.

In `agent-split`, `person-keeps-table-default` creates Codex twice, first from
the shipped entry and then from an entry that names nothing. The shipped entry
names every argument and would hide a change to the agent table's default. The
case covers the assertion of the retired `terminal-agent-create` journey that
the person's Create Codex gets the table default. In
`agent-split-keeps-maximize`, the verifier runs the last `hc run --bg` itself
with Voyager's `HC_TERMINAL_ID`, because the fixture's stand-in `claude` runs no
typed command.

The `terminal-agent` journey uses the stand-in `codex`, so it needs no login and
makes no model call. It reads each program's parent and folder from `/proc` and
the holder from Core's `server.status`.
`tests/native/controls/terminal-agent-created.patch` starts every created agent
without its wrapper shell. A candidate built with it must fail
`created-agent-sits-beside-the-retained-shell` on the expectation that the agent
is the new Program's foreground child.

The `avatar-drag` journey holds the avatar under load. `DRAG_REST` in
`src/native/settle.rs` copies the app's 120 ms `REST` in
`desktop/src/avatar/drag.rs`. The journey sets `VOYAGER_TRACE_TOOLS`, so
`native.log` records when each workspace request reaches the owner. A labelled
terminal is adopted only while no request is in flight and the owner's layout is
current, so that log shows which request held back an adoption that never came.

- `still` and `caught-up` look only at the start and the end of the glide.
  Under load, reading Core's screen between segments paused the pointer past
  the rest, which ends the hold by design. A run ends inconclusive with fixture
  blame, never as a pass, when a pause between moves or the end capture reached
  120 ms, when the staircase began before the hold or when it had not finished
  by the end. Rerun such a run. The glide lasts about 15 s, so a program
  printing after its 5 s wait finishes about 5 s before the hold ends. With a
  10 s glide, a staircase that finished 0.3 s before the end left the app still
  taking its last bytes when the hold released. That late intake redrew the
  pane, so the control could pass `caught-up`.
- `caught-up` requires the drawing to come no sooner than 120 ms after the last
  move. It records the time after that and does not judge it, because under
  Xvfb and llvmpipe a present alone takes 40 to 117 ms.
- In `kept` and `throughput`, a pause past the rest would end the hold mid-drag
  and let a terminal that stopped reading catch up, so such a run is
  inconclusive. A late look after the glide is not, because neither case judges
  the pane while the hold lived.
- Each `kept` staircase row follows about 32 KiB of invisible SGR resets, so
  about 4.25 MiB in, Core's 4 MiB queue limit would drop rows from a terminal
  that stopped reading. A row never read clear of the avatar on any page counts
  as missing, so skipping unknown rows cannot hide a lost row.
- Under Xvfb the app draws with llvmpipe, which uses about 15 cores during a
  drag, so the `throughput` timing includes the renderer's own cost and is not
  the product's number. No harness on main judges the drag's cost to a printer.
- `drop-after-switch` holds `DOCK_FOLLOW_MARGIN`, 400 ms, after every layout
  save has Core's reply. That margin is a timing margin, not a state wait. The
  canvas drops a Fleet click made while it finishes a dock's follow-up inspect
  (issue 405), and no observable state marks the end of that follow-up. Clicks
  made 300 ms or more after a dock were kept in 70 of 70 measured trials. A
  state wait replaces the margin once one exists.
- `docks` aims at the centre of the widest other terminal's pane, not the
  Vessel name. A pane among nine tiled terminals can be too narrow to draw its
  name, and a docked avatar must be drawn inside a pane wider than itself.

The journey judges no frame budget. The drag's frame timing was measured with
the exploratory Wayland harness in `experiments/avatar-motion/` on the
`experiment/canvas-redraw` branch. It runs a candidate built with the frame
profiler on a headless mutter compositor with a GPU and injects moves through
RemoteDesktop.

### Profile fixtures, live edits and a second build

A first-party file from `--profile-fixture` wins over the shipped one unless the
app judges it untouched.
[First-party profile files](../../docs/content.md#first-party-profile-files)
gives the rule. `--core-document NAME=FILE` seeds a Core document before the app
launches.

After launch, `Native::seeded_intact(relative)` tells a journey whether a seeded
file is still what the fixture wrote. State that as an expectation, so a product
that overwrites or deletes a seeded file is product blame.

A relaunch ends the run with fixture blame when the profile folder changed after
the first build exited, because only the verifier ran then. What the product did
to the profile before it exited is the product's, and a case blames it by
checking the files.

The `profile` journey takes a fixture, a Core document and a second build:

```sh
tests/native/target/debug/voyager-verification run --journey profile --binary "$candidate" --sha256 "$expected" --second-binary "$other" --second-sha256 "$other_hash" --profile-fixture tests/native/fixtures/profile-theme --core-document voyager-verifier-probe=tests/native/fixtures/core-document/verifier-probe.json --hc-sha256 "$core" --assets "$PWD/desktop/assets" --evidence "$run_parent/profile"
```

To add a case, put its files in a fixture folder and edit them with
`Native::edit_profile_file`. Read the result with `Native::watch`, which returns
`None` when patience runs out. Record a `None` as a failed expectation, so it
blames the product.

### Battery

`voyager-verification --help` lists the `battery` options. `--runs` defaults to
3 and `--threshold` to 0.15.

```sh
tests/native/target/debug/voyager-verification battery --base "$old/target/release/voyager-shell" --base-assets "$old/desktop/assets" --head "$new/target/release/voyager-shell" --head-assets "$new/desktop/assets" --evidence /var/tmp/battery-NEW --runs 3 --history /var/tmp/battery-history.jsonl
```

`hc` is `VOYAGER_VERIFY_HC`, or else the `hc` on `PATH`. Each build's recorded
hash names the file that ran. It does not prove how the file was built.

`battery.json` holds the `result`, which is `green`, `flaky`, `red` or
`inconclusive`. Exit 0 is `green` or `flaky`, 1 is `red`, and 2 is
`inconclusive`. When a journey's timing was not compared, its `timing_note` says
why, and a green verdict then means only that the head passed.

Limits.

- Three rounds make a median of three. Two slow runs can move it. The rerun of a flagged journey protects against this.
- Observed on this machine, equal builds differed by at most 5 percent in every journey over three rounds, and a 400 ms sleep in the scroll path made terminal-scrolling 39 percent slower. A planted 60 ms sleep made it 5 percent slower and was not flagged. In one battery, two slow runs in three moved a journey's head median 12 percent with no code change.

### Manifest Vessels

The `manifest-vessel` journey runs on the checked-in
`tests/native/fixtures/manifest-vessel`. Its cases are in
`src/journey/manifest_vessel.rs`.

```sh
tests/native/target/debug/voyager-verification run --journey manifest-vessel --binary "$candidate" --sha256 "$expected" --profile-fixture tests/native/fixtures/manifest-vessel --hc-sha256 "$core" --assets "$PWD/desktop/assets" --evidence "$run_parent/manifest-vessel"
```

### Canvas stack

The `canvas-stack` journey runs on the same profile fixture as
`manifest-vessel`. Its cases are in `src/journey/canvas_stack.rs`.

```sh
tests/native/target/debug/voyager-verification run --journey canvas-stack --binary "$candidate" --sha256 "$expected" --profile-fixture tests/native/fixtures/manifest-vessel --hc-sha256 "$core" --assets "$PWD/desktop/assets" --evidence "$run_parent/canvas-stack"
```

`update-carries-inspected-version` sends a different, stale stack. Sending the
current canvas again would write nothing and apply without a conflict, so it
cannot prove the check. The frame has no sidebar element, so
`selection-after-relaunch` reads the sidebar toggle's left edge in place of the
sidebar's width. The toggle's fixed offset from the sidebar's edge cancels out.

Each control patch in `tests/native/controls` fails one case:

- `canvas-stack-created.patch` fails `voyager-creates-a-voyage-and-vessel`.
- `canvas-stack-folder.patch` fails `new-shell-starts-in-its-folder`.
- `canvas-stack.patch` fails `invalid-stack-refused-unchanged`.
- `canvas-stack-applied.patch` fails `applied-equals-proposal`.
- `canvas-stack-inspected.patch` fails `update-carries-inspected-version`.
- `canvas-stack-kept.patch` fails `applied-equals-proposal` first, on the changed Vessels, so the drive does not reach `terminal-and-content-kept`.
- `canvas-stack-reopened.patch` fails `selection-after-relaunch`, because only that case reads the drawn view.
- `canvas-stack-untouched.patch` fails `applied-equals-proposal`.
- `canvas-stack-once.patch` makes a second, identical Voyage and leaves the first selected, so setup still works and only the exactly-once expectation of `voyager-creates-a-voyage-and-vessel` fails.

### Profile updates

The `profile-updates` journey runs on the checked-in
`tests/native/fixtures/profile-updates`. Its cases are in
`src/journey/profile_updates.rs`.

```sh
tests/native/target/debug/voyager-verification run --journey profile-updates --binary "$candidate" --sha256 "$expected" --profile-fixture tests/native/fixtures/profile-updates --hc-sha256 "$core" --assets "$PWD/desktop/assets" --evidence "$run_parent/profile-updates"
```

`kept-edit-that-cannot-load-still-draws` replaces the kept `canvas/status.js`
with a file that imports a bare module name. The file is edited and has no newer
shipped version, so only the install record's kept paths can name it. A bare
name is the form where the engine's error names the module and not the importing
file, and the case records whether the engine named it.
`failed-standard-canvas-stays-named` edits `canvas/status.js` a second time,
because the app retries the profile canvas only when its source changes.

`profile-updates.patch` is the journey's control.
`profile-updates-kept-edit.patch` is the control for
`kept-edit-that-cannot-load-still-draws` only, and
`profile-updates-failed-standard.patch` is the control for
`failed-standard-canvas-stays-named` only.

The journey uses no second build. A record in the fixture stands for the older
build. The journey does not check that a build older than the profile's writer
leaves the files alone. That is a known gap.

### Client decorations and window requests

`--decorations client` makes the owned display look composited, so the app takes
the client-decoration path that GNOME forces on it. A bare Xvfb has no window
manager, so GPUI sees no compositor and keeps server decorations. `Compositor` in
`src/x11/compositor.rs` owns `_NET_WM_CM_S<root window id>` as well as
`_NET_WM_CM_S0`, because GPUI names the selection from the root window id and not
the screen number. It starts before the app launches, because GPUI checks once at
startup. The flag makes client decorations available, and the app must ask for
them.

`Requests` in `src/x11/requests.rs` records each `_NET_WM_MOVERESIZE`,
`WM_CHANGE_STATE`, `_NET_WM_STATE` and `_NET_ACTIVE_WINDOW` message that a client
sends to the window manager. `Native::window_requests` returns the app window's
requests without the activations, and `Native::activations` returns the
activations. Nothing in the verifier answers the requests, so no window moves. A
journey asserts on the returned requests.

The first `window-request` event in the ledger is the verifier's own test move.
It names the observer's window and never the app's. A run starts the observer
when it switches to client decorations or lays out an install for `daily-start`
or `release-update`. Any other run writes no `window-request` events.

### Stand-in Voyager

Without `--claude`, the app's `claude` is the verifier binary, which runs as the
stand-in Voyager in `src/agent.rs`.
[The chat recipe](../../.agents/skills/verify/features/chat.md) describes what it
answers.

### Codex stand-in

`voyager-verification codex-selftest` proves that the environment can run the
real Codex program with no account and no network. `voyager-verification --help`
describes it. Run it against the installed Codex package:

```sh
package=$(dirname "$(dirname "$(readlink -f "$(command -v codex)")")")
tests/native/target/debug/voyager-verification codex-selftest --codex "$package" \
  --codex-sha256 "$(sha256sum "$package/bin/codex" | cut -d' ' -f1)" \
  --evidence "$run_parent/codex"
```

A journey answers the stand-in model. With `stream`, the journey adds each
`delta` and calls `finish` when a state it observed says so. No timer drives the
stand-in.

Limits. The proof was run on Codex 0.167.0 on one machine. The stand-in fakes the
model's words, timing and tool calls. It cannot show how a real model follows a
rule, real latency or the ChatGPT sign-in. Which client gets an approval request
when Codex's own screen is attached with `--remote`, and whether Core then sees a
blocked status, are not shown.

Each `agent-switch` case quits and relaunches the app, because the app switches
Voyager's agent only at its next start.

### Claude stand-in

`voyager-verification claude-selftest` proves that the environment can run the
real Claude Code with no account and no network. `voyager-verification --help`
describes it. Run it against the installed Claude Code package:

```sh
package=$(dirname "$(dirname "$(readlink -f "$(command -v claude)")")")
tests/native/target/debug/voyager-verification claude-selftest --claude "$package" \
  --claude-sha256 "$(sha256sum "$package/bin/claude.exe" | cut -d' ' -f1)" \
  --evidence "$run_parent/claude"
```

The request shapes the self-test expects come from a recorded run of Claude Code
2.1.322. A request that offers the `Bash` tool is the main conversation, and any
other request gets a side reply.

`run --claude PACKAGE_FOLDER --claude-sha256 HASH` starts the real Claude Code as
Voyager for the `claude-voyager` journey. Claude Code 2.1.322 starts a fresh
setup in auto mode. The app always resumes Voyager's one conversation, so one run
cannot hold both auto mode and default mode. The installed-default case runs alone
on the plain home, and a run of the `in-default-mode` cases writes default mode
into the home.

A default-mode run also writes `"hasSeenAutoDefaultNudge": true` into
`.claude.json`. Without it, Claude's offer to make auto mode the default opens in
Voyager's terminal at the first start, and Voyager waits on it. This was read from
the installed package's code and seen in a run, not taken from documentation. The
fixture starts as a person in default mode who has already answered that offer,
the person the allow rule is for. In that mode the cases show what the app's allow
rule changes and say nothing about auto mode.

When the compound case leaves a permission prompt open, the substituted-command
case relaunches the app. It checks that the prompt on screen names its own file,
so a prompt left from the compound case cannot pass it.

Limits. The proof was run on Claude Code 2.1.322 on one machine. The stand-in
fakes the model's words, timing and tool calls. It cannot show how a real model
chooses a command, real latency or a sign-in. A case reads the permission prompt
by its words, so a later Claude Code that words its prompt differently fails the
compound case until the words in `src/journey/claude_voyager.rs` change.

### Core reply relay

`run --core-delay METHOD=MS[,METHOD=MS]` holds Core's replies to the named
methods, so a journey can prove what the app does while Core is slow. In the
same list, `watch:METHOD` records a method's requests and replies without
holding them, and `arm` puts the relay in the path with nothing held, for the
armed faults below. Only an armed fault drops or stalls a request. The relay
forwards every other request at once, so Core does the work on time and only
the app's knowledge of it is late.

A zero delay still puts the relay in the path, so zero measures the relay and
not its absence. `Journey::core_delay` in `src/journey.rs` declares the delay
that `slow-save`, `outcomes`, `slow-list`, `home-create`, `socket-dock` and
`avatar-drag` run under, and `--core-delay` replaces it. Any other journey run
without `--core-delay` has no relay. The driver's own
Core requests go to the socket directly and are never held, so an observation
sees the true state while the app sees the delayed one.

A watch proves that every request sent so far has its reply. It cannot see a
request the app has not sent yet.

#### Armed faults

`Fault` in `src/core_relay.rs` defines the faults that `System::arm_core` arms,
and the tests in `src/core_relay.rs` hold the ledger audit's rules.

The audit fails a release more than 1000 ms past its due time. In 40 runs of
`slow-save` and `outcomes` a release was at most 3 ms late on a quiet machine
and at most 8 ms late under 18 busy loops. In 7 runs of `quit-restore` beside
heavy builds it was at most 119 ms late.

The audit does not catch a relay that overruns its delay by less than 1000 ms,
or a reply lost in the last 1000 ms of a relay's life. Only the journeys' own
checks catch a `released` line written without the reply. `slow-save` picks its
save by `method` and `releasedAtMs`, and `outcomes` finds its line by arm id
through `System::arm_spent`. No journey fails when either filter is removed, so
both filters are unproved.

The driver refuses a method that Core does not offer when it first binds Core.
That is before the app launches when the run seeds Core documents, and after the
app starts otherwise.

The app refuses a new Core request as busy once `PENDING_LIMIT` in
`app/src/core_pending.rs` is reached, so a long delay on a busy method can make
the app refuse. That is the app's behavior and what the delay is for.

Observed on one machine, `--core-delay doc.set=2000` stretched the `workspace`
journey from about 24 s to between 70 s and 100 s, and three of five runs
passed. A journey that holds a method this long measures the app's tolerance for
the delay, and a failure under it is the journey's finding about the app, not a
defect of the relay.

`.agents/skills/verify/features/slow-save.md` and `slow-list.md` describe those
journeys' cases. In `slow-save`, the round trip of `inspect` includes starting
the `voyager` command and its socket connection.

`home-create` arms one 1500 ms hold on `terminal.attach` and then clicks Home.
The owner waits for that attach, so a create sent from Voyager's terminal during
the hold is applied before the canvas's own read after the attach.
`created-right-after-a-home-click-is-drawn` holds nothing. The first
milliseconds, where the create lands while Home is still being prepared, are
covered by `created-while-preparing-is-drawn`, which holds the attach.

### Audio

Run `audio-selftest` at the head of any change under `src/audio/`. CI does not
run it.

**Host tools.** On Fedora the packages are `pipewire`, `wireplumber`,
`pipewire-pulseaudio`, `pipewire-alsa`, `pipewire-utils`, `pulseaudio-utils` and
`alsa-utils`. `espeak-ng`, `edge-tts` and `ffmpeg` are needed only to regenerate
the speech files.

**The stack.** The sandbox has no `/dev/snd`, so the private audio server has no
hardware. A `Source/Virtual` node was tried first and recorded silence, so the
source is a remap.

**Speech.** `src/audio/speech.rs` is the one list of speech that can be fed, and
only that module can build one, so no personal recording can enter a run or its
evidence. `fixtures/speech/` holds ten WAVs. `open-the-roadmap` and
`rename-the-fleet` are espeak-ng 1.51.1, resampled with ffmpeg by the commands
below. `rename-this-fleet-to-harbor` and `dock-on-this-fleet` are Edge text to
speech, and their commands are in The voice journey. `yeah`, `stop` and
`what-about-the-tests` are Edge text to speech, and their commands are in
Talking over a reply. `hello-how-are-you`, `hey-im-here` and
`open-the-roadmap-then-dock` have no recorded source.

```sh
espeak-ng -v en-us -s 150 -w a.wav "Open the roadmap."
ffmpeg -i a.wav -ar 48000 -ac 1 -sample_fmt s16 -map_metadata -1 -fflags +bitexact -flags:a +bitexact open-the-roadmap.wav
espeak-ng -v en-us+f3 -s 140 -w b.wav "Rename this fleet to review."
ffmpeg -i b.wav -ar 48000 -ac 1 -sample_fmt s16 -map_metadata -1 -fflags +bitexact -flags:a +bitexact rename-the-fleet.wav
```

**Blame.** Once the verifier's own canary exchange holds, an unmet expectation
of the app's exchange is the app's. The server's stream list tells a program
that never recorded from one that recorded the wrong sound.

**Judging.** On one run, `score` gave the same phrase 1.000, the same phrase at
0.3 of the gain 0.981, the other phrase 0.657, noise only 0.091 and digital
silence 0.000. `MATCH` at 0.8 sits between the same phrase and other sound, and
the other phrase is nearest to it. These scores come from synthetic speech only,
two phrases from one synthesizer. Measure them again before a recording of a
person is ever judged, because a real voice, microphone or room may need a
different threshold.

Limits. The proof is of PipeWire 1.4.10 and WirePlumber 0.5.13 on one machine.
Only Pulse and ALSA clients are shown to work. A program that lists input
devices and skips a source with no hardware has not been tried.

### The voice journey

The `--voice-engine` folder is the one [Set up local voice](../../README.md#set-up-local-voice) makes. The sandbox has no graphics device, so the engine runs on the CPU.

Every voice case starts from a quiet app. `voice::turn_on` and `voice::turn_off` wait for any owed or playing reply to settle around their click, and each feed with the microphone open first runs `voice::await_floor`.

| Case | What it shows |
| --- | --- |
| `engine-ready` (setup) | The control reads Start voice once the engine has loaded and warmed up, and the engine holds memory while idle. |
| `no-capture-without-click` | No recorder is on the microphone while nobody clicks. This is the control case. |
| `voyager-is-bound` (setup) | The app's binding file, `voyager.json` in the profile, names the live terminal of the Voyager the app started at launch. |
| `auto-on-speakers-keeps-the-microphone-paused` | With Auto and the fixture's `speaker` sink, which reports no headphones, "What about the tests?" fed during a reply neither cuts it nor becomes a turn. The reply plays both its pieces once. The control reads Busy, never Listening while speaking. |
| `turn-waits-for-the-sentence` | A request whose longest pause, counted in 20 ms frames, is 1.3 to 1.45 s, under the 2.5 s end-of-turn silence, is one turn. |
| `start-thump-is-not-speech` | A 0.2 s, 120 Hz thump as the microphone opens, then a sentence, is one turn that holds the whole sentence. |
| `connecting-then-listening` | A click shows Connecting, then Listening, at least 0.28 s after the microphone opens. |
| `silence-keeps-voice-on` | Through 12 s of silence the control reads Listening and no turn is marked. |
| `click-turns-voice-off` | A click while listening shows Start voice and closes the microphone. Speech fed afterwards is never heard. |
| `room-sound-is-never-a-turn` | Five minutes of room sound with no speech in it gives no turn and sends nothing. |
| `request-in-room-sound-is-sent` | A request among the soft fan and typing is one turn, sent once. The case checks the gate, not hearing. `requests-are-written-down` checks hearing in quiet. |
| `quiet-voice-is-a-turn` | "Dock on this fleet." at 0.15 and 0.06 of its level over room tone, and at 0.15 over each fan, is one turn each time, sent once. |
| `rename-is-heard` | The words heard equal the words spoken, listening resumes without a click, and a click off closes the microphone. |
| `small-talk-is-sent-to-voyager-and-says-sent` | The verifier plants a 28.88 s tone as the kept "Sent." clip, the length of the longest run-on clip a journey kept, and the app renders the clip again before the first turn. "Hello, how are you?" then reaches the stand-in as `[spoken] Hello, how are you?`, and the speaker plays Sent. |
| `request-says-sent-after-it-is-sent` | The app's one acknowledgement is the key `sent`, it starts after the `sent` mark, and the speaker plays Sent. |
| `words-reach-voyager` | The stand-in receives `[spoken] Dock on this fleet.` exactly. No engine log, trace or scrollback holds an audio payload. |
| `reply-is-spoken` | The stand-in's whole final message is spoken, as the engine's own hearing judges it. A fresh render is not the judge, because the engine renders one sentence differently each time. |
| `typed-reply-is-silent` | No typed reply is spoken, and exactly one reply is spoken for the one spoken prompt. |
| `long-reply-is-clear` | The 117-word reply to "Open the roadmap." is heard back with at most a tenth of its words wrong. That bound is a target, not a measurement. A mishearing that skips the long reply ends the case inconclusive. |
| `long-sentence-splits-at-a-comma` | A 36-word sentence with commas is spoken as two pieces, split at its last comma within 25 words. |
| `long-sentence-is-cut-at-the-limit` | A 31-word sentence with no comma is spoken as its first 25 words and then the rest. |
| `long-reply-waits-only-for-rendering` | The long reply plays through one speaker stream. Each pause over 150 ms is speech, at most 700 ms, or a wait for a `piece-rendered` mark. The 700 ms is the engine's longest pause between joined clips, 660 ms over 12 replies, plus about 40 ms for the player. |
| `numbers-are-spoken-as-words` | The reply's numbers are spoken as words, and no digit reaches the engine. |
| `two-turns-with-echo` | With the speaker looped into the microphone at 20 ms, two requests are two turns and each reply is spoken. Neither the acknowledgement nor the reply becomes a turn. |
| `click-off-lets-the-reply-finish` | A click as the reply starts closes the microphone at once, and the reply plays to its end. |
| `click-off-keeps-the-microphone-closed` | After that click, no `capture-open` comes until the next click. |
| `acknowledgement-is-prompt` | Ten turns each of three requests play Sent. alone after the `sent` mark, with a median first sound under 2,100 ms. That bound is the fixture's CPU-engine bound, not a measurement and not what a person hears. Every kept clip must open quiet. The verifier can't tell a clip the trim cut from one the engine rendered loud. |
| `refusal-is-in-the-chat` | With the binding pointed at a removed terminal, the app says "Voyager isn't running.", sends nothing and never says Sent. The chat draws a `Not sent` line. |
| `requests-are-written-down` | 40 committed Edge requests have a word error rate of at most 5%, a target to measure. This set scored 0.9% in a CPU sweep, and 47 real recordings scored 3.9%. |
| `a-reply-is-spoken-and-noted-in-the-chat-while-voyager-is-never-shown` | With Voyager placed nowhere, the reply to a spoken request is spoken and noted in the chat. |

This table is not the full list. `voyager-verification journeys` prints every case.

The speech was made with Edge text to speech, because the engine must hear it exactly. The two phrases and the commands that made them:

```sh
edge-tts --voice en-GB-SoniaNeural --text "Rename this fleet to Harbor." --write-media a.mp3
ffmpeg -i a.mp3 -ar 48000 -ac 1 -sample_fmt s16 -map_metadata -1 -fflags +bitexact -flags:a +bitexact rename-this-fleet-to-harbor.wav
edge-tts --voice en-GB-SoniaNeural --text "Dock on this fleet." --write-media b.mp3
ffmpeg -i b.mp3 -ar 48000 -ac 1 -sample_fmt s16 -map_metadata -1 -fflags +bitexact -flags:a +bitexact dock-on-this-fleet.wav
```

The room sound in `src/audio/room.rs` is synthetic stand-ins for the kinds of sound a room makes, not measurements of a real room.

`tests/native/fixtures/hearing/` renders its three speech sets with `make.sh WORK_FOLDER`, `make-long.sh ENGINE_FOLDER WORK_FOLDER` and `make-runon.sh ENGINE_FOLDER WORK_FOLDER`.

`a-paused-request-reaches-voyager-as-two-messages-in-order` feeds two requests 2.8 s apart (`RESUMED_PAUSE_MS`), and they reach Voyager as two messages in order. The 2.8 s gap starts the second part about 0.3 s into the time the first turn is heard and sent, which lasted 598 ms in one CPU run. The journey runs with Auto on speakers, where speech said during Sent. is lost, so a later start would test that loss and not the kept speech.

`an-unheard-piece-is-marked-and-the-rest-arrives` freezes the engine with SIGSTOP while the second piece is heard. It resumes the engine once the app marks the piece, or after 75 s. `src/audio/engine.rs` admits only the sandbox's own engine, and it never signals or reads a host process.

`engine-memory-stays-flat-across-requests` sends 60 hearing requests straight to the engine, and the last 20 must add less than 43 MB. 43 MB is the ratio midpoint of a head run's 8 MB and the 229 MB of a run without `--cache-ram 0`.

The patches below are in `tests/native/controls/`. A control stops at its first failing case, so case order matters. The Sent. cases run right after `voyager-is-bound`, and `auto-on-speakers-keeps-the-microphone-paused` runs next, so each control fails its own case first.

- `voice-turn.patch` ends a turn after 0.6 s of quiet and fails `turn-waits-for-the-sentence`.
- `voice-handoff.patch` sends the words without the spoken marker and fails `small-talk-is-sent-to-voyager-and-says-sent` with "previous reply still playing after 60 s".
- `voice-speak.patch` speaks typed turns too. Run it with `reply-is-spoken` and `typed-reply-is-silent` picked. It fails `typed-reply-is-silent`.
- `voice-first-paragraph.patch` speaks only the reply's first line. Run it with `reply-is-spoken` picked, and it should fail that case. In a whole run, the shorter reply can end before `auto-on-speakers-keeps-the-microphone-paused` finishes its feed, which ends that case inconclusive. Both outcomes are predictions until the control runs.
- `voice-hearing.patch` puts back the old hearing instruction and fails `requests-are-written-down`.
- `voice-reply-marker.patch` leaves the `[vy]` marker in replies. Speech never reads a bracketed word aloud, so the spoken pieces don't change. It should fail first at `refusal-is-in-the-chat`, on `no chat line carries the reply marker`. This is a prediction until the control runs.
- `voice-room.patch` turns the speech detector off and fails `room-sound-is-never-a-turn`.
- `voice-quiet.patch` puts the old speech-band onset in front of the detector and fails `quiet-voice-is-a-turn`.
- `voice-floor-wait.patch` holds every reply that starts "Docked on this fleet" for 100 s. The stand-in gives that reply to the first spoken request, so `small-talk-is-sent-to-voyager-and-says-sent` fails with "previous reply still playing after 60 s" and feeds nothing after it. This is a prediction until the control runs.
- `voice-click-cuts.patch` cuts the reply's audio at a click and fails `click-off-lets-the-reply-finish`.
- `voice-mic-reopens.patch` opens the microphone after a reply without checking the switch and fails `click-off-keeps-the-microphone-closed`.
- `voice-sentences.patch` speaks the whole reply as one piece. It fails first at `auto-on-speakers-keeps-the-microphone-paused`. Picked to `long-reply-is-clear`, it fails that case too.
- `voice-comma.patch` never splits a long sentence at a comma and fails `long-sentence-splits-at-a-comma`.
- `voice-limit.patch` leaves a long sentence with no comma whole and fails `long-sentence-is-cut-at-the-limit`.
- `voice-numbers.patch` keeps the digits and fails `numbers-are-spoken-as-words`.
- `voice-streams.patch` opens a speaker stream for each piece and fails `long-reply-waits-only-for-rendering`.
- `voice-hearing-cap.patch` puts back the flat 120-token allowance, so a 60 s piece of `a-run-on-request-past-sixty-seconds-is-written-down-whole` is cut off partway through.
- `voice-hearing-backlog.patch` drops the frames kept while a turn is heard and sent and fails `a-paused-request-reaches-voyager-as-two-messages-in-order`.
- `voice-escape.patch` makes a Claude Voyager's interrupt press nothing and fails `a-rest-while-voyager-works-stops-it-and-gets-one-reply`.
- `voice-escape-read.patch` removes the read that refuses to stop a turn while Voyager waits for a permission and fails `the-escape-read-catches-a-voyager-that-turned-blocked`.
- `voice-queued-credit.patch` gives a queued spoken request's credit to a typed turn and fails `a-rest-queued-behind-a-turn-escape-did-not-stop-gets-both-replies`.
- `voice-ack-drop.patch` marks the Sent. clip without playing it and fails `small-talk-is-sent-to-voyager-and-says-sent`.
- `voice-sent-first.patch` plays the Sent. clip before the send and fails `request-says-sent-after-it-is-sent`.
- `voice-sent-on-refusal.patch` plays the Sent. clip on a refused send and fails `refusal-is-in-the-chat`.
- `voice-kept-clip.patch` drops the length check on a kept clip and fails `small-talk-is-sent-to-voyager-and-says-sent`.
- `voice-trim-late.patch` trims a kept clip from 145 ms after its first sound and fails `acknowledgement-is-prompt`.
- `voice-talk-over-auto.patch` reads Auto as headphones and fails `auto-on-speakers-keeps-the-microphone-paused`.

A case that checks what the chat gained can't see a stray line that scrolled out of view above the new lines. The journey does not cover a stalled engine. Voyager is the verifier's stand-in `claude` in `src/agent.rs`.

### Talking over a reply

| Case | What it shows |
| --- | --- |
| `engine-ready` (setup) | As in `voice`. |
| `voyager-is-bound` (setup) | As in `voice`. |
| `wave-is-green-while-a-reply-plays` | While the reply plays, the control reads Listening while speaking at least once and never Busy, and the app records the microphone. This is the control case. |
| `a-cut-reply-stays-stopped-with-the-rest-in-the-chat` | "Stop." fed during the 117-word reply cuts it. The speaker goes quiet for 1 s, no piece plays again, and the chat holds the whole reply. The case runs right after the wave case, so each cut control fails its own case first. |
| `a-backchannel-cuts-the-reply-and-is-sent-as-a-new-turn` | "Yeah." fed during the reply cuts it and is sent once. The times to 1 s of quiet and to `speech-cut` are recorded. |
| `words-over-a-reply-reach-voyager-as-a-new-turn` | "What about the tests?" fed during the reply reaches the stand-in as one more `[spoken]` line, with no `[cut off]` prompt. |
| `speech-during-the-acknowledgement-cuts-it-and-gets-both-replies` | Speech fed during Sent. stops the clip. Both requests reach the stand-in as two `[spoken]` messages in order, and both replies are spoken. |

The patches below are in `tests/native/controls/`.

- `voice-talk-over.patch` reads `on` as Auto and fails `wave-is-green-while-a-reply-plays`.
- `voice-no-cut.patch` leaves a reply playing under speech and fails `a-cut-reply-stays-stopped-with-the-rest-in-the-chat`.
- `voice-cut-unsent.patch` sends nothing for words heard right after a cut and fails `a-backchannel-cuts-the-reply-and-is-sent-as-a-new-turn`.
- `voice-cut-off.patch` sends those words with a `[cut off]` mark and fails `words-over-a-reply-reach-voyager-as-a-new-turn`.
- `voice-ack-listens.patch` doesn't keep the microphone open while Sent. plays and fails `speech-during-the-acknowledgement-cuts-it-and-gets-both-replies`.

The three clips were made with Edge text to speech, as the other Edge phrases were. "Yeah." is padded with quiet to 1.2 s, because every committed phrase is longer than 1 s:

```sh
edge-tts --voice en-GB-SoniaNeural --text "Yeah." --write-media a.mp3
ffmpeg -i a.mp3 -af apad=whole_dur=1.2 -ar 48000 -ac 1 -sample_fmt s16 -map_metadata -1 -fflags +bitexact -flags:a +bitexact yeah.wav
edge-tts --voice en-GB-SoniaNeural --text "Stop." --write-media b.mp3
ffmpeg -i b.mp3 -ar 48000 -ac 1 -sample_fmt s16 -map_metadata -1 -fflags +bitexact -flags:a +bitexact stop.wav
edge-tts --voice en-GB-SoniaNeural --text "What about the tests?" --write-media c.mp3
ffmpeg -i c.mp3 -ar 48000 -ac 1 -sample_fmt s16 -map_metadata -1 -fflags +bitexact -flags:a +bitexact what-about-the-tests.wav
```

The journey shows On with a microphone that hears only the fed speech. It does not show
headphones that the system labels, a loudspeaker that the microphone hears, a real voice
or a room.

### Daily start

The run's `.bashrc` makes the profile's first shell print a rising count. The count comes from the shell, because the fixture's Core client has no input operation and an app started by `voyager start` writes no inspection. Each case from `second-start-focuses` to `failed-build-returns` requires the count to rise by at least two, so the program kept running, not only its pid.

The candidate is build A and carries every app-behaviour verdict. The second binary is build B, a distinct binary for the switch mechanics only.

| Case | What it shows |
| --- | --- |
| `starts-installed-build` (setup) | `voyager start` launches the installed build and nothing else, with a live program in the first Vessel. `current` names A. |
| `second-start-focuses` | While A runs, a second `voyager start` launches nothing and asks the window manager to activate A's window. |
| `update-and-restart-keeps-programs` | After `voyager update --from` and a quit, `voyager start` runs B, and the first Vessel runs the same program with the same pid. |
| `rollback-runs-the-previous-build` | `voyager rollback` and then `voyager start` run A, and the programs keep their pids. |
| `failed-build-returns` | A start of the stand-in falls back to A and prints the stand-in's log. `previous` still names B, and Core's terminals and the layout document don't change before A is ready. |
| `starts-with-core-only-where-the-installer-put-it` | With Core only at `~/.local/bin/herdr-core` and `PATH=/usr/bin:/bin`, `voyager start` connects the app to that copy. |

`failed-build-returns` runs while A is current, after the update cases, and only `starts-with-core-only-where-the-installer-put-it` runs after it. Each plant in `tests/native/controls/` fails one case:

- `daily-start.patch` treats every exit before ready as a failure, so `failed-build-returns` fails.
- `daily-start-core.patch` starts the app with the caller's environment and no Core lookup, so `starts-with-core-only-where-the-installer-put-it` fails on the app's Core connection.
- `daily-start-installed.patch` launches the build `previous` names, which a first start lacks.
- `daily-start-update.patch` clears `next` without moving `current`.
- `daily-start-focus.patch` answers a raise without activating the window. It fails `second-start-focuses` with any distinct B.
- `daily-start-rollback.patch` leaves `previous` alone when a failed start falls back, so `failed-build-returns` fails on `previous`. No plant reaches A's rollback, because `rollback-runs-the-previous-build` runs `voyager rollback` from B.
- `daily-start-counter.patch` kills every Core terminal when the app quits, so `update-and-restart-keeps-programs` fails on the counter and the same pid.

### Release update

Build the pair from one commit:

```sh
VOYAGER_RELEASE=1 cargo build --release --locked -p voyager-desktop -p voyager-app --bin voyager-shell --bin voyager
mkdir -p "$pair/release" && cp target/release/voyager-shell target/release/voyager "$pair/release/"
sed -i '0,/^version = ".*"/s//version = "0.1.1"/' app/Cargo.toml contract/Cargo.toml desktop/Cargo.toml
cargo build --release -p voyager-desktop -p voyager-app --bin voyager-shell --bin voyager
mkdir -p "$pair/source" && cp target/release/voyager-shell target/release/voyager "$pair/source/"
git checkout app/Cargo.toml contract/Cargo.toml desktop/Cargo.toml Cargo.lock
```

The sandbox has no network but loopback, so no build in the run can reach the real releases address. The run launches the candidate itself, because the run clicks the card and an app started by `voyager start` writes no inspection.

| Case | What it shows |
| --- | --- |
| `offers-restart` (setup) | The release build stages the second build as `next`, leaves `current` on itself and shows the card with Restart and Later. The program keeps its pid and keeps counting. |
| `card-clears-the-avatar` | The card and the avatar are drawn apart at each size and avatar place the case tries. At 600x600 there is no room, so the card sits at the top-right corner over the avatar, and at least 90% of the covered avatar pixels fall between the card's background and text colours. |
| `bad-checksum-changes-nothing` | A `latest.json` with the wrong sha256 makes `voyager update` exit 1 and say the download is damaged. Nothing changes. |
| `failed-download-changes-nothing` | A missing archive makes `voyager update` exit 1 and say the download failed. Nothing changes. |
| `restart-runs-the-newer-build` | A click on Restart runs `voyager start` once, which launches the second build. The same Voyage is selected and the program keeps its pid. |
| `source-build-stages-nothing` | The source build's `voyager update` exits 1 with the source-build refusal. 25 s after a relaunch it shows no card, and the run's loopback listener has received no request. `voyager update --from` still stages a folder. |

The patches below are in `tests/native/controls/`. Apply `release-update-refusal.patch` and `release-update-source.patch` to the second build only. Without the refusal, a source build reads the default GitHub address, which the sandbox can't reach, so the journey alone can't show that it sends no request. The unit test `a_source_build_refuses_update_and_asks_a_serving_stand_in_nothing` in `app/src/release_tests.rs` shows it.

- `release-update.patch` makes Restart's relaunch do nothing and fails `restart-runs-the-newer-build`.
- `release-update-checksum.patch` skips the sha256 comparison and fails `bad-checksum-changes-nothing`.
- `release-update-refusal.patch` removes the source build's refusal and fails `source-build-stages-nothing` on the refusal line.
- `release-update-source.patch` treats every build as a release build and fails `source-build-stages-nothing`.
- `release-update-card.patch` makes the card ignore the avatar and fails `card-clears-the-avatar`.
- `release-update-card-drag.patch` makes the avatar record its rectangle during a drag and fails `card-clears-the-avatar`.
- `release-update-card-order.patch` draws the fallback card under the avatar and fails `card-clears-the-avatar`.

A `--video on` recording is a demo, not evidence. The checks, captures and action log are the result.

### Negative controls

Each journey has a control patch in `tests/native/controls/`. A candidate built
with the patch must fail the journey's control case.

To run a control, use a checkout that you can discard:

1. Apply the patch with `git apply tests/native/controls/terminal-scrolling.patch`.
   A patch that changes a canvas script changes its compiled `.js` file too,
   so no generation step is needed.
2. Build the candidate with the release command in Build and inspect below.
3. Run the journey against that candidate with a new evidence directory.
4. Confirm that the run exits 1 and that `firstFailingCheck.check` in
   `checks.json` is the control case. A failed case skips every case after it.
5. Revert the patch with `git apply -R` and build again before any other run.

The `agent-split` control ends `inconclusive` by design and exits 2. The
control holds when `checks.json` shows `create-vessel-splits-beside` failed
and blamed on the product.

The extra controls below name their case and expectation only here. Each patch
is `tests/native/controls/<patch>.patch`.

| Patch | Journey | Case that must fail | Expectation that fails |
| --- | --- | --- | --- |
| `voice-queued-credit` | `voice` | `a-rest-queued-behind-a-turn-escape-did-not-stop-gets-both-replies` | |
| `codex-voyager-voice` | `codex-voyager` | `chat-message-steers-the-running-turn`, or picked alone, `spoken-words-reach-the-codex-voyager-and-its-reply-is-spoken` | |
| `codex-voyager-dock` | `codex-voyager` | `dock-note-reaches-the-next-turn` | |
| `layouts-load` | `arrangement` | `layout-save-load-then-home` | `after Load Focus the Fleet's tree is the saved tree` |
| `chat-follow` | `chat` | `scroll-and-follow` | |
| `rests-where-put` | `workspace` | `rests-where-put` | `a drop on the empty Fleet tab bar left the avatar docked on the Vessel, at the same bounds and pixels` |
| `folder-at-once` | `workspace` | `new-vessel-shows-folder-at-once` | `no header or footer says unavailable while the new Vessel opens` |
| `views-leave-avatar-put` | `workspace` | `views-leave-avatar-put` | `switching Fleet, opening Home and switching Voyage left the dock on the Vessel` |
| `views-leave-avatar-put-parked` | `workspace` | `views-leave-avatar-put` | `while the second Fleet is shown, the avatar is drawn at the parked size with its centre inside the status row` |
| `core-events-unreported-idle` | `core-events` | `silent-program-is-unknown` | `the Agents row of an agent that never reported shows no status word` |
| `core-events-reported-decays` | `core-events` | `report-stays-until-replaced` | `the row keeps showing Working for 3 s while the agent stays silent` |
| `settings-last-good` | `settings` | `a-broken-hand-edit-shows-its-error-and-keeps-the-last-good` | `Claude stays marked as chosen` |
| `restart-waits` | `settings` | `restart-waits-for-the-turn` | `the dialog said the restart waits and offered Cancel restart` and `Voyager finished that turn before its terminal ended` |
| `restart-only-voyager` | `settings` | `restart-stops-only-voyager-and-starts-the-chosen-agent` | `the Terminal Vessel started before the restart still runs its own program` |
| `restart-resumes` | `settings` | `restart-on-the-same-agent-resumes-the-same-conversation` | `the same conversation is kept and the new screen resumes it` |
| `settings-broken-start` | `settings` | `a-file-broken-before-the-next-start-starts-the-last-good-agent` | `Voyager starts on Claude, the last good choice, under the new Core, where the defaults give Codex` |
| `settings-bad-entry-start` | `settings` | `a-voyager-entry-that-cannot-start-says-why-in-plain-words` | `the status line on screen says Voyager didn't start, gives the entry's reason and says what to do` and `the status line holds no Debug text` |
| `agent-resize` | `agent-split` | `agent-resize-refused` | |
| `agent-plain` | `agent-split` | `agent-starts-plain` | `the saved agent's launch is exactly codex` |
| `agent-person-plain` | `agent-split` | `person-keeps-table-default` | Only the two `with a Codex entry that names no permissions` expectations |
| `agent-keeps-maximize-clears` | `agent-split` | `agent-split-keeps-maximize` | |
| `agent-voyager-keeps` | `agent-split` | `voyager-split-clears-maximize` | |
| `agent-keep-hides-piece` | `agent-split` | `new-piece-shows-after-unmaximize` | |
| `socket-dock-home` | `socket-dock` | `dock-home-keeps-keyboard` | `the canvas focus stayed on the Home Vessel the user had clicked` |
| `tool-call-round-trip` | `socket-dock` | `tool-call-round-trip` | `each counted voyager status and voyager do call made one connection, wrote one request line and read one reply line on the Vessel socket` |
| `tool-call-round-trip-slow` | `socket-dock` | `tool-call-round-trip` | `19 in 20 voyager status calls and 19 in 20 voyager do calls finished in under 50 ms` |
| `dock-with-no-chosen-behaviour-adds-no-model-work` | `socket-dock` | `dock-with-no-chosen-behaviour-adds-no-model-work` | `Voyager's terminal heard no new line in the 2 s after the docks` |
| `avatar-click-home` | `socket-dock` | `avatar-click-at-home-opens-home` | `a click on the avatar at home showed the Home view` |
| `avatar-click-wait` | `socket-dock` | `avatar-click-while-docking-home-is-held` | `the click made while the dock waited was kept and opened the Home view once the reply landed` |
| `dock-home-view` | `socket-dock` | `dock-home-keeps-keyboard` | `a dock home from the Fleet view left the view where it was` |
| `avatar-click-away` | `socket-dock` | `avatar-click-away-changes-nothing` | `a click on the avatar docked away from home sent no request for the window` |
| `avatar-click-parked` | `socket-dock` | `avatar-click-parked-returns-to-dock` | `a click on the parked avatar showed the docked shell's Fleet with the shell drawn` |
| `avatar-click-portal` | `portals` | `portal-stays-in-its-voyage` | `a click on the parked avatar changed nothing, the new Voyage stayed selected and the Portal was not drawn` |
| `avatar-click-portal` | `portals` | `avatar-click-beside-hidden-portals-changes-nothing`, run alone | `after a click on the avatar the column stayed hidden and the Portal was not drawn` |
| `vessel-socket-arranged-only` | `portals` | `closed-portal-keeps-the-voyager-command` | `voyager status from the closed Portal's shell exits 0` |
| `avatar-home-prepare` | `home-create` | `created-during-avatar-home-click-is-drawn` | `a click on the avatar that the app accepted and drew, with the app prepared before it, opened the Home Vessels through terminal.attach` |
| `home-notice-dropped` | `home-create` | `created-right-after-a-home-click-is-drawn` | `the Vessel created right after a click on Home from a Fleet view is drawn with its terminal` |
| `home-terminal-every-load` | `home-create` | `a-fresh-profile-starts-home-with-one-plain-terminal` | `a fresh profile's Home Fleet holds exactly one terminal Vessel` |
| `voyager-home-portal` | `quit-restore` | `voyager-starts-at-launch` | `the saved Voyager Vessel holds that terminal and has no placement in any Fleet or Portal` |
| `voyager-portal-drop-rebinds` | `quit-restore` | `a-live-voyager-is-kept-through-the-home-portal-removal` | `the same Voyager program runs: same terminal, same process and same launch line` |
| `agent-switch-late-capture` | `agent-switch` | `codex-to-claude-points-at-codexs-rollout` | `Claude's first message is the approved text and names that rollout` |
| `agent-switch-not-found` | `agent-switch` | `a-missing-transcript-is-said-not-hidden` | `the status line on screen says Voyager is on Claude but Codex's transcript was not found, and where it looked` |
| `agent-switch-repeats` | `agent-switch` | `the-handoff-is-sent-once` | `the saved record held no handoff once the first start was confirmed` |
| `agent-switch-notice-fades` | `agent-switch` | `a-missing-transcript-is-said-not-hidden` | `the status line on screen says Voyager is on Claude but Codex's transcript was not found, and where it looked` |

The rows for `avatar-click-wait`, `dock-home-view`, `avatar-click-away`,
`avatar-click-parked`, `avatar-click-portal` and `home-notice-dropped` are
predictions until each control runs.

`dock-home-keeps-keyboard` does not fail with `avatar-home-prepare`. No journey
control reaches the expectation that the not-found line is still there when the
canvas draws the rename. The canvas test `a start-up notice stays through replies
that carry no message until the person next clicks or types` in
`desktop/canvas-test.cjs` holds it, and `agent-switch-notice-fades` breaks it too.

Five `settings` cases need `--codex` and `--codex-sha256`. Four check for it,
and the bad-entry case needs the broken-start case. `--codex` also writes a
`voyager` entry of kind `codex` into `launches.json`, so a full run adds
`--profile-fixture tests/native/fixtures/settings`, whose `settings.json` chooses
Claude. Without the Codex package, pick
`choosing-an-agent-writes-the-file-and-stops-nothing` and
`restart-waits-for-the-turn` with `--case`. Each broken-file case first checks
that the last good settings and the defaults name different agents, because an
app that forgot the last good would otherwise still pass.

`restart-waits-for-the-turn` sends a request with the words "crew" and
"working", because the Claude stand-in takes a slow turn only for both.
Otherwise it answers within milliseconds and the case cannot see the wait.
`SLOW_TURN` in `src/agent.rs` is 16 s, because
`a-rest-while-voyager-works-stops-it-and-gets-one-reply` needs the rest's Escape
to land inside the turn. Core replies to a send only after its 200 ms paste gap
and up to 5 s for the program to report working (Herdr Core's `PASTE_GAP` and
`started_window`). So the line can reach the stand-in up to 5.2 s before the app
traces `sent`. From `sent` to the Escape's outcome measured about 6.2 s, and the
rest's line reaches the stand-in about 0.2 s later, about 11.6 s in all. 16 s
leaves 4.4 s of margin. With 8 s the case failed once, when one send took
2.25 s, and `--core-delay terminal.send=2300` reproduces that failure.
`SLOW_TURN_ENDED` in `src/native/settle.rs` is the turn plus 4 s plus a 4 s
margin. The old 12 s watch left the same 4 s around the old 8 s turn, which
passed in every settings run. The case reads the stand-in's `heard` line from the ended terminal, so a
terminal that ends before the turn is over still fails it.

`typing-right-after-a-dock-reaches-the-vessel` sends its probe key 50 ms after
the harness first sees the dock, because the inspection frame carries no
timestamp. A probe sent more than 60 ms after that sight ends the run
inconclusive with the fixture blamed, so load can waste a run but never turn
the old build green. Keys typed while the drag is held go to the avatar, so
that Escape can cancel the drag. The 19 in 20 limit of `tool-call-round-trip`
is a share of recorded samples, not a wait, so it is not an `Owed`. No Vessel
type declares a dock behaviour yet, so
`dock-with-no-chosen-behaviour-adds-no-model-work` says nothing about a dock
whose behaviour the user chose.

`the-handoff-is-sent-once` runs right after
`codex-to-claude-points-at-codexs-rollout`, before any other switch. No restart
on the same agent delivers a waiting handoff, so a handoff that is never cleared
would first show at the next switch, and
`claude-to-codex-points-at-claudes-transcript` would fail instead. The
stand-in's transcript counts what it received, so a handoff delivered again by
any path shows there.

`--fault kill:SECONDS` and `--fault stop:SECONDS` are the controls for a
candidate that crashes or hangs, in every journey and after every relaunch.

### Frame probe

`run --probe frame` keeps `frames.jsonl` in the evidence folder and adds a
`frames` entry with `medianMs`, `p95Ms` and `maxMs` to `checks.json`. The
record is the observed prefix up to the end of the journey, not the process
lifetime.

- Build the candidate with `--features voyager-desktop/frame-profiler`.
  Without it the run is `inconclusive` and `firstFailingCheck.check` is
  `frame-probe`.
- A journey that starts the app a second time, such as `quit-restore`, records
  the first launch only.

`tests/native/controls/frame-stall.patch` plants a 50 ms sleep in the terminal
snapshot. Built with it, `terminal-scrolling --probe frame` reports `maxMs` and
`p95Ms` over 50 ms, and `terminal-input/typing-echo` fails on the expectation
`19 in 20 timed keys were echoed in under 60 ms`. The sleep raised the case's
`p50Ms` by about 50 ms, which shows that the case times the drawn echo.

### Build and inspect

From the selected checkout:

```sh
python3 desktop/prepare-sdk.py
CARGO_BUILD_JOBS=1 cargo build --manifest-path tests/native/Cargo.toml --locked --offline
tests/native/target/debug/voyager-verification check-lifecycle
```

The offline build does not establish fresh-machine installation. The parent
Cargo patch warnings concern unused SDK crates. Don't alter or remove the shared
SDK configuration to hide them.

Unit tests that need a folder take one from `Scratch` in `src/scratch.rs`,
named `vv-<label>-<pid>-<time>-<count>` in the temporary folder. Dropping it
removes the folder, and the first `Scratch` in a later test process removes the
folder of a killed test.

Build the release candidate with
`cargo build --release --locked -p voyager-desktop -p voyager-app --bin voyager-shell --bin voyager`,
then check and run it:

```sh
candidate="$PWD/target/release/voyager-shell"
expected=$(sha256sum "$candidate" | cut -d" " -f1)
core=$(sha256sum "${VOYAGER_VERIFY_HC:-$(command -v hc)}" | cut -d" " -f1)
tests/native/target/debug/voyager-verification doctor --binary "$candidate" --sha256 "$expected" --hc-sha256 "$core" --assets "$PWD/desktop/assets"
run_parent=$(mktemp -d /var/tmp/voyager-verification-XXXXXX)
tests/native/target/debug/voyager-verification run --journey terminal-scrolling --binary "$candidate" --sha256 "$expected" --hc-sha256 "$core" --assets "$PWD/desktop/assets" --evidence "$run_parent/scrolling"
```

For a retained candidate, take the expected hash from its reviewed build receipt
and the `hc` hash from the Core release you intend to test. A hash computed from
a file alone does not establish build provenance. Doctor needs `parec` and
`paplay` from `pulseaudio-utils` on the host.

### Hermetic runs

`run` and `doctor` start bubblewrap (`/usr/bin/bwrap`) with an empty
environment, and every process of the run lives in its namespaces. The host
needs bubblewrap and unprivileged user namespaces.

`Sandbox::command` in `src/sandbox.rs` binds every path a run can see. The
programs that a journey starts by name are these:

| Path in the sandbox | Source |
| --- | --- |
| `/voyager/bin/hc` | The hashed `hc`. It is the only `hc` on `PATH`. |
| `/voyager/bin/codex` | The verifier, as a stand-in agent that prints its arguments. |
| `/voyager/bin/claude` | Without `--claude`, the verifier, as the stand-in agent that [Stand-in Voyager](#stand-in-voyager) describes. With `--claude`, the package's `bin/claude.exe`. |
| `/voyager/bin/voyager` | The candidate's sibling `voyager` command, when its folder holds one, in every journey except `voyager-command`. Its hash is not pinned. |
| `/voyager/bin/hc-delay` | The verifier, as the Core reply relay. It does nothing unless `--core-delay` or the journey's declared delay names it. |
| `/voyager/codex` | The `--codex` package. Its entrypoint must match `--codex-sha256` when it opens. A `run` puts its `bin` folder on the app's `PATH` ahead of `/voyager/bin` and does not check the hash again. |
| `/voyager/claude` | The `--claude` package. Its entrypoint must match `--claude-sha256` when it opens and again after the run, and a changed package makes the run unavailable. |

The `ENVIRONMENT` table forces Mesa software rendering, because Xvfb would
otherwise load a host GPU driver's EGL library and crash, as the sandbox has no
GPU devices. The network namespace has loopback only and hides the host's
abstract sockets, the real X server's among them.

Pass `--assets` with the `desktop/assets` folder of the checkout that built a
candidate that reads its artwork from a folder. A candidate whose `--version`
reports `assets: embedded` needs none.

A crew session sets `VOYAGER_VERIFY_HC` to the real `hc`, because the first `hc`
on a crew's `PATH` is a stand-in. Compute `--hc-sha256` from the same path,
`${VOYAGER_VERIFY_HC:-$(command -v hc)}`.

Before Xvfb starts, a canary looks for the host session and writes
`containment.json`. `absent` means the path does not exist in the sandbox,
`replaced` means a different object is there, and `reached` means the sandbox
can see the host object, which makes the run inconclusive.

`terminal-input` ends `inconclusive` when the fixture home holds a shell
startup file, because the journey would then measure a line editor's startup
and not the app. Readline still reads the host's `/etc/inputrc`.

The sandbox does not virtualize the kernel, and `/usr` and `/etc` are the
host's. A different host package set can still change a result.

### One implementation and one result contract

Core owns terminals and processes. The verifier reads Core through existing-only
JSON-RPC on the run's dedicated socket. It never starts or reconnects a lost
Core, and it stops Core through the same API after checking Core's recorded
identity.

The verifier's input checks are not proof of an accessibility adapter or of
physical input latency.

#### Locating controls

`Native::click_at` and `Native::drag_between` take a point inside a named
control. `Terminal::click_cell` takes a column and a row and clicks the centre
of that cell through `click_at`. Each refuses a point outside that control or
under the avatar.

An `Owed` in `src/native/settle.rs` is a wait that the product or a run option
owes a case. Declare each one once, and name its source in the pull request that
adds it. The table records the source of 17 of the 36 constants. The others have
no source recorded here.

| Owed | Source |
| --- | --- |
| `CORE_DEADLINE` | The canvas's wait for a Core reply, `DEADLINE` in `app/src/core_pending.rs`. |
| `PAST_CORE_DEADLINE` | A Core pause longer than `CORE_DEADLINE`. |
| `CORE_SILENT` | Core silent past the owner's read. |
| `CANVAS_REFRESH` | The canvas's observation loop in `docs/terminal.md`. |
| `AGENTS_ROW` | The `core-events` journey's bound for the Agents row to name a program that Core reported. |
| `AVATAR_AT_REST` | Longer than the 2 s float that an applied dock plays. |
| `POPOVER_AFTER_HOVER` | Longer than a popover needs to appear. The reviewer's probe used 3 s. |
| `STRIPS_AT_REST` | The gap between two looks with no pointer on the target, to tell a redraw from a popover. |
| `VESSEL_CLOSED` | The `core-events` journey's bound for the layout to hold a finished program's Vessel closed. |
| `FLOAT_SPACING` | The pace between two looks at the floating avatar. |
| `KEY_SPACING` | The least gap between two timed keys in `typing-echo`, so each echo lands before the next key. |
| `STATUS_AFTER_CLICK` | Long enough for the canvas to show a render error after a click on the avatar at home. |
| `CHAT_FOLLOW_LOOK` | Five reads of the reply store, which the chat reads every 100 ms (`LOOK` in `app/src/chat.rs`). |
| `PROBE_AFTER_DOCK` | The bar for `typing-right-after-a-dock-reaches-the-vessel`. |
| `PROBE_LATEST` | How late the probe key may go out. A later send ends the run inconclusive. |
| `MODEL_WORK_WAIT` | The control's heard line arrived inside it. |
| `PAST_FIRST_CHECK` | More than twice `FIRST_CHECK` in `app/src/release.rs`. |

A deadline that a journey needs becomes an `Owed` in the settle file. A new
constant elsewhere does not pass. Widening an `Owed` to pass a run loosens a
check.

A glance pairs the layout document with the latest frame, and nothing says which
document a frame drew. The app saves a change before it draws it. Until the draw
is published, a glance holds the new document beside a `prepared` frame from
before the input. A wait after an input therefore names what the input must draw,
and its check gives a value only from a frame that shows that result. The same
rule holds for a capture that a later capture is compared with. Before this rule,
`create-fleet` failed 2 of 20 runs of a correct candidate on a loaded machine.

`Terminal::cell` derives the cell size from Core's `cols` and `rows` and the
drawn terminal area. The derivation was checked only at scale 2. At another
scale, a cell far from the left edge may be off by up to one pixel per column.

The app maps the pointer to the cell under it (`cell_at` in
`desktop/src/terminal_view.rs`) for both selection and click-to-move.
`a-drag-inside-one-cell-copies-that-cell` judges a one-cell selection at a cell from
`Terminal::cell`.

A layout document that does not parse as the contract's `Layout` is a fixture
error. Rebuild the verifier from the candidate's checkout.

The avatar sharpness cases `avatar-sharp`, `avatar-float` and `avatar-small` run
at scale 2 only and do not cover a fractional scale.

Xvfb runs with `-noreset`. A reset when the last client disconnected dropped the
`Xft.dpi: 192` resource, so the candidate drew at scale 1. A reset during
cleanup also left Xvfb deaf to SIGTERM in 1 of 30 runs.

`Owned::stop` in `src/system.rs` sends SIGTERM again every second until the
process exits or 12 s pass. An X server checks its exit flag and then sleeps in
its poll. A signal that lands between the two only sets the flag, and the server
sleeps on until a second signal wakes it. Before the repeat, Xvfb outlived the
wait in 2 of 744 runs.

Cleanup stops the display before it closes the driver's X connection. The runs
so far are too few to prove that this order matters.

The verifier's clipboard owner (`Clipboard` in `src/x11/clipboard.rs`) is a
second X client with its own connection. It must answer the app's clipboard
request while the journey waits on the first connection, where the app would
wait out its 4 s timeout. It also reads what the app copied as another X client
does. The app answers its own paste from a cache, so a copy and a paste inside
the app prove nothing about X.

`doctor` and `run` need `--assets` unless the candidate's `--version` reports
`assets: embedded`.

The candidate's stderr goes to `native.log`. A clean start writes nothing
there, so an empty file is expected then. `VOYAGER_TRACE_TOOLS` and the voice
journey's cut-at-limit line do write to it. `VOYAGER_VOICE_TRACE` and
`VOYAGER_FRAME_PROFILE` write their own trace files instead.

A run that ends early leaves no `checks.json`. Treat it as inconclusive and
start a new run in a new directory. A timeout is not permission to replay.

## Running chosen cases

`run --case NAME[,NAME]` runs the named cases of a journey in their declared
order, with the journey's `setup` cases and every case that a picked case needs.
A case that uses the state of an earlier case declares that need after the case
list:

```rust
cases! { First => "first", Second => "second"; "second" needs "first" }
```

If a picked case did not run because an earlier case was left out, declare the
need in the journey or pick the earlier case too.

## Run roles and the verdict manifest

`manifest --folder VERDICT_FOLDER --input INPUT_JSON` writes
`VERDICT_FOLDER/verdict.json`. The input is a JSON object with these fields:

- `pr` and `head`.
- `runs`, each `{"path", "role"?, "partial"?}`. The path is a run folder inside
  the verdict folder. Declare `role` only for a run recorded before `--role`
  existed.
- Optional `gates` (`{"name", "result", "log"}`), `mutants`
  (`{"name", "run"?, "log"?, "caught"}`), `perf` (`{"metric", "trunk", "head"}`
  run paths) and `media` (file paths).

### Finite verification

`check-lifecycle` runs `src/proof.rs`, which explores the run gate in
`src/lifecycle.rs`. The `verification-lifecycle` skill and
`tests/native/verification-sync.json` record its properties and scope.

### ETC, orthogonality and DRY

A review of this crate checks these criteria. No tool scores them.

- Easy to change. A new journey reuses the shared setup, identity, recording
  and cleanup. A platform change does not rewrite expected feature behavior.
- Orthogonality. Product code does not depend on the fixture. The reporting
  gate in `src/lifecycle.rs` does no I/O. Core owns programs.
- DRY. One owner defines each run rule and action. Repeated text alone is not
  evidence of duplicated knowledge.

`tests/architecture/` holds the crate's architecture rules.

### Inspected sources

The pstack generators and Codex mapping were inspected in a third-party port at
`bc09365fe61c725c486ba95157fc4048bf8a0b99`, version 0.9.135, which keeps its MIT
notice. No global plugin hook or workflow policy was activated.

Herdr Core was inspected at its 0.1.19 source revision
`06793ede1bedb1fed8d22d3cae476d3eb239edf0`. `hc connect` can autostart Core, so
the adapter uses the plain JSON-RPC socket protocol, which has no start
behavior. Herdr App guidance was inspected at
`1581a587919dddd6f1efd5f78eb542c4b2b02cb5`. Upstream approval policies stay
upstream.

The scrolling checks judge the drawn lines of a capture, not whether the screen
changed. Each run of pixel rows that holds a pixel other than the background is
one drawn line, identified by the SHA-256 of its pixels. A capture that holds
still for 150 ms does not prove that the app drew what Core holds. So
`normal-history` and `reattached-history` keep the shell's first prompt line as
a reference, and the live screen they keep must differ from it and end with the
prompt again. The checks claim no scroll distance for shell history or for the
cell that a wheel report names.

`exit-closes` proves that a shell's exit closes its Vessel through Core's
finished event, not through the canvas's observation, which runs every 3 s. A
loop in `~/tick` writes the time to `exit-ticks/at-N` every 50 ms and then
changes into `exit-ticks/tick-N`. The first Vessel label that names `tick-N`
dates an observation, so the next observation cannot start before `at-N` plus
3 s. A newer layout must be saved before then, so the bound does not depend on
machine speed. The case assumes that nothing else saves the layout or observes
the workspace in that interval. That holds after `foreign-exit`, which leaves the
layout unchanged.

A journey types to a `keys` or `line` probe only after a capture shows the
probe's ready block. The app parses output in order, so the drawn block shows
that the app parsed the modes the probe set. The state file shows only that the
probe wrote them. Check that no ready block is drawn before you start a probe.
No case waits on a status that the shell reports itself, because Core drops such
a status within about 100 ms.

## Retained Python journey reference

The route checks in `tests/native/test_routes.py` launch no app, model, Core or
desktop-input session. The native input script opens a desktop session when it
runs, so inspect input scripts without importing them. A native journey
needs the actual candidate binary, a unique session, profile and evidence path,
and serialized input.

Pass an explicit `--binary` path, because binary resolution is relative to the
caller. Moving source does not reaccept an old journey or prove the migrated
native path.

Each `prove.py` route needs `--legacy-reproduction`. A route started with
`--review` leaves the app and its processes running. In `terminal-scrolling`,
set `VOYAGER_SCROLL_ISOLATED_X11=1` only with `--isolated-x11`.
`VOYAGER_SCROLL_AGENT=1` makes one real call to the installed Codex.

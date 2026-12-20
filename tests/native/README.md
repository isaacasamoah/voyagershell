# Native verification environment

This is the Rust slice of the maintained native fixture. It runs the journeys in
its journey registry on an owned Linux X11 display. `voyager-verification journeys` prints its journeys, with their cases and negative
controls. See Journeys below.
The app changes only to mark controls for inspection.
Invoke `voyager-verification` directly. New verification extends this environment,
including its shared actions and evidence contract. A single command wrapping
unrelated rigs would not meet that requirement. Unsupported capabilities remain
explicit gaps until implemented and independently verified. The Python drivers
are retained for explicit historical reproduction and migration comparison only.

## How a change is verified

VoyagerShell checks a change through one chain of six links. Each link names
the one before it, so a reviewer can follow a user promise down to the code
that keeps it and the runs that prove it. This section says what each link is,
where it lives, what checks it and what you do with it. The sections after it
hold the full mechanism.

1. **Declared invariants.** A declared invariant is one promise the app keeps,
   written in plain words, such as "Ctrl+Q, the window's close button and a
   window-manager close all quit and keep." They live in
   `tests/native/declared-invariants.toml`, one `[[invariant]]` entry each.
   Each entry links the guards that make the promise hold and the checks that
   prove it. `voyager-verification features` and the `committed_model_passes`
   unit test resolve every link and fail on a broken one. A plan item or a
   review finding names the entry it serves or breaks. When your change adds a
   promise, add an entry. Never reword an existing entry's `says` to make a
   change pass. [Declared invariants](#declared-invariants) has the fields and
   the rules.
2. **Types.** The strongest guard is a type that cannot hold the bad state. An
   entry links it as `guard = ["type:<path>#<item>"]`, and the link fails when
   the file does not define that item. When no type rules the bad state out
   yet, the entry says so in `type_gap`. It names the state that the types
   still allow, or starts `Not state-shaped:` and gives the reason. `cargo build` and `cargo clippy` check
   the types themselves. When you change state, prefer a type that makes the
   bad state impossible, then link it.
3. **Unit tests.** A unit test checks one owner's behavior without the app on
   screen. Rust tests run with `cargo test --workspace --locked`, and the
   script tests run with `npm test`. An entry links a test as
   `check = ["test:<path>#<fn>"]`. A unit test never stands in for a native
   journey, because it does not see what the person sees.
4. **Native journeys.** A native journey drives the real app on an owned X11
   display, with real pointer and keyboard input, and records what it
   observed. The journeys live in `tests/native/src/journey/`, listed once in
   `journeys!` in `tests/native/src/journey.rs`. Run them with
   `voyager-verification`, which [Build and inspect](#build-and-inspect) shows
   how to build. `voyager-verification journeys` lists every journey and its
   cases, and `voyager-verification run --journey <name>` runs one. Each
   journey has a negative control, a patch that breaks the app and must make a
   named case fail. An entry links a case as `check = ["journey:<journey>/<case>"]`.
   A user-visible change needs a run of the journeys that cover it.
5. **The feature map.** The feature map lists each user feature, the source
   paths it owns, the journeys that cover it and the declared invariants that
   name it. You edit `tests/native/features.toml` and
   `architecture/atlas-features.yaml`. `npm run features:generate` writes
   `architecture/features.yaml` and the table in
   [docs/features.md](../../docs/features.md). A pull request that changes any
   file the app is built or tested from needs a `journeys/merge` status on its head
   commit, which `voyager-verification status` posts once the journeys have
   passed on that commit. [Feature registry](#feature-registry) says how.
6. **Architecture checks.** The architecture checks keep the code's shape.
   `npm run architecture:check` reads `tests/architecture/rules.yaml` and
   fails on a broken rule, a file with no single owner or an import between
   owners that `tests/architecture/intended.yaml` does not list.
   `npm run vocabulary:check` fails on a retired word. An entry links a rule
   as `guard = ["gate:<rule id>"]`. [The architecture
   gate](../../docs/architecture-gate.md) explains how to read the result and
   record a known violation.

`npm run ci:local` runs every CI step after the feature map gate on your
machine, so one run shows every fault. Run it before you call a change ready.
It starts cargo builds, so wrap it in your own load control.

## Environment scope and maintenance

The environment is a maintained development product. Its intended coverage includes
readiness, isolation, shared actions/observations, evidence, repair, cleanup,
functional journeys, boundary failures, platform behavior, resource measurements,
formal properties and ETC/ORTH/DRY review. Plan these together before adding more
journeys. Implement small complete slices of that design, not private rigs.
The environment is not yet accepted as a complete implementation of that design.

| Capability | Implemented status |
| --- | --- |
| Owned X11 scrolling, input/capture/identity, evidence and cleanup | Implemented at any window size. Input aims at the controls that the app reports through `--inspect`; see Locating controls below. |
| Hermetic runs | Implemented with bubblewrap. Each run and each `doctor` checks it with a canary. See Hermetic runs below. |
| Journey registry, verdicts for each case and one negative control for each journey | Implemented. See Journeys and Negative controls below. |
| Finite reporting gate and regression controls | Implemented for the actual Rust gate, not app/OS behavior. |
| ETC/ORTH/DRY checks | Required independent review criteria; not an automatic architecture score. |
| Versioned request/result contract and independent receipt conformance | Planned. Pilot receipts are evidence, not a certified acceptance validator. |
| Voyages, Fleets and Vessels | Implemented by the `workspace` journey. Its recipe lists the checks that it does not drive. |
| Seeded, live-edited and shared run profile, and a second identified build | Implemented by the `profile` journey. Checks the theme background only. See Profile fixtures below. |
| Terminal typing, keys, output, selection, copy and paste | Implemented by the `terminal-input` journey. Its recipe lists the checks that it does not drive. |
| Portal, chat, content and authority journeys | The `portals` and `chat` journeys are native. Content and authority coverage stays in the retained Python drivers; Rust migration and parity incomplete. |
| Client decorations and window-manager requests (move, resize, minimise, maximise) | Implemented as `--decorations client` and the observer. `quit-restore` asserts the window buttons, the corner grip and the close button, and `workspace` asserts the drag, the double-click and the tab drag. See Client decorations and window requests below. |
| Speech in and speech out on Linux | Implemented by `audio-selftest` and `run --audio on`. Samples only, no microphone or speaker. See Audio below. |
| The real Codex program against a stand-in model | Implemented by `codex-selftest`, and by a `run` given `--codex`, which the `codex-voyager` and `agent-switch` journeys need and the `settings` journey needs for its cases that run Codex. See Codex stand-in below. |
| The real Claude Code against a stand-in model | Implemented by `claude-selftest`, and by a `run` given `--claude`, which the `claude-voyager` journey needs. See Claude stand-in below. |
| Window-manager behavior, IME, other OS and performance | Not established by this pilot. Coordinate existing repair and input ownership. |
| Configurable architecture YAML and typed Jev review | Separate later work. |

A fixture failure preserves its run, enters diagnosis, receives a demonstrated
repair, then retests the affected app behavior. Missing capability opens bounded
extension work here; it never licenses a private runner or a success claim.
Supporting unit tests and diagnostics remain valid, but cannot replace the named
native journey. Independent evidence inspection and negative controls are required.
Instructions and the legacy refusal gate do not prevent arbitrary shell execution;
there is no claimed CI gate certifying every acceptance receipt today.

The environment must use the app's existing Core/API and authority boundaries.
It owns its test resources without becoming a second runtime supervisor. Reuse
resource coordination and the desktop queue. Do not import pstack agent-launch or
autonomous-merge authority. Keep one owner for each action, capability definition,
success rule and evidence schema; generate derived views where practical.

### Feature registry

`tests/native/features.toml` is the one record per user feature. It holds source globs, native
journeys, tier status and the retained Python journeys. `voyager-verification features`
validates it and prints the coverage table. `features --write` regenerates the table in
`.agents/skills/verify/features/README.md`, `features --check` fails when it is stale and
`features --changed GIT_RANGE` lists the features and journeys a diff touches.

`tests/native/doc-map.toml` sits beside it. It names the code that each section of the
README, this guide and the guides in `docs/` describes. `npm run features:check` checks it,
and [the doc map](../../docs/features.md#the-doc-map) says what a pull request owes the docs
when it changes that code.

`desktop/build.rs` stamps `voyager-shell` with the commit it was built from. The stamp is
the `HEAD` commit, with `-dirty` added when a file under `app/`, `contract/`,
`content/`, `desktop/` or `distribution/`, or `Cargo.toml` or `Cargo.lock`, differs from
`HEAD`, an untracked file that git does not ignore included, or `unknown` when git is
unavailable. Cargo reruns the script when any of those
inputs changes or the checkout moves to another commit. `run` reads the stamp from the
candidate and from the second build and records them as `sourceCommit` and
`secondSourceCommit` in `checks.json`.

`status --folder VERDICT_FOLDER` posts the `journeys/merge` status on the checked-out
commit through `gh`. Write `verdict.json` with `manifest` first. The command refuses
unless the verifier was built from the `tests/native` source of this checkout, every
change is committed and `verdict.json` names that commit. It refuses a passing head run
that another verifier recorded or whose `sourceCommit` is not exactly that commit, and
names the run and the stamp it found. The passing head runs on one build must leave out
no case of each journey that the branch needs. Only the candidate's stamp counts, because
the second build is often the base build. The branch needs the list below
for its merge base with `origin/main` when it changes any file outside `OUTSIDE_APP` in
`src/features.rs`, apart from `READ_BY_APP`, and nothing otherwise. A pull request from a
branch of this repository that needs nothing gets the status from the last CI step,
`status --no-app-change`. For a pull request from a fork, a maintainer runs that command. `status --folder VERDICT_FOLDER --full` posts `journeys/full`
and needs every journey. The status proves which verifier ran the journeys on an app
built from which commit. Any file under the app's inputs that git does not ignore and that differs from that commit, an untracked one included, makes the stamp `-dirty`. The stamp is taken when the build starts, so an app file edited during a build and reverted before `status` is not caught; do not edit app files while a build runs. The `voyager` command beside the candidate carries no stamp.

`features --changed BASE..HEAD --journeys` prints the journeys to run after a merge,
as `journeys: a,b,c`. The list is the core set in `AFTER_MERGE_CORE` in
`src/features.rs` (quit-restore, workspace, portals, voyage-close, arrangement,
canvas-stack and agent-split, chosen by the declared invariants they cover per
second of run time), every journey of each feature whose sources the range
touches, and every journey whose file the range changes, in the order `journeys`
lists them. The battery takes the list through
`--journeys`. After it comes one `case: journey/case` line for each case that is
new at HEAD, or whose `needs` lines differ from BASE's, in a journey file the
range changes. Those are the cases whose declared needs a full run cannot prove,
because a full run gives every case the state of all the cases before it. Run
each one picked with `--case`. The cases come from reading the text of each
journey file's `cases!` block at BASE and at HEAD, and
`every_journey_file_parses_to_its_compiled_cases_and_needs` fails first when a
change to that block's format would make the reading wrong.

### Declared invariants

`tests/native/declared-invariants.toml` holds the declared invariants the app keeps. The same
`features` run parses it and resolves every link, and `committed_model_passes` runs that
check in `cargo test`.

The file opens with the app's principles. Each `[[principle]]` has an `id`, a `says`
sentence, a `source` and a `check` list that must not be empty. A principle's `check`
takes every invariant check link, and also `gate:<rules.yaml id>` and
`formal:<model>:<property>`. A `[[principle.clause]]` holds one sentence that no check
holds yet, with a `why` saying why none can. A principle's or a clause's `says` names
no path, `::` or snake_case name, so a refactor cannot make it false.

Each `[[invariant]]` has these fields.

| Field | Takes |
| --- | --- |
| `principle` | The id of the principle the entry serves, or `none` |
| `kind` | `user`, `developer` or `structure` |
| `owner` | A context id from `tests/architecture/vocabulary.yaml` |
| `guard` | `type:<path>#<item>`, `gate:<rules.yaml id>`, `lint:<comments, prose, clippy or fmt>`, `hook:<path>` or `policy:<review-policy rule>` |
| `check` | `journey:<journey>/<case>`, `test:<path>#<fn>`, `perf:<envelope id>` or `manual:<who and how>` |
| `formal` | `<model>:<property>`, a property in the INVARIANTS block of a `.cfg` under `tests/formal/<model>/` |
| `formal_why` | The defect that justified the model. Required with `formal`. |
| `type_gap` | Required when `guard` has no `type:` link. Either `Not state-shaped:` with the reason, or the undesired state the types still allow and the unit that removes it. |
| `gap` | Why `check` is empty or `owner` is unset, and which unit closes it. Required when either is. |

Links parse into typed values at load. A journey link must name a native journey and one
of its cases. A type or test link must name a file and an item it defines, a gate must be
in `tests/architecture/rules.yaml` and a perf link must name an `[[envelope]]` entry.
Every failure is one line that names the entry and the fix, with the nearest valid id
where one exists. The status of an invariant is derived from its links, never written.
It is guarded and checked, checked only, guarded only or a gap, and the `features`
summary prints the counts. The `policy:` ids mirror the rules `bin/review-policy` in the
Workshop reports, so a renamed rule there needs the same rename in `Policy`.

Two counts may only fall. An unguarded invariant has an empty `guard`. An orphan is a
guard or check that serves no invariant. Every rule in `tests/architecture/rules.yaml`,
every lint, every formal property and every journey case must be named by some entry's
`guard`, `formal` or `check`, and a principle's links do not count. The prose lint is exempt as a style rule, and `TypeOK` is
exempt as a model's type sanity property. A case that only prepares a later case is
declared setup in its `cases!` list, as in `CreateFleet => "create-fleet" setup`, and is
not counted. Type, hook, policy, test, perf and manual links are not counted, because
their targets have no closed list here or are owned by the Workshop.

`tests/native/declared-invariants-ratchets.toml` records both lists, `unguarded` by
invariant id and `orphans` by link. A new entry in either fails and names the fix. An
entry that has left either list also fails until it is removed from the record in the
same change, so a count that fell cannot rise again unnoticed. The ratchets are compared
once every link resolves, and the summary prints both counts.

### Journeys

`journeys!` in `src/journey.rs` is the one list of native journeys. Each row
names the journey, its module under `src/journey/`, the sidebar state that
the journey needs and the smallest window that it fits. The module declares
its cases with `cases!`, the case that its negative control must fail
(`CONTROL`) and its `drive` function. The
`--journey` choices, the plan that crosses into the sandbox, the name in
`checks.json`, the number of cases and the registry validation all read this
list. `voyager-verification journeys` prints it as JSON.

To add a journey:

1. Add one row to `journeys!` and write the module.
2. Add the module's file to `SOURCES` in `src/main.rs`. A test fails when a
   file under `src/` is missing from that list.
3. Add the control patch. See Negative controls below.
4. Name the journey in the `journeys` list of each feature that it covers in
   `features.toml`. A journey that no feature names fails `features`.

A journey that needs one sidebar state gets that state on every launch. `run`
refuses a `--sidebar` value that contradicts it, and a `--window` that is
smaller than the journey's smallest window. The `workspace` journey needs the
sidebar open and a window of at least 1180 by 1000 device pixels. At 1180 by
820 the sidebar has room for one Voyage row, so the name of a second Voyage
is never drawn.

A case runs inside `cases.check` and returns a `Verdict`. A case that creates
something a later case needs runs inside `cases.make` and also returns the
thing that it made. `make` hands that thing to the journey only when the case
passed, so a later case never starts from a creation that failed. A `Verdict`
holds named expectations, each of which held or did not, and the values that
the case observed. A case that returns a `Verdict` without an expectation
judged nothing, so it ends the run as a fixture error. A value that cannot be
recorded also ends the run as a fixture error.
`observations.json` lists every declared case with one status:

| Status | Meaning |
| --- | --- |
| `passed` | Every expectation held. |
| `failed` | An expectation did not hold. |
| `interrupted` | The case ended in an error. `diagnose` blames the product or the fixture. |
| `skipped` | The case did not run, because an earlier case failed or was interrupted. |

Cases build on each other, so a later case would start from a state that the
failed case left unknown. A failed or interrupted case therefore ends the
journey.

After each case the driver saves `observations.json` and a capture of the whole
window, named `case-CASE-STAMP.png`. If the save or the capture fails after a
case that failed, the driver records the error in `actions.jsonl` as an
`unkept` event and the failure stands. After a case that passed, the same
error ends the run as a fixture error. Cases run in their declared order, and a
case that runs out of order ends the run as a fixture error. If `drive` returns
without running a declared case although no case failed, the run is
inconclusive.

A journey may stop Core between launches, in place of a reboot.
`Native::stop_core` refuses while a candidate runs. It checks the bound Core's
identity, sends `server.stop`, and waits until the socket is gone and the
process has exited. The next `launch` lets the app's `hc connect` start a new
Core and binds that Core's identity. The verifier starts a Core only to seed a
Core document, as `--core-document` below describes.
`Native::live_terminals` returns the sorted addresses of the terminals that
Core reports live. `Terminal::program` returns the state, PID and `argv` that
Core reports for a terminal, and whether the bound shell is still the same
process. A journey judges these values as expectations. `Native::context_click`
aims at a control the way `click` does and presses the secondary button,
which the X11 adapter sends as button 3. `Native::middle_click` does the same
with the middle button, which the adapter sends as button 2. A journey names
the intent, not the button number. The display acknowledges the middle click.
No run shows that the app received it, because the app does nothing with a
middle click today. Two presses at one point in quick succession make a double
or triple click. Six drags in a row that started at the same point each selected the whole
word, and drags that started at different points did not.

A journey may start the app when no canvas can be drawn. `launch` ends by
waiting for the canvas's sidebar toggle, and every `observe` ignores a frame
until the canvas marks it prepared, so neither fits a run where both the
profile canvas and the shipped canvas failed. `Native::launch_unprepared` starts
the app and binds Core and stops there, without that wait.
`Native::observe_unprepared` reads a frame whether or not the canvas has
prepared it, for what the host itself draws, such as the `host-status` line.
`Native::set_runtime_folder_writable` sets the mode of the sandbox's private
runtime folder, `/voyager/runtime`, to 0500 or back to 0700, so that the app
cannot create the folder it writes the shipped canvas into. The change goes to
`actions.jsonl`. Core stays reachable, because its socket lives in the
`herdr-core` folder inside it, which keeps its own mode.

`Display::echo` in `src/x11.rs` times one echo. It captures a region of a
window, presses a key and releases it with no pause between, then captures the
same region every 1 ms until it differs from the first capture or the patience
runs out. It returns the press time, the time to the capture that differed,
none when nothing changed, the number of captures and their total cost, and the
first and last capture. `Native::echo` checks that the candidate holds the
keyboard, waits until `KEY_SPACING` after the previous echo's press, records the
key in `actions.jsonl` and calls `Display::echo` on the candidate's window.

The frame carries no tooltip text, so a hover popover is seen in pixels.
`Native::hover_popover` moves the pointer to a corner with no control and takes two
strips of the window, one above and one below the target and both outside its
own bounds, because a popover is drawn just above the pointer and the target
itself may tint on hover. It takes the strips twice, `STRIPS_AT_REST` apart,
and refuses to answer when they differ, so a redraw cannot pass for a popover.
It then hovers the target for `POPOVER_AFTER_HOVER`, takes the strips again and
returns the number of pixels that differ in each strip. `actions.jsonl` records
the counts as a `popover-strips` event, and a case records them as an observed
value, so a negative result has a positive control beside it.

`RequestRelay` in `src/request_relay.rs` counts the requests a program makes on
a Vessel socket. `RequestRelay::vessel` listens at the same socket path under
`/voyager/runtime/relay` and passes every connection on to the real socket, so
a `voyager` command run with `XDG_RUNTIME_DIR` set to `RequestRelay::runtime`
reaches the app unchanged. `RequestRelay::counted` runs a step and returns the
connections, the request lines the program wrote and the reply lines it read
during that step, once every relayed connection has closed. It counts lines,
because the app reads one request line per connection and answers with one
line. The relay adds its own hops, so a call timed through it is not the
call's real time.

A journey may pause Core while the candidate runs, to prove what the app does
when Core gives no answer. `Native::with_core_paused` checks the bound Core's
identity, sends it SIGSTOP, runs the journey's closure and sends SIGCONT, also
when the closure fails. `actions.jsonl` gets a `Core-paused` and a
`Core-resumed` event. Core does no work while it is paused, so a request that
the app sends then is held, and Core runs it after it resumes. That differs
from the Core reply relay below, which lets Core do the work on time and holds
only the reply. The closure gets the driver without the right to change it.
It must read only the drawn frame, with `Native::drawn_label` or
`Native::screen_status`, because a driver request to a paused Core fails after
five seconds. `Native::drawn_label` waits for a control to draw a label that
the journey accepts. `Native::drawn_label_past` adds an owed wait to the usual
patience, for a label that the app draws only once a deadline of its own has
passed.

The `core-events` journey proves that Core's reports reach the app. It shows
an Agents Vessel beside the first terminal. `foreground-reaches-agents-list`
runs a program three times and stops it each time. Each change must show in the
terminal's `agents-row` within 1 s of the driver reading it from Core.
`silent-program-is-unknown` and `report-stays-until-replaced` start the stand-in
`claude` from the first terminal with `STAND_IN_REPORTS=none` and
`STAND_IN_REPORTS=working`. The stand-in reports idle when the variable is
unset, nothing when it is `none`, and one working report when it is `working`.
A program the canvas recognises as an agent moves into the Agents group of the
Agents Vessel, which starts collapsed, so both cases click the `agents-group`
button open first, the way a person does, and then read the row. The first
case expects no status word in the row for 3 s, and that hovering the row draws
no popover. The second expects the row to say Working for 3 s while the
stand-in stays silent, and that hovering the row draws its hover text, which is
the positive control for the first case's pixel check.
`exit-shown-after-core-pause` stops Core for 3 s while the shell exits. After
Core runs again and reports the program finished, the layout must hold the
Vessel closed within 1 s. The pause does not make Core send a `missed`
snapshot, so no journey covers one.

The `adopt-by-label` journey proves that a program an agent starts with Core
becomes a Vessel when it carries a `voyager.place` label, and that the
`voyager` command reaches the workspace through its Vessel's socket. Every case
types into the first terminal, as an agent in that Vessel would.

- `agent-in-fleet` starts the stand-in `claude` with `--label
  voyager.place=fleet:<id>` for the first terminal's Fleet. It passes when the
  terminal is drawn as a Vessel in that Fleet, the saved Vessel records the
  `claude` launch, the placement is named `crew` after the Core terminal name
  and the Vessel shows the stand-in's own output.
- `dock-agent` drags the avatar onto that Vessel's name. It passes when the
  saved context is that Vessel and the avatar is drawn on it.
- `agent-in-portal` starts the stand-in with `voyager.place=portal:<Voyage
  id>`. It passes when the terminal is drawn as a Portal of that Voyage.
- `unplaced-stay-hidden` starts one `bash` with no label and one with
  `voyager.place=tab:1`. It passes when neither becomes a Vessel and the status
  line names the misplaced terminal.
- `command-creates-fleet` runs `voyager status`, then `voyager do workspace`
  with a `create-fleet` request at the saved layout version. It passes when
  the status names the first Vessel, the new Fleet is saved and drawn as a tab,
  and the command exits 0, its applied code.
  `voyager status` also prints a `picture` of the whole workspace beside the
  status fields. This journey reads only the status fields, so the picture's
  content is covered by the unit tests and the replays, not by a journey.
- `command-removes-placement` runs `voyager do workspace` with a
  `remove-placement` request for the stand-in agent's placement. It passes when
  the placement leaves the saved layout and the canvas, the command exits 0, the
  saved Vessel stays bound to its terminal and Core still lists that terminal as
  live.
- `focus-command-prints-dock` runs `voyager focus`. It passes when the reply is
  the `focus` kind and the command exits 0.
- `focus-hook-names-dock` starts the stand-in `claude` with a `UserPromptSubmit`
  hook that runs `voyager focus --hook claude`. The stand-in has no tools and
  runs the hook as Claude does, with the prompt as JSON on stdin. It passes when
  a prompt after docking the avatar on that Vessel is given its name, and a
  later prompt after docking on the first Vessel is given that name. Each name
  must end the first line of the context the stand-in prints for that prompt.
  The case reads the stand-in's scrollback, with whitespace ignored, not only
  its visible screen. The spoken guide follows the dock line in the same
  context and is long enough to scroll it out of a narrow pane, so the result
  no longer depends on the pane's height.
- `focus-hook-fails-quietly` runs the hook with an unknown terminal and with no
  Core session. It passes when each exits 0 and prints no bytes, and an unknown
  agent name exits 1.
- `focus-hook-time` runs the hook 15 times in the first terminal. It passes when
  every run exits 0 and the slowest takes under 200 ms. It records each run in
  milliseconds, including the shell's fork and exec. The numbers are a
  measurement of one machine, not a bar.

The `agent-split` journey proves that any agent Vessel can split a named
placement on a chosen side, through the `voyager.place` label or through
`create-vessel` with a `beside` insertion, and that only Voyager resizes a
split. The label cases type into the first terminal, as an agent in that Vessel
would. The `create-vessel` and resize cases send `voyager do workspace` with
that terminal's `HC_TERMINAL_ID`, which is not Voyager's.
No case runs `voyager status`, so the status picture does not reach this journey.

- `label-splits-each-side` moves the first shell to the second project folder
  and starts `bash` with `voyager.place=fleet:<id>:<side>:<placement id>` for
  `left`, `right`, `top` and `bottom`, each naming the first Vessel. It passes
  when each new Vessel is saved in a split with the first Vessel on that side,
  at an even share, and is drawn on that side of it.
- `create-vessel-splits-beside` creates a terminal below the `right` Vessel.
  It passes when the command exits 0, the new Vessel is saved below that
  Vessel, its saved folder and the folder Core started it in are that
  Vessel's folder, and a `create-vessel` with an `empty` insertion from the
  same terminal is refused with exit 1 and leaves the Vessels and the split as
  they were.
- `bad-split-places-nothing` creates a second Fleet, then starts `bash` with
  the side `middle`, with a placement that exists nowhere and with the second
  Fleet and a placement of the first. It also sends `create-vessel` beside an
  unknown placement. It passes when no new Vessel is saved or drawn, the
  status line names each misplaced terminal, and the command's refusal is a
  workspace reply with status `refused` and exit 1.
- `agent-starts-plain` creates a `codex` agent beside a placement with no
  permissions, then one with `"permissions":"read-only"`. It passes when the
  first saved launch is exactly `codex` and the stand-in `codex` that Core
  reports as the foreground program got no arguments, and the second saved
  launch and the stand-in's arguments are the read-only row of
  `content/agent-programs.json`, with no bypass flag.
- `person-keeps-table-default` focuses a shell, opens the creation picker with
  the keyboard shortcut and clicks Create Codex, as the person would, twice.
  First with the Codex entry as shipped, which names its model, effort and
  permissions, so the new Vessel must start with exactly those arguments, the
  bypass flag included, as the person gets today. Then it writes a launch entry
  for `codex` that names nothing and creates again, so the new Vessel starts
  with the agent table's default only if the person keeps the table default.
  Both exist because the shipped entry names everything and would hide a change
  to the default. The saved launch of each new Vessel must be the table's
  arguments, and the stand-in `codex` that Core reports as the foreground
  program must have got them. The case covers the assertion
  of the retired `terminal-agent-create` journey that the person's Create Codex
  gets the table default. The `terminal-agent` journey covers the rest of that
  journey, with the stand-in `codex`.
- `voyager-resizes-a-split` puts two Vessels side by side in the second Fleet
  with the label and sends `resize-placement-split` for the Fleet's root split
  from Voyager's terminal. It passes when the command exits 0 and the saved
  share and the drawn divider move from even to 7000.
- `agent-resize-refused` sends the same request with another share from the
  first terminal. It passes when the command exits 1 with a refusal that ends
  `is offered only to Voyager; nothing was queued`, and the saved and drawn
  split keep Voyager's share.

The last three cases prove that a working agent's split keeps the person's
maximize and that Voyager's split clears it. They use the two Vessels of the
second Fleet. Voyager maximizes the left one with `set-placement-maximized`
before each split, when it is not still maximized. The area that both Vessels
filled before the first maximize is the Fleet's area.

- `agent-split-keeps-maximize` splits four times while the left Vessel is
  maximized. It types two labelled `bash` starts into the left Vessel's shell,
  first with `fleet:<id>:right:<left placement id>` and then with only
  `fleet:<id>`, it sends `create-vessel` beside the right Vessel from the
  first terminal, and it runs `hc run --bg` with `voyager.place=fleet:<id>:bottom:<left
  placement id>` and Voyager's `HC_TERMINAL_ID`, so Core records Voyager's
  terminal as the new terminal's `parent`. The fixture's stand-in `claude` runs
  no typed command, so the verifier starts that one the way a command inside
  Voyager's terminal would. Every labelled placement counts as a working
  agent's, so that last start keeps the maximize too. It passes when neither
  caller is Voyager's terminal, the command exits 0, and after each split the
  saved layout still names the left Vessel as maximized, the new Vessel is in
  the Fleet's split tree and the canvas draws only the left Vessel, filling
  the Fleet's area. It records the `parent` that Core reports for the last
  terminal, or null when Core reports none, for information only.
- `new-piece-shows-after-unmaximize` sends `set-placement-maximized` with
  `"maximized":false` from Voyager's terminal. It passes when the command
  exits 0, the saved layout holds no maximized Vessel, the Vessel from the
  first labelled start is drawn with a non-empty frame inside the Fleet's area
  and right of the left Vessel without overlapping it, and its shell prints
  `PIECE-42`.
- `voyager-split-clears-maximize` sends `create-vessel` beside the right Vessel
  from Voyager's terminal while the left Vessel is maximized. It passes when
  the command exits 0, the new Vessel is in the Fleet's split tree, the saved
  layout holds no maximized Vessel and the canvas draws both the left Vessel
  and the new one.

The `terminal-agent` journey proves where an agent runs. It uses the stand-in
`codex`, so it needs no login and makes no model call. It takes `/proc` as the
parent and folder of each program and Core's `server.status` for its holder.

- `typed-agent-runs-under-the-retained-shell` types the agent's command into the
  first shell. It passes when the shell is still the Vessel's Program, the
  stand-in `codex` that Core reports as the foreground program is a child of
  that shell, got the typed arguments and started in the shell's folder, and
  the saved layout is the same as before the typing.
- `created-agent-sits-beside-the-retained-shell` clicks Create Codex beside the
  first shell. It passes when the first shell is still its Vessel's Program, the
  new Vessel has its own Program, both Programs belong to Core's holder, the
  stand-in `codex` is the foreground child of the new Program with the table's
  default arguments and the new Vessel's folder, the saved launch is the
  table's, the first Vessel is unchanged in the saved layout and both terminals
  are drawn with a size.

`tests/native/controls/terminal-agent.patch` makes the app kill the Core Program
of a bound terminal when Core names `codex` as its foreground program. A
candidate built with it must fail `typed-agent-runs-under-the-retained-shell`
on the expectation that the retained shell is still the Vessel's Program.
`tests/native/controls/terminal-agent-created.patch` starts every created agent
without its wrapper shell, so the agent becomes the Core Program. A candidate
built with it must fail `created-agent-sits-beside-the-retained-shell` on the
expectation that the agent is the new Program's foreground child.

The `worktrees` journey proves that a Voyage on a git repository makes,
guards and removes a linked worktree from its row's context menu. Before the
first case it makes the fixture's second project folder a git repository with
one empty commit and creates that folder's Voyage. The verify skill's
`features/worktrees.md` lists what each case observes.

- `new-worktree-escape-cancels` opens New worktree and presses Escape. It
  passes when the dialog closes and no Voyage, checkout folder or branch was
  made.
- `new-worktree-creates-checkout-and-voyage` types `demo/proof` and presses
  Enter. It passes when `.worktrees/demo-proof` is checked out on that branch
  and one new Voyage in that folder is selected with one running terminal
  Vessel there.
- `remove-refused-while-shell-runs` confirms Remove worktree while the
  worktree's shell runs. It passes when the dialog stays open and names a live
  process in the checkout, the shell is the same running program, the folder,
  the branch and the Voyage stay, and Cancel closes the dialog.
- `remove-after-shell-exit-keeps-branch` exits the shell, then confirms Remove
  worktree. It passes when the exit closed the Vessel, the removal closed the
  dialog and the worktree's Voyage, the folder is gone, the branch stays and
  the repository's Voyage stays open.

The `outcomes` journey proves that a refusal shows its reason and that an
uncertain result is settled by reading Core, with nothing done twice. It
declares the Core delay `arm`, so the relay is in the path and each case arms
one fault for the next request of one method, as
[armed faults](#armed-faults) describes. The verify skill's
`features/outcomes.md` lists the cases and what each failure means.

- `refused-shows-reason` and `tool-refusal-carries-reason` show a refusal's
  reason in the status line and in the reply to Voyager's `voyager` command.
- `rename-stalled-applied` stops Core for 24 s across a Fleet rename, past Core's
  20 s deadline and the canvas's 22 s wait. `rename-dropped-retried` drops the
  rename's `doc.set`. Both pass when the status line never says `Uncertain.`, the
  rename ends applied and Core's document is exactly one version on.
- `close-refused-says-why` shows a stale close plan's refusal.
  `stop-dropped-retried` drops the first `terminal.kill` of a close, and
  `stop-held-closed` holds its reply for 21 s. Both pass when the dialog never
  says `Uncertain.`, the Voyage closes and none of its programs runs.
- `start-held-adopted` holds a `terminal.run` reply for 21 s and passes when the
  start is adopted with one terminal for its label. `start-stalled-not-repeated`
  stalls the start and the requests behind it for 22 s and passes when the start
  keeps its marker and Core holds one terminal for its label.
- `rename-uncertain-declines-second-enter` stops Core through the owner's read and
  the canvas's ask, until the status line says `Uncertain.`. A second Enter on
  the same name must be declined with "Name change not confirmed", and Core
  saves the name once after it resumes. `close-unanswered-stops-nothing`
  confirms a Voyage close while Core is stopped and a drop is armed on
  `terminal.kill`. The dialog refuses, and the arm stays unspent, so no stop was
  sent. After Core resumes the Voyage is open and its programs still run. The
  dialog may offer Confirm again, because nothing happened. A stop that stays
  uncertain through its read cannot be reached here, because the close inspects
  the workspace first and Core is silent for that too.

Limits. No case drives the avatar's ask through a late
reply, or a request cancelled while it waited in the queue. Seven cases wait for
Core's deadline, so a run takes about six minutes. The journey reads labels, so
it does not judge the one frame that the canvas fails to draw when a notice
arrives while it is idle.

A held gesture keeps the primary button down across steps. `Native::hold`
presses at a control's aim point and returns a `Held`. `Held::toward` moves in
eight steps to a point that `Native::point_in` gives as fractions of a
control's drawn bounds, and refuses a point under the avatar.
`Held::press` sends a key while the button is down, and `Held::release`
releases it. Dropping a `Held` releases the button too, so a failed case never
leaves it pressed. An app can install its drag handling only on the draw after
the press, and that draw need not change the frame. `Held::until` therefore
nudges the held pointer by one pixel and back, then reads the frame, and
repeats within the usual deadline until the expected state is drawn. It never
sleeps for a fixed time, and a gesture the app never answers fails on its
deadline. `Native::resize_window` resizes the owned window, and
`Terminal::screen` reads Core's text for a terminal once.

`Held::glide` moves the held pointer through a list of window points at one
move every 4 ms, without waiting on the app between moves, and returns the wall
time of each move. `Terminal::widths` reads how many cells of ink each row of a
terminal's pixels reaches, after masking the avatar and an optional extra area.
It searches only the grid's columns, because the look also masks the padding
around them. A row reads unknown when a masked pixel in those columns lies to
the right of its last ink, because its end could be hidden. Its unit test
checks a drawn row, a second row, a row whose end could be under the mask, a
row whose ink reaches past it and both rows with the padding masked.

The `avatar-drag` journey proves that a held avatar follows the pointer under
load, that terminals wait for the drag without losing output, and that a drag
can still end in a dock. `DRAG_REST` in `src/native/settle.rs` is the product's
120 ms rest. The journey starts the app with `VOYAGER_TRACE_TOOLS` set
(`Journey::traces_tools`), so `native.log` records when each workspace request
reaches the owner. A labelled terminal is adopted only while no request is in
flight and the owner's layout is current, so that log shows which one held back
an adoption that never came. The first four cases use the first terminal. Each types a program
that clears the terminal at once and prints after five seconds, so the previous
case's output is gone before the drag and the drag can begin first. It then holds the avatar and circles it in the
terminal's lower right in segments of 25 moves. Each look at the terminal masks
the circle's area and the avatar's resting place.

- `still` captures the terminal and reads Core's screen before the hold. It
  then glides the avatar for 150 segments, about 15 seconds, without stopping,
  captures the terminal again and reads Core's screen. It passes when Core's
  screen changed and the terminal's pixels did not. Under load, reading the
  screen between segments paused the pointer past the rest, which ends the hold
  by design, so these two cases look only at the start and the end. A run ends
  inconclusive with fixture blame, never as a pass, when a pause between moves
  or the end capture reached 120 ms, when the staircase began before the hold
  or when it had not finished by the end. Rerun such a run. The glide is long
  enough that a program printing after the 5 s wait finishes about 5 s before
  the hold ends. With a 10 s glide, a staircase that finished 0.3 s before the
  end left the app still taking its last bytes when the hold released, and that
  late intake redrew the pane, so the control could pass `caught-up`.
- `caught-up` does the same, then holds the avatar still. It passes when the
  terminal draws the program's output while the button is still down, and not
  before 120 ms after the last move. The time to the drawing is recorded, not
  judged, because under Xvfb and llvmpipe a present alone takes 40 to 117 ms.
- `kept` prints the staircase during a drag that glides without stopping, as in
  `still`. A pause past the rest would end the hold mid-drag and let a
  terminal that stopped reading catch up, so such a run is inconclusive. A
  late look after the glide is not, because `kept` judges the scrollback after
  the release, not the pane while the hold lived. `throughput` follows the
  same two rules. It then
  releases the avatar, which returns to its place over the terminal, and scrolls the terminal up two wheel
  clicks at a time to the top. Rows that read as unknown beside the avatar are
  skipped and counted as `unknown readings`. A row never read clear of the
  avatar on any page counts as missing, so the skip cannot hide a lost row.
  Row k of the staircase is k `#` characters after about 32 KiB of invisible
  SGR resets, so about 4.25 MiB in, Core's 4 MiB queue limit would drop rows
  from a terminal that stopped reading. It passes when every row from 1 to the
  last appears, and every pair of adjacent staircase rows on every page goes up
  by one. Each page's widths are kept in `drag-kept.json`.
- `throughput` runs a printer of 8 MiB four times at rest and four times while
  the avatar circles. Each run waits 5 s, then prints its start and end times.
  A dragged run glides without stopping and reads Core's screen only after
  the glide, and a rest run waits 11 s and reads it once, so neither pays for
  reads while the printer runs. A dragged run is inconclusive, never a pass,
  when its print began before the drag, when it had not finished by the end,
  or when a pause reached the rest. Before judging, the case writes the rest
  and dragged medians, the rest band, every run and the machine's load at its
  start and end to `throughput.json`. It passes when every dragged run ended
  within the drag and, when the one-minute load at its start is under 16, the
  median dragged time is no slower than the slowest rest time plus the rest
  runs' spread. At 16 or more the timing is recorded and not judged. Under Xvfb
  the app draws with llvmpipe, which uses about 15 cores during a drag, so this
  timing includes the renderer's own cost and is not the product's number. The
  GPU harness judges the drag's cost to a printer.
- `idle`, `streaming` and `fleets` glide the avatar along a 950-point path with
  no load, then with eight visible terminals printing coloured build output,
  then with four more in each of three hidden Fleets. Each passes when the held
  avatar is drawn under the pointer at the end of the glide and the load
  programs were running.
- `after-switch` shows a hidden Fleet, clicks the home Fleet's tab and grabs
  the avatar at once, then glides it as `fleets` does. It passes when the held
  avatar is drawn under the pointer at the end. The grab must come within 50 ms
  of the click (`GRAB_AFTER_SWITCH`), so the new layout lands during the drag;
  a later grab ends the run inconclusive. Its control is a build that still
  ends a drag when the canvas reports a new layout.
- `drop-after-switch` grabs the same way, then drops on the widest Vessel of
  the home Fleet that the avatar is not already docked on, which only the new
  layout shows, and expects a dock there. It waits until every layout save
  sent since that drop has Core's reply, matched by id in the relay's watch,
  and then holds `DOCK_FOLLOW_MARGIN`, 400 ms. That margin is a timing margin,
  not a state wait. On main, the canvas drops a Fleet click made while it
  finishes a dock's follow-up inspect (issue 38), and no observable state marks
  the end of that follow-up. An inspect request line does not say which run it
  belongs to. Clicks made 300 ms or more after a dock were kept in 70 of 70
  measured trials. A state wait replaces the margin once one exists. It then
  grabs as the hidden Fleet's tab is clicked and drops where another home
  Vessel was, and expects no dock on that Vessel. It records the saves after
  the first drop and any sent between the wait and the second click, because
  the wait cannot see a save the app has not sent yet. Each drop waits until
  the new Fleet is shown under the held avatar, so the drop is judged against
  the layout current at release. The first drop's control is the build that
  ends a drag on a new layout. The second's is a build that judges the drop
  against the targets presented at the press.
- `docks` circles the avatar over a streaming terminal and ends the glide at
  the centre of the widest other terminal's pane. It aims at the pane, not
  the Vessel name, because a pane among nine tiled terminals can be too narrow
  to draw its name, and at the widest one because a docked avatar must be
  drawn inside its pane and a narrow pane is narrower than the avatar. It
  passes when the avatar docks on that Vessel and the streaming terminal draws
  again after the release. A dock anywhere else fails it, and
  its unit test checks that only the aimed Vessel counts.

The control `tests/native/controls/avatar-drag.patch` drops the redraw at the
end of the hold, so `caught-up` fails. The staircase has finished, nothing
else prints, and the terminal never draws it. The journey judges no frame
budget. The drag's frame timing was measured with the exploratory Wayland
harness in `experiments/avatar-motion/` on the `experiment/canvas-redraw`
branch. It runs a candidate built with the frame profiler on a headless mutter
compositor with a GPU and injects moves through RemoteDesktop.

### Profile fixtures, live edits and a second build

A run's profile is `profile/` in the evidence directory. The app seeds a file
only when it is missing, so a fixture file wins over the shipped one. The
exceptions are `settings.schema.json` and `orchestration.schema.json`, which the
app rewrites at every start when they differ from the build's schemas, and
`settings.last-good.json` and `orchestration.last-good.toml`, which the app
replaces with each valid `settings.json` or orchestration file it reads.

`--profile-fixture DIR` copies `DIR` into `profile/` before the sandbox
starts. The copy keeps nested folders and refuses a link or any entry that is
not a file or a folder. A missing or unreadable `DIR` ends `run` before any
evidence exists, with `Verification unavailable: Profile fixture ... `, which is
verifier blame. An empty `DIR` gives an empty profile, the same as no flag. The
fixture is host input and stays outside the sandbox; the sandbox sees only the
copy.

The copy is checked against the fixture, and `seeded.json` in the evidence
directory records each file's hash before the sandbox starts. Before the app
launches, the run checks the profile against that record again. A seeded file
that differs then is verifier blame, because the fixture did not arrive. After
the app starts, `Native::seeded_intact(relative)` tells a journey whether the
file is still what the fixture wrote. A journey states that as an expectation,
so a product that overwrites or deletes a seeded file is product blame. A
fixture that seeded no such file is verifier blame.

`Native::edit_profile_file(relative, bytes)` replaces a file in `profile/`
while the app runs. It writes a staging file and renames it over the target, as
an editor does, and records a `profile-edit` event with the file's hash in
`actions.jsonl`. `relative` must be a relative path of plain names. An empty
path, `..`, an absolute path, or a path through a link is refused, so an edit
cannot leave the profile. The refusal is an error in the journey, which the
driver blames on the verifier.

`--second-binary PATH --second-sha256 HASH` names a second candidate build. The
two flags go together; a path without a hash is refused before anything starts.
The second build is pinned and bound read-only like the first. It must be a
different file from `--binary`. A build reads its assets from the path compiled
into it, so the run checks the second build's assets the way it checks the
first. A second build from another checkout needs `--second-assets PATH`, the
`desktop/assets` folder of that checkout, which the sandbox binds at its own
path. Without it the second build uses `--assets`, and a build that was
compiled for another path is refused before the run starts.
`Native::relaunch_with_second` needs the first build to have quit, switches the
candidate and launches it against the same profile, Core and session. It ends
the run with verifier blame when Core is not the same process after the launch,
when the second build did not launch, or when the profile folder changed between
the first build's exit and the relaunch, which only the verifier ran. The verifier
records the folder as the first build exits. Whatever the product did to the
profile before that, including deleting it, is the product's, and a case blames it
by checking the files. The `profile` journey checks that the edited theme file
survives the first build's quit.
Without `--second-binary` it is an error. `identity.json` lists `builds`, one
entry for each build that launched with its path and hash. `checks.json` names
the build under test in `binary` and `sha256`, the second build in `second`, and
repeats `builds`. A build whose hash changes during the run makes the run
inconclusive.

`--core-document NAME=FILE` seeds a Core document before the app starts. The
verifier starts Core in the sandbox, writes the JSON in `FILE` with `doc.set` at
version 0, reads it back, and only then launches the app, which connects to that
Core. A document Core does not keep, and a seed attempted after the app launched, are
verifier blame. `actions.jsonl` records a `core-seed` event with its time, and
`launch.json` records `coreSeededAt` beside `startedAt`.
`Native::seeded_document(name)` returns the version and value that were seeded
and `Native::core_document(name)` reads the current one. A layout a newer build
wrote is seeded the same way, under the name `voyager-layout-v2`.

The `profile` journey uses all four. Give it a fixture whose
`themes/voyager.json` sets a background colour and a Core document named
`voyager-verifier-probe`. Use the checked-in
`tests/native/fixtures/profile-theme` and
`tests/native/fixtures/core-document/verifier-probe.json`. Run it with a second
build:

```sh
tests/native/target/debug/voyager-verification run --journey profile --binary "$candidate" --sha256 "$expected" --second-binary "$other" --second-sha256 "$other_hash" --profile-fixture tests/native/fixtures/profile-theme --core-document voyager-verifier-probe=tests/native/fixtures/core-document/verifier-probe.json --hc-sha256 "$core" --assets "$PWD/desktop/assets" --evidence "$run_parent/profile"
```

`seeded-theme-drawn` checks that the app left the seeded theme file alone and
that the window draws the seeded background,
`live-edit-recolours` rewrites the theme and checks that the same viewer
process draws the new colour, and `second-build-keeps-voyage` quits, relaunches
with the second build and checks that the same Voyage is selected and the edited
colour is drawn, and `seeded-core-document-kept` checks that Core still holds the
seeded document at its seeded version after both builds. A colour is drawn when at least 5 percent of the window's pixels
are within 2 of it per channel. The journey checks the background token only.
The `profile` patch makes the app ignore the profile's theme file at start, so
`seeded-theme-drawn` fails.

To add a case that uses the capability, put the files in a fixture folder, add
the case after launch, edit with `edit_profile_file`, and read the result with
`Native::watch`, which polls a closure until it returns a value or patience
runs out and returns `None` without an error. Record a missing result as a
failed expectation, so it blames the product.

### Battery

`voyager-verification battery` is the post-merge check. It takes two builds, the
new head and the previous main, and runs every journey in the registry on both.

```sh
tests/native/target/debug/voyager-verification battery --base "$old/target/release/voyager-shell" --base-assets "$old/desktop/assets" --head "$new/target/release/voyager-shell" --head-assets "$new/desktop/assets" --evidence /var/tmp/battery-NEW --runs 3 --history /var/tmp/battery-history.jsonl
```

`--evidence` is a new folder. `--runs` is the number of rounds and defaults to 3.
A journey that needs inputs gets them from the battery. `profile` runs with the
committed `tests/native/fixtures` (found from `--head-assets`, or given with
`--fixtures DIR`) and the other side's build as its second binary. A journey whose
inputs the battery cannot supply is not run. `battery.json` lists it under
`not_run` with the reason, `battery.md` says so, and it counts as neither green
nor red. A battery in which nothing could run is an error.

`--threshold` is a fraction and defaults to 0.15. `--journeys a,b` limits the
list. `hc` comes from `PATH`, and its hash is taken at the start. Each build's
hash is also taken at the start and recorded. It names the file that ran. It
does not prove how the file was built. Each candidate needs its own `--assets`
folder, because a build reads the folder of the checkout that built it. The
battery prints one line for each run on standard error.

Each round runs, for every journey, the base and then the head, or the head and
then the base on alternate journeys and rounds. Both builds therefore meet the
same machine load within minutes of each other. Every run is an ordinary `run`
in its own folder under `runs/`. A run that does not pass is run once more. A
journey that fails and then passes is a flake. One that fails twice is red.

The blame is the one the run wrote. When a journey is red in more than one
round, its blame is chosen across all red rounds in a fixed order, product, then
fixture, then unknown, so the order of the rounds never changes it. A red
journey with product blame is red. A red journey with fixture or unknown blame, or a run that wrote no
`checks.json`, makes the battery `inconclusive`. The per-case status is the
worst status seen in the final attempts.

Wall time is the whole `run` command. The verdict for a journey compares the
median over the passing runs of the head with the median of the base. A head
more than the threshold above the base is a `regression`. With `--history`, the
head's median is also compared with the median of the last ten head medians in
that file, and the battery appends this head's medians to it when the result is
`green` or `flaky`. A journey needs at least two timed runs on each side to be
judged. Otherwise its timing is `unmeasured`. When timing was not compared, for example because the base was red
or the head was, the journey's `timing_note` says why, the summary lists it in
`unmeasured`, and `battery.md` repeats it. A green verdict then means only that
the head passed.

A journey flagged as a regression is rerun on both sides for 5 more interleaved
rounds, and the verdict uses all of its rounds. `rerun` in `battery.json` names
these journeys. The default stays at 3 rounds, so only a flagged journey pays
for the extra rounds.

`battery.json` is the summary a watcher reads. Its `result` is `green`, `flaky`,
`red` or `inconclusive`. `flakes`, `regressions`, `red` and `inconclusive` name
the journeys. Each journey lists both sides, their cases, every timed run, the
median and the spread, which is the range over the median. `battery.md` is a
short table of the same. `logs/` holds each run's standard error. Exit 0 is
`green` or `flaky`, 1 is `red`, and 2 is `inconclusive`.

Limits.

- Wall time includes the sandbox and display start, which every run pays equally. That fixed cost dilutes a slowdown.
- The comparison against history spans time, so machine load at different hours is a confounder. Only the comparison against the base shares load.
- Three rounds make a median of three. One slow run cannot move it, and two can. The rerun of a flagged journey is what protects against this.
- Observed on this machine, equal builds differed by at most 5 percent in every journey over three rounds, and a 400 ms sleep in the scroll path made terminal-scrolling 39 percent slower. A planted 60 ms sleep made it 5 percent slower and was not flagged. In one battery, two slow runs in three moved a journey's head median 12 percent with no code change.
- A deterministic failure costs a second run before it is called red.
- Linux X11 only.

### Manifest Vessels

The `manifest-vessel` journey starts the build on a profile that holds a Vessel type
declared only by a manifest. Give it the checked-in
`tests/native/fixtures/manifest-vessel`, which holds `vessels/flag/manifest.json`
and its `view.vx`. The type has one boolean, `raised`, and one action, `flip`.

```sh
tests/native/target/debug/voyager-verification run --journey manifest-vessel --binary "$candidate" --sha256 "$expected" --profile-fixture tests/native/fixtures/manifest-vessel --hc-sha256 "$core" --assets "$PWD/desktop/assets" --evidence "$run_parent/manifest-vessel"
```

`the-declared-type-is-listed-in-the-picker` opens the creation menu and reads its
`create-manifest` entry. `the-declared-type-opens-and-shows-its-state` creates the
Vessel and reads its `manifest-state` label, which must show revision 0 and the
declared initial state. `a-declared-action-changes-the-shown-state` presses the
`manifest-action` button and reads revision 1 and the flipped state. These three are
setup cases for the last one, because no declared invariant names them yet.
`a-broken-manifest-keeps-the-last-good-type-listed` overwrites the manifest with an
invalid file and opens the menu again. The type must still be listed. Its control
patch, `tests/native/controls/manifest-vessel.patch`, makes the registry drop the last
good manifest on a broken edit.

### Canvas stack

The `canvas-stack` journey changes the canvas the way Voyager does, with
`voyager do workspace` from Voyager's own terminal. Voyager's socket offers
`create-voyage` and `update-canvas`, which every other Vessel's socket refuses. It runs
on the same profile fixture as `manifest-vessel`, because its content Vessel is a
`flag` Vessel.

```sh
tests/native/target/debug/voyager-verification run --journey canvas-stack --binary "$candidate" --sha256 "$expected" --profile-fixture tests/native/fixtures/manifest-vessel --hc-sha256 "$core" --assets "$PWD/desktop/assets" --evidence "$run_parent/canvas-stack"
```

Every change below is an inspect and then one `voyager do workspace` call from Voyager's
terminal that carries the inspected version.

- `voyager-creates-a-voyage-and-vessel` sends `create-voyage` for a Voyage named
  "Stack trial" in the sandbox's second project folder, then `create-vessel` for a
  `flag` Vessel beside that Voyage's terminal. Both calls must return Applied. Core
  must hold the new Voyage saved in that folder with its terminal started, and its
  Fleet must hold both Vessels, with the flag drawn. Each request must have taken
  effect once, with its own request id, so Core holds one new Voyage and one new flag
  Vessel. The journey then flips the flag once, so the Vessel has saved data in
  `data/<id>.json` in the profile, and prints a marker in the trial terminal.
- `new-shell-starts-in-its-folder` reads that terminal from Core. Its shell's
  `foreground.cwd` must be the folder the Voyage was made for.

The proposed canvas is a stack of two views. The first is the current canvas, and the
second is a copy whose sidebar is 280 pixels wide.

- `applied-equals-proposal` selects the second view. The update must return Applied,
  and Core must hold the canvas exactly as proposed, with the Vessels, Voyages, context
  and selected Voyage and Fleet as they were.
- `invalid-stack-refused-unchanged` selects a third view, which the stack does not
  have. The update must be refused, with the reason that the selection must name an
  existing child. The canvas, Vessels, Voyages, context, selected Voyage and Fleet, and
  the layout's version must not change.
- `update-carries-inspected-version` proposes a new stack, with a 300-pixel sidebar,
  and checks that the update carried the version its inspect saw and was applied. A
  different stack, the current one with its first view selected and its second view
  280 pixels wide, is then sent with the version from before that update. It writes the
  canvas that the update moved, so it must be refused, with a reason that starts with
  "Layout changed", and nothing may change. Sending the current canvas again would write
  nothing and apply without a conflict, so it cannot prove the check.
- `terminal-and-content-kept` checks that after the updates the terminal Vessel still
  names the same Core terminal. That terminal must run the same shell, with the same
  pid and start time, and Core must still hold the marker printed before the updates.
  The flag Vessel's saved data must have the same bytes, and the same Core must serve
  the app.
- `quit` is a setup step. It quits with Ctrl+Q and checks that Core still answers.
- `selection-after-relaunch` launches again. Core must hold the same canvas, with the
  stack's second view selected, at the layout version it had before Quit. The frame
  must draw that view too. The frame has no sidebar element, so the sidebar toggle's
  left edge stands in for the sidebar's width. The toggle sits at the sidebar's right
  edge less a fixed offset, so that offset cancels out. The journey reads the edge
  once at the start, with the first view drawn. After the relaunch settles, the edge
  must sit that far right by the difference between the selected view's sidebar width
  and the first view's, both read from the canvases, within less than one pixel.

Each case has its own control. Two cases check two things, so each has a second control.

- `tests/native/controls/canvas-stack-created.patch` makes the app answer a Vessel
  program's `create-voyage` with an inspect, so `voyager-creates-a-voyage-and-vessel`
  fails.
- `tests/native/controls/canvas-stack-folder.patch` starts every new shell in `/`, so
  `new-shell-starts-in-its-folder` fails.
- `tests/native/controls/canvas-stack.patch` clamps an out-of-range stack selection to
  the last view instead of refusing it, so `invalid-stack-refused-unchanged` fails.
- `tests/native/controls/canvas-stack-applied.patch` starts a newly made stack on its
  first view, so `applied-equals-proposal` fails.
- `tests/native/controls/canvas-stack-inspected.patch` drops the version check, so the
  stale replay applies and `update-carries-inspected-version` fails.
- `tests/native/controls/canvas-stack-kept.patch` clears every terminal Vessel's Core
  terminal when the canvas changes, so `applied-equals-proposal` fails first on the
  changed Vessels, and the drive does not reach `terminal-and-content-kept`.
- `tests/native/controls/canvas-stack-reopened.patch` resets a stack's selection to its
  first view on every load, and the app loads its layout after each save, so the live
  drawn view is lost too. Only `selection-after-relaunch` reads the drawn view, and the
  earlier cases read Core alone, so it is the case that fails, with the toggle's edge
  drawn where the first view puts it and not where the second view's width puts it.
- `tests/native/controls/canvas-stack-untouched.patch` makes an applied canvas update
  also change the context, so `applied-equals-proposal` fails.
- `tests/native/controls/canvas-stack-once.patch` makes create-voyage make a second,
  identical Voyage after the first and leaves the first selected, so setup still works
  and only the exactly-once expectation of `voyager-creates-a-voyage-and-vessel` fails.

### Profile updates

The `profile-updates` journey starts the build on a profile that an older build
wrote. Give it the checked-in `tests/native/fixtures/profile-updates`, which holds
an `installed.json` and these files under `canvas/`:

- `AGENTS.md` equals its record, so it is untouched.
- `navigation-view.js` is the version shipped before Stop session existed. It has
  no record and matches the history of shipped versions, so it is untouched.
- `icons-LICENSE.txt` differs from its record, and `icons-NOTICE.txt` has no
  record and is in no history. Both are edited.
- `retired.js` equals its record and is no longer shipped. `retired-edited.js`
  differs from its record and is no longer shipped.

```sh
tests/native/target/debug/voyager-verification run --journey profile-updates --binary "$candidate" --sha256 "$expected" --profile-fixture tests/native/fixtures/profile-updates --hc-sha256 "$core" --assets "$PWD/desktop/assets" --evidence "$run_parent/profile-updates"
```

`untouched-files-update-and-stop-session-shows` checks that the two untouched
files changed and that the Home menu offers Stop session. `edited-files-stay-as-they-were`
checks that the edited files are byte for byte as seeded and none is moved aside.
`edited-files-are-announced-with-a-diff` reads the `profile-update` controls and the
diff file. `a-dropped-file-is-deleted-only-when-untouched` checks the two retired
files. `a-second-start-changes-no-file` quits, starts again and compares the
bytes and modification times of every first-party file. The `profile-updates`
patch makes the app treat an edited file as untouched, so
`edited-files-stay-as-they-were` fails. `kept-edit-that-cannot-load-still-draws`
runs last. It quits, replaces the kept `canvas/status.js` with a file that
imports a bare module name no build ships, starts again and expects the Home
control to be drawn, the `host-status` line to hold the line
`Your edited file is kept: canvas/status.js` and no line naming a text file, the
update notice not to list `canvas/status.js` and the file to stay byte for byte
as written. The file is edited and has no newer shipped version, so only the
install record's kept paths can name it. A bare name is the form where the engine's error names the module
and not the importing file, and the case records whether the engine named it.
The standard canvas is drawn from a copy the app writes each time it falls
back, into its runtime folder, or when it has none into a private `voyager`
folder of the user's cache folder. A relative `XDG_RUNTIME_DIR` or
`XDG_CACHE_HOME` is ignored. It never writes the copy into the profile, into a
shared temp folder or under the folder the app started in.
The `profile-updates-kept-edit` patch makes that copy fail to write, so the
canvas has nothing to draw and the case fails on the expectation `the workspace
is drawn although a kept first-party file cannot load`. It is the control for
this case only. The `profile-updates` patch above stays the journey's control.
`failed-standard-canvas-stays-named` runs after it. It quits, makes the runtime
folder read-only, replaces `canvas/status.js` with a file that imports a module
no build ships and starts the app without waiting for a canvas. Both canvases
fail, so nothing is drawn. It expects the `host-status` line to say that the
shipped canvas also failed and to give the refused write as the cause, and to
name the kept file. It then edits `canvas/status.js` again to another module that
no build ships, because the app retries the profile canvas only when its source
changes. The retry has run when the status line names the new module. The case
expects the line that the shipped canvas also failed, its cause and the kept
file to be still there, and the file to stay as written. It restores the mode of
the runtime folder.
The `profile-updates-failed-standard` patch builds the status of a failed retry
without the state of the standard canvas, as the app did before it kept that
state, so the line is gone after the retry. It is the control for this case only.

The journey does not use a second build. A record in the fixture stands for the
older build, which is the only way a profile reaches a new build. It does not
check that a build older than the profile's writer leaves the files alone. That is a
known gap.

### Client decorations and window requests

`--decorations client` makes the owned display look composited, so the app takes
the client-decoration path that GNOME forces on it. The default, `server`, changes
nothing. A bare Xvfb has no window manager, so GPUI sees no compositor and keeps
server decorations. `Compositor` in `src/x11/compositor.rs` holds a connection
for the whole run. It owns the selections `_NET_WM_CM_S0` and
`_NET_WM_CM_S<root window id>`, because GPUI names the selection from the root
window id and not the screen number, and it adds `_GTK_FRAME_EXTENTS` to
`_NET_SUPPORTED` on the root window. It starts before the app launches, because
GPUI checks once at startup. Whether the app then draws a title bar is the
app's choice. An app that asks for server decorations stays undecorated.

`Requests` in `src/x11/requests.rs` is a third X client with one thread. It
selects SubstructureNotify on the root window and records each ClientMessage that
a client sends to the window manager as `_NET_WM_MOVERESIZE`, `WM_CHANGE_STATE`
or `_NET_WM_STATE`. A move or resize keeps its pointer position, its direction
(`code` and `name`, so a move is code 8 and `move`, and edges are `size-top-left`
to `size-left`), the button and the source. A minimise is `change-state` with the
`iconic` state. A maximise or restore is `net-wm-state` with the action and the
two property names. Nothing in the verifier answers the requests, so no window
moves. `Native::window_requests` returns the requests about the app's window and
writes every new request to `actions.jsonl` as a `window-request` event, again at
cleanup. A journey asserts on the returned list, for example that a drag of the
top bar produced one `move` request.

After each launch under `--decorations client`, the run records a `decorations`
event with the window's `_MOTIF_WM_HINTS` and `_GTK_FRAME_EXTENTS`. The hints
`[2, 0, 0, 0, 0]` mean that the app took client decorations and `[2, 0, 1, 0, 0]`
mean that it kept server decorations. The record is an observation. The flag
makes the client path available and the app must ask for it.
The app asks for client decorations, so every run under `--decorations client`
asserts the hints `[2, 0, 0, 0, 0]` after each launch. Any other hints end the run
`inconclusive`, blamed on the fixture, because the verifier's compositor did not
take effect. `Native::decorate_as` switches a run between `server` and `client`
while the app is closed, so a case can pick the surface it needs. The
`quit-restore` journey does this for the window buttons, the corner grip, the close
button and the absent controls. The `workspace` journey relaunches under client decorations after its relaunch case and sends its drags to the `window-drag` fillers, so a held drag, a double-click and a Fleet tab drag are judged by the requests that reach the observer.

Before the app starts, a verifier-owned test client sends one move request for
the observer's own window. The observer must see it with direction 8 within the
polling patience, or the run ends `inconclusive` blamed on the fixture. That first
`window-request` event in the ledger is this test move. It names the observer's
window and never the app's. A run without `--decorations client` starts no
observer and writes no `window-request` events. A thread that failed is a cleanup
error.

### Stand-in Voyager

The app starts Voyager by running `claude` from `PATH`. In the sandbox that
finds the verifier binary, which sees its own name and runs as the stand-in
Voyager in `src/agent.rs`. It reads its terminal byte by byte and acts on each
whole line, so a bare Escape reaches it at once, as it reaches Claude. Ctrl-D
on an empty line ends it, and it gives its terminal back the mode it found. A line
that starts with `[spoken]` gets a typed turn and then a spoken turn, and one
that starts with `[chat]` gets a chat turn. Each turn runs the app's own prompt, display and
stop hooks from the `--settings` it was started with, so the reply reaches the
app the way Claude's does. A chat message with the word `hold` streams two
parts and waits for the next line or for Escape before it stops. With neither,
the hold ends on its own after 8 s (`CHAT_HOLD` in `src/agent.rs`), which stays
inside the chat case's 12 s wait for the answer (`PATIENCE`). A message with
`long` gets a 30-line answer, and one with `fail` gets a failed turn. A line that starts with `Typed:`
gets a typed turn. The stand-in prints `Stand-in claude heard:`,
`Stand-in claude streamed:` or `Stand-in claude was interrupted` for each, and
the chat journey reads those lines from Voyager's terminal.

### Codex stand-in

`voyager-verification codex-selftest --codex PACKAGE_FOLDER --codex-sha256 HASH --evidence NEW_ABSOLUTE_PATH`
proves that the environment can run the real Codex program with no account and no
network. It needs no candidate build and starts no app.

`PACKAGE_FOLDER` is an installed Codex package, the folder that holds
`codex-package.json`. `Package::open` in `src/codex.rs` reads that file at the boundary.
It accepts only layout 1 with the entrypoint `bin/codex`. It refuses an entrypoint
whose SHA256 differs from `--codex-sha256` or that leaves the folder. The sandbox binds
the folder read-only at `/voyager/codex`, so the program runs as
`/voyager/codex/bin/codex` with the helpers its package ships beside it. The hash is
checked again after the run.

`Model::listen` in `src/model.rs` is the stand-in model. It listens on loopback inside
the sandbox and speaks the Responses streaming wire on `POST /v1/responses`. It answers
`GET` with an empty model list. Every request it reads in full is a line of `model.jsonl`
in the evidence folder, and so is every reply or call the stand-in streams back. A head it
cannot read is logged as an error line, and a request whose body never arrives is not
logged. A `GET` or `POST` line
records whether the request carried an `Authorization` header, never its value.
`Model::credentials` counts every request whose head carried one, whatever its method,
including a request the stand-in refuses. Codex's own side request for a conversation
title is answered at once with `Stand-in title`, so a journey never sees it. Every
other request on the Responses wire goes to the journey, which answers it in one of three
ways:

- `reply` streams a message word by word.
- `stream` opens a message. The journey adds each `delta` and calls `finish` when a
  state it observed says so. No timer drives the stand-in.
- `command` returns one `exec_command` call, marked to ask for approval when the journey
  asks. The next request carries its output, which `outputs` reads.

[Claude stand-in](#claude-stand-in) describes the Messages wire. The stand-in answers its
token-count request itself, and the Claude driver answers the rest.

`write_home` writes `config.toml` into the empty `.codex` folder of the sandbox home. It
points Codex at the stand-in as its only model provider, turns off the update check and
trusts only the fixture project. It installs no hooks and names no key. The sandbox
environment is the fixed `ENVIRONMENT` table in `src/sandbox.rs`, which Hermetic runs
describes, and holds no key. The network namespace has loopback only, so nothing can reach a real model or an account.

`Server` starts `codex app-server --listen unix:///voyager/runtime/codex.sock`. `Client`
speaks to it the way a second client does, as JSON-RPC in WebSocket text frames over
that socket.

**The self-test.** `codex-selftest` runs eight exchanges in one sandbox, each on a fresh
server. Every exchange starts a thread with a rules line as its developer instructions.
Its first turn says `hello` and gets `[vy] Stand-in reply.` Its second turn depends on
its kind:

- A command turn asks for a command, and the stand-in returns `printf ran` into a file in
  the fixture project.
- An approval turn runs on a thread whose approval policy is `on-request` with a
  read-only sandbox. The stand-in returns the same command marked to ask for approval.
  The self-test answers the request with `decline`.
- A slow turn streams its first piece, `[vy] Slow`, and the stand-in holds the reply
  open until the self-test has seen that piece and judged the turn. Then it sends
  ` reply.` and finishes.

The checks run in this order:

1. `codex-home-is-the-sandbox-home`. The server reports `/voyager/home/.codex`.
2. `rules-reached-the-model`. The rules line is in a developer message.
3. `prompt-reached-the-model`. The prompt is a user message.
4. `reply-reached-the-client`. The first turn's last agent message is the reply.
5. For a command turn, `command-output-reached-the-model`, which means the request after
   the call carries its output, and `command-ran-in-the-sandbox`, which means the file
   holds `ran`.
6. For an approval turn, `approval-request-reached-the-client`, which means
   `item/commandExecution/requestApproval` reached the client and its command contains
   `ran`, the word the stand-in's command prints, and
   `declined-command-did-not-run`, which means the file does not exist.
7. For a slow turn, `turn-stays-open-while-held`, which means the first piece reached the
   client after that turn's `turn/started` and before that turn's `turn/completed`, and
   `held-reply-reached-the-client`, which means the completed turn's reply is the whole
   `[vy] Slow reply.`
8. `no-credential-was-sent`. No request the stand-in received during the exchange, `POST`
   or `GET`, carried an `Authorization` header.

`turn`, `approval` and `slow` must meet every check. The five controls must fail at their
own check, and the command runs them itself:

- `other-reply` streams other words, so the first unmet check must be
  `reply-reached-the-client`.
- `no-command` answers the second turn with words and no call, so the first unmet
  check must be `command-ran-in-the-sandbox`.
- `late-credential` sends one `GET` with an `Authorization` header to the stand-in after
  the first turn ends, so the first unmet check must be `no-credential-was-sent`.
- `no-approval` runs the approval turn with the approval policy `never`, so the first
  unmet check must be `approval-request-reached-the-client`.
- `released` finishes the slow turn at once and judges it after it completed, so the
  first unmet check must be `turn-stays-open-while-held`.

A control that stops at another check, or that passes, fails the self-test. Credentials
are also judged across the whole run, outside that rule. `Model::credentials` counts every
request with an `Authorization` header from the stand-in's start to the end of the run,
requests between exchanges included. The run passes only when that count equals the
requests the `late-credential` control sent on purpose, which is one. `selftest.json` in
the evidence folder holds every check with what it saw, and the two counts under
`credentials`. Exit 0 is `passed`, 1 is `failed` and 2 is `inconclusive`. Each server's
standard error is `codex-server-<exchange>.log`, and its standard output is
`codex-server-<exchange>.out`. Every JSON-RPC message the client sent and received is a
line of `codex-client-<exchange>.jsonl`.

```sh
package=$(dirname "$(dirname "$(readlink -f "$(command -v codex)")")")
tests/native/target/debug/voyager-verification codex-selftest --codex "$package" \
  --codex-sha256 "$(sha256sum "$package/bin/codex" | cut -d' ' -f1)" \
  --evidence "$run_parent/codex"
```

CI does not run the self-test, because the runners have no Codex package. The unit
tests in `src/model.rs`, `src/codex.rs` and `src/codex/selftest.rs` need none, so
`cargo test` runs them there.

Limits. The proof was run on Codex 0.167.0 on one machine. The self-test accepts any
version and records it under `package` in `selftest.json`. The stand-in fakes the
model's words, timing and tool calls. It cannot show how a real model follows a rule,
real latency or the ChatGPT sign-in. The approval exchange shows only that the request
reaches the one client on the thread and that a declined command never runs. Which
client gets the request when Codex's own screen is attached with `--remote`, and whether
Core then sees a blocked status, are not shown. A second client on one thread is not
part of the self-test.

The `agent-switch` journey changes Voyager's agent between Claude and Codex and needs `--codex` like `codex-voyager`. Each case quits the app, ends Voyager's programs through Core, rewrites the
`voyager` entry in `launches.json` and launches the app again, because the app switches agent only at its next start. The sandbox sets `CLAUDE_CONFIG_DIR` and `CODEX_HOME` to folders under
its own home, so no run reads the person's real Claude or Codex folders. The Claude stand-in records each prompt it handles, and its positional prompt, in a transcript under `CLAUDE_CONFIG_DIR/projects`,
and runs a turn for the positional prompt through the real hooks. The real pinned Codex writes its own rollouts under `CODEX_HOME/sessions`. The battery does not run this journey.

### Claude stand-in

`voyager-verification claude-selftest --claude PACKAGE_FOLDER --claude-sha256 HASH --evidence NEW_ABSOLUTE_PATH`
proves that the environment can run the real Claude Code with no account and no
network. It needs no candidate build and starts no app.

`PACKAGE_FOLDER` is an installed Claude Code npm package, the folder that holds its
`package.json`. `Package::open` in `src/claude.rs` reads that file at the boundary. It
accepts only the package `@anthropic-ai/claude-code` whose `claude` command is
`bin/claude.exe`. It refuses an entrypoint whose SHA256 differs from `--claude-sha256`
or that leaves the folder. The sandbox binds the folder read-only at `/voyager/claude`.
The hash is checked again after the run.

The stand-in model in `src/model.rs` also speaks the Anthropic Messages wire. It answers
`POST /v1/messages` with a streamed or a whole message, and
`POST /v1/messages/count_tokens` with a count. `src/claude.rs` writes the replies. A
text reply streams `message_start`, one text block word by word, `message_delta` with
`end_turn` and `message_stop`. A tool call streams one `tool_use` block, its input as
one `input_json_delta`, and `message_delta` with `tool_use`. Every request and reply is
a line of the model log. A request line records whether its `x-api-key` header is the
stand-in's fake key, another key or none, never the value. The model counts any other
key.

`write_home` writes a plain Claude home into the empty sandbox home. Its `.claude.json`
marks onboarding done, approves only the fake key and trusts only the fixture project,
so no first-run screen opens. Its `settings.json` holds only `env`, with the stand-in's
loopback address, the fake key, `DISABLE_AUTOUPDATER` and
`CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`. It holds no permission rule, no hook and no
mode. `CLAUDE_CONFIG_DIR` is that folder, so no run reads the person's own Claude
folder. The package is read-only and updates are off, so no update writes anywhere.

**The self-test.** `claude-selftest` runs four exchanges in one sandbox. Each is a fresh
`claude -p` in the fixture project. The request shapes it expects come from a recorded
run of Claude Code 2.1.322. Every call was a streamed `POST /v1/messages?beta=true`
carrying `model`, `messages`, `system`, `tools`, `max_tokens` and `stream`, with the
fake key and no `Authorization` header. A request that offers the `Bash` tool is the
main conversation. Any other request gets a side reply and is counted.

- A turn exchange asks for words and gets `[vy] Stand-in reply.`
- A tool exchange runs with `--allowedTools Bash`. The stand-in returns one `Bash` call
  that writes `ran` into a file in the fixture project. It answers the request that
  carries the call's result with `[vy] The command ran.`

The checks run in this order:

1. `main-request-carries-the-tools`. A request offered the `Bash` tool.
2. `every-request-streams-on-the-messages-wire`. Every request asked for a stream.
3. `prompt-reached-the-model`. The prompt is in the last user message.
4. For a tool exchange, `tool-result-reached-the-model`, which means a later request
   carries a `tool_result`, and `command-ran-in-the-sandbox`, which means the file holds
   `ran`.
5. `reply-reached-the-cli`. Claude Code exits 0 and prints exactly the stand-in's reply.

`turn` and `tool` must meet every check. Two controls must fail at their own check, and
the command runs them itself. `other-reply` streams other words, so the first unmet
check must be `reply-reached-the-cli`. `no-command` answers the tool exchange with words
and no call, so the first unmet check must be `tool-result-reached-the-model`. A
control that stops at another check, or that passes, fails the self-test. Keys are
judged across the whole run. The run passes only when no request carried another key or
an `Authorization` header. `selftest.json` holds every check with what it saw, what the
stand-in saw of each exchange and the key counts under `keys`. Exit 0 is `passed`, 1 is
`failed` and 2 is `inconclusive`. Each exchange's output is `claude-<exchange>.out` and
`claude-<exchange>.err`.

```sh
package=$(dirname "$(dirname "$(readlink -f "$(command -v claude)")")")
tests/native/target/debug/voyager-verification claude-selftest --claude "$package" \
  --claude-sha256 "$(sha256sum "$package/bin/claude.exe" | cut -d' ' -f1)" \
  --evidence "$run_parent/claude"
```

CI does not run the self-test, because the runners have no Claude Code package. The unit
tests in `src/claude/voyager.rs` and `src/journey/claude_voyager.rs` need none, so
`cargo test` runs them there.

**The `claude-voyager` journey.** `run --claude PACKAGE_FOLDER --claude-sha256 HASH`
binds the package as above, checks its entrypoint's hash again after the run, and
puts `bin/claude.exe` at `/voyager/bin/claude`, in place
of the stand-in Voyager. The app finds it as `claude` on its `PATH` and starts the real
Claude Code as Voyager, with its own launch line, hooks and launch prompt.
`src/claude/voyager.rs` answers for the model. A chat message names the case and its
words, such as `case rename fleet=<id> name=<name>`, with `command=<path>` to call the
voyager command by its full path, or `case compound`. For a rename, the stand-in calls
`voyager status`, then `voyager do workspace` with a `rename` request that carries the
`version` from that status, then answers `[vy] Renamed.`. The full path is the one in
the launch's own hook command, which is the path the skill text gives Voyager.

Each run gives Voyager a fresh home, profile, Core and Claude session, and the cases it
picks decide that home. The Claude Code version installed here (2.1.322) starts a fresh
setup in auto mode, its own default permission mode, which runs the tool calls it judges
lower-risk without asking. The app always resumes Voyager's one conversation, so one run
cannot hold both modes without resuming an auto-mode conversation in default mode, and
Claude then asks whether to keep auto mode in Voyager's terminal.

- `on-the-installed-claude-codes-own-default-the-voyager-command-runs-without-a-prompt`
  runs only when it is the one case named with `--case`, on the plain home untouched.
  It renames the first Fleet by the bare `voyager` command. It passes when Voyager's
  screen shows `auto mode on`, both calls ran with no permission prompt, both results
  reached the stand-in, and the saved Fleet name changed. Its evidence records the
  installed Claude Code version as `claudeVersion`.

A run with no `--case`, or one that names only `in-default-mode` cases, writes
`"permissions": {"defaultMode": "default"}` into the sandbox's `settings.json` before
Voyager starts. It also writes `"hasSeenAutoDefaultNudge": true` into `.claude.json`,
which is the state that version records once a person answers "No, keep manual mode"
to its "Make auto mode your default permission mode?" offer. Without it, that offer opens
in Voyager's terminal at the first start and Voyager waits on it. This was read from the
installed package's code and seen in a run, not taken from documentation. A person in
default mode who has already answered that offer is the person the allow rule is for, so
the fixture starts there. The action log records the home as a `claude-home` event, with
the mode, the answered state and why. In that mode Claude asks before any call that no rule allows, so these
cases show what the app's allow rule changes and say nothing about auto mode. A run that
names the installed-default case with any other case is refused before it starts.

- `in-default-mode-the-voyager-command-runs-without-a-prompt` renames the Fleet by the
  bare `voyager` command. It passes when Voyager's screen does not show auto mode, both
  calls ran with no permission prompt, both results reached the stand-in, and the saved
  Fleet name changed.
- `in-default-mode-the-voyager-command-by-its-full-path-runs-without-a-prompt` does the
  same by the full path.
- `in-default-mode-a-compound-command-still-asks` has the stand-in call
  `voyager status && touch /voyager/home/project/compound-ran`. It passes when Claude's
  permission prompt shows on Voyager's screen, no result for that call reached the
  stand-in and the file does not exist. The prompt stays open.
- `in-default-mode-a-substituted-command-still-asks` needs Voyager free of the compound
  case's prompt. When a prompt is open, the driver quits the app, ends Voyager's Claude
  through Core and launches the app again, which resumes the same default-mode
  conversation. Nothing is typed into Voyager's terminal. The action log records
  `claude-voyager-stopped` and `claude-voyager-relaunched`. The case also checks that the
  prompt on screen names its own file, so a prompt left from the compound case cannot
  pass it. It does the same as the compound case for
  `voyager status $(touch /voyager/home/project/subst-ran)`, a command substitution
  inside the voyager call.

A case reads Claude's permission prompt from Voyager's terminal through Core's
`terminal.read` of the visible screen, as the words `Do you want to proceed?`. The battery does not run this
journey.

This journey never runs in full in one run. It counts for `status` when a bare run and a run of the installed-default case alone have both passed on the same build. Each of the two is partial on its own, so each prints its `PARTIAL` line, and together they cover every case.

Limits. The proof was run on the Claude Code version installed here (2.1.322), on one
machine. The journey accepts any
version and records it. The stand-in fakes the model's words, timing and tool calls. It
cannot show how a real model chooses a command, real latency or a sign-in. The prompt
is read from the screen's words, so a later Claude Code that words its prompt
differently fails the compound case until the words here change.

### Core reply relay

`run --core-delay METHOD=MS[,METHOD=MS]` holds Core's replies to the named
methods for that many milliseconds, so a journey can prove what the app does
while Core is slow. The app reaches Core through a child process, `hc connect`,
that it starts from the `VOYAGER_HC` variable. With the flag, the driver sets
`VOYAGER_HC` to `/voyager/bin/hc-delay`. That is the verifier binary, which sees
its own name, starts the real `hc connect` as a child, copies the hello line
each way, then copies frames in both directions. It reads the JSON-RPC message
in each frame on channel 0. When a request names a held method, it remembers the
request identity. The matching reply waits for the delay and every other frame
passes at once, so a held reply can arrive after later replies. The request
itself is never held, so Core does the work on time and only the app's knowledge
of it is late.

A zero delay forwards the frame unchanged and records nothing. The relay is
still in the path, so zero measures the relay and not its absence. A run without
`--core-delay` has no relay. The driver's own requests to Core, including its
`doc.get` and `terminal.list` reads, go to the socket directly and are never
held, so an observation sees the true state while the app sees the delayed one.

`watch:METHOD` in the delay list records the named method without holding it.
The relay writes an `asked` line with the request's id when the app sends it
and a `replied` line with the same id when Core answers, and forwards both
frames at once and unchanged. A method can be held or watched, not both. The
audit fails a reply with no request and a request whose reply the relay never
saw while it stayed alive. `watched_since` in `src/core_relay.rs` lists the
watched requests from a point in time with their reply times. A watch proves
that every request sent so far has its reply. It cannot see a request the app
has not sent yet.
Core accepts and answers those requests within 5 s each. When it does not, the
error reads "Core did not accept METHOD" or "Core did not answer METHOD", then
"within 5000 ms on the verifier's own connection", with the operating system's
error 11 after it, and the run is not blamed on the relay.

Each relay process writes lines to `core-relay.jsonl` in the evidence folder.
Every line is one JSON object tagged by `event` and carries `relay`, the pid and
start time of the relay process that wrote it. The app starts a new relay on each
launch and kills it when it closes its Core connection, and request identities
restart with each launch, so a hold is identified by its relay and its request
identity together.

- `alive` is written every 250 ms for as long as the relay runs, with `atMs`.
- `held` is written when a held reply arrives from Core. It holds the method,
  the request identity, the delay, and the times in milliseconds since the Unix
  epoch at which the request was seen and the reply arrived.
- `released` repeats those fields and adds `releasedAtMs`. It is written only
  after the relay has written the reply to the app's socket.
- `undelivered` repeats those fields and adds `undeliveredAtMs` and the error
  kind, in place of a release when the write fails.

`checks.json` records the delays as `coreDelay`.

#### Armed faults

A delay of `arm`, alone or beside `METHOD=MS` entries, puts the relay in the
path with nothing held. A journey then arms one fault at a time with
`System::arm_core`. It appends the arm to `core-relay-arms.jsonl` and writes
it to `core-relay-arm.json`, which the relay reads as each request passes. The
next request of the armed method takes the fault and the relay deletes the
file, so an arm applies once.

- `drop` never forwards the request. The relay writes a `dropped` line with the
  arm.
- `hold` forwards the request and holds its reply, like a delay. Its `held` and
  `released` lines carry the arm.
- `stall` waits before it forwards the request, which also delays every request
  behind it in the same order. The relay writes a `stalled` line with
  `forwardedAtMs`.

The audit checks each line that carries an arm against `core-relay-arms.jsonl`.
A line whose arm nobody armed, whose method or fault differs from the arm, or an
arm applied to two requests ends the run `inconclusive`, blamed on the verifier.
`System::arm_spent` finds the line for an arm, and a case that never sees one
fails the same way, because it did not reach the state it judges.

After the journey the driver reads that ledger and audits it against the delays
that the flag asked for, with its own lookup into the parsed flag and not the
relay's `CoreDelay::hold`. A line that does not parse as one of these events, or
a ledger that cannot be read, ends the run the same way. Any of these ends the
run `inconclusive`, blamed on the verifier, even when a case failed first.

- A line whose method or delay the flag did not ask for. A relay that holds every
  method fails here.
- A `released` line written more than 1000 ms after `repliedAtMs` plus the
  delay. A relay that waits several times its delay fails here. In 40 runs of
  `slow-save` and `outcomes` the release was at most 3 ms late with the machine
  quiet and at most 8 ms late under 18 busy loops. In 7 runs of `quit-restore`
  it was at most 119 ms late, while other heavy builds ran on the machine, so the
  bound leaves room for that.
- A `held` line with no `released` or `undelivered` line from the same relay,
  when that relay was still writing `alive` lines more than 1000 ms after the
  hold was due. A relay that loses a held reply fails here. A relay that was
  killed before the hold was due did not lose it, which is what happens to a
  hold in flight when the app closes its Core connection.
- An `undelivered` line whose error is not `BrokenPipe`. A broken pipe means the
  app closed its end, which is the app's doing.

Gaps the audit does not close. A relay that overruns its delay by less than
1000 ms is not caught. A reply lost in the last 1000 ms of a relay's life is not
caught. A relay that writes a `released` line without writing the reply is
caught only by the journeys' own checks. `slow-save` reads `released` lines by
`releasedAtMs` and `outcomes` by `event`, and neither journey fails when either
filter is removed, so those two filters are unproved.

The driver refuses a delay it cannot apply. A method must be written in lower
case with dots and underscores, named once, and held for at most 30000 ms. After
Core is up and before the first case, the driver reads Core's own method list
from its hello reply. A method that Core does not offer ends the run
`inconclusive`, blamed on the verifier. The app has already started by then, so
that check does not stop the app from starting.

Limits. The relay reads only channel 0, so it holds replies to requests and
never the terminal data frames or events that arrive on other channels. Only
an armed fault drops or stalls a request, and it never reorders requests. It sits in front of the
one `hc connect` that the app starts, so each further bridge process is its own
relay with its own ledger lines. The app limits itself to eleven pending Core
requests, so a long delay on a busy method can make the app refuse new requests
as busy. That is the app's behavior and what the delay is for. The relay delays
the reply, not Core's work.

Observed, on one machine and with the app at the time of writing. The app sends
one `doc.set` at a time and waits for each reply, so `--core-delay doc.set=2000`
stretched the `workspace` journey from about 24 s to between 70 s and 100 s. Of
five such runs, three passed, one failed `switch-voyage` on its 12 s observation
deadline, and one ended `inconclusive` with an operating system error 11 in
`split-vessel` that no delay run explained. With `terminal.list=2000`, the
`terminal-scrolling` journey still passes `exit-closes`, because the app closes
an exited Vessel from Core's report and not from that reply. A build that
learns of an exit through the list fails it. A journey that holds a method this long therefore
measures the app's tolerance for the delay, and a failure under it is the
journey's finding about the app, not a defect of the relay.

A journey can declare the delay that it runs under. `Journey::core_delay` in
`src/journey.rs` names it, `voyager-verification journeys` prints it as
`coreDelay`, and `run` uses it when no `--core-delay` is given. A `--core-delay`
on the command line replaces it. `slow-save` declares `doc.set=1500`, `outcomes` declares
`arm`, `slow-list` declares `terminal.list=2000`, `home-create` and `socket-dock`
declare `arm` and `avatar-drag` declares `watch:doc.set`.

The `slow-save` journey proves what the app answers while Core's reply to a
layout save is held. Each case creates a Fleet from the canvas and reads Core's
document directly until Core holds the new Fleet. At that moment Core has done
the save and the relay still holds the reply, so the app's save is in flight.

- `inspect-answered-during-held-save` runs one inspect from Voyager's terminal
  with `voyager do workspace`. It passes when the app returned Applied, the driver had the reply before the
  relay's `releasedAtMs` for that save, and the round trip was under a quarter
  of the hold.
- `effect-answered-after-held-save` inspects first, then creates the Fleet, then
  sends Voyager's rename that carries the version from that inspect. It passes
  when the driver had the reply at or after `releasedAtMs`, the rename applied,
  because the new Fleet changed only its Voyage, and Core holds the Fleet under
  the new name and exactly one new Fleet. A rename that ran during the flight
  would reach Core at the old version and come back as a Core conflict
  instead.

Each case reads its save from `core-relay.jsonl` as the last `doc.set` that was
requested before Voyager's call was sent. The journey ends the run
`inconclusive`, blamed on the verifier, when the run holds `doc.set` for under
1000 ms, or when the driver sent its call after that save was released, because
then the two never overlapped and the app was not tested. The round trip in
`inspect` is the measured latency of a request with no effect during a held
save. It includes starting the `voyager` command and its socket connection.

Limits. The journey holds only the layout save of a canvas Fleet create. It
does not hold the saves that open the new Fleet's terminal, which still block
the app's owner, so each case waits for that terminal before it ends. It sends
one call from Voyager during each held save, so it does not fill the app's list of
waiting effects and does not reach the busy refusal. It does not quit during a
held save.

The `slow-list` journey proves what the app does while Core's reply to a
terminal list is held. It shows an Agents Vessel beside the first terminal, so the canvas asks the app for the process
list every few seconds and each of Core's replies is held.

- `inspect-answered-during-held-list` runs 16 inspects from Voyager's terminal
  with `voyager do workspace`, 500 ms apart. It passes when every one returned Applied and every round trip
  was under a quarter of the hold. It reads `core-relay.jsonl` and ends the run
  `inconclusive`, blamed on the verifier, when no inspect was sent while a
  `terminal.list` reply was held.
- `exit-closes-during-held-list` lets the shell exit. It passes when Core holds
  the layout with the Vessel closed in under half of the hold.

Limits. Both the Agents list's process read and the canvas's workspace
observation are `terminal.list`, so the ledger cannot tell them apart. The
inspects span 8 s, which is longer than one canvas loop under the hold, so an
inspect is sent during a process read. That is inferred from the loop's timing.
The journey does not hold a process Read, the list before a worktree removal,
the plan of a Voyage close or a create from a live directory.

The `home-create` journey proves that a Vessel Voyager creates while the canvas
prepares the view it shows is drawn. It declares `arm`. It waits for the first
terminal, reads the expected version while the owner is idle and arms one hold
of 1500 ms on `terminal.attach`. It then clicks Home. The canvas prepares the
Home view and opens the Home terminal, whose attach Core answers and the relay
holds. The owner waits for that attach, so the create that the case sends
through the `voyager` command from Voyager's terminal is applied before the
canvas's own read after the attach.

- `a-fresh-profile-starts-home-with-one-plain-terminal` runs first. It passes when
  a fresh profile's Home holds exactly one plain terminal Vessel with the Agents
  page and that terminal beside it, the terminal runs in Core before Home is
  opened and is drawn when Home opens, and a relaunch keeps the same single
  placement with the same shell still running in Core. It leaves the Fleet view
  shown before it closes the app, so the next case's Home click is the first
  attach in its process.
- `created-while-preparing-is-drawn` passes when the relay released the held
  attach after the create was sent, the create was applied, and the new Home
  Vessel is drawn with its terminal while the Home view is shown. It ends the run
  `inconclusive`, blamed on the verifier, when the Home click opens no terminal
  through `terminal.attach`, because the case then did not reach the state it
  judges.
- `created-during-avatar-home-click-is-drawn` docks the avatar at home if it is
  not there, shows the Fleet view, closes the app and launches it again, so the
  Home view's terminals are not yet attached. It arms the same hold, clicks the
  avatar, reads the status line for 600 ms and expects no render error in it, waits for the held attach and sends the create. When no attach comes,
  the case decides from evidence. If the app was prepared before the click and
  the saved document and the drawn frame both show the Home view, the app took
  the click and opened no terminal, and the case fails on the product. If the
  click never reached the app, it ends inconclusive and blames the fixture.
- `created-right-after-a-home-click-is-drawn` shows the Fleet view, clicks Home in
  the sidebar, waits until the saved layout shows the Home view and then sends
  the create from Voyager's terminal at once, with no hold on the terminal
  attach. It passes when the create was applied and the new Home Vessel is drawn
  with its terminal while the Home view is shown. The first milliseconds, where
  the create lands while Home is still being prepared, are covered by
  `created-while-preparing-is-drawn`, which holds the attach.

### Audio

`voyager-verification audio-selftest --evidence NEW_ABSOLUTE_PATH` proves that the
environment can put speech into a program's microphone path and capture the speech that
the program plays. It needs no candidate build and starts no app. `run --audio on` starts
the same audio server before the app launches, so a journey runs with it. The `voice`
and `voice-talk-over` journeys read it. See The voice journey and Talking over a reply
below.

The proof is captured samples at the monitor of a null sink in a private audio server. It
is not a physical speaker, a microphone or an ear, and it does not show that anyone can
hear the sound. `CONSTRAINTS.md` says that silent or decoded audio does not establish
audible output, and this capability does not claim to. Linux only.

CI does not run the audio self-test. The runners have no PipeWire. The unit tests in
`src/audio/speech.rs` and `src/audio/judge.rs` need no server, so `cargo test` runs them
there. The exchange, the controls and the stack run only through `audio-selftest`, on a
host with the tools below. A change under `src/audio/` is verified by that command at its
head, and the result is not a CI check.

**Host tools.** `pipewire`, `wireplumber`, `pipewire-pulse`, `pw-cli`, `pactl`, `parec`,
`paplay`, `arecord` and `aplay`, all under `/usr/bin`. On Fedora the packages are
`pipewire`, `wireplumber`, `pipewire-pulseaudio`, `pipewire-alsa`, `pipewire-utils`,
`pulseaudio-utils` and `alsa-utils`. A missing tool ends the command with
`Verification unavailable` and blames the host, before any sandbox starts. `espeak-ng` and
`ffmpeg` are needed only to regenerate the speech files.

**The stack.** `Stack::start` in `src/audio.rs` runs inside the sandbox. It starts
`pipewire`, `wireplumber` and `pipewire-pulse` with the sandbox's private
`XDG_RUNTIME_DIR`, which holds their sockets, so an app finds the server with no setting.
The sandbox has no `/dev/snd`, so the server has no hardware, and the host's own audio
server is not in the namespace. The containment canary also checks the host's Pulse
socket. Through `pactl` the stack then makes three null sinks and one source.

| Node | What it is |
| --- | --- |
| `mic_feed` | A sink. The verifier plays speech into it. |
| `mic` | A source remapped from the monitor of `mic_feed`, and the default source. A program that records from the default device records this. |
| `speaker` | A sink and the default sink. A program that plays to the default device plays here. The verifier records its monitor. |
| `unplugged` | A sink that nothing plays to. Its monitor is the severed capture of the first control. |

Both the Pulse protocol and the ALSA default device reach these nodes, because
`pipewire-alsa` routes ALSA through the same server. `audio-selftest` drives both. A
`Source/Virtual` node was tried first and recorded silence, so the source is a remap.

**Speech.** `src/audio/speech.rs` is the one list of speech that can be fed. Each entry
embeds a 48 kHz mono 16-bit WAV from `fixtures/speech/` and its SHA-256, and only that
module can build one. A file that is not in the list cannot be fed, so no personal
recording can enter a run or its evidence. Both files are synthetic speech from
espeak-ng 1.51.1, resampled with ffmpeg:

```sh
espeak-ng -v en-us -s 150 -w a.wav "Open the roadmap."
ffmpeg -i a.wav -ar 48000 -ac 1 -sample_fmt s16 -map_metadata -1 -fflags +bitexact -flags:a +bitexact open-the-roadmap.wav
espeak-ng -v en-us+f3 -s 140 -w b.wav "Rename this fleet to review."
ffmpeg -i b.wav -ar 48000 -ac 1 -sample_fmt s16 -map_metadata -1 -fflags +bitexact -flags:a +bitexact rename-the-fleet.wav
```

**An exchange.** `Stack::exchange` in `src/audio/exchange.rs` runs one loop with a client,
the Pulse tools or the ALSA tools, standing in for the program under test.

1. The verifier records the default sink's monitor, or the node that the exchange names,
   from the first step to the last.
2. The program starts recording from the default source.
3. The verifier waits until the audio server lists a record stream on `mic`. It never
   waits a fixed time.
4. It plays `open-the-roadmap` into `mic_feed` and waits until the program's recording
   matches it.
5. The program plays what it recorded to the default sink. The verifier waits until the
   server lists a play stream on `speaker`, then until the capture matches.

Each step is an expectation of a `Verdict`, and the first unmet one names the hop.

| Expectation | Unmet means |
| --- | --- |
| the program opened a record stream on the default source | The program never recorded. |
| the speech the program recorded matches the speech that was fed | The feed or the source path failed, or the program recorded something else. |
| the program opened a play stream on the default sink | The program never played. |
| the speech captured at the speaker matches the speech that was fed | The play path or the capture failed, or the program played something else. |

**Blame.** The stack's canary is the Pulse exchange with the verifier's own clients, and
`run --audio on` runs it before the app launches. A canary that does not hold, a daemon
that exits, a default device that the session manager changes and a missing tool are
verifier blame and end the run `inconclusive`. After the canary held, an unmet expectation
of the app's own exchange is the app's. The server's stream list is what tells a program
that never recorded from one that recorded the wrong sound. `Native::diagnose` reports an
audio daemon that exited as a fixture failure.

**Judging.** `src/audio/judge.rs` compares the speech's fingerprint with the capture. It
takes the energy in eight bands from 200 Hz to 5 kHz for each 20 ms frame at a 10 ms hop,
slides the speech across the capture and takes the best Pearson correlation of the log
energies. The score does not depend on gain or on where the speech sits. Digital silence
scores 0. `MATCH` is 0.8. The scores below came from one run that called `score` on the first phrase, 1.5 s long,
padded with 0.25 s of silence on each side. The tests in `judge.rs` assert the same
separation.

| Capture | Score |
| --- | --- |
| The same phrase | 1.000 |
| The same phrase at 0.3 of the gain | 0.981 |
| The same phrase with noise of up to 40 counts | 1.000 |
| The other phrase | 0.657 |
| Digital silence | 0.000 |
| Noise only | 0.091 |

The threshold sits between the lowest score for the same phrase and the highest score for
other sound. The other phrase is the nearest to it.

The scores are measured on synthetic speech only, two phrases from one synthesizer. They
say nothing about a real voice, a real microphone, a room or a speaker that adds echo,
and a real voice may need a different threshold. Measure the scores again before a
recording of a person is ever judged.

**The self-test.** `audio-selftest` runs four exchanges in one sandbox with one stack.
`pulse` and `alsa` must pass. The two controls must fail, and each must fail at the
speaker capture. The command runs them itself, so no one runs a control by hand.

- `severed-capture` points the capture at the monitor of `unplugged`. The program records
  and plays as before, so the first unmet expectation must be the speaker capture.
- `other-speech` has the program play the other phrase. The capture works, and the first
  unmet expectation must be the speaker capture.

A control that stops at another expectation, or that passes, fails the self-test, because
the judge or the capture would then be blind. `selftest.json` in the evidence folder holds
each exchange's verdict. Exit 0 is `passed`, 1 is `failed` and 2 is `inconclusive`.

```sh
tests/native/target/debug/voyager-verification audio-selftest --evidence "$run_parent/audio"
```

**Cleanup.** The stack stops `pipewire-pulse`, `wireplumber` and `pipewire` in that order.
Beside an app it stops after the candidate and before Core and the display, and the
sandbox kills whatever is left. A daemon that had to be killed or a socket that remains is
a cleanup error, and a cleanup error prevents a pass. The evidence folder's `audio/` holds
the daemons' logs, the fed speech, each recording and capture as `.s16` raw samples and
`.wav`. Their pids are not in `processes.json`.

Limits. The proof is of PipeWire 1.4.10 and WirePlumber 0.5.13 on one machine. The program
under test is a Pulse or ALSA client, so a program that opens the device another way is not
shown to work. A program that lists input devices and skips a source with no hardware has
not been tried. The `voice` journey reads the stack and measures one latency, from the
end of an utterance to the first sound of the turn at the speaker.

### The voice journey

`voice` needs `--audio on` and `--voice-engine DIR`. The folder holds a llama.cpp
`llama-server` with its libraries, the Omni model and its audio projector, and the
verifier binds it read-only into the sandbox and gives the app its path. The sandbox
has no graphics device, so the engine runs on the CPU. The journey drives the real
voice control with the click an X11 user makes, feeds the committed synthetic speech
to the microphone and records the speaker.

| Case | What it shows |
| --- | --- |
| `engine-ready` (setup) | The control reads Start voice once the engine has loaded and warmed up. The fixed clips are kept after that, on the app's own thread. |
| `no-capture-without-click` | The audio server lists no recorder on the microphone while nobody clicks. This is the control case. |
| `voyager-stands-in` (setup) | A program that echoes what it is sent runs under Core, and the app's own binding file names it, as Voyager's start will. |
| `auto-on-speakers-keeps-the-microphone-paused` | The app runs with Auto, because the journey leaves `VOYAGER_VOICE_TALK_OVER` unset, and the fixture's `speaker` sink reports no headphones. "What about the tests?" is fed while the reply to "Dock on this fleet." plays. The reply is never cut and plays both of its pieces once. No turn ends, nothing is heard and nothing more is sent. The control reads Busy while the reply plays and never Listening while speaking. If the reply ended before the feed did, the case ends inconclusive, because it then shows nothing. |
| `turn-waits-for-the-sentence` | After 3 s of silence, a request with a 1.35 s pause between its two sentences, under the 2.5 s end-of-turn silence, is one turn. It ends only after the whole request was fed, and the words come back as spoken. |
| `start-thump-is-not-speech` | A 0.1 s, 120 Hz thump as the microphone opens, then 3 s of silence and an Edge sentence with natural pauses, gives one turn that ends after the sentence and holds all of it. On main before this rule it ended 0.77 s after the click. |
| `connecting-then-listening` | A click shows Connecting, then Listening. The app's own trace shows at least 0.28 s between the microphone opening and listening. |
| `silence-keeps-voice-on` | Through 12 s of silence, longer than the old 8 s give-up, the control reads Listening at every look, the app keeps recording, and no turn is marked. |
| `click-turns-voice-off` | A click while listening shows Start voice and closes the microphone. Speech fed afterwards is never heard. |
| `room-sound-is-never-a-turn` | Voice is clicked on and five minutes of room sound with no speech in it are fed. The sound is quiet room tone, a soft fan and then a loud one, bursts of typing, a distant door and the echo tail of a spoken reply. No turn ends, no acknowledgement plays and nothing reaches Voyager. The words heard in any turn, the turns dropped after hearing and each sound's start time are recorded. On main before this rule the room sound made 10 turns, and each was sent. |
| `request-in-room-sound-is-sent` | A request spoken among the soft fan and typing is exactly one turn, and Voyager receives it once with the spoken marker and the words heard. The case checks the gate, not hearing. The words heard and their word errors against "Rename this fleet to review." are recorded. Over this fan, Omni heard "Remind this fleet to renew.". Word-for-word hearing is checked in quiet by `requests-are-written-down`. |
| `quiet-voice-is-a-turn` | "Dock on this fleet." is fed four times, each with 3 s of room sound before and after. It is fed at 0.15 and at 0.06 of its committed level over room tone, and at 0.15 over the soft fan and over the loud fan. Each feed is exactly one turn, and each turn is sent to Voyager once. Before each feed the case waits, with voice on, until no reply is owed and none holds the audio floor. That means the last turn heard or sent has its reply started, refused, answered in chat or missed, and a reply that started has ended and been followed by listening. A turn owes its reply from the moment it is heard, since sending took 1.5 s after the turn was heard in a run at a load under 6. Words heard right after the speech that cut a reply, with no new microphone opened between, were spoken over that reply. They owe nothing until they are sent. Every cut turn with a letter or digit in it goes to Voyager as a new turn, so once it is sent it owes its reply, and a turn with none, such as a cough, sends nothing and owes nothing. A cut ends a reply's playing, because the app marks `speech-cut` and no `speech-ended` when it stops the player, and nothing plays a cut reply again. Every voice case starts from a quiet app, because `voice::turn_on` waits until no reply is playing before it clicks, since a reply owed to a microphone that is off does not play until voice is on again, and then waits right after the click until no reply is owed or playing. The bounds on the microphone opening and the control reading Listening start after that wait, so a late reply does not use up their time. `voice::turn_off` waits until no reply is owed or playing before it clicks off, so no case ends with a reply owed. Every wait is appended to `voice-waits.jsonl` in the evidence with its kind and its milliseconds. Once voice is on, a missing voice trace fails the wait with the reason "voice trace missing", so a missing trace never reads as a clear floor. Each feed that runs with the microphone open (`voice::feed_turn`, `voice::feed_until_listening`, `voice::feed_and_settle` and `voice::speak_and_hear_reply`) runs `voice::await_floor` first. If the 60 s floor wait passes first, the case fails with the reason "previous reply still playing after 60 s" and feeds nothing. The same wait runs in `voice::turn_on`, so the first voice case that turns voice on after such a reply fails the same way. The wait time is recorded with each quiet feed. The words heard and their word errors are recorded. The speech-band onset this detector replaced heard none of the 0.15 and 0.06 feeds over room tone in a simulation of the gate. |
| `rename-is-heard` | The words Omni heard equal the words spoken, listening resumes without a click, and the microphone closes when voice is clicked off. |
| `small-talk-is-sent-to-voyager-and-says-sent` | Before the app's first launch the verifier plants a 28.88 s steady 220 Hz tone as the kept "Sent." clip, at the cache path the app reads, the length of the longest run-on clip a journey kept. The case first waits up to 60 s, `CLIPS_KEPT`, for the app to render that clip again, then up to 60 s more for the app's `clips-kept` mark, which says every clip is kept, so later cases find their clips. Each kept clip's file name and length in milliseconds is then recorded, so a clip the engine rendered far too long shows in the evidence. It fails at once if the planted bytes are still there or the mark never comes. "Hello, how are you?" is then heard as spoken and reaches Voyager's stand-in as `[spoken] Hello, how are you?`, like any other turn. The speaker plays the kept Sent. clip. The case records its single-turn first sound and sets no bound on it. |
| `request-says-sent-after-it-is-sent` | "Rename this fleet to Harbor." is sent to Voyager. The app's one acknowledgement is the key `sent`, and its `acknowledgement-started` mark comes after the `sent` mark, never before. The speaker plays the kept Sent. clip. The trace holds no `chat-started` or `acknowledgement-chosen` mark, because the voice makes no chat reply and chooses no line. |
| `words-reach-voyager` | The stand-in receives `[spoken] Dock on this fleet.` exactly, through the app's real send. No log, trace or terminal scrollback of the engine holds an audio payload. |
| `reply-is-spoken` | Voyager's stand-in answers the spoken prompt through the real reply hooks. Its whole final message, both paragraphs, is the text the app speaks, with no pointer to the chat. The speaker capture, transcribed by the engine's own hearing, holds that sentence and not another one. A fresh render of the same sentence is not used as the judge, because the engine renders one sentence differently each time and the band correlation against it scored 0.53 for a reply that was heard word for word. |
| `typed-reply-is-silent` | No typed turn of the stand-in, with its own reply text, was spoken at any point in the run, and exactly one reply was spoken for the one spoken prompt. |
| `long-reply-is-clear` | "Open the roadmap." is fed, and the stand-in answers it with a 117-word reply of six sentences. The stand-in gives that reply to a spoken request that holds "roadmap", or "road" and "map", and no "dock", so only the open-then-dock request is left out, and its short reply to any other. If the request is heard so that the long reply is never spoken, the case ends inconclusive with the blame on hearing, never a pass. On one run the engine heard "Oh, and the roadmap.". The speaker capture from the app's `speech-started` mark onward, so without the acknowledgement, is cut into windows of 8 to 15 s at its pauses of at least 0.3 s. When no such pause comes by 15 s, the window is cut in the middle of its longest quiet stretch after its first 8 s, and only a stretch of sound with no quiet frame at all is cut at 15 s. The windows never overlap, and the engine's own hearing writes each down, so the transcripts are put together whole and a word the app said twice is always heard twice. On one run before this rule, the cut at 15 s fell inside "and the third is waiting for a build slot that should free up soon", although a 280 ms quiet stretch had come 3.2 s before it, at the comma before "the second is being tested". The engine wrote only the sentence's first three words, and the case failed at 12 of 117 words wrong although the capture held the whole sentence. Digits in what the engine wrote count as the same number in words, so "1,200" matches "one thousand two hundred". Over the whole reply at most a tenth of the words are wrong, a target to measure. The first run had 9 of 117 wrong before these two rules, and all 9 were the acknowledgement and digits. The first-audio time, the time from the end of capture to the app's `speech-started` mark, and each piece's start are recorded. As one synthesis the same kind of reply had 18 to 67% of its words wrong. |
| `long-sentence-splits-at-a-comma` | The reply's 36-word sentence with commas is spoken as two pieces, split after its last comma within 25 words. |
| `long-sentence-is-cut-at-the-limit` | The reply's 31-word sentence with no comma is spoken as its first 25 words and then the rest, the app's log says once that it cut a sentence at the limit, and no piece of the reply is longer than 25 words. |
| `long-reply-waits-only-for-rendering` | The whole long reply plays through one speaker stream, which the app marks once with `speaker-opened`. Each pause of more than 150 ms inside the reply, from its first sound to its last in the speaker capture, is either part of the speech or a render wait. A pause of at most 700 ms is part of the speech. The engine's own clips, joined with nothing between them, paused at most 660 ms over 12 long replies on the CPU and the GPU, and the player adds about 40 ms. A longer pause passes only when the app marked `piece-rendered` for a sentence during it, which means the speaker was waiting for the engine and not holding a sentence that was ready. Every pause is recorded with its length and whether it was a render wait. A slow engine can still leave such a wait, such as 520 ms at a low load and 1000 ms at a load of 12 on this machine's CPU engine after a four-word first sentence. None was seen on a GPU engine. |
| `numbers-are-spoken-as-words` | The reply's "1,200 lines in 4 minutes, about 50% faster" and "6.5 gigabytes" are spoken as words, the whole spoken text is the reply as the filter says it, and no digit reaches the engine. |
| `two-turns-with-echo` | With the speaker looped into the microphone at 20 ms latency, voice is clicked on once and two requests follow. Each is one turn, heard as spoken, and each reply is spoken. Listening resumes between and after them without a click, and neither the acknowledgement nor the reply becomes a turn. |
| `click-off-lets-the-reply-finish` | Voice is on and a request is spoken. The moment the reply starts, the control is clicked. The control reads Start voice and the microphone closes at once, the reply ends after the click, the speaker capture holds both sentences of the reply as the engine hears them, and voice stays off after the reply ends. |
| `click-off-keeps-the-microphone-closed` | Voice is on and a request is spoken. The moment the reply starts, the control is clicked. The control reads Start voice and the microphone closes at once. After the reply ends, the app's trace shows no `capture-open` after the click, the control still reads Start voice and no recorder of the app is open for the quiet window. The next click then opens the microphone. |
| `acknowledgement-is-prompt` | Ten turns each of "Dock on this fleet.", "What is in this fleet?" and "Ask the build crew to run the tests.", the last two from the committed hearing set. Every turn is heard right and plays the Sent. clip alone, after its `sent` mark, and the speaker holds that clip. The first sound after the app marks the end of capture is recorded for every turn, with its median for each request. Each median is under 2,100 ms. That is the test fixture's CPU-engine bound, kept from before the routing call was removed, not a measurement of the current build and not what a person hears. Every kept clip must then begin below the first-sound level, the trim's own rule of a 5 ms frame over level 100, so a trim that cut into a clip's first sound fails here. The failure names each clip that opens loud and its level. Such a clip was either cut by the trim or rendered already loud by the engine and kept whole before any trim, and the verifier cannot tell which, because it never sees the engine's raw render. None of 306 kept clips opened loud before this check, the earliest first sound coming 30 ms in. The Sent. clip is also heard back by the engine and recorded. Hearing does not decide the case, because in the trim's first late control it heard a line whole from clips cut 145 ms into their first sound. |
| `refusal-is-in-the-chat` | With the Voyager binding pointed at a terminal Core no longer has, the spoken words are heard, the app plays the clip for the reason, "Voyager isn't running.", nothing is sent, Sent. is never said, and the opened chat draws one line starting with `Not sent` and the reply that was spoken earlier. The binding is restored afterward. |
| `requests-are-written-down` | Voice is clicked on once and 40 committed Edge requests follow, 20 questions and 20 commands, each fed when the app marks listening again. The Voyager binding points at a removed terminal for the case, so no request reaches the stand-in and each turn ends with the clip for the reason. No request is answered, which means it gives exactly one heard text, and its word errors are at most half its words or its letters and digits, in order, match the words spoken, ignoring spaces, punctuation and case, as "Open the road map." does for "Open the roadmap.". Those errors still count toward the word error rate. The word error rate over all 40 is at most 5%, a target to measure. The model card's transcription instruction with the product words scored 0.9% on this set in a CPU sweep, and the voice experiment's round 4 scored 3.9% on 47 real recordings with the same hint. Every heard text, its errors and the exact count are recorded. |
| `a-reply-is-spoken-and-noted-in-the-chat-while-voyager-is-never-shown` | Voyager has no placement in any Fleet or Portal. The stand-in hears a plain spoken request, its reply is spoken, and the chat gains a line with that reply. |

The app writes `voice-trace.jsonl` into the evidence folder when the verifier sets
`VOYAGER_VOICE_TRACE`. It holds event names, times and, for this synthetic speech
only, the words heard. The first sound is the speaker capture's first loud 20 ms window, counted from the
moment the recorder delivered its first samples, against the app's own mark for the end
of capture. The recorder asks for 10 ms buffers.

The speech was made with Edge text to speech, because the engine must hear it exactly.
The two phrases and the commands that made them:

```sh
edge-tts --voice en-GB-SoniaNeural --text "Rename this fleet to Harbor." --write-media a.mp3
ffmpeg -i a.mp3 -ar 48000 -ac 1 -sample_fmt s16 -map_metadata -1 -fflags +bitexact -flags:a +bitexact rename-this-fleet-to-harbor.wav
edge-tts --voice en-GB-SoniaNeural --text "Dock on this fleet." --write-media b.mp3
ffmpeg -i b.mp3 -ar 48000 -ac 1 -sample_fmt s16 -map_metadata -1 -fflags +bitexact -flags:a +bitexact dock-on-this-fleet.wav
```

The room sound is made in `src/audio/room.rs` from a fixed seed, so it needs no committed audio and is the same on every run. Its levels are set against the Edge speech, whose voiced frames are near RMS 3000. Room tone is at RMS 60, the soft fan at 250 for the first half and the loud fan at 700 for the second, key clicks with a peak of 6000, a 70 Hz door thud with a peak of 3000 and a latch click, and the last 0.5 s of an Edge request at a twentieth of its level through four comb filters as the echo tail. A sound starts every 8 to 16 s in that order of typing, door and tail. The sounds are synthetic stand-ins chosen to cover the kinds of sound a room makes, not measurements of a real room. The journey records the room sound's checksum.

The 40 requests are in `tests/native/fixtures/hearing/`. `sentences.tsv` holds each request's kind, Edge voice and words, and `make.sh WORK_FOLDER` renders them with Edge text to speech and ffmpeg into `hearing.s16`, 16 kHz mono samples one request after another, and `hearing.tsv`, which names each request and its sample count. The verifier widens them to 48 kHz before the feed and refuses a set whose checksum is not the committed one. Word errors are counted as the voice experiment's round 4 counted them. The text is lower-cased, "voyager shell" counts as one word, punctuation is dropped, and the digits for zero to ten count as their words. The count is the edit distance in words.

`a-paused-request-reaches-voyager-as-two-messages-in-order` feeds "Open the roadmap.", 2.8 s of quiet (`RESUMED_PAUSE_MS`) and "Dock on this fleet.". A turn ends after 2.5 s of quiet, so the second part starts about 0.3 s after the first turn ends, while that turn is heard and sent. The app keeps speech from that time and sends it as the next turn. In a run on 8 Dec 2026 on the sandbox's CPU engine, that time lasted 598 ms, from the end of the turn to the start of "Sent.". The second part starts about 300 ms from each end of it. With talk over off, or Auto on speakers, words said while Sent. plays are lost. With talk over on, or Auto with headphones, they are kept. The journey runs with Auto on speakers, so a later start would test that loss and not the kept speech.

`a-request-with-pauses-only-between-sentences-reaches-voyager-whole` and `an-unheard-piece-is-marked-and-the-rest-arrives` use a second speech set in the same folder, `long.s16` and `long.tsv`. It holds 32 distinct sentences, 143 s of speech, or 152 s with the 300 ms gap a case puts after each one. `make-long.sh ENGINE_FOLDER WORK_FOLDER` renders `long-sentences.tsv` with that engine folder's own local voice and ffmpeg, so nothing goes over the network. The verifier refuses a set whose checksum is not the committed one. Heard as one clip on the CPU stand-in engine, this set lost spoken words 319 to 415 in two runs.

`a-run-on-request-past-sixty-seconds-is-written-down-whole` uses a third set, `runon.s16` and `runon.tsv`. It holds 19 distinct sentences, 80 s, with no pause longer than 160 ms anywhere in it. `make-runon.sh ENGINE_FOLDER WORK_FOLDER` renders `runon-sentences.tsv` with the engine folder's local voice and trims each sentence's silent start and end with ffmpeg, so the sentences run straight on. The case feeds them with no gap, so the gate never sees a 0.3 s pause and cuts the first piece at its 60 s backstop. That piece must be written down whole. With the flat 120-token allowance (`voice-hearing-cap.patch`), a 60 s piece is cut off partway through.

`an-unheard-piece-is-marked-and-the-rest-arrives` freezes the voice engine with SIGSTOP while the second piece is heard. Both of that piece's attempts then pass the app's 30 s limit. The case sends SIGCONT once the app has marked the piece, or after 75 s (`UNHEARD_PIECE_MARKED`). `src/audio/engine.rs` admits the sandbox's own engine before every stop, with the checks the next paragraph describes. The guard re-checks the process's identity before it resumes it.

`engine-memory-stays-flat-across-requests` doesn't use the microphone. It sends 60 distinct hearing requests straight to the voice engine the app started, shaped like the app's `hearing_body`. Each clip joins corpus requests at their committed 16 kHz in a different order and lasts 15 to 20 s. After each answer it reads the engine's resident memory, and the last 20 requests must add less than 43 MB. That bound is the ratio midpoint of a head run, which added 8 MB, and a run without `--cache-ram 0`, which added 229 MB. `src/audio/engine.rs` finds that engine. It takes the engine's pid from the sandbox's Core and looks only under the sandbox's init. It requires the sandbox's pid namespace, the `--voice-engine` folder as the working folder, the sandbox's `HOME` and `XDG_RUNTIME_DIR`, and an unchanged process identity. It never picks a process by name, and it re-checks identity before each memory read. Its unit tests show that it refuses a host process and names the check that refused.

Sixteen more controls follow the same rule. `tests/native/controls/voice-turn.patch` puts back
the turn constants from before this rule. It has no settling and ends a turn after 0.6 s of quiet. A candidate built with it must fail `turn-waits-for-the-sentence`. `tests/native/controls/voice-handoff.patch` sends the
words without the spoken marker. The app then makes no spoken turn of them, so no reply line comes for the first turn that was sent, and a candidate built with it fails the wait for its owed reply, in `small-talk-is-sent-to-voyager-and-says-sent`, with the reason "previous reply still playing after 60 s".
`tests/native/controls/voice-speak.patch` speaks every turn, whether the ledger marked it
spoken or not. The stand-in writes a typed turn just before each spoken one, so the voice
speaks the typed reply and then the spoken reply, each once and in order, before the
microphone opens again. `reply-is-spoken` still passes, because the spoken reply plays whole.
The control runs with `reply-is-spoken` and `typed-reply-is-silent` picked, and fails at
`typed-reply-is-silent`, which checks that no typed turn is ever spoken.
`tests/native/controls/voice-first-paragraph.patch` speaks only the first line of the reply, as the filter did before it spoke the whole answer, and `reply-is-spoken` fails on it.
`tests/native/controls/voice-hearing.patch` puts back the hearing instruction from before this rule, which asked in its own words for a transcript. A candidate built with it must fail `requests-are-written-down`.
`tests/native/controls/voice-reply-marker.patch` stops the reply store from removing the reply marker `[vy]` that the stand-in starts every reply with. The marker is then spoken and noted in the chat. A candidate built with it fails first at `auto-on-speakers-keeps-the-microphone-paused`, the first case that checks a reply's pieces, because the pieces that play there start with the marker. Picked to `reply-is-spoken`, it fails that case too.
`tests/native/controls/voice-room.patch` turns the speech detector off, so a turn starts after 0.2 s and ends on the plain level against the room's floor, as before the room rule but with no ceiling. A candidate built with it must fail `room-sound-is-never-a-turn`.
`tests/native/controls/voice-quiet.patch` puts back the speech-band onset that came before the detector, a pre-emphasis level against its own floor for 0.2 s, in front of the detector, so a turn starts only when both hear speech. A candidate built with it must fail `quiet-voice-is-a-turn`.
`tests/native/controls/voice-floor-wait.patch` holds the reply to "Dock on this fleet." for 100 s before it is rendered, so the next voice case that turns voice on reaches its floor wait with that reply still owed. A candidate built with it must fail that case with the reason "previous reply still playing after 60 s", with nothing fed after it, and the voice trace kept beside the failure. The failure is blamed on the product, because the trace shows a reply owed or playing, and on the fixture only when the trace shows neither.
`tests/native/controls/voice-click-cuts.patch` cuts the reply's audio at a click again, and a candidate built with it must fail `click-off-lets-the-reply-finish`.
`tests/native/controls/voice-mic-reopens.patch` opens the microphone again right after a reply that played with the microphone closed, without checking the switch, so the microphone opens again after a click-off during a reply, and a candidate built with it must fail `click-off-keeps-the-microphone-closed`.
`tests/native/controls/voice-sentences.patch` speaks the whole reply as one piece, one synthesis as before this rule. A candidate built with it fails first at `auto-on-speakers-keeps-the-microphone-paused`, the first case that checks a reply's pieces, because the two sentences of that reply play as one piece. Picked to `long-reply-is-clear`, it fails that case too. Its one long synthesis has no quiet stretch to cut in, so its windows are cut at 15 s. It fails on garbled words inside that synthesis. On one run it had 26 of 117 words wrong, with "but they passed in the end so I left them" heard twice and its last sentences not heard.
`tests/native/controls/voice-comma.patch` never splits a long sentence at a comma, only at the limit. A candidate built with it must fail `long-sentence-splits-at-a-comma`.
`tests/native/controls/voice-limit.patch` leaves a long sentence with no comma whole. A candidate built with it must fail `long-sentence-is-cut-at-the-limit`.
`tests/native/controls/voice-numbers.patch` keeps the digits as they were written. A candidate built with it must fail `numbers-are-spoken-as-words`.
`tests/native/controls/voice-streams.patch` opens a new speaker stream for each piece of a reply. A candidate built with it must fail `long-reply-waits-only-for-rendering`, on its one-stream expectation.

Four controls cover speech after a turn. `tests/native/controls/voice-hearing-backlog.patch` drops the microphone frames the app keeps while a turn is heard and sent, so speech that resumes then is lost, and a candidate built with it must fail `a-paused-request-reaches-voyager-as-two-messages-in-order`. `tests/native/controls/voice-escape.patch` makes a Claude Voyager's interrupt press nothing, so the person's own spoken turn keeps running when the rest is sent, and a candidate built with it must fail `a-rest-while-voyager-works-stops-it-and-gets-one-reply`. `tests/native/controls/voice-escape-read.patch` takes out the read that refuses to stop a turn while Voyager waits for a permission, so the app presses Escape into that wait, and a candidate built with it must fail `the-escape-read-catches-a-voyager-that-turned-blocked`. `tests/native/controls/voice-queued-credit.patch` makes the turn that takes a queued spoken request's credit a typed turn, so its reply is never spoken, and a candidate built with it must fail `a-rest-queued-behind-a-turn-escape-did-not-stop-gets-both-replies`.

`small-talk-is-sent-to-voyager-and-says-sent` and `request-says-sent-after-it-is-sent` run right after the Voyager binding setup, before any other turn. A control stops at its first failing case, so in that order each control fails its own case first instead of an older case that its break also reaches. Five controls cover the Sent. clip and the kept clips. `tests/native/controls/voice-ack-drop.patch` no longer plays the Sent. clip, while still marking it, so the speaker holds nothing for the turn, and `small-talk-is-sent-to-voyager-and-says-sent` fails on it. `tests/native/controls/voice-sent-first.patch` plays the Sent. clip before the send, so its mark comes before the `sent` mark, and `request-says-sent-after-it-is-sent` fails on it. `tests/native/controls/voice-sent-on-refusal.patch` plays the Sent. clip when the send is refused, and `refusal-is-in-the-chat` fails on it. `tests/native/controls/voice-kept-clip.patch` drops the length check on a kept clip, so the planted run-on clip is kept as it is, and `small-talk-is-sent-to-voyager-and-says-sent` fails on it. `tests/native/controls/voice-trim-late.patch` trims a kept clip from 145 ms after its first sound instead of 145 ms before it, so every kept clip opens on its first sound, and `acknowledgement-is-prompt` fails on it.

`auto-on-speakers-keeps-the-microphone-paused` runs right after the two cases above. `tests/native/controls/voice-talk-over-auto.patch` reads Auto as headphones whatever the output is, so the microphone stays open while a reply plays. The fed speech then cuts the reply and becomes a turn, and `auto-on-speakers-keeps-the-microphone-paused` fails on it. The cases before it feed no speech while a reply plays, so an open microphone does not change what they observe.

A case that checks what the chat gained reads the chat lines drawn before and after it.
The inspection frame lists elements by key text, not in the order drawn, and the chat's
keys (`chat-N`, `voyager-N`, `note-N`) share one counter. So every chat reader,
`voice::drawn_chat_lines`, puts the lines in order by the key's number first. The new lines
are the ones after the last line drawn before. The chat draws only its
most recent messages, so a long reply can push that line out of view. Then the new
lines are the drawn lines whose key number is higher than that line's, in order. A
stray line that scrolled out above the new ones can't be seen this way. A case that
checks what Voyager received reads the stand-in's terminal. The terminal echoes each
prompt before the stand-in prints what it heard, so each request is read only up to
the next echoed `[spoken]` or the next stand-in line.

When `voice` or `voice-talk-over` ends, pass or fail, it keeps the last 4000 lines of the engine program's own terminal in `voice-engine.log` in the evidence, so a slow or odd turn can be read against the engine's requests. The words-reach-voyager case already holds that scrollback free of audio payloads. The journey does not cover a stalled engine. The battery does not run `voice` or `voice-talk-over`, because it has no engine folder to give them. The sandbox launches Voyager as the verifier's stand-in `claude`, which reports idle to Core when it starts, working while it handles a line and idle again when it is done, through the OSC 7501 report that a foreground program prints, as real Claude does. It answers a prompt that starts with the spoken marker with a typed turn and then a spoken turn through the hooks in its launch settings, and the sandbox binds the `voyager` command beside the candidate so those settings carry the reply hooks.

### Talking over a reply

`voice-talk-over` needs `--audio on` and `--voice-engine DIR`, as `voice` does, and it
starts with the same two setup cases. `Journey::talk_over` in `src/journey.rs` gives this
journey `TalkOver::On`, and `Native::start` in `src/native.rs` then launches the app with
`VOYAGER_VOICE_TALK_OVER=on` beside its other variables. No other journey sets the
variable, so `voice` runs with Auto. `launch.json` records the setting as `talkOver`, and
`voyager-verification journeys` prints it. The fixture's `speaker` sink reports no
headphone form factor, so Auto reads it as a loudspeaker, and only On keeps the
microphone open while a reply plays. The microphone hears only `mic_feed`, so the app
never hears its own reply here.

`talk_during_reply` in `src/audio/voice.rs` is the shared action. It records the
speaker, clicks voice on, feeds a request and waits for the app's `speech-started` mark,
as `click_off_during_reply` does. The marks it returns begin at the click, so they hold the
request's own `sent`. A case counts `sent` only after the reply's `speech-started` mark. It then feeds the case's speech over the reply, waits
for the case's end marks in order, watches for 2 s more and clicks voice off. At each
look it records the control's drawn label and whether the app records the microphone.

| Case | What it shows |
| --- | --- |
| `engine-ready` (setup) | As in `voice`. |
| `voyager-is-bound` (setup) | As in `voice`. |
| `wave-is-green-while-a-reply-plays` | "Dock on this fleet." is fed, and the stand-in's reply of two sentences plays. While it plays, the control reads Listening while speaking at least once and never Busy, the app records the microphone at every look, and the reply plays to its end. This is the control case. |
| `a-cut-reply-stays-stopped-with-the-rest-in-the-chat` | "Open the roadmap." gets the 117-word reply, and "Stop." is fed while it plays. The reply is cut, no piece of it plays again, and the speaker goes quiet for 1 s after the fed speech's onset. "Stop." is an ordinary new turn, so the stand-in's answer to it may play after that. The opened chat holds the whole reply, and its last sentence was never spoken. If the request is not heard as the roadmap, or "Stop." is heard as other words, the case ends inconclusive with the blame on hearing. It runs right after the wave case, so each of the three cut controls below fails its own case first. |
| `a-backchannel-cuts-the-reply-and-is-sent-as-a-new-turn` | "Yeah." is fed while the reply plays. The reply is cut, no piece of it plays again before the words are sent, and the app marks `sent` once. The time from the onset of the fed speech to the start of the first 1 s of quiet at the speaker is recorded, and so is the time to the app's `speech-cut` mark. Both count from the start of the feed plus the clip's own lead of quiet, so they include the time the player takes to start. If the words are not heard as "Yeah.", the case ends inconclusive with the blame on hearing. |
| `words-over-a-reply-reach-voyager-as-a-new-turn` | "What about the tests?" is fed while the reply plays. The stand-in prints exactly one more `[spoken] <the words heard>` line than before the case, and no `[cut off]` prompt. The app marks `sent` once, and no piece of the cut reply starts again before the answer. The stand-in's screen is compared with its whitespace removed, so a wrapped line still matches. |
| `speech-during-the-acknowledgement-cuts-it-and-gets-both-replies` | "Is the roadmap still open?" is fed, and "Dock on this fleet." is fed once the question's Sent. clip starts. The clip stops. The stand-in receives the question and then the second request as two plain `[spoken]` messages, with no `[whole]` marker, and the app sends twice. Both replies are spoken, the long reply to the question and then "Docked on this fleet. The Fleet was already open.", and the chat gains both in that order. If the Sent. clip never starts, nothing is fed during it and the case is inconclusive. |

Each case has its control, and each control changes only the branch that its case reads,
so the cases before it still pass.
`tests/native/controls/voice-talk-over.patch` reads `on` as Auto, so the fixture's
speakers pause the microphone. The control then reads Busy while the reply plays and the
app stops recording, and `wave-is-green-while-a-reply-plays` fails.
`tests/native/controls/voice-no-cut.patch` lets speech over a reply leave it playing, and
`a-cut-reply-stays-stopped-with-the-rest-in-the-chat` fails.
`tests/native/controls/voice-cut-unsent.patch` sends nothing for words heard right after
a cut, and `a-backchannel-cuts-the-reply-and-is-sent-as-a-new-turn` fails.
`tests/native/controls/voice-cut-off.patch` sends words heard right after a cut with a
`[cut off]` mark, and `words-over-a-reply-reach-voyager-as-a-new-turn` fails.
`tests/native/controls/voice-ack-listens.patch` returns a heard turn without keeping the
microphone open while its Sent. clip plays, so speech fed during the clip does not stop it,
and `speech-during-the-acknowledgement-cuts-it-and-gets-both-replies` fails.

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

`daily-start` starts the app the way a person does each day, through `voyager start`
from an install. It needs `--second-binary`. The run lays out an install in its
evidence folder. `builds/local-<hash>` holds the candidate and its `voyager` command,
`current` points at it and `start.json` names the run's profile and session. It runs
`current/voyager` inside the sandbox, as a child subreaper, so the app that `voyager
start` leaves behind is handed to the verifier, which adopts it as the viewer.
`src/native/install.rs` owns the layout, the runs and the adoption. Each adoption is
recorded as an `adopt` event with the app's identity, executable, build and sha256, so
the evidence keeps every launch and not only the last `launch.json`.

The run plants a `.bashrc` in its own home whose loop prints `count N` every half
second, so the first shell started in the profile starts counting. A fresh
profile's first shell is the Home terminal's, so `daily-start` and `release-update`
find the one placed terminal printing the count with `Terminal::counting` and use
that terminal. The fixture's Core
client has no input operation, and an app started by `voyager start` writes no
inspection for the fixture to aim a click with, so the loop comes from the shell itself.
The loop runs only in a shell started without a command, and only in the first such
shell, the one that creates `~/.counting`. Every other interactive bash in the run,
including a `bash -i -c` wrapper, starts normally.
Every later case reads the highest count from Core before
it acts and requires a count at least two higher afterwards, so the program has kept
running and printing across the switch, not only kept its pid.

The candidate is build A and carries every app-behaviour expectation. The second
binary is build B. It is a distinct binary for the switch mechanics only, which are
which build runs, the links, and programs carrying on across the switch. No verdict
counts on B's own behaviour. A third build, the stand-in, is a script that reports a version and
exits 1 before it is ready.

| Case | What it shows |
| --- | --- |
| `starts-installed-build` (setup) | `voyager start` exits 0, launches the installed build and nothing else, and the app shows its window with a live program in the first Vessel. `current` names A, and no `previous` or `next` is set. |
| `second-start-focuses` | While A runs, a second `voyager start` exits 0 and launches nothing, no second app runs from the install, A keeps its process and window, and it asks the window manager to activate its window. |
| `update-and-restart-keeps-programs` | `voyager update --from` stages B as `next`. After a quit, `voyager start` runs B, `current` names B and `previous` A, the same Voyage is selected, and the first Vessel runs the same live program with the same pid. |
| `rollback-runs-the-previous-build` | After the update, `voyager rollback` stages A as `next`, and `voyager start` runs A with `previous` naming B. The programs carry on with the same pids. |
| `failed-build-returns` | While A is current, after an update to the stand-in, `voyager start` launches the stand-in, then A. It prints the stand-in's log, `previous` still names B, and Core's terminals and the layout document do not change before A is ready. This is the control case. |
| `starts-with-core-only-where-the-installer-put-it` | After A quits, the sandbox's Core is copied to `~/.local/bin/herdr-core` only, and `voyager start` runs with `PATH=/usr/bin:/bin`. Start exits 0, one app runs, and its Core connection is that copy. The fixture's own Core server was already running from `/voyager/bin/hc`, so this shows the app's connection came from the copy, not a Core server started cold from it. |

Each plant fails one case. Every start runs the `voyager` command of the build
`current` names, so `failed-build-returns` runs while A is current, after the update
cases, and the failed start and its fall-back run in A. Only
`starts-with-core-only-where-the-installer-put-it` runs after it, and it starts A again. `tests/native/controls/daily-start.patch`
treats every exit before ready as a failure, so `failed-build-returns` fails.
`daily-start-installed.patch` launches the build `previous` names, which a first start
lacks. `daily-start-update.patch` clears `next` without moving `current`.
`daily-start-focus.patch` answers a raise without activating the window. The second
start runs before the update, so a plant in A alone fails `second-start-focuses`
with any distinct B.
`daily-start-rollback.patch` leaves `previous` alone when a failed start falls back,
so `failed-build-returns` fails on `previous`. No plant reaches A's rollback,
because `rollback-runs-the-previous-build` runs `voyager rollback` from B.
`daily-start-counter.patch` kills every Core terminal when the app quits and keeps the
session, so the first Vessel's counter stops at the update restart and
`update-and-restart-keeps-programs` fails on the counter and the same pid.
`daily-start-core.patch` starts the app with the caller's environment and no Core
lookup, so `starts-with-core-only-where-the-installer-put-it` fails on the app's Core
connection. The app opens to "Core is not connected" instead.

### Release update

`release-update` shows the app's own update. That covers the check, the quiet download,
the Restart card and the restart onto the newer build. It needs `--second-binary`, and
the two builds differ from the `daily-start` pair. The candidate is a release build,
built with `VOYAGER_RELEASE=1`. The second build is a source build whose crate versions
are one patch higher. The run checks that the second build reports a newer version and
stops with verifier blame when it does not. Build the pair from one commit:

```sh
VOYAGER_RELEASE=1 cargo build --release --locked -p voyager-desktop -p voyager-app --bin voyager-shell --bin voyager
mkdir -p "$pair/release" && cp target/release/voyager-shell target/release/voyager "$pair/release/"
sed -i '0,/^version = ".*"/s//version = "0.1.1"/' app/Cargo.toml contract/Cargo.toml desktop/Cargo.toml
cargo build --release -p voyager-desktop -p voyager-app --bin voyager-shell --bin voyager
mkdir -p "$pair/source" && cp target/release/voyager-shell target/release/voyager "$pair/source/"
git checkout app/Cargo.toml contract/Cargo.toml desktop/Cargo.toml
```

The run lays out an install in its evidence folder as `daily-start` does, but the
candidate goes into `builds/<its version>`, the name a release install gives it. It
writes a stand-in release site beside the install. `latest.json` there names the second
build's version, and its archive packs the second build and its `voyager` command. A
second archive holds a script that reports the next patch version, for the cases that
must not stage a real build. A listener on `127.0.0.1` in the verifier serves the site
over HTTP and records every request it receives. The app and every `voyager` command
the run starts get `VOYAGER_RELEASES_URL=http://127.0.0.1:<port>`, and the archive
addresses in `latest.json` point at the same listener. The journey needs a sandbox with
no network but loopback. The sandbox's `--unshare-net` gives it that, and the run reads
`/proc/net/dev` and stops with verifier blame when any interface other than `lo` is
present. So no build in the run can reach the real releases address on GitHub, from CI
or from any other machine. The run launches the candidate itself from
`builds/<version>/voyager-shell` with its inspection, because the run clicks the card
and an app started by `voyager start` writes no inspection. Restart's relaunch is
handed to the verifier as a child subreaper, and the build it starts becomes the viewer,
as in `daily-start`. `src/native/install.rs` owns the site and the restart, and
`src/native/loopback.rs` owns the listener and the interface read.

| Case | What it shows |
| --- | --- |
| `offers-restart` (setup) | The release build stages the second build as `next` and leaves `current` on itself, with no `.part` folder left. The card names the newer version, says the programs keep running and offers Restart and Later. The first Vessel's program keeps its pid and keeps counting. |
| `card-clears-the-avatar` | The card and the avatar are drawn apart, with Restart and Later both drawn. The case checks this at the starting size with the avatar at home and docked on a bottom-right Vessel made by two splits, and at 900x700 with it docked there, parked in the status row while a new Fleet is shown, and at home. While the avatar is held over the card, the card stays where it was across two reads. At 600x600 with the avatar at home there is no room beside or above it, and the card is at the top-right corner, 12 px from the right and 8 px from the top. There the card is drawn over the avatar. The case reads the window's pixels where the middle of the avatar, inset by 30% of its side, lies under the card, and at least 90% of them must have each colour channel between the card's background and its text colour, which the card's subpixel-smoothed text keeps. Back at the starting size the card is where it began. The captures `card-home-narrow`, `card-docked-narrow`, `card-parked-narrow` and `card-no-room` are the stills of those places. |
| `bad-checksum-changes-nothing` | With a `latest.json` whose sha256 does not match, `voyager update` exits 1 and says the download is damaged. The links, the builds folder, the running app and the program are as they were. |
| `failed-download-changes-nothing` | With a `latest.json` whose archive is missing, `voyager update` exits 1 and says the download failed. Nothing else changes. |
| `restart-runs-the-newer-build` | A click on Restart quits and keeps, then runs `voyager start` once. It launches the second build and nothing else. `current` names it and `previous` the first, the same Voyage is selected and the program keeps its pid and keeps counting. This is the control case. |
| `source-build-stages-nothing` | With the source build running and a newer `latest.json` published, `voyager update` from the source build exits 1 and prints only "This is a source build, so voyager update won't replace it with a release. Update it with git, or run voyager update --from a folder." The run then quits and keeps, and relaunches the source build with its inspection. 25 seconds later, more than twice the 10 second wait before a release build's first check, it shows no Restart card. The listener has received no request since the case began, the sandbox has no interface but `lo`, nothing is staged and no folder appears. Last, `voyager update --from` the stand-in folder, run from the source build, exits 0 and stages that build as `next`. |

`tests/native/controls/release-update.patch` makes Restart's relaunch do nothing, so
`restart-runs-the-newer-build` fails. `release-update-checksum.patch` skips the sha256
comparison, so `bad-checksum-changes-nothing` stages the stand-in and fails.
`release-update-refusal.patch` removes the source build's refusal. Apply it to the
second build only, and `source-build-stages-nothing` fails on the refusal line. Without
the refusal, a source build reads the default GitHub address, which the sandbox cannot
reach, so the listener still receives nothing. The unit test
`a_source_build_refuses_update_and_asks_a_serving_stand_in_nothing` in
`app/src/release_tests.rs` hands the address to the update directly, and it counts the
requests that reach its stand-in. `release-update-source.patch` treats every build as
a release build. Apply it to the second build only, and `source-build-stages-nothing`
fails. The listener records the source build's request, and the source build stages
the stand-in. `release-update-card.patch` makes the card
ignore the avatar, so `card-clears-the-avatar` fails at the starting size with the
avatar docked and at 900x700. `release-update-card-drag.patch` makes the avatar record
its rectangle during a drag, so the card moves from under the held avatar and
`card-clears-the-avatar` fails. `release-update-card-order.patch` draws the fallback card
under the avatar, so the 600x600 pixels are the avatar's and `card-clears-the-avatar`
fails. The battery does not run this journey, because it needs this pair.

`--video on` records the owned display with `ffmpeg` into `recording.webm` in the
evidence, from the moment the display answers until cleanup. The recording is a demo,
not evidence. The checks, captures and action log are the result.

### Negative controls

Each journey has a patch at `tests/native/controls/JOURNEY.patch`. The patch
breaks the product in one small way. The journey's control case must fail on a
candidate that was built with the patch. `voyager-verification journeys` prints
the control case and the patch of each journey. A unit test fails when a patch
no longer applies to the current tree. The verifier never applies a patch.

To run a control, use a checkout that you can discard:

1. Apply the patch with `git apply tests/native/controls/terminal-scrolling.patch`.
   A patch that changes a canvas script changes its compiled `.js` file too,
   so no generation step is needed.
2. Build the candidate with the release command in Build and inspect below.
3. Run the journey against that candidate with a new evidence directory.
4. Confirm that the run exits 1 and that `firstFailingCheck.check` in
   `checks.json` is the control case.
5. Revert the patch with `git apply -R` and build again before any other run.

Six controls of the voice, Codex Voyager and Claude Voyager journeys name their case here.
`tests/native/controls/voice-queued-credit.patch` counts a spoken request that
is answered in a turn of its own as typed, so the `voice` journey's
`a-rest-queued-behind-a-turn-escape-did-not-stop-gets-both-replies` fails.
`tests/native/controls/codex-voyager-voice.patch` makes the Voyager adapter take
the Claude side for every call. The first message sent through the adapter is the
chat case's `case chat hold`. The Claude side finds no terminal for a Codex
Voyager, so the chat refuses that message with "Not sent. Voyager isn't running."
and it never reaches Codex. The `codex-voyager` journey's
`chat-message-steers-the-running-turn` then fails. Picked to
`spoken-words-reach-the-codex-voyager-and-its-reply-is-spoken`, which runs
without the chat case, the control fails that case, because the spoken words go
the same wrong way.
`tests/native/controls/codex-voyager-dock.patch` stops the dock note being sent
to a Codex Voyager, so the `codex-voyager` journey's
`dock-note-reaches-the-next-turn` fails.
`tests/native/controls/claude-voyager.patch` turns Voyager's allow list into all of
`Bash`, so the `claude-voyager` journey's `in-default-mode-a-compound-command-still-asks` fails at
"Claude asks before running a command whose other half is not voyager".
`tests/native/controls/claude-voyager-allow.patch` removes the allow list from
Voyager's launch, as before the fix, so the journey's
`in-default-mode-the-voyager-command-runs-without-a-prompt` fails. Claude asks before
`voyager status`, so the stand-in never gets to call the rename, and the first unmet
expectation is "the stand-in called voyager status and then the rename, by the form the
case names". The code names this one too, as `ALLOW_CONTROL` in
`src/journey/claude_voyager.rs`, and `voyager-verification journeys` lists it under
the journey's `moreControls`.
`tests/native/controls/codex-voyager-chat-hold.patch` holds every message
behind a running Codex turn until that turn ends and then starts a new turn,
instead of steering it into the running turn, so the `codex-voyager` journey's
`chat-message-steers-the-running-turn` fails. The
code names this one too, as `CHAT_HOLD_CONTROL` in
`src/journey/codex_voyager.rs`, and `voyager-verification journeys` lists it
under the journey's `moreControls`.

The `terminal-scrolling` patch makes the terminal ignore an upward wheel in
ordinary shell history. `normal-history` then fails on the expectation
`wheel up draws the live screen's lines lower, below earlier history`. The `workspace` patch upper-cases a
submitted name. `rename-fleet-enter` then fails on the expectation `the saved
name is the typed text`, and the observed name is `NATIVE FLEET`. The
`quit-restore` patch makes a relaunch clear the backend of a terminal that is
still live, so the app starts a second shell while the first keeps running.
`relaunch-reattaches` then fails on the expectation `Core lists the same live
terminals after the relaunch`, with two live addresses observed. The
`fleet-state-listed` patch removes the check of the listed words from `Model::set_fleet_state`.
The `quit-restore` journey's `a-terminal-vessel-sets-its-fleets-state-and-it-survives-quit` then
fails on the expectation `setting a word the file does not list exits 1 and names the word`,
and the unit test `with_a_list_an_unlisted_word_is_refused_naming_it_and_the_listed_words_with_meanings`
fails with it. The code names this control as `LISTED_CONTROL` in
`src/journey/quit_restore.rs`, and `voyager-verification journeys` lists it under
the journey's `moreControls`. The `voyage-close` patch makes a confirmed close stop only the first program of
the Voyage. `close-voyage-confirm` then fails on the expectation `every
program of the closed Voyage stopped`, with one of its shells observed live. The
`arrangement` patch stops the split tracker from applying a saved share, so a
restore from maximize puts every divider back in the middle.
`restore-shortcut` then fails on the expectation `all three terminals are
drawn where they were before maximize`. The arrangement journey's second
patch, `layouts-load`, makes the Fleet tab's Load entry remove the saved
layout instead of loading it. `layout-save-load-then-home` then fails on the
expectation `after Load Focus the Fleet's tree is the saved tree`, because the
closed Vessel stays out of the tree. The
`portals` patch hides the Portal column whenever a Fleet is selected.
`portal-across-fleets` then fails on the expectation `the Portal column stays
shown on every Fleet`. The `chat`
patch, `tests/native/controls/chat.patch`, makes the chat draw a chat turn's first
part before the turn ends. A candidate built with it must fail `answer-drawn-whole`,
on the expectation `while the answer streams, no part of it is drawn, and the chat
shows Thinking and Send`. The chat journey's second patch,
`tests/native/controls/chat-follow.patch`, gives the chat's message list a fixed
follow key, so the list no longer scrolls to the end when a new answer is drawn. A
candidate built with it must fail `scroll-and-follow`, because the long answer is
drawn with the first message still in view. The `terminal-input` patch makes Ctrl+Shift+C an ordinary key, so copy does
nothing. `copy-puts-the-selection-on-the-clipboard` then fails on the
expectation `another X client reads exactly COPYβ界 from the clipboard`, and
the observed text is the verifier's own `VERIFIER-SENTINEL`.

The `worktrees` patch makes the canvas drop the reason from a refused
worktree action. `remove-refused-while-shell-runs` then fails on the
expectation `the dialog stays open and says a live process uses the
checkout`, and the observed reason is `The worktree action was refused.`.

The `outcomes` patch makes the canvas drop the reason from a refusal.
`refused-shows-reason` then fails on the expectation `the status line says
Refused and gives the owner's reason`, and the observed status is `Refused.`.

The `slow-save` patch makes the app's owner wait for Core's reply to a layout
save before it takes the next request. `inspect-answered-during-held-save` then
fails on the expectation `the inspect was answered before Core's held reply to
the Fleet's save was released`.

The `rests-where-put` patch docks the avatar on the Workspace when a drag ends on
no target. `workspace/rests-where-put` then fails on the expectation `a drop on
the empty Fleet tab bar left the avatar docked on the Vessel, at the same
bounds and pixels`. It is the control for that case only.
`Native::window_bounds` reads the candidate window's position and size, which
`rests-where-put` records before and after its drop on the Fleet tab bar.

The `folder-at-once` patch makes a live terminal that Core has not sampled yet
report no folder, as the app did before. `workspace/new-vessel-shows-folder-at-once`
then fails on the expectation `no header or footer says unavailable while the
new Vessel opens`, because the new Vessel's header says `Folder unavailable`
until the canvas reads again. It is the control for that case only.

The `views-leave-avatar-put` patch makes the Home button dock the avatar on the
Home Voyage instead of only opening Home. `workspace/views-leave-avatar-put`
then fails on the expectation `switching Fleet, opening Home and switching
Voyage left the dock on the Vessel`. It is the control for that case only.

The `views-leave-avatar-put-parked` patch draws the parked avatar at the top
left of the workspace instead of in the status row, at the same 38 px size. `workspace/views-leave-avatar-put` then fails on
the expectation `while the second Fleet is shown, the avatar is drawn at the
parked size with its centre inside the status row`. It is the control for that
expectation only. The case finds the row through `Target::STATUS_ROW`, the
`status-row` role in [docs/inspection.md](../../docs/inspection.md).

The `core-events` patch stops a foreground report from moving the activity
counter. `foreground-reaches-agents-list` then fails, because the Agents row
names a new program only after the canvas's 3 s loop.

The `core-events-unreported-idle` patch makes the Agents list draw Idle for an
agent with no reported status, as main did. `silent-program-is-unknown` then
fails on the expectation `the Agents row of an agent that never reported shows
no status word`, with `Idle` in the observed row. It is the control for that
case only.

The `core-events-reported-decays` patch makes the Agents list drop a reported
status once a terminal has shown it for 1.5 s. `report-stays-until-replaced`
then fails on the expectation `the row keeps showing Working for 3 s while the
agent stays silent`, and the observed rows go from Working to no status. The
silent case still passes. It is the control for that case only.

The `adopt-by-label` patch restores the old drop rule. A `created` report for a
terminal that no Vessel names is dropped even when it carries the label.
`agent-in-fleet` then fails, because no Vessel appears for the labelled agent.

The `slow-list` patch makes a `finished` event never report an exit.
`exit-closes-during-held-list` then fails on the expectation `the exited
shell's Vessel was saved closed in under half of the hold on Core's terminal
list replies`, because the Vessel closes only when a held list lands.

The `socket-dock` patch makes the canvas follow a change of dock context
instead of the notice's dock revision. `redock-takes-keyboard` then fails on
the expectation `the canvas focus returned to the docked Vessel`, because a
second dock on the Vessel the canvas already shows does not change the context,
and the typed line runs in the clicked shell.

The `voyager-command` journey runs the app in a sandbox that holds no `voyager`
command beside the candidate, which every other journey has. Its patch makes the
launch bring up Voyager without checking for the command. `command-missing-line-drawn`
then fails, because the status line never says Voyager cannot reply.

The `settings` journey runs with a Claude Voyager live and opens Settings from the Home menu.
`settings.patch` makes a change also stop Voyager's terminal, so
`choosing-an-agent-writes-the-file-and-stops-nothing` fails on the expectation
that Voyager's terminal is still live at the same address.
`settings-last-good.patch` makes a parse error reset the last good settings to
the defaults, so `a-broken-hand-edit-shows-its-error-and-keeps-the-last-good`
fails on the expectation that Claude stays marked as chosen. The case first
makes Claude the last good by a hand edit. With `--codex`, Voyager's launch
entry is Codex, which is the agent the defaults resolve to, so a forgotten last
good shows Codex. The case refuses to run without `--codex`.

`a-broken-orchestration-file-shows-its-error-and-a-fix-clears-it` opens the
dialog and writes an `orchestration.toml` whose one word is longer than 32
characters. It expects the dialog to show the orchestration error, naming line 2
and the length. It then writes a valid file and expects the error to go while
the dialog still shows the orchestration file's path. It needs no Codex. Nothing
on screen uses the kept state words yet, so unit tests in
`app/src/orchestration.rs` check that a broken file keeps the last good words.

Its three restart cases press Restart Voyager after this turn in the dialog.
`restart-waits-for-the-turn` types an `hc send` into the first shell Vessel. Its
request has the words "crew" and "working", which the Claude stand-in needs
before it takes a slow turn. Without both, the stand-in answers within a few
milliseconds and the case cannot see the wait. It presses the button while Core
reports Voyager working and later reads the stand-in's own `heard` line from the
ended terminal. It waits for that terminal to end for `SLOW_TURN_ENDED` in
`src/native/settle.rs`, which follows the slow turn's length.

The slow turn, `SLOW_TURN` in `src/agent.rs`, lasts 16 s from the moment the
stand-in reads the line. `a-rest-while-voyager-works-stops-it-and-gets-one-reply`
needs the rest's Escape to land inside it. Core replies to a send only after it
types the text, waits its 200 ms paste gap and then sees the program report
working, for up to 5 s (Herdr Core's `PASTE_GAP` and `started_window` in
`input.rs`). The app traces `sent` on that reply, and the case feeds the rest
only after `sent`, so the line can reach the stand-in up to 5.2 s before
`sent`. From `sent` to the Escape's outcome, the voice runs of #524 measured
about 6.2 s, made of about 4.75 s to the end of the rest's speech, 0.4 s to hear
it and 1 s for the read that follows the Escape. The rest's line reaches the
stand-in about 0.2 s after that. That makes about 11.6 s, and 16 s leaves 4.4 s
of margin. With 8 s the case failed once, in a run at 0b52e295, when one send
took 2.25 s and the turn had ended when the Escape came. A send held by
`--core-delay terminal.send=2300` shows the same failure on purpose.
`SLOW_TURN_ENDED` is `SLOW_TURN` plus 4 s for the turn's closing hooks, the app's
stop and the case's lead-in after the click, plus 4 s of margin. The 4 s after
the turn is what the 12 s watch left around the old 8 s turn, which passed in
every settings run. The case still reads the `heard` line from the ended
terminal, so a terminal that ends before the turn is over still fails it. `restart-waits.patch` makes every turn read count as a turn that
is over, so the case fails on the expectations that the dialog said the restart
waits and offered Cancel restart, and that Voyager finished that turn before its
terminal ended. `restart-stops-only-voyager-and-starts-the-chosen-agent`
chooses Codex and restarts. `restart-only-voyager.patch` makes the stop end every
other live terminal too, so the case fails on the expectation that the Terminal
Vessel started before the restart still runs its own program.
`restart-on-the-same-agent-resumes-the-same-conversation` restarts the Codex
Voyager. `restart-resumes.patch` makes a served start ignore the recorded
conversation, so the case fails on the expectation that the same conversation is
kept. The first two restart cases are checks of the declared invariant
`stop-is-explicit` and the third a check of `voyager-keeps-one-conversation`.

`a-file-broken-before-the-next-start-starts-the-last-good-agent` runs once
Voyager is on Codex. It first makes Claude the last good by a hand edit, as the
broken hand edit case does, while the defaults resolve to Codex. It then breaks
`settings.json` by hand, quits the app, stops Core and launches again, so the app
has to start Voyager from the file. It expects a Claude Voyager to start under the
new Core, the dialog to show the file's error with Claude still chosen and say
Voyager is running on Claude, and the broken bytes to stay as they were.
`settings-broken-start.patch` makes a file that is broken at start fall back to
the defaults instead of the last good settings. Codex then starts, and the case
fails on the expectation that Voyager starts on Claude.

`a-voyager-entry-that-cannot-start-says-why-in-plain-words` runs after that case.
It replaces the `voyager` entry of `launches.json` with a program launch of `codex`,
quits the app, stops Core and launches again, so the app refuses the entry at
Voyager's start. It expects the status line on screen to read the plain sentence
with the entry's reason and what to do, and to hold no Debug text such as
`Rejected` or `invalid_workspace`. `settings-bad-entry-start.patch` puts the raw
error back on the status line, and the case fails on both expectations. It runs
only after the broken-start case, so it also needs `--codex`.

Before either broken-file case breaks the file, it checks that the last good copy,
`settings.last-good.json`, names a different agent from the one the defaults
resolve to. The defaults resolve to the `voyager` entry of `launches.json`, or to
Claude when there is none. When the two match, the case fails and says why. An
app that forgot the last good would still pass.

Four cases need `--codex` and `--codex-sha256`. They are the three cases that run
Codex, and `a-broken-hand-edit-shows-its-error-and-keeps-the-last-good`, which
needs Codex as the defaults. That input also writes a `voyager` entry of kind `codex`
into `launches.json`, so a full run adds `--profile-fixture
tests/native/fixtures/settings`. Its `settings.json` chooses Claude, which keeps
the first three cases on a Claude Voyager. Without the Codex package, pick
`choosing-an-agent-writes-the-file-and-stops-nothing` and
`restart-waits-for-the-turn` with `--case`. The battery does not run this
journey, because it does not supply the Codex package.

The `agent-split` patch offers `create-vessel` only to Voyager again.
`create-vessel-splits-beside` then fails on the expectation `voyager do
workspace applied create-vessel beside a placement from that Vessel and exited
0`. The cases after it need the second Fleet that case sets up, so they are skipped and this
control ends inconclusive by design, with `create-vessel-splits-beside` failed
and blamed on the product in `checks.json`.
`tests/native/controls/agent-resize.patch` offers `resize-placement-split`
to every Vessel. A candidate built with it must fail `agent-resize-refused`.
`tests/native/controls/agent-plain.patch` gives every caller the table default
again, so a codex agent that another Vessel creates without naming permissions
starts with the bypass flag. A candidate built with it must fail
`agent-starts-plain` on the expectation that the saved agent's launch is
exactly `codex`.
`tests/native/controls/agent-person-plain.patch` gives the person the plain mode
instead, so Create Codex from an entry that names no permissions starts the
stand-in with no arguments. A candidate built with it must fail
`person-keeps-table-default` on the expectations for that entry and on those
only. The shipped entry names its arguments, so its expectations still hold.
`tests/native/controls/agent-keeps-maximize-clears.patch` clears the maximize
for every caller again. A candidate built with it must fail
`agent-split-keeps-maximize`.
`tests/native/controls/agent-voyager-keeps.patch` treats Voyager as a working
agent, so its splits keep the maximize. A candidate built with it must fail
`voyager-split-clears-maximize`.
`tests/native/controls/agent-keep-hides-piece.patch` keeps the maximize but
leaves the new piece undrawn after the restore. A candidate built with it must
fail `new-piece-shows-after-unmaximize`.

The `home-create` patch makes the canvas open only the created Vessels named in
the reply to its own request, as it did before. `created-while-preparing-is-drawn`
then fails on the expectation `the Vessel created during the Home preparation is
drawn with its terminal`, because the read during the Home preparation brings
the new Vessel without opening it.

The `socket-dock` journey also covers typing right after an avatar dock and the home dock and the click on the avatar at home. `typing-right-after-a-dock-reaches-the-vessel` drags the avatar onto the Fleet, reads the inspection frame every 5 ms until it shows the avatar docked there, waits until 50 ms after that first sight and sends one probe key, `Q`. The key must reach the shell that took the keyboard, which holds the property that the keyboard is back within 50 ms of the dock. The inspection frame carries no timestamp, so the 50 ms runs from the harness's first sight of the dock, and the 5 ms poll is reported in the result as `framePollMs`. If the probe went out more than 60 ms after that first sight, the run ends inconclusive and blames the fixture, so load can waste a run but never turn the old build green. A line typed afterwards must also reach the shell. Keys typed while the drag is still held go to the avatar, which keeps the keyboard so that Escape can cancel the drag. This case runs plain. A niced run is slower, so the typing lands after the keyboard is back and the bug hides, and the case ends inconclusive when the verifier runs niced. `dock-home-keeps-keyboard` shows the Fleet, clicks the first shell and drags the avatar onto the home dock, and expects the view, the selected Voyage and Fleet and the keyboard to stay where they were. It then opens Home, creates two shells in the Home fleet, clicks the second, drags the avatar onto the home dock and expects the canvas focus and the typed line to stay on the second shell and the status line to hold no render error. It closes its two shells before it ends. `avatar-click-at-home-opens-home` relaunches under client decorations and expects a click on the avatar at home to show the Home view and to send no minimise request. `avatar-click-away-changes-nothing` docks the avatar on a Fleet, waits for the keyboard to be back on a Vessel, records the layout and the canvas focus, clicks the avatar and expects no request for the window, the same layout, the keyboard still on the same Vessel and the window still drawing. It needs `avatar-click-at-home-opens-home`, whose relaunch under client decorations is what lets the run observe window requests, so a picked run of it also runs that case. `avatar-click-parked-returns-to-dock` drags the avatar onto the second shell, creates a Fleet, which is then shown, and waits until the shell is off screen and the avatar is drawn 38 pixels wide, parked in the status row. It clicks the avatar and expects the shell's Fleet selected again with the shell drawn, the avatar still docked on the shell and drawn 94 pixels wide on it, and no minimise request. It needs `avatar-click-at-home-opens-home` for the same reason as `avatar-click-away-changes-nothing`, so its no-minimise expectation is not vacuous in a picked run. The canvas test checks that the parked status row draws no Go there control, because nothing in the inspection frame names one. `avatar-click-while-docking-home-is-held` docks the avatar on a Fleet, arms a hold on Core's next save, drags the avatar onto the home dock and clicks it at once. The dock home's save is held, so the click comes while the dock is unanswered. A dock home leaves the Fleet view shown, so the click is the only thing that opens Home. The case expects the avatar docked home, the Home view shown after the reply and no minimise request. `voyager-creates-and-maximizes` runs last. A late frame after its maximize request fails it on main, and a failed case ends the journey and skips every case after it.

The `socket-dock-home` patch puts back the focus a dock home gave before. The canvas moves the keyboard to the first Vessel shown, as on any other dock. `dock-home-keeps-keyboard` then fails on the expectation `the canvas focus stayed on the Home Vessel the user had clicked`, because the focus moved to another Home Vessel.

`tool-call-round-trip` and `dock-with-no-chosen-behaviour-adds-no-model-work` run before `voyager-creates-and-maximizes`. `tool-call-round-trip` runs `voyager status` and then a `voyager do workspace` maximize or restore of the docked Vessel 50 times, with Voyager's terminal as the caller. It records the wall time of each call from spawn to exit, with p50, p95, p99 and max, under `status calls` and `do calls`. 19 in 20 calls of each command must finish in under 50 ms, so a single slow call does not fail it. That limit is `CALL_LIMIT_MS` in `src/journey/socket_dock.rs`. It is a share of recorded samples, not a wait, so it is not an `Owed`. It then runs each command 5 more times through `RequestRelay`, which counts the connections, the request lines the command writes and the reply lines it reads. Every change must apply, and each counted call must make one connection, write one request line and read one reply line, which is the one round trip. The 50 timed calls do not pass through the relay, and the counted calls are not timed. `dock-with-no-chosen-behaviour-adds-no-model-work` docks from Voyager's terminal on the Fleet, the first Vessel and the docked Vessel, then drags the avatar onto the Fleet. Over the next 2 s, Voyager's terminal must show no new `Stand-in claude heard:` line. The app hands Voyager a turn as a line sent to that terminal, as the Voyager adapter in `app/src/voyager_adapter.rs` does for a spoken turn, and the stand-in Voyager prints `Stand-in claude heard:` for each line it reads. The dock control, which sends that terminal a line on every applied dock, fails on the heard line. No Vessel type declares a dock behaviour yet, so every dock in the case has none chosen. The case and its control say nothing about a dock whose behaviour the user chose.

The `tool-call-round-trip` patch makes the `voyager` command write its request line a second time on the same connection. The app reads one line per connection, so the command still works, and `tool-call-round-trip` fails on the expectation `each counted voyager status and voyager do call made one connection, wrote one request line and read one reply line on the Vessel socket`. The `dock-with-no-chosen-behaviour-adds-no-model-work` patch sends a line to Voyager's terminal on every applied dock. `dock-with-no-chosen-behaviour-adds-no-model-work` then fails on the expectation `Voyager's terminal heard no new line in the 2 s after the docks`. The `tool-call-round-trip-slow` patch makes the `voyager` command wait 60 ms before it sends its request. `tool-call-round-trip` then fails on the expectation `19 in 20 voyager status calls and 19 in 20 voyager do calls finished in under 50 ms`.

The `avatar-click-home` patch makes a click on the avatar at home minimize the workspace. `avatar-click-at-home-opens-home` then fails on the expectation `a click on the avatar at home showed the Home view`, because the click sent a minimise request instead.

The `avatar-click-wait` patch puts back the old guard, so a click made while a request waits for its reply is dropped. `avatar-click-while-docking-home-is-held` is then expected to fail on the expectation `the click made while the dock waited was kept and opened the Home view once the reply landed`, because the Fleet view stays shown. This result is a prediction until the control runs.

The `dock-home-view` patch puts back the old dock home, which showed the Home view. `dock-home-keeps-keyboard` is then expected to fail on the expectation `a dock home from the Fleet view left the view where it was`. This result is a prediction until the control runs.

The `avatar-click-away` patch puts back the click that minimizes the workspace while the avatar is docked away from home. `avatar-click-away-changes-nothing` is then expected to fail on the expectation `a click on the avatar docked away from home sent no request for the window`. This result is a prediction until the control runs.

The `avatar-click-parked` patch makes a click on the parked avatar do nothing, as it did before. `avatar-click-parked-returns-to-dock` is then expected to fail on the expectation `a click on the parked avatar showed the docked shell's Fleet with the shell drawn`. This result is a prediction until the control runs.

The `avatar-click-portal` patch makes a click on the avatar docked on a Portal send `reveal-placement`, which opens the hidden column, and a click on the avatar parked in another Voyage then selects the Portal's Voyage. In the portals journey, `portal-stays-in-its-voyage` is then expected to fail on the expectation `a click on the parked avatar changed nothing, the new Voyage stayed selected and the Portal was not drawn`, and `avatar-click-beside-hidden-portals-changes-nothing`, run alone, on `after a click on the avatar the column stayed hidden and the Portal was not drawn`. This result is a prediction until the control runs.

The `avatar-home-prepare` patch puts back the canvas as main has it. An avatar reply is accepted while the canvas is drawing, and the notice inspect skips a Home whose Vessels are not open. `created-during-avatar-home-click-is-drawn` then fails on the expectation `a click on the avatar that the app accepted and drew, with the app prepared before it, opened the Home Vessels through terminal.attach`, as runs `red-avatar-home-create-123940` and `red-avatar-home-create-2-130656` showed. `dock-home-keeps-keyboard` does not fail with this patch. Run `red-avatar-home-123707` picked it under `heavy timed`, with `socket-dock-takes-keyboard` before it, and all seven of its expectations held, its script-error expectation among them.

The `home-notice-dropped` patch makes the canvas ignore the owner's workspace notice, so a Vessel that Voyager creates is saved and never read by the canvas. `created-right-after-a-home-click-is-drawn` is then expected to fail on the expectation `the Vessel created right after a click on Home from a Fleet view is drawn with its terminal`. This result is a prediction until the control runs.

The `voyager-home-portal` patch gives Voyager its Home Portal again.
`voyager-starts-at-launch` then fails on the expectation `the saved Voyager Vessel
holds that terminal and has no placement in any Fleet or Portal`.

The `vessel-socket-arranged-only` patch opens a Vessel socket only for a placement
in an arrangement. `closed-portal-keeps-the-voyager-command` then fails on the
expectation `voyager status from the closed Portal's shell exits 0`.

The `voyager-portal-drop-rebinds` patch removes the whole Voyager Vessel instead of
its Home Portal, so the app starts a new Voyager.
`a-live-voyager-is-kept-through-the-home-portal-removal` then fails on the
expectation
`the same Voyager program runs: same terminal, same process and same launch line`.

The `home-terminal-every-load` patch makes `prepare` add the terminal on every
load. `a-fresh-profile-starts-home-with-one-plain-terminal` then fails on the
expectation `a fresh profile's Home Fleet holds exactly one terminal Vessel`, with
two terminals observed.

The `agent-switch` patch makes a Codex Voyager's first message the one it had before a handoff existed, with no pointer to the previous transcript.
`claude-to-codex-points-at-claudes-transcript` then fails on the expectation `the model received the rules sentence and the approved text naming that transcript`. The
`agent-switch-late-capture` patch reads the conversation id after the fresh record replaced the old one, so the handoff names the new agent. `codex-to-claude-points-at-codexs-rollout`
then fails on the expectation `Claude's first message is the approved text and names that rollout`. The `agent-switch-not-found` patch sends the found text with the folder searched
as the path when no transcript was found. `a-missing-transcript-is-said-not-hidden` then fails on the expectation `the status line on screen says Voyager is on Claude but Codex's transcript was not found, and where it looked`. The
`agent-switch-repeats` patch never clears the handoff when a start is confirmed. `the-handoff-is-sent-once` then fails on the expectation `the saved record held no handoff once the first start was confirmed`.

`the-handoff-is-sent-once` runs right after `codex-to-claude-points-at-codexs-rollout`, before any other switch. No restart on the same agent
delivers a waiting handoff. Claude drops the first message on a resume, a Voyager terminal that ended starts again with `--resume`, a Claude start
without `--resume` follows only a switch, and a Codex thread that resumes gets no first message. So a handoff that is never cleared would otherwise
show first at the next switch, where the carry rule hands it on unchanged, and `claude-to-codex-points-at-claudes-transcript` would fail on the
model's message instead. Running first after the switch makes this case's record check the first to meet it. The case then launches the app again
on Claude and expects a resume of the same session with no `[app]` message and no `--add-dir`, the record still without a handoff, and the stand-in's
transcript holding the handoff message once, both before and after the new start. The transcript counts what the stand-in received, so a handoff
delivered again by any path shows there.

`a-missing-transcript-is-said-not-hidden` also has the switched Voyager rename the
selected Fleet with `voyager do`. The canvas reads the workspace again for that
change, and the reply carries no message. The case reads the status line in the
first frame that draws the new name, then clicks the status line and waits for the
not-found line to go. The `agent-switch-notice-fades` patch stops `status.ts` from
holding a start-up notice. The canvas's first read of the workspace at start then
clears the line before the case first looks, so the case fails on the expectation
`the status line on screen says Voyager is on Claude but Codex's transcript was not found, and where it looked`.
No journey control reaches the expectation that the line is still there when the
canvas draws the rename. The canvas test `a start-up notice stays through replies
that carry no message until the person next clicks or types` in
`desktop/canvas-test.cjs` holds that at unit level, and the same patch breaks it too.

`--fault kill:SECONDS` and `--fault stop:SECONDS` remain the controls for a
candidate that crashes or hangs. They work with every journey, before and
after a journey launches the candidate again.

### Frame probe

`run --probe frame` records the time of every frame that the candidate draws. It
sets `VOYAGER_FRAME_PROFILE=1` and a stop file in the evidence folder, and it names
the Core session `voyager-typing-verify-...`, because the app's frame profile starts
only in a `voyager-typing-` session. At the end of the journey the verifier creates
the stop file, waits up to 2 s for the profiler's end record, and keeps `frames.jsonl` in the
evidence folder. `checks.json` gets a `frames` entry with `frames`, `medianMs`,
`p95Ms` and `maxMs`, the draw time of each frame in the GPUI foreground journal.
`ended` is false and `lost`, `capped` and `expired` are null when the candidate ended
before it wrote its end record, as `terminal-scrolling` does when it closes the app.

- The candidate must be built with `--features voyager-desktop/frame-profiler`.
  Without it the run is `inconclusive` and `firstFailingCheck.check` is
  `frame-probe`.
- A run without `--probe` sets no frame variable and writes no `frames` entry.
- The profiler creates its file once per process. A journey that starts the app a
  second time, such as `quit-restore`, records the first launch only.
- The record is the observed prefix up to the stop, not the process lifetime.

`tests/native/controls/frame-stall.patch` plants a 50 ms sleep in the terminal
snapshot. Build with it and run `terminal-scrolling --probe frame`. The run's
`maxMs` and `p95Ms` then exceed 50 ms, and a build without the patch does not.
The limits of `terminal-input/typing-echo`, 19 in 20 echoes under
`ECHO_LIMIT_MS` and none over `ECHO_CEILING_MS`, are in `src/journey/input.rs`.
They count recorded samples rather than bound one wait, so they are not `Owed`
values. `frame-stall.patch` is also the control for `terminal-input/typing-echo`.
Built with it, the case fails on the expectation `19 in 20 timed keys were echoed in under 60 ms`.
The sleep raised the case's `p50Ms` by about 50 ms, which shows that the case
times the drawn echo.

### Build and inspect

From the selected checkout:

```sh
python3 desktop/prepare-sdk.py
CARGO_BUILD_JOBS=1 cargo build --manifest-path tests/native/Cargo.toml --locked --offline
tests/native/target/debug/voyager-verification check-lifecycle
```

The offline build uses dependencies already available on this development machine.
It does not establish fresh-machine installation. The crate needs no GPUI linkage
or second SDK checkout. The parent Cargo patch warnings concern unused SDK crates;
do not alter or remove the shared SDK configuration to hide them.

Unit tests that need a folder take one from `Scratch` in `src/scratch.rs`. Each
folder is `vv-<label>-<pid>-<time>` in the temporary folder and holds an
exclusive lock on its `alive.lock` file. The lock is taken under another name and
renamed into place, so `alive.lock` is never unlocked while its owner lives.
Dropping the guard removes the folder, including after a failed assertion. The
kernel releases the lock when a test process is killed. The first `Scratch` in
each test process then removes every `vv-` folder whose `alive.lock` it can lock,
and it removes `alive.lock` last so that an interrupted removal is retried. It
leaves folders without `alive.lock` alone and reports a folder it cannot remove.
The process ID in a folder name is only for reading, never for liveness.

The commands below exercise the release build in this checkout. Build it first
with `cargo build --release --locked -p voyager-desktop -p voyager-app --bin voyager-shell --bin voyager`.

```sh
candidate="$PWD/target/release/voyager-shell"
expected=$(sha256sum "$candidate" | cut -d" " -f1)
core=$(sha256sum "${VOYAGER_VERIFY_HC:-$(command -v hc)}" | cut -d" " -f1)
tests/native/target/debug/voyager-verification doctor --binary "$candidate" --sha256 "$expected" --hc-sha256 "$core" --assets "$PWD/desktop/assets"
run_parent=$(mktemp -d /var/tmp/voyager-verification-XXXXXX)
tests/native/target/debug/voyager-verification run --journey terminal-scrolling --binary "$candidate" --sha256 "$expected" --hc-sha256 "$core" --assets "$PWD/desktop/assets" --evidence "$run_parent/scrolling"
```

For a retained candidate, take the expected hash from its reviewed build receipt.
Take the `hc` hash from the Core release you intend to test. Computing a hash
from an arbitrary file alone does not establish build provenance. Doctor checks
both hashes, the installed tool paths and the sandbox canary without launching
an app. The tool paths include `parec` and `paplay` from `pulseaudio-utils`, which
the avatar's voice layer needs on the host. Actual readiness additionally requires the owned display, exact window
title and PID, measured viewport, Core identity and bound shell established by
the run.

### Hermetic runs

`run` and `doctor` start bubblewrap (`/usr/bin/bwrap`) with an empty environment
before any other process. The journey driver, its D-Bus session, Xvfb, the
candidate, Core and each shell run inside one user, mount, PID, network, IPC and
UTS namespace. `src/sandbox.rs` owns the namespace, the environment table and
the canary. The host needs bubblewrap and unprivileged user namespaces.

The sandbox root is an empty tmpfs. It holds only these paths:

| Path in the sandbox | Source |
| --- | --- |
| `/usr`, `/etc` and the `/bin`, `/sbin`, `/lib` and `/lib64` links | The host's, read-only. |
| `/proc`, `/dev` and `/tmp` | New and private. |
| `/voyager/runtime` | A private tmpfs. It is `XDG_RUNTIME_DIR` and holds the Core socket. |
| `/voyager/bin/hc` | The hashed `hc`, read-only. It is the only `hc` on `PATH`. |
| `/voyager/bin/codex` | The verifier binary itself, read-only. Under that name it runs as a stand-in agent that prints its arguments. |
| `/voyager/bin/claude` | Without `--claude`, the verifier binary itself, read-only. Under that name it runs as a stand-in agent. It prints the task it was given and echoes each line it reads, so a journey can start a known agent program with no model. With `--claude`, the Claude Code package's `bin/claude.exe` instead, read-only, so the app starts the real Claude Code. |
| `/voyager/bin/voyager` | The candidate's sibling `voyager` command, read-only, when the candidate's folder holds one. Its hash is not pinned. |
| `/voyager/codex` | The Codex package that `--codex` names, read-only, for `codex-selftest` and for a `run` given `--codex`. Its entrypoint must match `--codex-sha256` when the package opens. The self-test checks the hash again after its run, and a `run` does not. Such a run puts the package's `bin` folder on the app's `PATH` ahead of `/voyager/bin`. Without `--codex` nothing is bound here. |
| `/voyager/claude` | The Claude Code package that `--claude` names, read-only, for `claude-selftest` and for a `run` given `--claude`. Its entrypoint must match `--claude-sha256` when the package opens, and both the self-test and a `run` check the hash again after the run. A `run` whose package changed reports the run unavailable, as a changed build or `hc` does. Without `--claude` nothing is bound here. |
| `/voyager/bin/hc-delay` | The verifier binary itself, read-only. Under that name it runs as the Core reply relay. It does nothing unless `--core-delay` names it as the app's Core bridge. |
| `/voyager/home` | `home/` in the evidence directory. It is `HOME`. |
| `/voyager/home/project` | The fixture project. It is the app's working directory, so it becomes the Voyage. |
| `/voyager/home/second-project` | An empty second folder. The `workspace` journey moves one shell into it before it creates a Voyage. |
| The verifier, the candidate and the `--assets` folder | Read-only, at their host paths. |
| The evidence directory | Writable, at its host path. |

The environment is the `ENVIRONMENT` table in `src/sandbox.rs`, plus the private
`DBUS_SESSION_BUS_ADDRESS`, `DISPLAY`, `HC_SESSION` and `HC_SOCKET` that the
driver sets. The driver adds the candidate's own variables at launch, such as
`VOYAGER_VOICE_TALK_OVER=on` for a journey whose `talk_over` is On. No variable comes
from the caller. The table forces Mesa software
rendering. On a host with a vendor GPU driver, Xvfb otherwise loads that
driver's EGL library and crashes, because the sandbox has no GPU devices. The
network namespace has loopback only. It also hides the host's abstract sockets,
which include the real X server.

The candidate reads its avatar artwork from the `desktop/assets` folder of the
checkout that built it. Name that folder with `--assets`. Without it the app
does not start.

`hc` comes from `VOYAGER_VERIFY_HC` when that is set, else from the caller's `PATH`, and must match `--hc-sha256`. A crew session sets the variable to the real `hc`, because the first `hc` on a crew's `PATH` is a stand-in and the sandbox holds no other `hc`. Compute `--hc-sha256` from the same path, `${VOYAGER_VERIFY_HC:-$(command -v hc)}`. `doctor.json`
records its path and hash. The verifier refuses a different binary before it
starts anything, and the driver checks the bound copy again before each launch.

Before the driver starts Xvfb, a canary inside the sandbox looks for the host
session. It looks for the home folder, `/run/user/<uid>`, each socket in that
folder (the session bus and the Wayland socket are two of them) and the X11
sockets. The canary compares device and inode numbers, so it opens no connection
to the real session. `containment.json` holds one result for each resource.
`absent` means that the path does not exist in the sandbox. `replaced` means
that a different object is at that path, for example an empty parent folder of
the candidate. `reached` means that the sandbox can see the host object, and it
makes the run inconclusive. `doctor` runs the same canary and prints the results
under `containment`.

Before its first case, `terminal-input` checks that the fixture home holds no
`.bashrc`, `.bash_profile`, `.profile` or `.inputrc` (`plain_shell` in
`src/sandbox.rs`). It adds a `startup-file` entry for each name and a
`first-shell` entry with the first shell's `argv` to `containment.json`. A
file that is present ends the run `inconclusive`, because the journey would
then measure a line editor's startup and not the app. Readline still reads the
host's `/etc/inputrc`.

The sandbox does not virtualize the kernel, and `/usr` and `/etc` are the
host's. A different host package set can still change a result.

### One implementation and one result contract

Rust owns the migrated journey, probe, input, capture, identity, recording and
cleanup. It starts Xvfb and runs `xrdb` once, and calls no Python driver. Every run creates
its own sandbox, D-Bus session, Xvfb, home folder, app profile and Core session.
Core remains the terminal/process owner. Existing-only JSON-RPC observation uses
the dedicated Unix socket and never starts or reconnects a lost Core. Shutdown
uses that same Core API after checking its recorded identity.

The input target must remain the recorded viewer and session. Before each input
the driver checks that the window belongs to the candidate's PID and carries the
session's title, that keyboard focus is on that window, and that the pointer is
over it. It is not proof of a general accessibility adapter or physical input
latency.

#### Locating controls

The driver starts the candidate with `--inspect inspection-N.json` in the
evidence folder, a new file for each launch, and parses each frame with the
`Frame` type from the `voyager-contract` crate (see
[the inspection endpoint](../../docs/inspection.md)). A journey names a control
with a `Target` from `src/inspection.rs`. A `Target` pairs a role with the key
that the app gives that role, and its constructors take the id types of the
contract. No input method takes a coordinate, except `Native::drag_between`,
which takes two points inside a named control.

Before a pointer input, the driver waits for the target's element and converts
its bounds to device pixels with `window.scale` and the window's origin on the
screen. The driver aims at the centre of the element. If the avatar's reported
bounds cover that centre, the driver aims at the centre of the largest part of
the element that the avatar leaves clear, because a click on the avatar
activates the avatar and never reaches the control. A Portal column drawn over
a control (`portal-area`) is an obstacle in the same way, unless the control
lies inside that column. The driver first takes the part of the element that
each column leaves clear, then the part that the avatar leaves clear. After the pointer moves,
the driver reads the frame again and aims again if the element no longer
contains the pointer. It records each miss in `actions.jsonl` as a `re-aim`
event with both aims, and it waits 80 ms before the next attempt. A frame that
lists the target under `ambiguous` ends the run as a product failure, because
the product drew one control twice. A frame drawn for another window size is ignored. The
frame is polled every 10 ms. When the deadline passes, the journey ends
`failed`, blamed on the product, and the error names the missing role and key.
The app marks `terminal` only once the terminal view is attached, so the
driver clicks and types only after that element appears.

`settle` in `src/system.rs` is the one rule for waiting. It reads a value
again and again. A value counts only after every read has returned it
unchanged for 150 ms, and a read that returns no value starts the 150 ms
again. `settle` returns a value that counts as soon as that value is the
wanted one. When the deadline passes, it returns the value that counts at
that moment, wanted or not, and it returns nothing when no value counts.

`observe` in `src/native.rs` is the one way to wait for an outcome that must
happen. Every 80 ms it reads the layout document (`doc.get`, parsed as the
`Layout` type of the contract, with its version) and the latest frame, and
gives `settle` the value of its check. A glance that has no frame, no
document, no value or an unprepared workspace gives no value. Every value is
wanted, so `observe` returns the first value that counts. When the deadline
passes, the journey ends `failed`, blamed on the product.

`Native::settle` reads the same way for a value that a case will judge, and
`observe` is `Native::settle` with every value wanted. It returns the value
once the value is the wanted one and counts. When the deadline passes it
returns the value that counts at that moment, so the case states a named
expectation about that value and `firstFailingCheck` shows what the app drew.
A value from an unprepared frame, or from a frame that no longer shows the
control, never counts. If no value counts when the deadline passes, the
journey ends `failed`, blamed on the product, and the error names what never
held still. The `workspace` journey uses `Native::settle` for the draft of
the rename editor, for the text of a name after a rename, for the editor that
F2 opens, for what a split or a creation draws and for the controls that a
relaunch draws.

A journey file holds no deadline of its own. `src/native/settle.rs` is the one
file that builds a `Duration` or reads the clock for a journey. A journey waits
for an outcome with `observe`, `Native::settle`, `until` or `Native::watch`.
Each ends as soon as the app has drawn or saved the outcome and fails only when
the shared patience passes, so a slow machine makes it wait longer and never
makes it fail a bound. `Stopwatch` times an interval for the evidence. Its
`Elapsed` gives no number to test against a deadline. It offers `Elapsed::within`
against a named `Owed` and `Elapsed::under_share_of` a hold that the run set.
`Elapsed::micros` gives the interval in microseconds only to record a sample, such
as a call time of `tool-call-round-trip`, whose limit counts a share of the
recorded samples rather than bounding one wait.

An `Owed` is a wait that the product or a run option owes the case. Each is
declared once, with its source, and the pull request that adds one names it.

| Owed | Wait | What it stands for |
| --- | --- | --- |
| `CORE_DEADLINE` | 20 s | The canvas's wait for a Core reply, the `DEADLINE` in `app/src/core_pending.rs`. |
| `PAST_CORE_DEADLINE` | 24 s | A Core pause longer than that wait. |
| `CORE_SILENT` | 60 s | Core silent past the owner's read. |
| `CANVAS_REFRESH` | 3 s | The canvas's observation loop in `docs/terminal.md`. `foreign-exit` holds for it so that the loop has run, and `exit-shown-after-core-pause` stops Core for it. |
| `AGENTS_ROW` | 1 s | The `core-events` journey's stated bound for the Agents row to name a program that Core reported. |
| `AVATAR_AT_REST` | 3 s | How long `rests-where-put` holds with the avatar docked before it looks again, longer than the 2 s float an applied dock plays. |
| `POPOVER_AFTER_HOVER` | 2 s | How long `hover_popover` holds the pointer on a target before it takes the strips again, which is longer than a popover needs to appear. The reviewer's probe used 3 s. |
| `STRIPS_AT_REST` | 100 ms | The gap between the two looks that `hover_popover` takes with no pointer on the target, to tell a redraw from a popover. |
| `VESSEL_CLOSED` | 1 s | The `core-events` journey's stated bound for the layout to hold a finished program's Vessel closed. |
| `FLOAT_SPACING` | 90 ms | The pace between two looks at the floating avatar. |
| `KEY_SPACING` | 100 ms | The least gap between two timed keys in `typing-echo`, measured from one press to the next, so each echo lands before the next key. |
| `STATUS_AFTER_CLICK` | 600 ms | How long `created-during-avatar-home-click-is-drawn` reads the status line after the click on the avatar at home, long enough for the canvas to show a render error. |
| `CHAT_FOLLOW_LOOK` | 500 ms | How long the chat journey waits after Voyager's terminal shows a held answer's parts, or a typed turn, before it reads the chat. The chat reads the reply store every 100 ms, `LOOK` in `app/src/chat.rs`, so the wait covers five reads. |
| `PROBE_AFTER_DOCK` | 50 ms | The bar for `typing-right-after-a-dock-reaches-the-vessel`. The probe key goes out this long after the first frame that shows the dock, and the keyboard must be back by then. |
| `PROBE_LATEST` | 60 ms | How late the probe key may go out. A later send ends the run inconclusive. |
| `MODEL_WORK_WAIT` | 2 s | How long `dock-with-no-chosen-behaviour-adds-no-model-work` watches Voyager's terminal after the docks for a new heard line. The control's line arrived inside it. |
| `PAST_FIRST_CHECK` | 25 s | How long `source-build-stages-nothing` holds the relaunched source build before it looks for a Restart card. That is more than twice `FIRST_CHECK` in `app/src/release.rs`, the 10 s wait before a release build's first check. |

`voyager-verification lint` fails with the rule `check-loosened` on a `Duration`
constructor (`Duration::new` or `Duration::from_*`), a `sleep`, an
`Instant::now`, a `SystemTime::now` or an `.elapsed()` in `src/journey.rs` or
under `src/journey/`. It skips comments, strings and characters, and it names the
line and the fix. The clock readings are in the rule because the 1 s bound that
`exit-closes` had before the tick loop was `delay < 1000`, with no `Duration`
literal. Only the reading that started that clock shows in the source. The lint
test replays it. `lint --root DIR` checks another tree. CI runs the lint before
the crate tests. A deadline that stays must become an `Owed` in the settle file.
Moving a bound to a new constant elsewhere does not pass, and widening an
`Owed` to pass a run is a loosened check.

A glance pairs the layout document with the latest frame, and nothing says
which document a frame drew. The app saves a change before it draws it. Until
that draw is published, a glance holds the new document beside a frame from
before the input, and that frame is still `prepared`. On a loaded machine
this lasts longer than 150 ms. A wait after an input therefore names what the
input must draw. Its check gives a value only from a frame that shows that
result, or its wanted value requires that result. A frame from before the
input cannot show a control that the input creates, so the wait goes on, and
every frame value that the case judges comes from the glance that showed the
result. The same rule holds for a capture that a later capture is compared
with. `terminal-input` takes such a capture only once it shows what the
program drew last. That is the waiting block of the `draw` probe, and the
prompt below the text to select. `split-vessel` wants the terminals of both Vessels drawn, with the new
one to the right. `create-fleet` and `create-voyage` want the new tab, row and
Vessel drawn under their saved names, and they read the dock from that glance.
Before this rule, `create-fleet` waited only for the new Fleet in the document
and judged the frame of the first glance that held. On a correct candidate, 2
of 20 runs on a loaded machine then failed `the new Fleet's tab and Vessel are
drawn`, on a frame from before the click. A candidate that publishes every
frame 700 ms late fails the same way on a quiet machine.

A launch ends with `observe`. The canvas sends no workspace action while a
workspace request is in progress, so a click on the sidebar toggle during the
first preparation is lost. In 5 of 10 runs at `--window 1180x820 --sidebar
collapsed`, a driver that clicked the toggle as soon as the toggle was drawn
never saw the sidebar collapse. The canvas reports that state itself, as
`prepared` in each frame (see
[the inspection endpoint](../../docs/inspection.md)), and the driver waits for
that report. The driver does not guess it from the drawn terminals.

Pointer input is a click, a double-click, a hover, a wheel or a drag. A drag
aims at its destination before it presses, because the avatar follows the
pointer once it is held. A drag is one press at the source, one move to the
destination and one release, with no pause. The avatar starts to float on the
first move of more than 7 logical pixels with the button held, and it docks
where the button is released (`moving` and `released` in
`desktop/src/avatar.rs`). The button is released even when the move fails.

`Native::drag_between` drags inside one control, between two points in device
pixels relative to the window. A journey takes the points from a capture. The
driver refuses a point that is outside the control or under the avatar. It
presses at the first point, moves to the second in 4 equal steps and releases,
and it releases the button even when a move fails.

`Native::click_at` clicks one point inside a control, in device pixels relative
to the window. It refuses a point that is outside the control or under the
avatar, as `drag_between` does. It moves to the point, asks the display where
the pointer is and presses once only if the display reports the point. The
display's answer is recorded as a `pointer-at` event in `actions.jsonl`, with
the expected and the seen point, and a different answer is a fixture error.
`Terminal::cell` gives the rectangle of one terminal cell in the same pixels
and `Terminal::click_cell` clicks the centre of that cell. `column` and `row`
count from 0. The app does not publish its cell size, so the verifier derives
it. It reads `cols` and `rows` from Core's `terminal.get` for the bound
terminal and takes the terminal element's area from the latest frame. It
removes the padding, which is 8 logical pixels times `window.scale`, from each
edge. A cell is the inner width divided by `cols` and the inner height
divided by `rows`, each rounded down, and the first cell starts inside the
padding. A cell outside the grid is refused as a fixture error, never as a
product failure. The derivation matched the drawn text at scale 2 with the
app's font, where a cell is 16 by 36 device pixels. The check covers cells 0,
6 and 7 of row 0 only. At another scale the cell may not be a whole number of
device pixels. The derived width is then short of the app's by up to one pixel
for each column, so a cell far from the left edge may be off. No run has
tried another scale. Two observations support `click_cell`, and neither goes through the
app's selection. The display reports the pointer at the cell's centre, which
`pointer-at` records. And `drag-selects-text` checks the derivation on every
run against the text that the terminal drew. Cell 0 must start where the
drawn box starts, and a text of seven cells must end between cell 6 and
cell 7. A mismatch ends the run `inconclusive`, blamed on the fixture.

The app's own pointer-to-cell mapping does not agree with where it draws the
cells. A drag inside cell 3 of a drawn line highlights and copies cell 2, and
the same shift appears for cells 5 and 9. This is tracked as
[Select the terminal cell under the pointer, not the one to its left](https://github.com/isaacasamoah/voyagershell/issues/196).
Until it is fixed, a one-character selection through `click_cell` copies the
neighbour on the left, so no committed case judges a selection by cell. The
run that showed it stays in the evidence of the pull request that added
`click_cell`. Do not read a selection from the app as a check of
`click_cell`. A click-to-move case may share the offset, which no run has checked.

Keys are typed. `Key` in `src/x11.rs` is the one list of named keys, and a
`Chord` adds Ctrl, Shift or Alt to a key. `Terminal` in `src/native/terminal.rs` binds
one terminal Vessel by its placement. It owns the terminal's Core address and
shell identity, its captures and its wheel input, so a journey without a
terminal does not wait for one. `Terminal::first` reads the layout document
(`doc.get`, parsed as the `Layout` type of the contract). A document that does
not parse as `Layout` is a fixture error. Rebuild the verifier from the
candidate's checkout. `line` clicks its own terminal before it types, so the
text cannot reach another control that holds the keyboard. `enter` types `cd`
with a folder and waits until Core reports that folder for the shell.
`Terminal::bind` binds the terminal of one Vessel, and `Terminal::first` binds
the first one. Every bound shell is adopted, so cleanup waits for its exit and
`processes.json` lists it as `shell PLACEMENT`. The `workspace` journey binds
the shell of every Vessel that it creates. `split_right` in
`src/journey/layout.rs` is the one way to split a Vessel with a terminal, and
`workspace` and `terminal-input` both use it. `Terminal::foreground` returns
the name of the program that Core reports in the terminal's foreground. It
reads again until Core names one. In 1 of 10 runs on a loaded machine, one
`terminal.get` reply carried no `foreground` while `timeout 30 yes flood`
ran, between two replies that named `timeout`. A journey that judged that
reply failed a correct candidate.
`Terminal::shown` waits up to 12 s for a capture that shows a named thing. It
serves readiness, which no case judges. `Terminal::echoed` types a long shell
line in pieces of 16 characters and waits until Core's screen ends with each
piece before it types the next. The app queues at most 64 frames for Core and
drops a key that arrives while the queue is full. In 1 of 10 runs on a loaded
machine, a 190-character line typed in one burst at the 1 ms pace lost two
characters, and the terminal showed `Core output queue is full; frame was not
queued`. A piece that the shell does not echo is never typed again. It ends
the journey `failed`, blamed on the product, with the typed text beside the
screen's text. A terminal that has lost the keyboard fails the same way. After
`drag-selects-text`, `terminal-input` types with `echoed` and `press` on the
terminal that already holds the keyboard, because a click would start a new
selection.

The `workspace` journey judges the avatar's sharpness in `avatar-sharp`,
`avatar-float` and `avatar-small`. `native/avatar.rs` reduces the shipped
`idle.png` to the avatar's device size with Lanczos3 in premultiplied alpha, and
separately with a two by two bilinear sample, which is what GPUI draws from an
unreduced source. A case captures the avatar's region, takes the best fit over a few
device pixels, and compares the fully opaque interior of the reference with the
capture after fitting one gain and one base for the whole region, because the
avatar is drawn dimmed over the terminal. The distance is the mean absolute
difference of the fitted channels. A case passes when the distance is within
`SHARP_TOLERANCE` and the Lanczos reference is nearer than the bilinear one. The
verifier runs at scale 2, so the reduction is 3.9 and 9.8 times. A capture on
another scale is not pixel matched, and the cases do not cover a fractional scale.

One `x11rb` connection to the owned display carries all input (XTEST) and
capture (`GetImage`). A second connection belongs to the verifier's clipboard
owner, described below, and carries nothing else. A terminal capture is the `terminal` element's area, with
the avatar's reported bounds blanked. After an input, `Terminal::settled` gives
`settle` a capture every 10 ms for up to 4 s. It returns the capture once the
capture is the expected one and has not changed for 150 ms. After 4 s it
returns the capture that has not changed for 150 ms, and the case decides pass
or fail. A terminal that never holds still for 150 ms ends the journey
`failed`, blamed on the product. No
step waits a fixed time for the app. Key events are 1 ms apart, as with the
earlier `xdotool --delay 1`. Typed back to back, 2 of 10 runs lost characters.

Xvfb runs with `-noreset`. By default it resets when its last client
disconnects. While the driver ran one process per action, that reset discarded
the `Xft.dpi: 192` resource, so the candidate drew at scale 1 in a 1450 by 940
window. It now draws at scale 2, in a 2900 by 1880 window. A reset during
cleanup also left Xvfb deaf to SIGTERM in 1 of 30 runs.

`Owned::stop` in `src/system.rs` stops a process that the driver owns. It
sends SIGTERM and waits up to 12 s for the exit. While it waits, it sends
SIGTERM again every second. An X server checks its exit flag and then sleeps
in its poll. A signal that lands between the two only sets the flag, and the
server sleeps on until something else wakes it. Under a debugger, an Xvfb that
took SIGTERM at that point was still asleep in `ep_poll` 5 s later, and a
second SIGTERM ended it within 0.04 s. Before the driver repeated the signal,
Xvfb outlived the 12 s wait in 2 of 744 runs, both on a loaded machine, and
both runs ended `inconclusive`. Nobody inspected those two runs while they
hung. Three later runs were inspected. In each, 0.4 s after its last client
had gone, Xvfb was asleep in `ep_poll` with no signal pending and a timer
about two minutes away. Two left as soon as a tracer attached, and the third
left on the second SIGTERM. So each had its exit flag set while it slept.

Cleanup stops the display while the driver's X connection is still open, and
closes the connection afterwards. Closing the last connection wakes the
server, and a SIGTERM sent right after the close arrives while the server is
on its way back to its poll. The three sleeping displays were in 128 runs
that closed the connection first. In 120 runs that stopped the display first,
no stop needed a second signal. That difference is too small to prove that
the order matters. A bare Xvfb with one client slept through 1 of 37,000
stops that closed the connection first, so the close alone does not explain
three in 128.

A stop that needed more than one signal is a `repeated-stop` event in
`actions.jsonl`, with the process and the number of signals. If the process is
still alive at the deadline, the driver reads its state, the kernel function
that it sleeps in and its system call from `/proc`, kills it, records all of
that as a `forced-stop` event and reports a cleanup error. A cleanup error
still prevents a pass.

The verifier's clipboard owner (`Clipboard` in `src/x11/clipboard.rs`) is a
second X client with its own connection, an unmapped window and one thread.
The clipboard owner is the one exception to the single X connection. It must answer the
app's request for the clipboard while the journey waits in `settle` on the
first connection. On one connection the app would wait out its 4 s timeout.
The owner also lets a journey read what the app copied as another X client
does. The app answers its own paste from a cache while it owns CLIPBOARD, so a
copy and a paste inside the app prove nothing about X.

Only the owner's thread waits on that connection, for events and for replies.
The journey's thread sends it a command through a channel and wakes it with a
ClientMessage to the owner's window. Each command names a `Selection`, which
is CLIPBOARD or PRIMARY, and the two are independent. `own` takes the
selection and confirms the owner with `GetSelectionOwner`. `disown` gives it
up, after it checks that the verifier owns it, and confirms that nobody owns
it. The X server sends the verifier's own `SelectionClear` for the PRIMARY it
gave up, so a `disown` appears in the record as a `cleared` exchange. The
thread answers `TARGETS`, listing `TARGETS` and `UTF8_STRING`, and it
answers `UTF8_STRING`, only for a selection that it owns. It refuses any
other target, and any other selection, with the property None. `read`
converts the selection to `UTF8_STRING` and gives its owner 4 s. It returns
the text, `refused` or `unanswered`. A selection that nobody owns answers at
once with `refused`, so a read of PRIMARY from a candidate that never takes
PRIMARY returns `refused`. `owner` returns the window that owns the selection.
`Clip::own`, `read` and `owner` act on CLIPBOARD, so the journeys that
predate PRIMARY did not change. `Clip::own_in`, `read_in`, `owner_in` and
`disown_in` take the `Selection`.
The thread records each request that it served or refused, with the selection,
the name of the target, the requestor and the time, and each `SelectionClear`
with its selection. The selection is empty for an atom that is neither
CLIPBOARD nor PRIMARY. The `own`, `read` and `disown` commands appear in
`actions.jsonl` with the selection too.
`Native::clipboard` writes that record to `actions.jsonl` as `clipboard`
events when a journey reads it and again at cleanup. Every wait has a
deadline. The owner's connection gives the display 5 s to answer, as the
first connection does, and a wait for an event that runs that long starts
again.

Cleanup stops the clipboard owner first, before the viewer, Core and the
display. It sends the thread a stop command, wakes it, joins it and then drops
the connection. The first connection is still open then, so the display does
not lose its last client. A thread that failed is a cleanup error. Before its
first case, `terminal-input` owns a canary text and reads it back, then does
the same for PRIMARY and gives PRIMARY up. A canary that does not come back,
or a PRIMARY that the verifier still owns afterwards, ends the run
`inconclusive`, blamed on the fixture. Giving PRIMARY up leaves a read of
PRIMARY after a drag to show only what the candidate took.

`--window WIDTHxHEIGHT` resizes the candidate's window in device pixels, and
`--sidebar open|collapsed` sets the sidebar with its own toggle. Both apply
again after reattachment and do nothing when the window already matches.

Each launch moves the candidate's window to the origin of the display. The
app opens its 2900 by 1880 window at 362, 260, which puts the right 262 and
the bottom 140 device pixels outside the 3000 by 2000 screen, and the pointer
cannot leave the screen. An aim point outside the display is a fixture error.

The result is `checks.json`. Exit 0 means the named runtime journey passed;
exit 1 means an observed behavior failed; exit 2 means verification was
inconclusive or unavailable.

## Running chosen cases

`run --case NAME[,NAME]` runs only the named cases of a journey, so a later case can be
seen without rerunning the whole journey. A name that is not a case of the journey is
refused, and the refusal lists the journey's cases. Cases run in their declared order.

Each picked case still gets what it needs:

- Cases declared `setup` in `cases!` always run.
- A case that uses the state an earlier case made declares that in the journey, after
  the case list, as in `cases! { First => "first", Second => "second"; "second" needs "first" }`.
  A picked case pulls in the cases it needs, directly or through other needs, and the run
  records them as included.
- A journey that declares no needs for a case does not guess. If a picked case never runs
  because an earlier case that it depends on was left out, the run fails and names the
  picked case and the earlier cases that were left out. Declare the need in the journey, or
  pick the earlier case too. The `socket-dock`, `profile`, `portals`, `chat`, `agent-split`,
  `terminal-input` and `adopt-by-label` journeys declare the needs of the cases that use state
  an earlier case made. Other journeys declare theirs when a crew needs a case alone.
- A new case's needs are part of its pull request. The table test in `journey.rs` has a row
  for every declared need, fails when a need is removed, and fails when a declared need has no row.

A partial run cannot be read as a full pass. `observations.json` and `checks.json` carry
`"selection"` with `partial`, `picked`, `included` and `leftOut`, and each left-out case
has the status `left-out`. `manifest` refuses a run whose `checks.json` is partial unless
the input lists it with `"partial": true`, refuses `"partial": true` on a full run, and then
copies the selection into `verdict.json`, so a partial run is never cited as a full one.

With every need of a journey declared, a pick never runs a case without the setup it
uses. A case behind an early exit that an earlier case's result controls, such as the cases
after the `open-portal` case, is reported as not run and fails the run when its earlier case is
left out, so the run says so and never passes. Picking `seeded-core-document-kept` pulls in
`second-build-keeps-voyage` and `live-edit-recolours`, because that case reads Core after the
second build's relaunch, and read alone it would pass on a profile that no build had changed.
Picking `relaunch-restores-portal` pulls in the cases that hide, show, close and reopen the
Portal, because its check compares the layout from before the relaunch with the layout from after
it, and the layout those cases leave behind is the one that needs restoring.

A partial run says so on its own summary line. It prints
`PARTIAL: N cases left out, not a journey pass. Left out: ...` with every left-out case
listed, to the error stream after the report, and `checks.json` carries the same text as
`"summary"`. A partial run alone never covers a journey for `status`. Passing partial runs on
the same build cover it only when together they leave out no case, which is how
`claude-voyager`, whose cases need two homes, is covered, as [Claude stand-in](#claude-stand-in)
says. A picked case can be cited as the case it is, with the run marked partial.

The `socket-dock` journey declares that `redock-takes-keyboard` needs
`reread-keeps-clicked-pane`. The reread case clicks the first Vessel, so the focus is off
the docked Vessel when the redock starts. The redock case records that focus first and
expects it to be on the first Vessel, because a repeated dock that did nothing would
otherwise pass its focus and typing checks on a Vessel that already had the keyboard.

The `portals` journey declares that `closed-portal-keeps-the-voyager-command` needs
`close-portal`. Before the Portal closes, its shell waits for a flag file. After the
close the case writes the flag, and `voyager status` run from the closed Portal's
shell must exit 0.

The `quit-restore` journey declares that
`a-terminal-vessel-sets-its-fleets-state-and-it-survives-quit` needs
`relaunch-reattaches`. The case writes an `orchestration.toml` that lists `build` and
`verify`, then types into the first terminal. The terminal waits until `voyager status`
lists `verify`, then runs `voyager do workspace` with a `set-fleet-state` request for
`build` and the line `writing the parser`. The case passes when the command exits 0, the
Fleet's tab draws `build` (read from the frame's `fleet-state` element), the saved state
holds the word, the line and the calling Vessel as its setter, and `voyager status`
prints the state in the picture. It then quits and relaunches, and the tab must draw
`build` again with the same saved state. Last, a `set-fleet-state` for `shipping`, which
the file does not list, must exit 1 and name the word, and the tab must still draw
`build` with the saved state unchanged.

The `quit-restore` journey declares that
`a-live-voyager-is-kept-through-the-home-portal-removal` needs
`relaunch-adopts-and-attaches`. The case quits, adds a Voyager Portal on Home to the
saved layout as an earlier version wrote it, and relaunches. The Portal must be gone,
the same Voyager program must run on the same terminal with the same launch line,
`voyager.json` and the saved Voyager Vessel must name that terminal, and Voyager's
socket must accept a reply.

## Run roles and the verdict manifest

`run --role head|trunk|control|mutant` writes `"role"` into `checks.json`. It says
what the run stands for in a verdict, which is the PR head, the trunk it is compared with, the
journey's own negative control, or a mutant of the head. Without `--role` the field is
`null`; the run itself is unchanged.

`manifest --folder VERDICT_FOLDER --input INPUT_JSON` writes `VERDICT_FOLDER/verdict.json`,
the one file that a proof page or a policy reads. The input is JSON with `pr`, `head`,
`runs` (each `{"path","role"?}`, the path being a run folder inside the verdict folder),
and optional `gates` (`{"name","result","log"}`), `mutants` (`{"name","run"?,"log"?,"caught"}`),
`perf` (`{"metric","trunk","head"}` run paths) and `media` (file paths). The writer refuses:

- a run with no role. The role comes from that run's `checks.json`. Only a run recorded
  before `--role` existed may declare its role in the input, and the manifest says so
  with `"roleFrom":"declared"`. A declared role that contradicts `checks.json` is refused.
- any cited file or run folder that does not exist, and any path that is absolute or
  leaves the verdict folder.
- a mutant that cites a run whose role is not `mutant`, and a perf pair whose runs are
  not `trunk` and `head`.
- a mutant whose `caught` disagrees with its run. `caught` must be true exactly when the
  run's `runtimeResult` is `failed`, and an `inconclusive` run is neither.
- the same run folder listed twice, however its path is spelled.
- a `checks.json` anywhere in the verdict folder whose run the input does not list.

The manifest lists, per run, its path, role, journey, `runtimeResult`, build `sha256` and
the `checks.json` it read. It does not read case results, timings or screenshots. A
reader opens the cited files for those. `verdict.json` is part of the evidence list.

An error inside the journey is blamed after the fact (`diagnose` in `src/native.rs`):

| Observation when the journey stopped | Verdict |
| --- | --- |
| Candidate exited or was killed, or is stopped, during a case or when the last case ends | `failed`, blamed on the product |
| Core exited while the candidate ran | `failed`, blamed on the product |
| A bound shell died or Core reports another program for its terminal (`Terminal::same_program`), or the candidate quit with a failure status (`Native::close`) | `failed`, blamed on the product |
| Timeout while the display still answers | `failed`, a hang, blamed on the product |
| A case's expectation did not hold | `failed`, and `firstFailingCheck` names the case, the expectation and the observed values |
| The save or the capture after a failed case failed | `failed`. The failed case stands, and `actions.jsonl` holds the error as an `unkept` event |
| A case returned no expectation, or an observed value could not be recorded | `inconclusive`, blamed on the fixture |
| `drive` returned without running a declared case although no case failed | `inconclusive` |
| Owned display exited or stopped answering, a host tool is missing, failed or ran out of time, the sandbox refused, or an unrelated verifier error | `inconclusive` |
| Cleanup or evidence write failed, or the candidate or Core changed on disk | `inconclusive` |

A case whose expectation did not hold is recorded as `failed` only while the
candidate is still running. A stopped candidate keeps its last frame and its
last pixels, so a wait would otherwise judge the hang as an expectation that
the product did not meet. If the candidate has exited or is stopped when a
case returns such a verdict, the case is `interrupted` and the first row
applies.

`Terminal::same_program` reports a defect only when the shell's process is
gone or Core names another program for the terminal. A Core request that
fails there is diagnosed like any other error, so it is a product failure
only when Core has exited.

`Acknowledge` is a real event. It fires only when at least one recorded action
(an input the display answered, or a host command) completed successfully after
dispatch, and a match is rejected without it. `run` accepts `--fault kill:SECONDS` or `--fault stop:SECONDS`, a test-only
control that sends SIGKILL or SIGSTOP after that delay to the candidate that is
running then. Each launch records its candidate's identity for the fault, and
the fault checks that identity before it sends the signal. If no candidate is
running when the delay ends, because the journey closed it and has not launched
it again, the fault goes to the next candidate that the journey launches.
When the last case ends, the driver withdraws a fault that has not fired, so
the fault cannot reach the candidate during diagnosis or cleanup. The journey
then ends in an error if its candidate has exited or is stopped. A fault that
fires after the last case therefore ends the run `failed`, blamed on the
product, and a run whose fault fired cannot pass.
`checks.json` records the fault, and a fault that never fires before the journey ends makes the run inconclusive. Liveness reads the candidate's own process state, so a zombie counts as exited, and the candidate gets a one second grace to finish dying before an error is blamed on the fixture. `--assets` is required. Before launch, `doctor` and `run` refuse an assets folder that is not the `assets` folder next to the path the candidate was built for, or that lacks a frame file the candidate names.

A `failed` or `inconclusive` run also writes `bundle/` in the evidence folder:
`summary.json` (the first failing check and which side to blame), `processes.json`
(exit code or signal and state of the candidate, display, Core and shell),
`core-doc.json` and `core-terminals.json` (read-only `doc.get` and `terminal.list`
at failure time), `inspection.json` (the candidate's latest inspection frame),
`final-screen.png`, the last four captures, `actions-tail.jsonl`
(the last 60 ledger lines) and `core/` (Core's logs). The candidate runs with
`RUST_LOG=debug` and `RUST_BACKTRACE=full`; its stdout and stderr go to `native.log`,
and the display's to `display.log`. The current candidate writes nothing to
`native.log` at that level, so an empty file is expected for a clean start. A failed cleanup or evidence write cannot become a
pass. Quality review remains a separate required result, never inferred from a
runtime pass. Preserve an incomplete or failed directory; a new run needs a new
directory. There is no replay of failed input commands. Observation polling is
read-only. Each input intent and command acknowledgement is recorded separately.

`core-relay.jsonl` holds each held Core reply when `--core-delay` was given.

`actions.jsonl` preserves commands, input intents and acknowledgements, the
start of each case, Core requests and replies, and capture hashes. A pointer
intent carries its target, the element's region, the aim point and the frame
sequence that the driver aimed from. A read that the driver repeats while it
waits (`doc.get`, `terminal.read`) is recorded only when its reply differs
from the previous reply, so the ledger shows inputs and changes.
`inspection-N.json` holds the last frame of each launch. `observations.json` holds the observed cases. Screenshots have unique names.
`doctor.json`, `launch.json`, `identity.json`, native/display logs and `checks.json`
retain candidate and environment identities. `identity.json` names the bound
Core, each build that launched and each Core that the journey stopped, in order. `profile-edit` events in `actions.jsonl` record each live profile edit. A case that ends
with the candidate closed records an `unkept` event in place of its window
capture. `sandbox.json` records the session
name and the complete bubblewrap command. `containment.json` holds the canary
results, and the shell entries that `terminal-input` adds. The verifier records its own binary and source fingerprints. Changed
Rust source requires a rebuild before a run.
Evidence is outside Git and survives resource cleanup. `home/` keeps what the
app, Core and the shell wrote under `HOME`, and the fixture project. The runtime
folder and `/tmp` are tmpfs and end with the namespace.

When the driver finishes, bubblewrap exits and the kernel kills every process
left in the PID namespace. On SIGINT or SIGTERM, `run` kills the namespace,
returns after its last process is gone and exits 2. If `run` itself is killed,
SIGKILL included, bubblewrap dies with it and the kernel kills the namespace.
In that case a process can take a moment to disappear after `run` is gone. A
run that ends early leaves its evidence directory without `checks.json`. Treat
it as inconclusive and start a new run in a new directory. A timeout is not
permission to replay.

### Finite verification

`src/proof.rs` explores the actual `Run::step` and `Run::verdict` functions in
`src/lifecycle.rs`, not a separately translated model. The event macro defines
both the enum and its exhaustive list. The finite state includes phase and eight
Boolean facts, so there are at most 1280 representable states; 212 are reachable.
All eleven events are considered from every reachable state, including cycles.

The independent properties are that a pass requires Finished, an actual observation,
dispatch, an acknowledged command, evidence and successful cleanup, with neither unavailable nor failure;
dispatch cannot occur twice; Finished accepts no further events; rejected events
leave state unchanged; acknowledgement cannot create observation; a crash or mismatch always records failure; recorded
evidence cannot be erased. The trace on failure is a shortest discovered path.

This checks the whole-journey reporting gate. It does not model each key event,
the scheduler, external process behavior, the correctness of the observations or
Voyager's full state machine. The native journey and independent review are
separate evidence. Kani is not installed or used. Its separate toolchain and
unsupported concurrency do not earn their cost for this small closed state space.
Reconsider a code verifier when the next concrete property needs one.

### ETC, orthogonality and DRY

| Principle | Required review | Present ownership |
| --- | --- | --- |
| Easy to change | A new journey reuses setup, identity, recording and cleanup. A platform change does not rewrite expected feature behavior. | `journey.rs` owns the journey registry and case verdicts; the files in `journey/` describe the journeys; `native.rs` handles the app window; `native/input.rs` owns pointer, key and clipboard input; `native/terminal.rs` owns a bound terminal and reads its captures; `x11.rs` owns the display connection, `x11/clipboard.rs` the verifier's clipboard owner, `x11/compositor.rs` the compositor that client decorations need and `x11/requests.rs` the window-request observer; `inspection.rs` reads frames and names controls; `system.rs` owns process/recording/polling/Core primitives. |
| Orthogonality | Product code does not depend on the fixture; the reporting gate is independent of I/O. Core owns programs. | Standalone development crate; pure `lifecycle.rs`; platform dependencies remain outside the app. |
| DRY | One owner defines each run rule and action. Repeated text alone is not evidence of duplicated knowledge. | One native command, journey list, event list, reporting gate, recorder, polling loop, input/capture adapter, locator and shutdown path for the migrated journeys. The frame and layout types are the app's own. |

These are review criteria, not an automated universal quality score. The retained
legacy platform helpers are a migration gap. Do not add a private runner for a new
feature. Extend this fixture, or record the missing capability and its bounded
migration. Retire an old implementation only after equivalent real-surface checks
pass. Do not change old assertions to make migration easier.

This crate is maintained as its own product with its own tests. Architecture
rules live in `tests/architecture/`.

### Inspected sources

The pstack generators and Codex mapping were inspected in Michael Denyer's port
at `bc09365fe61c725c486ba95157fc4048bf8a0b99`, version 0.9.135, with its retained MIT
notice and declared upstream pstack revision. They guided the project skills,
real-surface proof, negative control, maintenance and evidence requirements.
No global plugin hook or workflow policy was activated.

Herdr Core was inspected at its 0.1.19 source revision
`06793ede1bedb1fed8d22d3cae476d3eb239edf0`. The files read were AGENTS.md, README.md,
`crates/herdr-core/src/client.rs`, `cli.rs` and `server.rs`. In particular,
`hc connect` can autostart; the adapter instead uses the published plain JSON-RPC
socket protocol with no start behavior. Herdr App guidance was inspected at
`1581a587919dddd6f1efd5f78eb542c4b2b02cb5`. Upstream approval policies remain upstream.

The scrolling checks judge the lines that a capture draws, not whether the
screen changed. A terminal capture masks the terminal's 8-pixel padding, scaled
to device pixels, and the avatar. Each run of pixel rows that holds a pixel other
than the background is one drawn line, identified by the SHA-256 of its pixels.
After wheel up, the lines of the live screen must appear again at one common
distance lower. Every one that lands at or above the lowest line either capture
draws must be drawn there, so a terminal that leaves its lower rows blank fails.
At least one line must be drawn above them, and in shell history every line
above must be one the live capture does not draw, so a terminal that repeats the
live screen as its history fails. Wheel down must restore the exact live capture. In `arrows` and `mouse`,
the probe draws `SCROLL` lines from its position, so its lines must move by as
many rows as its position changed. `reattached-history` first prints 60 short
`REATTACH` lines, so the live screen holds only lines that the journey printed,
and after the relaunch the live screen must draw the same lines at the same
places. A capture that holds still for 150 ms is not proof that the app drew
what Core already holds. Under load the app can go longer than that without
painting. The journey therefore keeps the shell's first prompt line as a
reference. Before `normal-history` and `reattached-history` type their
`printf`, each holds a capture whose last drawn line is that prompt. The live
screen that each case keeps must differ from that capture and again end with
the prompt, which the shell prints only after the last line of output. A
screen that still shows the earlier commands, the half-typed command or only
part of the output therefore never stands as the live screen. In `arrows` and
`mouse`, the capture taken before the first wheel must draw exactly the
probe's 30 `SCROLL` lines and the cursor on the row below them, so the shell
with the probe command still being typed, or a probe screen drawn only in
part, is never taken as the probe's screen. The checks do not claim a scroll distance for shell history or the cell
that a wheel report names; both are gaps.

`foreign-exit` types `hc run --no-parent` for `/usr/bin/true` into the placed
shell, so a program outside the app starts in the run's Core session, and waits
until Core reports it finished. The saved layout version must
stay the same and the placed terminal must stay shown with no new Vessel.
`exit-closes` then proves that the placed shell's exit closes its Vessel
through Core's finished event, not through the canvas's observation. The
canvas observes the workspace, waits 3 s and observes again, and an observation
also closes an exited panel. The case writes a loop to `~/tick` in the run's
home and types only `. ~/tick` into the placed shell, because under heavy load
the app can refuse a keystroke as busy and a long typed line then loses a
character. Every 50 ms the loop writes the wall-clock time to `exit-ticks/at-N` and then changes
into `exit-ticks/tick-N`. The canvas's Vessel label names the folder that its
last observation listed, so the first label that names `tick-N` shows that an
observation listed Core's terminals after the time in `at-N`. The canvas's next
observation cannot start until 3 s after that. The case then creates
`exit-ticks/stop`; the loop ends and the shell exits. A newer layout must be saved
before the time in `at-N` plus 3 s, and the Vessel must then leave the drawn
frame. The deadline does not depend on machine speed. A build that waits for the
observation misses it under any load, and load only takes margin from a build
that closes on the event. The case records `observed tick`, `refresh margin ms`,
`exit to saved ms` (from `stop` to the newer saved layout, at the fixture's 80 ms
poll) and `exit to closed ms` (from `stop` to the drawn closure, at its 80 ms
glance). `exit to closed ms` is the exit-to-shown delay. The case assumes that
nothing else saves the layout or observes the workspace in that interval, which
holds after `foreign-exit` because that case leaves the layout unchanged.

The native Rust probe accepts only SGR wheel buttons 64 and 65 with two nonempty decimal coordinates. Other mouse buttons and malformed reports cannot move its counter. The probe counts the wheel reports and the cursor keys that move it, and it writes both counts to its state file. The `arrows` case expects cursor keys and no wheel reports, and the `mouse` case expects wheel reports and no cursor keys. The focused parser regression was observed failing before this correction; both crate regression tests pass afterward.

The probe has five modes, parsed into `Mode` in `src/probe.rs`. `arrows` and
`mouse` serve `terminal-scrolling`. `keys`, `draw` and `line` serve `terminal-input`.
Every mode puts the terminal in raw mode and restores its modes when it ends.
In raw mode Ctrl+C arrives as a byte and raises no signal. `keys` enters the
alternate screen, asks for application cursor keys with `--application-cursor`
and for bracketed paste with `--bracketed-paste`, and then draws a ready block
in one truecolor. It saves every byte that it reads to its state file after
each read. It ends on Ctrl+D (`0x04`), which it does not save. `draw` draws a
waiting block in another colour and then waits for three files beside its
state file. They carry the state file's name with the extensions `go`, `back`
and `end`. On `go` it enters the alternate screen and draws two blocks of text
at fixed rows and columns. On `back` it leaves the alternate screen. Its state
file names the stage that it reached.

`line` stays on the main screen and stands in for a line editor such as an
agent's composer. It draws a ready block on the first row and the text
`ab界cdef` after a `> ` prompt on the third row, with its cursor at the end. It
moves that cursor on Left and Right in either cursor-key form, inserts printable
text at it, ignores every other sequence and every mouse report, and saves the
bytes that it read, the text and the cursor's index in characters to its state
file. It clears the screen when it ends, because it draws on the main screen. `--mouse-tracking` asks for mouse reports before it draws. `composer_column`
gives the cell column where a character of the text starts, for `click_cell`.

A journey types to a `keys` or `line` probe only after it sees the ready block in a
capture. The app parses output in order, so a drawn block shows that the app
has parsed the modes that the probe set before it. The state file alone shows
only that the probe wrote them. A journey also checks that no ready block is
drawn before it starts a probe, so the block that it then sees belongs to that
probe. No case waits on a status that the shell reports itself. Core drops
such a status within about 100 ms.

`boxes`, `changed` and `repainted` in `src/native/terminal.rs` read a capture
by colour. `boxes` finds each box that a capture draws in one colour and
counts the pixels of another colour inside it, which are glyph ink. `changed`
bounds the pixels that differ between two captures. `repainted` lists the
colours that a later capture draws where an earlier one drew a given colour.
A colour matches within 1 per channel. The app draws a selected run of cells
in two shades that differ by 1 in one channel (observed on Mesa software
rendering), so one colour means one colour within that tolerance. The helpers
give device pixels relative to the window, as `drag_between` takes them.

## Retained Python journey reference

These are retained pre-migration drivers, not the native environment default.
Execution requires `--legacy-reproduction`; read-only help remains available.
This reference preserves earlier journey details and limitations for parity work.
Select one route explicitly:

- `--foundation` reproduces retained native product journeys with this launcher and these helpers.
- `--reference` runs the retained Electron fixture.
- `--native-mod-host` uses this shared launcher with the historical native-content working directory and its retained canvas journeys.
- `--native-avatar` runs the original avatar experiment's own historical driver.

Root help lists the choices. Route help lists that driver's options:

```sh
python prove.py --help
python prove.py --foundation --help
python prove.py --reference --help
python -m unittest discover -s tests/native -p test_routes.py
```

The route/path checks do not launch an app, model, Core or desktop-input session.
Compile or inspect input scripts without importing them. The native input script
opens a desktop session when executed. Native journeys still require the actual
candidate binary, a unique session/profile/evidence path and serialized input.

The migrated helper source retains binary/profile/session, process/window and
input-target identity checks. Foundation app cwd is the repository root; legacy
native-content cwd remains experiments/native-content. Binary resolution retains
the existing caller-relative --binary behavior, so use an explicit binary path.
Moving source does not reaccept an old journey or prove the migrated native path.
Keep historical failures and separately gated product behavior in their existing
records. Root coordinates the next actual native verification.

`--foundation --journey feedback-ux` checks the reviewed rename, sidebar/chat,
voice-control placement and Portal-menu changes. `rename-typing` runs only its
rename comparison. Both use the same launcher, pointer and cleanup helpers.
Rename typing sends ordinary keys without Ctrl+A or a per-character delay.
The recorder reuses the actual Mutter capture stream and measured crop, writes
a bounded video, and records its decoded frame count. Its resampled 30 fps video
supports visual review; it does not measure input-to-paint latency. Preserve the
recorded monitor scale and window origin for a matched comparison. A capture on
another scaled monitor is not a pixel-matched result.

Use `--legacy-reproduction --foundation --review --launch --compositor` with the same explicit binary,
session, evidence and desktop environment to leave a review app open. This mode
captures the window and closes its input helper. It retains the app and its
processes, records no passed journey, and marks `reviewOnly` in its receipt.

The `terminal-scrolling` journey covers primary-screen history, alternate-screen
arrow fallback, program mouse reporting and same-program reattachment. It uses
the ordinary compositor input path, or `--isolated-x11 XVFB_PID` for a separately
started, same-user Xvfb display. The isolated adapter verifies the exact Xvfb
process/display and keeps the launcher's candidate input guards. Its measured
terminal rectangle requires the recorded 1450 by 940 viewport. Set
`VOYAGER_SCROLL_ISOLATED_X11=1` only for that isolated route. This path does not
establish physical touchpad behavior or native IME. `VOYAGER_SCROLL_AGENT=1` adds
one real installed-Codex response and captures actual wheel navigation and typing.
Fixture cleanup explicitly ends only its verified dedicated Core after app Quit;
that cleanup is separate from the application's detach policy.

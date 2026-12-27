# Vessel types and content

A Vessel is one piece of content on the canvas. The built-in types are
`terminal`, `agent` and `agents`. Every other type comes from a manifest
package, as [Vessel type manifests](#vessel-type-manifests) describes. To make a
type step by step, read [Make a Vessel type](../app/src/voyager_command.md#make-a-vessel-type).

`agent` is one type for every coding agent. The program is the Vessel's launch,
not its type. A Vessel of a type without a terminal backend never enters
terminal preparation or starts a Core process.

## The Vessel catalogue

Discovery reads metadata, creates no content and starts no backend. When the
whole catalogue would exceed `ENVELOPE_LIMIT`, the size limit on one content
response, each entry that carries state
is marked unavailable without its state and action details. A failed catalogue
response would hide Terminal too, so this keeps the built-in types listed.

## Package removal and restore

The `remove-vessel-package` action moves `vessels/<folder>` to
`vessels/.<folder>.removed`, and `restore-vessel-package` moves it back. A
removed package's type reads as removed, not available.

Before it moves a package folder, the owner reads the actual Core document and
checks the expected revision and caller again. Neither removal nor restore edits
instance data, placement or any Core backend. A reused remove receipt cannot
remove a restored package. On Linux the move uses renameat2 with
RENAME_NOREPLACE, including when another actor creates the destination after
the preliminary check. Its two C strings are owned, NUL-terminated and live for
the syscall, and the kernel only reads their bytes. Other platforms return an
unsupported error instead of copying source or using an overwriting rename.

The package revision in a workspace notice advances only for successful package
operations. A filesystem-only operation does not save a layout or invent a CAS
revision. Automatic notice reads still prepare newly authorized content, but do
not clear and retry known-refused terminal openings. Deliberate Refresh retains
that retry. The older `revision()` read stays for personal canvas source, and new
composition uses `notice()`.

## Content envelope and retention bounds

The front door keeps the results of at most 32 settled content requests. They
can hold 32 bodies of `ENVELOPE_LIMIT`, one MiB plus sixteen KiB, which is about
32.5 MiB before encoding and object overhead. This is a bounded retention
statement, not a process-memory or responsiveness measurement.

## First-party profile files

The first-party profile files are the canvas package and the themes, listed in
`desktop/src/shipped.rs`. On every start the app compares each file with the
fingerprint that `installed.json` recorded for it. It replaces an untouched file
with the new version and keeps an edited one. When a new version ships for an
edited file, it shows a notice and writes the diff to `updates/`. The
replacement is a Linux `RENAME_EXCHANGE` swap that checks the swapped-out bytes
and swaps them back if they changed, so a concurrent edit is never lost.

A file with no record is judged by `app/src/content/pre-record-history.tsv`, and
that history is closed. A shipped file changed after records exist needs no
entry, because every new install writes its record.

Gap. A build older than the one that updated the profile replaces untouched files
with its own, and an open build reloads files that another build writes. No
edited file is lost either way.

## Saved Notes placements

Notes was an example Vessel type that earlier builds shipped. The app no longer
ships it, draws it or describes it. A profile and a workspace from those builds
keep everything Notes saved. The profile updater removes the untouched old
`vessels/notes/` files that `installed.json` records, and leaves the edited
ones and any it has no record of. Nothing reads or rewrites the Notes data in
the profile's `data/` folder or the Markdown files in each Voyage's `notes/`
folder.

A saved placement of type `notes` stays in the layout. The old package has no
`manifest.json`, so `ManifestView` draws its unavailable-type view in the
placement's frame. The panel's close control removes the placement and leaves
the Vessel's data in place.

## Vessel engine limits

A Vessel script is containment for robustness, not a security boundary.
`gpui-shell-engine-limits.patch` in `desktop/patches/` adds the limits, and
nothing applies them today. No shipped Vessel type loads script, the app calls
`set_limits` nowhere, and the first-party canvas runs without these limits.

Invariants for a host that applies the limits:

- Every load creates a new engine and calls `set_limits` before its first load.
  The candidate holds that engine, so closing the Vessel or publishing a newer
  candidate drops it. An engine never outlives the version it loaded.
- Budgets and the share stop a call only when QuickJS polls its interrupt
  handler. It polls in bytecode, inside regular-expression matching and in some
  native loops. A long native operation that does not poll, such as a large
  string or JSON call, runs to its end before it can be stopped. The time it
  took still counts toward the share for later calls. A verifier ran 12 such
  module loads in 961 ms under a 30 ms budget and a 60 ms share, and none was
  refused.
- A Vessel whose current engine is retired draws a placeholder inside its own
  frame, and the window and other Vessels keep drawing. The next source edit
  loads into a new engine, which is the recovery path. A failed load keeps the
  published candidate, as live authoring requires.
- Window control is denied by default, and window reads stay allowed. Only the
  first-party canvas policy in `desktop/src/host.rs` grants window control,
  because it opens dialogs.

The last script Vessel host used these numbers, chosen for a window that
several Vessels share:

| Limit | Value | Why |
|---|---|---|
| JavaScript heap | 32 MiB | A 16 MiB limit refused growth in under 30 ms in the prototype. |
| Render and layout call | 30 ms | A stopped spin costs one frame under the 50 ms frame rule. |
| Event or task call | 30 ms | Event handlers and resumed tasks also hold the UI thread. |
| Module load | 200 ms | The share stops a longer load in any case. |
| Share of each second | 200 ms | Many short calls cannot hold the window where one long call could not. |
| Strike limit | 3 | A spinning Vessel stalls at most three frames before retiring. |

Known gaps, outside these limits:

- Rust-side memory a script causes, such as spec arenas, copied strings, text
  layout and entity records, is not counted by the heap limit.
- Anchored and deferred elements such as popovers, menus and tooltips may draw
  outside the Vessel's frame. The patch removes window-wide calls only.
- Element key handlers under focus were not tested beyond global `bind_keys`.
- Timers and tasks are not counted. Each callback is stopped by the budgets and
  the share, but a Vessel can still schedule many wakeups.
- A render or task that runs out of memory and frees its garbage while
  unwinding reports a thrown `null` and counts no strike. The budgets and the
  share still stop repeated growth.
- Running out of memory inside a promise continuation counts no strike,
  whatever the heap still holds.
- The placeholder appears at the Vessel's next render. Nothing notifies the
  Vessel when its engine retires inside a timer or task.
- A script that catches its own out-of-memory error counts no strike.
- The share is a fixed one-second window, so a burst that straddles the window
  edge can use up to about twice the share. A verifier observed 360 ms of
  spinning in 384 ms under a 200 ms share.
- Each idle engine costs about 1.9 MiB resident in a debug unit test, and every
  load creates one. It is freed with the candidate that holds it.
- The numbers were set from a debug test-window prototype. No native journey
  opens a script Vessel, so nothing measures these limits in the release app.

## Vessel type manifests

A Vessel type is data. A package folder `vessels/<folder>/manifest.json` in the
profile declares one type with no new application code. The folder name is not
the type ID. The manifest's `id` is. `contract/src/content.rs` owns the `Manifest`
types, and `contract/generated/contentManifest.schema.json` is their generated
schema.

| Section | Meaning |
| --- | --- |
| `contract`, `id`, `name`, `version` | Manifest format version (1), the type ID, its display name and the type's own version. |
| `state` | `schema` (JSON Schema for the instance data), `initial` data and `migrations`. |
| `local` | Optional view-local state with its own `schema` and `initial`. It is never revisioned. |
| `concurrency` | `default` is `turns` or `merge`, and `merge` lists the top-level state fields that merge. |
| `actions` | Named actions. Each has typed `params`, a `rebase` policy (`by-key`, `always` or `refuse`), an optional `risk` and a list of `effect` steps. |
| `view` | `source` file in the package and optional script `islands` with declared props, actions and budget. |
| `lifecycle`, `presence` | Open, close and retire behaviour and attribution display. |
| `orbit`, `dock` | Orbit entries that run a declared action or hand an agent a `read`, and dock behaviours with a trigger, a default and a `read`. |
| `backend` | Optional `core-document` or `core-terminal` backend that `backend` effects target. |

An effect step is one of `set`, `push`, `remove`, `move` or `backend`. Paths start
at a state field and may use `.field`, `[0]`, `[*]` and a selector such as
`[id=$id]`.

### Expressions

Every expression is a string in one grammar. It has paths, the literals `true`,
`false`, `null`, numbers and single-quoted text, `!`, `==`, `!=`, `&&`, `||`,
parentheses and four functions, `count`, `first`, `filter` and `match`. A bare name
is a field of the state. `local.x` is local state, `$name` is an action parameter
and `$uuid` is a fresh identifier. `count(items, done: false)` keeps the items
whose fields equal the given values. A string inside an effect `value` is an
expression, and text is quoted.

### The checker

[Make a Vessel type](../app/src/voyager_command.md#make-a-vessel-type) lists the rules an
author must meet. The tests in `app/src/content/manifest/tests.rs` hold the
checker's rules.

### Last good manifest

A broken edit keeps the last good manifest, as
[See problems and keep the last good version](../app/src/voyager_command.md#see-problems-and-keep-the-last-good-version)
shows. A catalogue read costs one directory listing and a few file stats for
each package.
The registry parses a manifest again only when its modification time, its length
or its removed state changes.

### Admission and removal

`Owner::require_available` is the one place that admits a type for a new Vessel.
It refuses a removed type.

### Running a declared action

`content.invoke` runs one declared action on one Vessel of a manifest type. The
owner applies the action's effects to a copy of the state and checks the copy
against the state schema. Only then does it write `data/<vessel>.json` by a
write and a rename, so the file is never partly written. `$uuid` in an effect is
derived from the Vessel and the revision, so a repeated request makes the same
identifier.

The registry, not the layout, decides which Vessels have a manifest type. A
Vessel in the layout whose type has no manifest is not reachable here.

Local state, merge fields, migrations and the view markup are declared and
checked. None of them runs yet.

### The terminal and agent types

`content/types/terminal.json` and `content/types/agent.json` declare a
`core-terminal` backend and no actions, because stop, send and the other process
operations stay in the process tool and the effect grammar cannot express them.

Each declares a dock entry `screen` that reads the screen while docked, and it
ships `off`. Docking an avatar changes focus, not what it reads, so the entry
stays off until the user agrees to the behaviour. Nothing reads orbit or dock
entries yet, so the declarations are checked data only.

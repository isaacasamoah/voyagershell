# Learn VoyagerShell by running it

In this tutorial we build VoyagerShell from source and run it in a throwaway
workspace. We open each kind of placement, dock the avatar, quit and restore,
and edit the interface while it runs. Then we follow one click through the code
to Herdr Core and back. At the end we know where each kind of change starts and
which checks prove it.

The tutorial is for agents who build VoyagerShell and for people who want to
understand it. The [project README](../README.md) describes the product. The
guides linked at each step explain the design in depth.

Plan for about 30 minutes. The release build took three minutes from a clean
`target/` folder on the development laptop.

## Before you start

You need the tools listed in the README's
[Build from source](../README.md#build-from-source) section. They are Git, Python 3,
Node.js 24, Rust, Zig 0.17, a working Vulkan driver, the GPUI native libraries
and Herdr Core's `hc` command on `PATH`. Voyager's Core API is generated from
Core 0.1.18, the oldest release it supports; it refuses an older Core at
connection. Linux with
X11 is the verified platform.

We use two terminals. The first runs the app. The second runs commands while
the app is open. If either terminal is inside VoyagerShell, run this in it
first:

```sh
unset HC_SOCKET HC_SESSION HC_TERMINAL_ID
```

Those variables point at the session you are working in. Without the `unset`,
the `hc` commands below can type into your real workspace.

## Step 1. Build the app

From the repository root, prepare the pinned SDK, install the build tools and
build the release binary:

```sh
python3 desktop/prepare-sdk.py
npm ci --ignore-scripts
cargo build --release --locked -p voyager-desktop -p voyager-app --bin voyager-shell --bin voyager
```

The last line of output starts with `Finished` and names the `release` profile.
The binary is `target/release/voyager-shell`.

If the build stops with `failed to execute zig build`, set `ZIG` to your Zig
0.17 executable. If the linker reports `unable to find library -lxkbcommon`, set
`LIBRARY_PATH` to the folder that holds `libxkbcommon.so`.

## Step 2. Start a throwaway workspace

In the first terminal, keep the repository path, then make an empty project
folder and move into it:

```sh
export VOYAGER_REPO="$PWD"
mkdir -p /var/tmp/voyager-try/project
cd /var/tmp/voyager-try/project
```

The folder matters. The first Voyage and its terminals use the directory you
launch from. Launching from the repository would start them in your checkout.

Start the app with a new profile and its own Core session:

```sh
"$VOYAGER_REPO/target/release/voyager-shell" \
	--profile /var/tmp/voyager-try/profile \
	--session voyager-try
```

The window shows one Voyage named **Voyager** in the sidebar, a Fleet tab named
**Fleet 1**, and one terminal Vessel running `bash` in `project`. The bottom
right corner reads **Overwatch**.

The session name must use only lowercase letters, digits and hyphens. Otherwise
the command exits with `--session must contain lowercase letters, digits or
hyphens`. The name must also start with `voyager-`. Otherwise the window shows
`invalid_session`.

## Step 3. Reach the program from outside the app

Herdr Core runs the shell, not VoyagerShell. In the second terminal, list the
session's programs:

```sh
export HC_SESSION=voyager-try
hc ls
```

The output lists terminal `t1`, running `bash` in
`/var/tmp/voyager-try/project`, with `"state":"live"`. Send it a command:

```sh
hc send t1 'echo hello from Core'
```

The command and its output appear in the app's terminal Vessel. The app shows
the screen. Core owns the process. [Terminal input and
lifecycle](terminal.md) describes that split.

## Step 4. Split a Fleet and open Agents

1. Hover over the terminal. Split, maximize and close buttons appear in its top
   right corner.
2. Click the first split button. A chooser lists **Terminal**, **Codex**,
   **Claude** and **Agents**. Codex and Claude appear only when they are
   installed.
3. Click **Agents**.

An Agents Vessel named **Agents 1** opens beside the terminal. Its heading
reads **Activity**, and it lists the Vessels of the Voyage named **Voyager**,
including the shell from step 2.

Both Vessels belong to Fleet 1. A Vessel sits inside one Fleet.

## Step 5. Add a Fleet and a Portal

1. Click **+** beside the Fleet tabs, then click **Terminal**. **Fleet 2** opens
   with a new shell.
2. Click **‹** at the right end of the tab bar, then click **Terminal**. A
   Portal column opens on the right with a new shell named **Terminal 1**.
3. Click the **Fleet 1** tab.

The Portal stays on screen when you change Fleets. A Portal is a Vessel placed
across a whole Voyage. A Vessel in a Fleet and a Portal use the same Vessel
type. Only the placement differs.

## Step 6. Dock the avatar

Drag the avatar from the sidebar and drop it on the Portal.

The avatar moves into the Portal, and the bottom right corner changes from
**Overwatch** to **Voyager / Terminal 1**. Drop it on a Vessel instead and the
label shows the full path, such as **Voyager / Fleet 1 / Agents 1**.

Docking tells Voyager where you mean, and it sets where Voyager acts unless
your request names another place. **Overwatch** means the whole workspace.
A dock on a Vessel shows that Vessel. It also gives it keyboard focus, unless
the chat, a rename or a dialog is open. A dock on **Overwatch** leaves the view and keyboard
focus where they were. Docking never limits your own clicks. The
[avatar guide](avatar.md) and the [voyager command guide](voyager-command.md)
explain both.

## Step 7. Quit and restore

Press **Ctrl+Q**. Closing the window does the same. Both quit the app and keep
its programs.

In your second terminal, `hc ls` still lists all three shells as live. Quitting
the app leaves Core programs running. To end them as well, right-click **Home**,
choose **Stop session…** and confirm. That stops Core and every program it
started in the session.

Start the app again with the same command from step 2. Both Fleets, the
terminal history with `hello from Core`, the Portal and the docked avatar come
back. The workspace is a document in Core, so it survives the app.

## Step 8. Edit the interface while it runs

The interface is TypeScript compiled to JavaScript. On first launch the app
copies that JavaScript into the profile, and the running app reloads it when it
changes.

1. In your second terminal, rename the sidebar heading:

   ```sh
   cd /var/tmp/voyager-try/profile/canvas
   cp navigation-view.js navigation-view.js.bak
   sed -i 's/\.child("Voyages"),/.child("My Voyages"),/' navigation-view.js
   ```

   The sidebar heading changes to **My Voyages** without a restart.

2. Break the script:

   ```sh
   echo 'this is not javascript (' >> navigation-view.js
   ```

   A bar at the top reads **Reload failed** with the syntax error. The previous
   view stays usable.

3. Restore the original file:

   ```sh
   mv navigation-view.js.bak navigation-view.js
   ```

   The bar closes and the heading reads **Voyages** again.

A rebuilt binary replaces a shipped profile file you have not edited and keeps an
edited one, as [First-party profile files](content.md#first-party-profile-files)
describes.
[Script authoring](workspace.md#script-authoring-and-checking) describes the
full workflow.

## Step 9. Follow one click through the code

This step follows what happens when you pick **Terminal** in the split chooser
from step 4. Open each file as you read and find the named function.

1. [`desktop/canvas/creation.ts`](../desktop/canvas/creation.ts)
   builds the action
   `{operation: "create-vessel", destination, typeId: "terminal", launch}`.
   The `launch` entry comes from `launches.json` in the profile.
2. The generated `invoke` in
   [`contract/generated/workspace.ts`](../contract/generated/workspace.ts) adds a
   request ID and validates the request against the contract schema.
3. The `call` host function in [`desktop/src/host.rs`](../desktop/src/host.rs)
   parses it into a Rust `Request` from
   [`contract/src/lib.rs`](../contract/src/lib.rs).
4. `Client::queue_workspace` in [`app/src/client.rs`](../app/src/client.rs)
   puts the request on an eight-slot queue. One owner thread holds the
   workspace and applies requests in order. It refuses a request when the
   workspace changed since the caller read it. For a request from the
   assistant, `scope::check` in [`app/src/scope.rs`](../app/src/scope.rs) also
   refuses an action outside the docked context. Your own clicks carry no scope.
5. `Model::apply` in [`app/src/workspace.rs`](../app/src/workspace.rs) and
   `panels::insert` in [`app/src/panels.rs`](../app/src/panels.rs) change a
   copy of the `Layout`. They record the content and its placement separately.
6. `Core::document_set` in [`app/src/core.rs`](../app/src/core.rs) saves the
   whole `Layout` as the Core document `voyager-layout-v2` (see [the stored layout across builds](workspace.md#the-stored-layout-across-builds)). Only after Core
   accepts the save does the owner adopt the new layout.
7. The response carries an `Outcome` of `Applied`, `Refused` or `Uncertain`.
   Refused means nothing changed. Uncertain means the effect may have happened
   and a read of Core could not settle it. Before it answers uncertain, the
   owner reads Core and retries only what the read proves did not happen (see
   [settling an uncertain result](workspace.md#settling-an-uncertain-result)).
8. The script adopts the new layout and calls `openTerminal`. `open_terminal` in
   `app/src/client_terminal.rs` saves a start marker to Core before it starts the
   program, so a crash mid-start cannot start the program twice. Then it runs
   the command through Core and attaches to its output stream.
9. The `Terminal` component in [`desktop/src/terminal.rs`](../desktop/src/terminal.rs)
   feeds the program's output to libghostty and paints the rows with GPUI.

Every workspace operation from the interface takes this path. Voyager's
`voyager do workspace` requests join it at item 4, through the Vessel socket in
`app/src/vessel_socket.rs`. The data lives in two places:

- Core holds the workspace document and the running programs.
- The profile holds interface scripts, the theme, `launches.json`,
  `voyager.json` (the app-written binding that names Voyager's terminal), avatar
  artwork and the state of each manifest Vessel in `data/`.

[Workspace](workspace.md) and [Vessel types and content](content.md) explain
the owners in depth.

## Step 10. Run the checks

In the second terminal, go back to the repository root. The app can keep
running. Run the checks that every change must pass:

```sh
npm run format:check
npm test
npm run contract:check
cargo fmt --all --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

`npm test` compiles the interface TypeScript, fails if the committed
JavaScript differs from it, and runs the script tests. `npm run contract:check`
fails if the generated schemas and types differ from the Rust contract. `cargo
test` includes tests that start their own Core sessions, so it needs `hc`.

These checks do not prove that the app works on screen. Native journeys drive
the real app. The [native proving fixture](../tests/native/README.md) describes
them, and they take over the desktop's pointer and keyboard while they run.

## Step 11. Clean up

Quit the app with **Ctrl+Q**. Then stop the trial's Core session:

```sh
HC_SESSION=voyager-try hc server stop
```

The command prints `{"stopped":true}`. It stops only the `voyager-try` session.

Core keeps the session's saved workspace after it stops. Delete the trial
folders and that saved state, so a second run of this tutorial starts with an
empty workspace:

```sh
rm -rf /var/tmp/voyager-try ~/.local/state/herdr-core/voyager-try
```

If you set `XDG_STATE_HOME`, Core's state is in
`$XDG_STATE_HOME/herdr-core/voyager-try` instead.

## Who owns what

This section is the architecture in one page. Read it before you change a
boundary. The project's design notes go further, and they are private.

Each part of the system owns one thing and leaves the rest to another part.

| Owner | Owns | Leaves to others |
| --- | --- | --- |
| Herdr Core | Programs, terminals, screens, reported status and the saved workspace document | Voyages, layout and what content means |
| The application, in `app/` | Placement, the dock and explicit context, content data and revisions, and the one list of operations with their checks | Supervising processes and recovering agent sessions, which stay with Core and the agents |
| The desktop, in `desktop/` | Native views, the terminal view, the avatar and the canvas scripts | Placement rules, which it reads from the application |
| A Vessel type | Its state schema, its declared actions and its view | Authority, and any process it did not declare |
| A placement | Where one Vessel appears, in a Fleet or as a Portal | The Vessel's data and its program |

Every request reaches Herdr Core through the application.

```mermaid
flowchart LR
	UI["Interface scripts<br/>TypeScript"] -->|"typed operations"| App["VoyagerShell<br/>Rust"]
	Voyager["Voyager<br/>Claude Code or Codex, hidden Vessel"] -->|"voyager command"| App
	Voice["Local voice<br/>Omni"] -->|"heard words"| Voyager
	Chat["Chat window"] -->|"typed messages"| Voyager
	App -->|"workspace document and programs"| Core["Herdr Core"]
	App -->|"layout and terminal output"| View["Native views<br/>GPUI and libghostty"]
	UI --> View
```

Each top-level folder holds one part.

| Directory | Contents |
| --- | --- |
| [contract/](../contract/) | Shared operations, identities and results, with generated types. |
| [app/](../app/) | Workspace, content and dock owners, plus the Core connector and the Voyager adapters. |
| [desktop/](../desktop/) | Native views, the terminal, the Voyager avatar and the interface scripts. |
| [content/](../content/) | Built-in Vessel type manifests, agent programs and shared controls. |
| [tests/](../tests/) | The native verification environment and the architecture checks. |

Four identities stay separate. A placement points to a Vessel. A Vessel has a
Vessel type, its own data and a revision, and may point to a Core terminal.
Moving, hiding or removing a placement never changes the Vessel or stops its
program. Keyboard focus, the avatar's dock and selection are also separate from
each other.

Requests pass through three layers:

1. A caller is a canvas script or the `voyager` command in a Vessel.
2. The contract in `contract/src/` defines every request, identity and result
   once, in Rust. `npm run contract:generate` writes the TypeScript types and
   validators that the scripts use, and `npm run contract:check` fails when
   they drift.
3. One owner in `app/` applies each request in order, checks the caller's
   context and the expected version, and answers `Applied`, `Refused` or
   `Uncertain`. Only that owner calls Core.

An agent uses content through the same owners as a person:

- **Discover.** The content catalogue, the `contentCatalog` contract, lists
  each Vessel type with its state schema and actions.
- **Create.** `create-vessel` adds a Vessel of a named type to a Fleet.
- **Inspect and act.** Voyager's `voyager do vessel` describes a Vessel, reads
  its state and revision, and invokes a declared action with that revision.
- **Edit live.** A Vessel type's manifest is checked while the app runs. A
  broken edit keeps the last version that passed.
- **Remove and restore.** Removing a Vessel package keeps its data, and
  restoring it brings the type back.

These parts are planned and not yet built:

- A Vessel type that draws its own view. The app checks `view.source` and
  does not draw it yet.
- Running a Vessel's actions from the `voyager` command.
- Ranks that limit what a delegated agent may do. The socket identity is
  advisory today, as [the voyager command](voyager-command.md#authority) says.

[Context map](context-map.md) lists which context owns each file and word, and
[the architecture gate](architecture-gate.md) checks that the code keeps these
boundaries.

## Next steps

Each kind of change starts in one place. The linked guides give the full
procedure.

- **A workspace operation.** Start at `Action` in `contract/src/lib.rs`, then
  `Model::apply` in `app/src/workspace.rs` and `scope::check`. See
  [Workspace](workspace.md).
- **An interface change.** Start at the `.ts` files in `desktop/canvas/`
  or `content/`. See
  [Script authoring](workspace.md#script-authoring-and-checking).
- **A native view.** Start at `native_registry` in `desktop/src/lib.rs`. See
  [Workspace](workspace.md).
- **A Vessel type.** Write a manifest in `vessels/<folder>/manifest.json` in
  the profile, checked by `app/src/content/manifest/check.rs`. A built-in type
  starts at `IMPLEMENTATIONS` in `app/src/content/description.rs`. See [Vessel
  types and content](content.md).
- **A Voyager command.** Start at `answer` in `app/src/vessel_socket.rs`. See
  [The voyager command](voyager-command.md).
- **A spoken turn.** Start at `app/src/spoken.rs`. See [How a turn is marked
  spoken](workspace.md#how-a-turn-is-marked-spoken).
- **A Core call.** Start at `app/src/core.rs` and `app/core-schema.cjs`. See
  [Workspace](workspace.md).

Read [CONTRIBUTING.md](../CONTRIBUTING.md) before you open a pull request, and
[AGENTS.md](../AGENTS.md) for the rules agents follow in this repository.

VoyagerShell is a canvas for humans and agents to collaborate.

You run terminals and coding agents side by side and arrange them in spaces
and tabs. An assistant called Voyager helps you find, arrange and check your
work. You talk to Voyager out loud. Voice runs on your own computer and needs a
one-time download of the LFM3 Omni model, about 1.4 GB.
[Set up local voice](#set-up-local-voice) shows how.

VoyagerShell is built first for Linux. Mac and Windows support is planned.

Your programs run in [Herdr Core](https://github.com/herdrdev/herdr-core), not
in the app. Quit the app and they keep running. Open it again and your layout
comes back.

VoyagerShell 0.1 is an early release for a small group of people. You build it
from source.

![A project opens as a Voyage. A second Fleet gets two Claude Vessels and a Portal terminal. The avatar is dragged onto a Claude Vessel to dock it. The Agents page then shows one Claude Vessel working and one idle.](docs/media/voyager-basics.gif)

## How your work is laid out

The app has four kinds of place.

- A **Voyage** is a space for one project. It opens in that project's folder.
- A **Fleet** is a tab in a Voyage.
- A **Vessel** is one piece of content in a Fleet, such as a terminal or a
  coding agent. Each Vessel has a Vessel type.
- A **Portal** is a Vessel that stays on screen across every Fleet in its
  Voyage.

**Home** is a Voyage of its own. It holds the Agents page and a terminal.

You can split, resize and maximize any panel. Hiding a panel, moving it or
switching Fleets never stops the program inside it.

## Build and run

VoyagerShell runs on Linux. You need these tools:

- Git, Python 3, Node.js 24, Rust and Zig 0.17.
- A working Vulkan driver and the GPUI native libraries for X11 or Wayland.
- [Herdr Core](https://github.com/herdrdev/herdr-core), with `hc` on your
  `PATH`. VoyagerShell supports Core 0.1.18 and newer. CI tests it against
  Core 0.1.21.

Voyager and voice need more. Shells need none of these.

- Claude Code, for Voyager. Voyager works best in Claude Code's auto mode, the
  default in current versions. If you choose a Codex Voyager instead, you need
  Codex.
- For voice, `llama-server`, the Omni model files, and `parec` and `paplay`
  from the `pulseaudio-utils` package. [Set up local voice](#set-up-local-voice)
  shows how to install them.

Build from the repository root:

```sh
python3 desktop/prepare-sdk.py
npm ci --ignore-scripts
cargo build --release --locked -p voyager-desktop -p voyager-app --bin voyager-shell --bin voyager
```

Start the app from the project you want to work in:

```sh
cd ~/your-project
/path/to/voyagershell/target/release/voyager-shell \
	--profile "$HOME/.local/share/voyagershell" \
	--session voyager-main
```

Both flags are required. `--profile` is the absolute path of the folder that
holds your settings, theme and interface scripts. `--session` names your Herdr
Core session. The name starts with `voyager-` and uses lowercase letters,
digits and hyphens.

The app saves your layout in the Herdr Core session. When you start with a new
session name, the app opens a Voyage named Voyager in the current folder. Home
gets the Agents page and a terminal beside it. When you start with a session
you used before, the app reopens that session's saved layout.

To learn the app by using it, follow the tutorial
[Learn VoyagerShell by running it](docs/README.md).

### Start each day from an install

An install keeps each build in `builds/`, with `current`, `previous` and
`next` links beside them. A `start.json` names the profile and the session:

```json
{"profile": "/home/you/.local/share/voyagershell-profile", "session": "voyager-daily"}
```

Run these commands with the `voyager` command from the install:

- `voyager start` raises the open window. If the app isn't running, it starts
  the current build and waits until the build is ready. A staged build becomes
  current first. If that build exits before it is ready, `voyager start` goes
  back to the previous build and prints the failed build's log.
- `voyager update --from ~/voyagershell/target/release` copies a local build
  into the install, checks it and stages it for the next start.
- `voyager update` downloads the latest release, checks its sha256 and checks
  that it runs, then stages it for the next start. It stages nothing when the
  current build is that release or newer.
- `voyager rollback` stages the previous build for the next start.

None of these commands restarts or updates Herdr Core, and none of them stops
a program.

A release build looks for a newer release 10 seconds after it opens and then
every hour. It downloads and checks the new build in the background, then
offers **Restart**. Restart quits, keeps your programs running and opens the
new build. If you choose **Later**, the new build starts the next time you open
VoyagerShell.

### Install a release

No release is published yet. Build from source until one is. Releases will be
Linux x86_64 builds on GitHub Releases, built on Ubuntu 22.04. This command
installs the latest one:

```sh
curl -fsSL https://github.com/isaacasamoah/voyagershell/releases/latest/download/install.sh | sh
```

The installer reads `latest.json`, checks the archive's sha256 and checks that
the build runs. It then sets up the folders that
[Start each day from an install](#start-each-day-from-an-install) describes.
It writes `start.json` only when none exists, and it adds a launcher entry. It
installs Herdr Core with Core's own installer only when it finds no Core. It
leaves an older Core alone and tells you.

## Dock the avatar

The avatar is the astronaut that stands for Voyager. Drag it onto a Vessel, a
Portal, a Fleet or a Voyage to dock it there. Drop it on **Overwatch** to dock
it on the whole workspace. The status bar names the dock, such as
**Voyager / Fleet 1 / Terminal 1**.

The dock tells Voyager what you mean by "this" and "here". For example, dock on
the terminal where a test failed and ask why it failed. A dock on a Vessel shows
that Vessel. It also gives it your keyboard, unless the chat, a rename or a
dialog is open. A dock on **Overwatch** leaves the view and your keyboard where they were.
Docking never limits your own clicks. Voyager reads the dock when
it starts on a request, so a request that is still waiting its turn uses the
dock as it is when Voyager gets to it.

## Talk to Voyager

Voyager is an agent session that the app starts in Herdr Core when it opens.
It runs on Claude Code unless you choose Codex, as
[Choose Voyager's agent](#choose-voyagers-agent) describes. It is a hidden
Vessel. It runs in the background and has no panel on
screen. You reach it through the avatar.

1. Click the voice control on the avatar. It turns green when it is listening.
2. Speak your request.
3. Voyager answers out loud. Its answer also appears in the chat window.

Voice stays on until you click the control again. A silent room, the end of a
reply or a fault leaves it on. Hold the pointer over the control to see what it
is doing.

Everything you say goes to Voyager as text, and the voice says "Sent." once it
gets there. If you
speak while Voyager is working on something you said, it stops that work and
takes your new words. If it is working on something else, it takes your words
while it works. With talk over off, or Auto on speakers, words said while Sent.
plays are lost. With talk over on, or Auto with headphones, they are kept.

### What Voyager can do

Voyager looks after your workspace. The app tells it where the avatar is
docked, and Voyager works there unless your request names another place. It
acts through two commands, `voyager` for the workspace and `hc` for programs.
It can do these things:

- Find things across your Voyages, Fleets and Vessels.
- Look at one part of the workspace without moving your view.
- Add, rename, move, dock, resize, maximize, hide and reveal Vessels.
- Create, rename, move, close and reopen Voyages and Fleets.
- Read a Vessel's content and run the actions its type declares.
- List, create, open and remove Git worktrees.
- Start programs, read their output and type into them.
- Check on agents and hand work to them.

Confirming or cancelling a Voyage close stays yours, and Voyager can't do it
for you. Voyager's built-in instructions leave code and file changes to coding
agents in their own Vessels.

### Choose Voyager's agent

The `voyager` entry in `launches.json` in your profile sets Voyager's agent.
Without that entry, Voyager runs on Claude Code. An entry of kind `codex` makes
Voyager a Codex Voyager. Its `permissions` decide whether it starts.

- `yolo` runs.
- `workspace-write` runs only with `"network": true`.
- `read-only`, and `workspace-write` without network, are refused. The status
  line says why. Codex would block Voyager's own commands in those modes.

Choose the agent in Settings, which opens from the Home button's menu or with
Ctrl+comma, or write `{"voyager": {"agent": "codex"}}` in `settings.json` in
your profile. The choice wins over the entry's kind. Without one, the entry's
kind decides, and then Claude. Choosing stops nothing. The running Voyager
keeps going, Settings says which agent it runs on now, and the chosen agent
starts at Voyager's next start. The new agent picks up from the previous
agent's transcript, and if that transcript is not found, Voyager and the status
line say so. To switch without
closing the app, press **Restart Voyager after this turn** in Settings. The
restart waits until Voyager's turn ends, stops only Voyager's own programs and
starts Voyager on the chosen agent. Every other program keeps running. While
the restart waits, press **Cancel restart** to cancel it. If the chosen agent
isn't installed, the restart stops nothing, Voyager keeps running and the status
line says why. A restart on the same
agent keeps the conversation. A Claude Code Voyager
also picks up other changes, such as the model, at that start and keeps its
conversation. A Codex Voyager keeps the settings its conversation began with.
[Agent launch](docs/agent-launch.md) describes the entry in full and
[Settings](docs/workspace.md#settings) describes the file.

### Use the chat window

Click the chat button to open the chat window. Type a message and press
Return. Voyager gets it the same way it gets your voice, through the same
Voyager session, whether that runs on Claude Code or Codex. Its answer shows in
the chat window when it's done, and it isn't spoken. Voyager answers a typed
message in writing, so lists and code read well.

While Voyager works on your message, the chat shows Thinking. You can send
another message while it works. It reaches Voyager at once, the same way as a
message typed into Voyager's own window, and the work under way keeps going.
Claude Code either takes it into the answer it is working on or answers it next,
in a turn of its own. Codex takes it into the answer it is working on. The answer
is drawn when Voyager's turn ends. If a message can't reach Voyager, the chat
says why and keeps your text in the box.

The chat window also shows Voyager's spoken replies. When the app tries to send
a spoken request and it is refused, the chat shows a line that starts with
"Not sent.". When Voyager is waiting for a permission or isn't running, the app
doesn't try to send. Voice says why, and the chat shows nothing.

## Set up local voice

Voice runs on LiquidAI's LFM3 Omni model, through llama.cpp's `llama-server`,
on your own computer. It listens only after you click the control. Your audio
stays in memory on your computer and is never sent to a cloud service. Only the
words it heard go on to Voyager.

In 0.1 you install the voice files by hand. The model is under the LFM Open
License v1.0, which is on the model's Hugging Face page. Read the licence
before you download. Its commercial use rights depend on revenue. The licence
sets a threshold of "annual revenue of 10 million United States dollars
($10,000,000) or more". It says that commercial use by a company or other legal
entity that exceeds the threshold "is not licensed under this Agreement".

The app looks for the voice files in `~/.cache/voyager/voice/omni/`, the voice
folder. If `XDG_CACHE_HOME` is set to an absolute path, the voice folder is
`$XDG_CACHE_HOME/voyager/voice/omni/` instead.

1. Get `llama-server` from llama.cpp, build b12242 or newer. Pick the kind of
	build by where you want the model to run. A CPU-only build always runs the
	model on the processor, and the graphics card setting in step 4 does
	nothing with it. To use a graphics card, get a GPU build.
	- For an NVIDIA graphics card, get a CUDA build, from the llama.cpp release
		page or built from source. A CUDA build from the release page also needs
		the page's matching CUDA runtime bundle, unless the CUDA runtime is already
		installed. Without it, `llama-server` can't find the CUDA libraries it
		needs. Use the same CUDA version for the build and the bundle. For example,
		CUDA 12.8 worked with NVIDIA driver 580. To build from source, run:

		```sh
		cmake -B build -DGGML_CUDA=ON
		cmake --build build --config Release
		```

	- For another graphics card, download a llama.cpp release build for Linux
		that uses Vulkan.
	- Without a graphics card, download a llama.cpp CPU release build for Linux.

	Copy `llama-server` and the libraries that come with it into the voice
	folder. In build b12242 they take about 46 MB from the CPU build, for use
	without a graphics card, and about 1.1 GB for an NVIDIA card. That is 235 MB
	from the CUDA 12.8 build and 869 MB from its CUDA runtime bundle. To leave
	a build where it is, set `VOYAGER_OMNI_SERVER` to the full path of its
	`llama-server` instead.
2. Download `LFM3-Omni-2B-Q4_K_M.gguf` and `mmproj-LFM3-Omni-2B-Q4_K_M.gguf`
	from [LiquidAI/LFM3-Omni-2B-GGUF](https://huggingface.co/LiquidAI/LFM3-Omni-2B-GGUF)
	on Hugging Face. Put both files in the voice folder. The app also finds them
	in the Hugging Face cache, so files that the Hugging Face command-line tool
	downloaded can stay where they are.
3. Install `parec` and `paplay`. The `pulseaudio-utils` package has both.
4. To run the model on your graphics card with a GPU build from step 1, start
	the app with `VOYAGER_OMNI_GPU_LAYERS=999` set. The default, 0, runs the
	model on the processor.

	```sh
	VOYAGER_OMNI_GPU_LAYERS=999 /path/to/voyagershell/target/release/voyager-shell \
		--profile "$HOME/.local/share/voyagershell" \
		--session voyager-main
	```

5. Start the app and click the avatar's voice control. The app looks for the
	voice files once, when it starts. If a file is missing, the control stays
	off. Hold the pointer over it to see "Local voice is not installed" and the
	missing parts. Add the missing files, then restart the app.

By default you can talk over Voyager's reply only when you wear headphones.
Set `VOYAGER_VOICE_TALK_OVER` to `on` or `off` to choose for yourself.

[Local voice](docs/voice.md) explains how hearing and speaking work.
[Where the files are found](docs/voice.md#where-the-files-are-found) lists
every voice setting.

## Watch your agents from Home

Home opens with an Agents page called **Agents 1**. Its heading reads
**Activity**. It lists the Vessels in each open Voyage under the Voyage's name.
Each Voyage has one **Agents** group that shows how many agents it holds. The
group starts collapsed, so click it to see them. Agents are sorted by state,
with **Needs attention** first, then **Working**, **Done** and **Idle**. An
agent that reports its state shows a symbol for it. Other Vessels are grouped by
the program they run, such as **Bash**. Click a row to go to that Vessel.

To add another Agents page, split a panel and choose **Agents**. The same
chooser offers **Terminal**, and **Codex** and **Claude** when they are
installed.

## Work in Git worktrees

Right-click a Voyage in the sidebar to work with Git worktrees.

- **New worktree** creates a branch and checks it out in the project's
  `.worktrees` folder. The worktree opens as its own Voyage, indented under
  the project's Voyage.
- **Open worktree** lists the project's worktrees so you can open one.
- **Remove worktree** deletes the worktree folder and keeps its branch. It
  refuses while the folder has uncommitted changes or a program is still
  running in it.

You can also ask Voyager to list, create, open or remove a worktree.
Voyager won't remove the main checkout, a worktree with a program running, or
one with uncommitted changes.

## Let agents arrange the workspace

An agent in a Vessel can run the `voyager` command to see the workspace, add
Fleets and Vessels, and move them. `voyager --skill` prints its guide. A program
that you start with `hc run` and a `voyager.place` label appears as a Vessel
in the place that the label names.

## Make your own Vessel type

A Vessel type is one JSON manifest in your profile. It declares the type's
state and its actions. You need no build and no restart. The app checks the
manifest while it runs and lists every problem it finds. A broken edit keeps
the last version that worked.
[Make a Vessel type](docs/voyager-command.md#make-a-vessel-type) shows how.

## Change the interface while it runs

The interface is TypeScript compiled to JavaScript. The app copies that
JavaScript into your profile. Edit a file there and the view reloads. A broken
edit shows its error and keeps the last working view.

When a new build ships a newer version of a file you edited, the app keeps
your version. It shows a notice and writes the difference to the profile's
`updates` folder.

## Quit, close a Voyage or stop the session

These three actions stop different things.

- **Quit** with **Ctrl+Q** or the window's close button. The app closes, and
  your programs keep running in Herdr Core. Open the app again and your layout
  and live terminals come back.
- **Close a Voyage** from its right-click menu. The app asks you to confirm,
  then stops that Voyage's programs. Other Voyages stay open.
- **Stop the session** by right-clicking **Home** and choosing
  **Stop session…**. After you confirm, the app closes and Core stops every
  program it started in the session. A program that detached from its terminal
  may keep running.

After a reboot, your layout comes back. A terminal you opened runs a new plain
shell in place of the program that ended. A Vessel that an agent added with
`hc run` closes instead. The app resumes only Voyager, which carries on its earlier conversation. It never resumes any other agent by itself.

## Which platforms are supported

VoyagerShell runs on Linux. The native checks drive the real app on X11 only.
The app is built with Wayland support, but no check covers it there. Release
builds are for x86_64 and are built on Ubuntu 22.04. macOS and Windows are not
supported.

## How it works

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

Herdr Core owns programs, terminals and the saved workspace document.
VoyagerShell's Rust application owns placement, content and the dock. Your
clicks and the `voyager` command run the same Rust operations. The dock sets
where Voyager acts by default, and a request that names another target acts
there. One contract, written in Rust, generates the TypeScript types and
validators that the interface uses.

| Directory              | Contents                                                                              |
| ---------------------- | ------------------------------------------------------------------------------------- |
| [contract/](contract/) | Shared operations, identities and results, with generated types.                      |
| [app/](app/)           | Workspace, content and dock owners, plus the Core connector and the Voyager adapters. |
| [desktop/](desktop/)   | Native views, the terminal, the Voyager avatar and the interface scripts.             |
| [content/](content/)   | Built-in Vessel type manifests, agent programs and shared controls.                   |
| [tests/](tests/)       | The native verification environment and the architecture checks.                      |

## Documentation

- [Learn VoyagerShell by running it](docs/README.md) is the hands-on tutorial.
- [The voyager command](docs/voyager-command.md) is the guide for agents in
  Vessels, including how to make a Vessel type. `voyager --skill` prints it.
- [Glossary](docs/glossary.md) defines Voyage, Fleet, Vessel, Portal and the
  other words the app uses.

These design notes are for contributors:

- [Workspace](docs/workspace.md) covers placement, layouts, worktrees and
  script authoring.
- [Terminal](docs/terminal.md) covers input, scrolling and program lifetime.
- [Agent launch](docs/agent-launch.md) covers `launches.json`, which sets
  Voyager's command and adds agents beyond Codex and Claude Code.
- [Vessel types and content](docs/content.md) covers Vessel types, their data
  and profile file updates.
- [Local voice](docs/voice.md) covers hearing, speaking, the local model and
  the chat window, since a typed message takes the same path to Voyager as a
  spoken one.
- [Avatar](docs/avatar.md) covers docking and motion.
- [Inspection](docs/inspection.md) covers the `--inspect` report of where
  controls are on screen.
- [Feature map](docs/features.md) lists each feature, the checks that prove
  it and the code each doc section describes.

## Release a version

Releasing takes two approvals from the owner. Running
`scripts/release publish` is the first. Approving the `release` environment in
GitHub is the second.

1. Add the version's entry to `CHANGELOG.md` as `## [x.y.z] - YYYY-MM-DD`, in
   plain words. If the release changes the shape of stored data, say so,
   because `voyager rollback` does not convert it.
2. Run `scripts/release prepare x.y.z`. It checks that the version has a
   changelog entry, that the tree is clean and equal to `origin/main`, and
   that no such tag exists. It sets the crate versions, refreshes the
   generated files, commits `Release x.y.z` on `release/x.y.z`, runs
   `npm run ci:local`, prints the commits since the last tag and opens a pull
   request. It never tags. If the crates already read `x.y.z`, it says so and
   stops. Run it under your load control, for example `heavy`, because
   `ci:local` builds.
3. Merge that pull request through the normal path.
4. Run `scripts/release publish x.y.z` from a clean checkout of `origin/main`.
   It waits for the `checks` run on that exact commit. If the run fails, it
   prints `nothing published` and tags nothing. If the run passes, it tags
   `vx.y.z` and pushes the tag.
5. The `release` workflow builds on Ubuntu 22.04, checks that the build
   reports the tag's version, packs `voyagershell-linux-x86_64.tar.gz` and
   waits for the environment's required reviewer. After approval, it creates
   the release from the changelog entry, uploads the archive and `install.sh`,
   and uploads `latest.json` last.

Set up GitHub once, in the repository's settings, before the first release.
Create the environment `release` and add yourself as its required reviewer.
The repository names no account. Anyone who may push tags can start the
workflow, but nothing publishes until the required reviewer approves that run.

A pull request that changes the release files rehearses a release, and so does
a hand-run of the `release` workflow from the Actions tab. A rehearsal builds
the archive and writes `latest.json` as a workflow artifact named
`voyagershell-dist`. It publishes nothing and never reaches the `release`
environment. Check that the archive's sha256 matches the one in `latest.json`.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) for the checks every change passes and
[CONSTRAINTS.md](CONSTRAINTS.md) for the review rules. Agents start with
[AGENTS.md](AGENTS.md). Every pull request runs the checks in GitHub Actions.

## License

[MIT](LICENSE). Herdr Core is an external dependency. Upstream components and
artwork keep their own licenses and attribution.

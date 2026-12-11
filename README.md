VoyagerShell is a canvas for humans and agents to collaborate.

You run terminals and coding agents side by side and arrange them in spaces
and tabs. An assistant called Voyager helps you find, arrange and check your
work, and you can talk to it out loud. Your programs run in
[Herdr Core](https://github.com/herdrdev/herdr-core), not in the app. Quit the
app and they keep running. Open it again and your layout comes back.

VoyagerShell 0.1 is an early release for a small group of people. It's built
for Linux first. Mac and Windows support is planned.

![A project opens as a Voyage. A second Fleet gets two Claude Vessels and a Portal terminal. The avatar is dragged onto a Claude Vessel to dock it. The Agents page then shows one Claude Vessel working and one idle.](docs/media/voyager-basics.gif)

## Install

```sh
curl -fsSL https://github.com/isaacasamoah/voyagershell/releases/latest/download/install.sh | sh
```

You need:

- Linux on x86_64. Releases are built on Ubuntu 22.04.
- A working Vulkan driver.
- Claude Code, for Voyager. Voyager works best in Claude Code's auto mode, the
  default in current versions. If you
  [choose a Codex Voyager](docs/workspace.md#settings) instead, you need Codex.
  Shells need neither.

The installer checks the download's sha256 and checks that the build runs. It
puts the build in `~/.local/share/voyagershell`, links the `voyager` command
into `~/.local/bin` and adds VoyagerShell to your apps. If it finds no Herdr
Core, it installs Core with Core's own installer. It leaves an older Core alone
and tells you. It doesn't set up Claude Code, Codex or voice.

Open VoyagerShell from your apps, or run `voyager start`.

A release build checks for a newer release 10 seconds after it opens and then
every hour. When one is ready, it offers **Restart**, and your programs keep running
through it. `voyager update` stages the latest release for the next start, and
`voyager rollback` stages the previous build.
[Install and daily start](docs/workspace.md#install-and-daily-start) describes
how the install keeps its builds.

Voice is optional and needs a one-time setup, which
[Set up local voice](#set-up-local-voice) describes.

## First steps

The app has four kinds of place.

- A **Voyage** is a space for one project. It opens in that project's folder.
- A **Fleet** is a tab in a Voyage.
- A **Vessel** is one piece of content in a Fleet, such as a terminal or a
  coding agent.
- A **Portal** is a Vessel that stays on screen across every Fleet in its
  Voyage.

**Home** is a Voyage of its own. Its Agents page lists your agents and shows
which ones are working and which need you. You can split, resize and maximize
any panel. Hiding a panel, moving it or switching Fleets never stops the
program inside it. **Ctrl+Q** quits the app and leaves your programs running.

The astronaut is the avatar, and it stands for Voyager. Drag it onto a Vessel,
a Portal, a Fleet or a Voyage to dock it there, or onto **Overwatch** for the
whole workspace. The dock tells Voyager what you mean by "this" and "here".

To talk to Voyager, click the voice control on the avatar. It turns green while
it listens, and it stays on until you click it again. Voyager answers out loud
and in the chat window. To type instead, click the chat button, write your
message and press Return. Voyager answers a typed message in writing. It finds
things across your workspace, arranges it, manages Git worktrees and hands work
to coding agents, which make code and file changes in their own Vessels.

[Learn VoyagerShell by running it](docs/README.md) is a hands-on tour, and the
[glossary](docs/glossary.md) defines the words the app uses.

## Set up local voice

Voice runs on LiquidAI's LFM3 Omni model, through llama.cpp's `llama-server`,
on your own computer. It listens only after you click the control. Your audio
stays in memory on your computer and is never sent to a cloud service. Only the
words it heard go on to Voyager.

In 0.1 you install the voice files by hand. The model files are about 1.4 GB.
The model is under the LFM Open License v1.0, which is on the model's Hugging
Face page. Read the licence before you download. Its commercial use rights
depend on revenue. The licence sets a threshold of "annual revenue of 10
million United States dollars ($10,000,000) or more". It says that commercial
use by a company or other legal entity that exceeds the threshold "is not
licensed under this Agreement".

The app looks for the voice files in `~/.cache/voyager/voice/omni/`, the voice
folder. If `XDG_CACHE_HOME` is set to an absolute path, the voice folder is
`$XDG_CACHE_HOME/voyager/voice/omni/` instead.

1. Get `llama-server` from llama.cpp, build b12242 or newer, and copy it and
   the libraries that come with it into the voice folder. To leave a build
   where it is, set `VOYAGER_OMNI_SERVER` to the full path of its
   `llama-server` instead. Pick the kind of build by where the model runs.
   - Without a graphics card, use a CPU release build for Linux. In build
     b12242 it takes about 46 MB.
   - For an NVIDIA card, use a CUDA build. A CUDA build from the release page
     also needs the page's CUDA runtime bundle of the same CUDA version, unless
     the CUDA runtime is already installed. CUDA 12.8 worked with NVIDIA driver
     580, and the build and its bundle took about 1.1 GB. To build from source,
     run `cmake -B build -DGGML_CUDA=ON` and then
     `cmake --build build --config Release`.
   - For another graphics card, use a release build for Linux that uses
     Vulkan.
2. Download `LFM3-Omni-2B-Q4_K_M.gguf` and `mmproj-LFM3-Omni-2B-Q4_K_M.gguf`
   from [LiquidAI/LFM3-Omni-2B-GGUF](https://huggingface.co/LiquidAI/LFM3-Omni-2B-GGUF)
   and put them in the voice folder. The app also finds them in the Hugging
   Face cache.
3. Install `parec` and `paplay`. The `pulseaudio-utils` package has both.
4. With a GPU build, start the app with `VOYAGER_OMNI_GPU_LAYERS=999` set, for
   example `VOYAGER_OMNI_GPU_LAYERS=999 voyager start` after you quit it. The
   default, 0, runs the model on the processor, and a CPU build always does.
5. Click the avatar's voice control. The app looks for the voice files once,
   when it starts. If a file is missing, the control stays off, and holding the
   pointer over it names the missing parts. Add them, then restart the app.

By default you can talk over Voyager's reply only when you wear headphones.
Set `VOYAGER_VOICE_TALK_OVER` to `on` or `off` to choose for yourself.
[Local voice](docs/voice.md) explains how hearing and speaking work, and
[Where the files are found](docs/voice.md#where-the-files-are-found) lists
every voice setting.

## Build from source

You need these tools:

- Git, Python 3, Node.js 24, Rust and Zig 0.17.
- A working Vulkan driver and the GPUI native libraries for X11 or Wayland.
- [Herdr Core](https://github.com/herdrdev/herdr-core), with `hc` on your
  `PATH`. VoyagerShell supports Core 0.1.18 and newer. CI tests it against
  Core 0.1.21.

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
	--profile "$HOME/.local/share/voyagershell-dev" \
	--session voyager-main
```

Both flags are required. `--profile` is the absolute path of the folder that
holds your settings, theme and interface scripts. `--session` names your Herdr
Core session. The name starts with `voyager-` and uses lowercase letters,
digits and hyphens. A new session name opens a new workspace, and a name you
used before reopens its saved layout.

The native checks drive the real app on X11 only. The app is built with
Wayland support, but no check covers it there.

Read [CONTRIBUTING.md](CONTRIBUTING.md) for the checks every change passes and
[CONSTRAINTS.md](CONSTRAINTS.md) for the review rules. Agents start with
[AGENTS.md](AGENTS.md). Every pull request runs the checks in GitHub Actions.

## Documentation

- [Learn VoyagerShell by running it](docs/README.md) is the hands-on tutorial.
  Its [Who owns what](docs/README.md#who-owns-what) section shows how the parts
  fit together.
- [The voyager command](docs/voyager-command.md) is the guide for agents in
  Vessels, including how to
  [make a Vessel type](docs/voyager-command.md#make-a-vessel-type).
  `voyager --skill` prints it.
- [Glossary](docs/glossary.md) defines Voyage, Fleet, Vessel, Portal and the
  other words the app uses.

These design notes are for contributors:

- [Workspace](docs/workspace.md) covers placement, layouts, worktrees, script
  authoring, settings, the install and
  [releasing a version](docs/workspace.md#release-a-version).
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

## License

[MIT](LICENSE). Herdr Core is an external dependency. Upstream components and
artwork keep their own licenses and attribution.

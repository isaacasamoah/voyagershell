# Native SDK and platform patches

`gpui-shell-native-overlay.patch` applies to GPUI Kit revision
`944803984cf0ba3111861d6e1aa9d6265c109ff9` from
[longbridge/gpui-kit](https://github.com/longbridge/gpui-kit).

It adds `ShellRoot::with_native_overlay(AnyView)`, an optional retained native
view after cached application content and before sheets/dialogs/tooltips.
Voyager uses it for the existing avatar. The SDK owns drawing order; Voyager
owns motion, placement, context, input and sound.
`ShellRoot::with_content_keeping_itself` stops the root from keeping its whole
content between frames, because GPUI then draws every view kept inside it again
whenever one of them changes.

Run `desktop/prepare-sdk` from the repository root. It prepares the
exact source and shared crate overrides. The upstream checkout retains its
licences and notices. No installed dependency checkout is modified or upstream
implementation copied into the application.

`gpui-shell-engine-limits.patch` applies after it. It adds `EngineLimits`,
`ShellRuntime::set_limits`, strikes and retirement, a default-deny window
capability with a `capabilities.window` manifest key, and an `Rc`-held engine in
`LoadedApplication`. A script's timer or sleep waits at least 1 ms, and a
repeating timer ends once its engine is retired. Without the window capability,
`set_theme` is refused, and a script's `focus()` does nothing unless the focus is
already in its view, which the host names with `Policy::with_focus_scope`, or the
script is answering a click, a press or a key in it.

`gpui-shell-window-drag.patch` applies after it. A drag area armed a window move
on any mouse move with the left button held, wherever the press began. The patch
arms the move on a left press on the drag area, starts it on the next move with
the button held and disarms it on a release, a press elsewhere, a double-click
or the move. This is the pattern of the title bars in Zed and Herdr App.

Keep these patches small. When upstream provides an equivalent interface, review
that version and replace the patch through the normal dependency update. This
local build integration does not publish an SDK fork or establish support on
untested platforms.

`gpui-linux-mailbox.patch` and `gpui-linux-monitor-clock.patch` apply to the
checksum-pinned gpui-pre-linux 0.3.10 crate. The first requests the same Mailbox
presentation mode used by its Wayland implementation, with the renderer's
existing capability check and FIFO fallback. The second selects the existing
X11 timer's interval from the window's monitor, using cached RandR geometry
within the window's X root. It follows monitor changes without an animation
cap or display queries during frames.

The preparer verifies the registry archive, applies these patches in a separate
digest-named source cache and checks the complete prepared tree. It preserves
installed registry sources and unrelated build configuration. Measured performance, native UX and supported
platforms require their own recorded evidence.

## The preparer

`desktop/prepare-sdk` runs the Rust library in `desktop/sdk`. It needs `git` and
`tar`, and `curl` when Cargo has not cached the platform crate. It also puts the
`aro` Zig package in Zig's cache, from GitHub and checked by Zig's package hash.
`libghostty-vt-sys` would otherwise download it from codeberg.org, and a first
build would fail whenever that site is down. `--check` changes nothing and fails
when the SDK is not prepared. `--test` runs the patched SDK's own tests.
`desktop/build.rs` calls the same check as a library.

The workspace does not resolve until the SDK is prepared, so the script builds
the library through `desktop/sdk/bootstrap`, a program with its own workspace and
lock file. The workspace also has the library as a member, which is how its tests
and lints run. The `patch-tests` feature holds the `--test` mode. App builds turn
it off, so they don't compile its parser. The script starts Cargo from `/`, because Cargo reads `.cargo/config.toml` from the folder
it starts in and refuses to run anything when that file names an SDK folder that
is gone.

A new checkout is cloned and patched in a `.unfinished` folder beside its final
place and then renamed, so another build sees either no checkout or a complete
one. Runs that must create something take turns on `.prepare.lock` in the same
folder. A run that finds everything prepared writes nothing there. A checkout
that an older preparer left unpatched is refused, with the folder to delete.

`--test` names each test that a patch adds by its full module path, and fails
when one is missing, ignored or did not pass. It also fails when a patch ignores
a test that ran upstream, or adds a test outside the `gpui-shell` library, because
no other tests run. A test that a macro writes is not seen.

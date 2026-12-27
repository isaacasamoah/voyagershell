---
name: verify
description: Check a VoyagerShell change by driving the real app with voyager-verification. Use after changing the app, its content or tests/native, to pick and run journeys, prove a journey catches a bug, or read a failed run. Linux X11 only.
---

# Verify a change

Never touch the user's running app or Core sessions. Drive only the app that `run` starts, which gets its own display, home folder and Core session. Kill nothing by name. If a journey can't show something, extend `tests/native`, not a script of your own.

Commit, then run every check CI runs with `npm run ci:local`. To drive the app, build it and the verifier. The steps below use the names this defines, so define them again in each new shell.

```sh
python3 desktop/prepare-sdk.py
cargo build --locked --manifest-path tests/native/Cargo.toml
cargo build --release --locked -p voyager-desktop -p voyager-app --bin voyager-shell --bin voyager
vv=$PWD/tests/native/target/debug/voyager-verification
app=$PWD/target/release/voyager-shell
sum() { sha256sum "$1" | cut -d' ' -f1; }
run() { "$vv" run --journey "$1" --evidence "$2" --binary "$app" --sha256 "$(sum "$app")" --hc-sha256 "$(sum "${VOYAGER_VERIFY_HC:-$(command -v hc)}")" --assets "$PWD/desktop/assets" "${@:3}"; }
evidence=$(mktemp -d /var/tmp/voyager-verification-XXXXXX)
```

**Pick the journeys.** `"$vv" features --changed origin/main..HEAD --journeys` lists what the branch needs before it merges. Before you commit, `"$vv" features --changed HEAD` shows the features your edits touch and their journeys. `"$vv" journeys` lists each journey's cases, controls and the extra inputs it asks for.

**Run them.** `run workspace "$evidence/workspace" --role head`, with a new folder each time, one at a time on a quiet machine, because some cases are timed. Exit 0 is a pass, 1 a failure in the app, 2 no verdict. When all have passed, `manifest` and then `status` post `journeys/merge`. `"$vv" --help` has every option.

**Read a failure.** In the evidence folder, `firstFailingCheck` in `checks.json` names the failed case in `check`, what it expected and saw in `detail`, and `product`, `fixture` or `host` in `blame`. `bundle/` holds the last screen, logs and Core state. Keep the folder. Fix the cause and never weaken a check. Rerun without a fix only when `blame` is `host`, on a quiet machine.

**Prove a journey can fail.** Each control is a patch that plants one bug, which its journey must catch.

```sh
git apply tests/native/controls/workspace.patch
cargo build --release --locked -p voyager-desktop -p voyager-app --bin voyager-shell --bin voyager
run workspace "$evidence/control" --control workspace.patch
git apply -R tests/native/controls/workspace.patch
```

A caught bug exits 1, with `control.caught` true in `checks.json`. Rebuild before any other run.

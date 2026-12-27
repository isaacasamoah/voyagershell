# Building VoyagerShell

Use the Node, Rust, Zig and Herdr Core versions that `.github/workflows/checks.yml` pins, with `hc` on PATH and the libraries in `.github/native-apt-packages.txt`. Claude Code or Codex is needed only to run Voyager. Ordinary tests use stand-ins and call no model.

## Checks

Prepare the pinned SDK in each worktree, then run every check CI runs. One command runs them all, in CI's order, from the repository root and without the Core and display variables.

```sh
desktop/prepare-sdk
npm ci --ignore-scripts
npm run ci:local
cargo build --release --locked -p voyager-desktop -p voyager-app --bin voyager-shell --bin voyager
```

`npm run ci:local` is `voyager-verification check --base origin/main`. It prints `PASS` or `FAIL` and the time for each check, keeps going after a failure and ends with the failed ids. `npm run ci:local -- --only rust-lints,prose` runs just those, `npm run ci:local -- --job model` runs one of the four groups CI runs as parallel jobs (node, rust, verifier, model), and `npm run ci:local -- --base <rev>` changes the revision that the notices, comments and prose checks diff against. The model check prints `SKIP` when the diff touches neither the model, its skill nor a file the model covers, and `--only core-viewers-model` runs it anyway.

Run it before you call a change code-ready, inside your own load control such as `heavy`, because it starts the cargo builds. It reads the diff from the base, so commit first. CI runs the same command once per group, as `--job NAME`. Its `--base` is the first parent on a pull request and the commit a push to main replaced, so a push is judged as a whole. A manual run passes none and runs every check.

Keep the prepared SDK checkout and installed dependency checkouts intact. Keep X11 presentation and the monitor clock in the platform patches in `desktop/patches/`, and application contracts, terminals and avatar timing in their owners. Record the selected patches with any measured release artifact.

Performance measurements use `target/release/voyager-shell` from a release build, and record the exact artifact, workload and helper processes. Debug timings and dependency preparation do not establish release performance.

VoyagerShell takes no new Python. The architecture check fails on any `.py` file that `tests/architecture/known-violations.yaml` does not list, and on a listed file that is gone, so delete the entry with the file.

## Tests that start a child process

`cargo test` runs a crate's tests as threads of one process, and a child holds a copy of every open file and socket until it runs its own program. A test that runs a file its own process just wrote, or drops a lock or listener and checks it is gone, can fail with `Text file busy` or a held lock. Wrap that test's body in `alone`, from `app/src/alone.rs` or `tests/native/src/alone.rs`, which reruns it in a process of its own. The guards catch executable bits in test code and the app's lock, socket and install helpers. Nothing catches a test that binds, drops and checks its own listener, so wrap that one yourself.

## How a change is verified

Every change passes one verification chain. Unit tests check one owner at a time. Native journeys in `tests/native`
drive the real app with `voyager-verification`. The feature map in
`tests/native/features.toml` ties each feature to its sources and to the
journeys or check that prove it, and a pull request that changes any file the app
is built or tested from needs the `journeys/merge` status that `voyager-verification status`
posts after its journeys pass. The architecture checks in
`tests/architecture` keep each file with one owner.
[How a change is verified](tests/native/README.md#how-a-change-is-verified)
says what each link is, where it lives, what checks it and how you use it.

## Integration and release sequence

1. Commit and push each complete increment, then open its PR against main or its published prerequisite. Keep one dependency path, and record experiment-only and unfinished work separately.
2. Review it against the outcome, architecture and UX references. Run the checks, the actual interaction and a relevant failure. Preserve failed evidence and report open gates.
3. Build review candidates from committed source. Record the source revision, dependency preparation and release executable.
4. Merge verified increments with the owner's approval as they finish. Check that main contains the selected source and reconcile the PR stack before starting another independent feature.
5. Link superseded PRs to their replacement. Archive finished task records and experiments, keeping experiment branches. Delete a merged feature branch only after checking its changes are on main. Keep any checkout a running session or build still uses.
6. Run the full release checks on the integrated main revision, and resolve or report remaining gates. Merging, installing and replacing a demo are separate owner decisions.
7. Release with `scripts/release x.y.z` once the CHANGELOG.md entry is on main. It opens the release pull request. Post `journeys/full` on its head with `voyager-verification status --folder VERDICT_FOLDER --full`, then merge. The merge tags and publishes.

Keep the MIT license and source attribution.

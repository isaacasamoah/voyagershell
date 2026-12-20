# Building VoyagerShell

Use the Node, Rust, Zig and Herdr Core versions that `.github/workflows/checks.yml` pins, with `hc` on PATH and the libraries in `.github/native-apt-packages.txt`. Claude Code or Codex is needed only to run Voyager. Ordinary tests use stand-ins and call no model.

## Checks

Prepare the pinned SDK in each worktree, then run the CI steps locally. `ci:local` runs `npm test` and every step from `features:check` on, so the five checks before it are listed separately.

```sh
python3 desktop/prepare-sdk.py
npm ci --ignore-scripts
python3 -m unittest discover -s .claude/hooks -p 'test_*.py'
npm run format:check
npm run contract:check
npm run architecture:check
npm run vocabulary:check
npm run ci:local
cargo build --release --locked -p voyager-desktop -p voyager-app --bin voyager-shell --bin voyager
```

Run `npm run ci:local` before you call a change code-ready, inside your own load control such as `heavy`, because it starts the cargo builds. It and the comment and prose checks read the diff from the merge base with `origin/main`, so commit first, or pass `--base <rev>`.

A failing check names its file and line. The commands that fix one are `npm run contract:generate` after a contract change, `npm run scripts:generate` after a composition or registration change, `npm run vocabulary:generate` after editing `tests/architecture/vocabulary.yaml`, `npm run architecture:intended` for a new cross-context edge, which you commit so reviewers see it, and `npm run notices:generate` after a dependency change.

Keep the prepared SDK checkout and installed dependency checkouts intact. Keep X11 presentation and the monitor clock in the platform patches in `desktop/patches/`, and application contracts, terminals and avatar timing in their owners. Record the selected patches with any measured release artifact.

Performance measurements use `target/release/voyager-shell` from a release build, and record the exact artifact, workload and helper processes. Debug timings and dependency preparation do not establish release performance.

## Tests that start a child process

`cargo test` runs a crate's tests as threads of one process, and a child holds a copy of every open file and socket until it runs its own program. A test that runs a file its own process just wrote, or drops a lock or listener and checks it is gone, can fail with `Text file busy` or a held lock. Wrap that test's body in `alone`, from `app/src/alone.rs` or `tests/native/src/alone.rs`, which reruns it in a process of its own. The guards catch executable bits in test code and the app's lock, socket and install helpers. Nothing catches a test that binds, drops and checks its own listener, so wrap that one yourself.

## How a change is verified

Every change passes one verification chain. Declared invariants in
`tests/native/declared-invariants.toml` state what the app promises. Types
guard each promise where they can, and a `type_gap` says where they cannot
yet. Unit tests check one owner at a time. Native journeys in `tests/native`
drive the real app with `voyager-verification`. The feature map in
`tests/native/features.toml` and `architecture/features.yaml` ties each feature
to its sources and journeys, and a pull request that changes any file the app
is built or tested from needs the `journeys/merge` status that `voyager-verification status`
posts after its journeys pass. The architecture checks in
`tests/architecture` keep each file with one owner, as
[the architecture gate](docs/architecture-gate.md) describes.
[How a change is verified](tests/native/README.md#how-a-change-is-verified)
says what each link is, where it lives, what checks it and how you use it.

## Retained journey reproduction

The following describes retained Python coverage pending migration. Use it only for an explicitly selected reproduction or parity comparison. Preserve its candidate, unique session, debugging port and new evidence directory. A later --quit requires that same explicit route, evidence and candidate. The focused terminal journey is:

```sh
python3 prove.py --legacy-reproduction --foundation --journey portal-terminal --launch --binary target/release/voyager-shell --session voyager-unique-name --evidence /absolute/new/evidence --desktop-env /absolute/desktop-environment.json
```

This journey verifies shell input/output, known refusal and explicit Refresh, retained Portal process identity across Fleet changes, rename-to-terminal focus and a refused sibling that must not block the Portal. Its final cleanup explicitly stops only its dedicated Core session after the application quits. It does not establish the application's full Quit lifecycle.

The `terminal-reported-status` journey uses two ordinary Fleets and
literal OSC 7501 shell reports, with Chat closed and no Refresh. It requires
`--compositor` for word-by-word native review when static AX text is unavailable.
Its cleanup observes product Quit and recorded exits without a later Core call.
Its bounded Linux run checks the reported words, clear/child-only/nonreporting
unknown and hidden-Fleet arrival. Constructed shell reports do not establish
that every agent integration emits them or that a reported done means success.

The retained Python routes need `--legacy-reproduction`. Their non-launch checks are `python3 -m unittest discover -s tests/native -p test_routes.py` and `test_rust_route.py`.

## Integration and release sequence

1. Commit and push each complete increment, then open its PR against main or its published prerequisite. Keep one dependency path, and record experiment-only and unfinished work separately.
2. Review it against the outcome, architecture and UX references. Run the checks, the actual interaction and a relevant failure. Preserve failed evidence and report open gates.
3. Build review candidates from committed source. Record the source revision, dependency preparation and release executable.
4. Merge verified increments with the owner's approval as they finish. Check that main contains the selected source and reconcile the PR stack before starting another independent feature.
5. Link superseded PRs to their replacement. Archive finished task records and experiments, keeping experiment branches. Delete a merged feature branch only after checking its changes are on main. Keep any checkout a running session or build still uses.
6. Run the full release checks on the integrated main revision, and resolve or report remaining gates. Merging, installing and replacing a demo are separate owner decisions.

Keep the MIT license and source attribution.

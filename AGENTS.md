# Working on VoyagerShell

VoyagerShell is a workspace built on Herdr Core for any Vessel type, not only terminals. Core owns terminals, screens and processes. Do not recreate native agent session recovery, and never restore an uncertain process.

## Build and check

Install the Node, Rust, Zig, cargo-about and Herdr Core versions that `.github/workflows/checks.yml` pins, with `hc` on PATH, and the libraries in `.github/native-apt-packages.txt`. Commit before you run the checks, because some read only the committed diff.

```sh
desktop/prepare-sdk
npm ci --ignore-scripts
npm run ci:local
cargo build --release --locked -p voyager-desktop -p voyager-app --bin voyager-shell --bin voyager
```

`npm run ci:local` runs every check CI runs. The [verify skill](.agents/skills/verify/SKILL.md) says how to check a change in the real app.

## Principles

`tests/native/declared-invariants.toml` holds the principles, the usage envelope and the out-of-scope states. Read the principles before planning. A plan item or review finding names the principle it serves or breaks, and one that names none is a note.

Before adding a rule, ask these in order. The first answer that ends the walk decides.

1. Is it a choice of how, inside an existing principle? Then it is a decision. It needs no new rule and no separate approval. Most work ends here.
2. Would the user notice if it broke, or would breaking it force a rewrite of a boundary they chose? If not, it is just code.
3. Did the user say it, or has it broken at a real cost? If not, it is just code.
4. Can it be said without naming a file, type or function, so it stays true after a refactor? If not, it is a decision, not a principle.
5. Can it widen an existing principle? Propose that wording, or else a new principle. The user approves the words.

## Working rules

- Inspect the branch and dirty state before editing. Preserve unrelated work and running sessions.
- Express a mechanism, invariant or decision as code, a type, a test, a journey case, an architecture rule or a feature map entry. Do not write it down in prose, in source or in docs.
- Prefer explicit types and few modules. Add a dependency or lint preset only when the change needs it now, never because a skill lists it.
- Bind the caller outside the request payload and check state at the effect owner.
- Keep the user's agreed interactions and supported options. If a fix would change one, explain the scenario to the user before choosing.
- Keep user-visible answers apart from private reasoning, credentials and account data.
- Keep runtime profiles, screenshots, transcripts, credentials, private task documents and evidence out of Git.
- Use the words in [tests/architecture/vocabulary.yaml](tests/architecture/vocabulary.yaml) in code, docs and UI. [docs/context-map.md](docs/context-map.md) says which context owns each word and file. Read it before you plan, build or review foundation work. Keep a Vessel's identity, its placement and its terminal address separate.
- Use the beautiful-rust `rust-best-practices` skill for Rust, and its `rust-review` skill alongside pstack's `thermos` for Rust review.
- Do not modify voyagershellapp's sources, profiles or processes.
- Human-facing documentation stays in the project's private notes until the user moves it.

## Tests and evidence

- Give every changed behavior a test that first fails without it, or a known-different comparison where a deterministic test does not fit. The reviewer plants a relevant bug, or runs an equivalent negative control, and sees it caught.
- Finish a change to the app only with evidence from the real app, covering the intended interaction and one relevant failure. A journey does what a user does. Service observations and stand-ins can support a UI action but never replace it.
- Keep observed, inferred, proposed and unproved claims separate. A source or unit check does not establish native behavior. Silent, decoded or scheduled audio does not establish audible output. A debug build or dependency preparation does not establish release performance. A performance result names its exact build, workload and helper processes. Linux evidence does not establish another platform, and a merge is not release acceptance.
- At review, look for secrets. Explain any skipped test, removed assertion, empty error handler or unfinished stub, and prove the behavior that replaces it.
- Wrap a test that binds, drops and checks its own listener in `alone`. No check catches a missing one.

## Branches and integration

- Make each change on a branch in its own worktree under `.worktrees/`. Keep exploratory source under `experiments/<name>/`.
- Never use an admin bypass or merge without the owner's approval. Merging, installing and replacing a demo are separate owner decisions.
- Work in small, complete increments, user-visible where the change allows. Keep each PR to one complete behavior. Open it against main or the PR it depends on. Stack with a native GitHub PR stack, not Graphite.
- Give each PR a fresh-context review with the code-review skill, and another after any fix. Report every Required issue that remains, and start no work that depends on that PR until it is resolved.
- Before a merge, post `journeys/merge` on a PR that changes any file the app is built or tested from.
- Keep selected source committed, pushed and on a PR path to main. At handoff, report checks that failed or have not run, and any work that is uncommitted, unpushed or outside a PR, and never call a build from that state canonical.
- Link a superseded PR to its replacement. Delete a merged branch only after checking that its changes are on main. Keep experiment branches, and any checkout that a running session or build still uses.
- Release with `scripts/release VERSION` once main has its `CHANGELOG.md` entry.

## Learn from Herdr first

Before designing runtime integration, extension APIs, agent guides, repository checks or release procedures, read the matching Herdr Core and Herdr App implementation and guidance. Start with their AGENTS.md, agent guides, schemas, tests and release recipes, and pin the revisions you read. Record what we adopt and why, and where Voyager's UX needs a different choice. Upstream approval rules, formatting and release machinery stay upstream, and the user owns decisions here. Do not copy upstream implementation as a shortcut.

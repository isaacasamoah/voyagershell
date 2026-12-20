# Working on VoyagerShell

Read CONSTRAINTS.md and CONTRIBUTING.md before changing code.

VoyagerShell is a workspace built on Herdr Core for any Vessel type, not only terminals. Core owns terminals, screens and processes. Do not recreate native agent session recovery, and never restore an uncertain process.

## Principles

`tests/native/declared-invariants.toml` holds the principles, the usage envelope and the out-of-scope states. Read the principles before planning. A plan item or review finding names the principle it serves or breaks, and one that names none is a note.

Before adding a rule, ask these in order. The first answer that ends the walk decides.

1. Is it a choice of how, inside an existing principle? Then it is a decision. Write the code and a test or journey case, and link it from that principle's check list. It needs no new rule and no separate approval. Most work ends here.
2. Would the user notice if it broke, or would breaking it force a rewrite of a boundary they chose? If not, it is just code.
3. Did the user say it, or has it broken at a real cost? If not, it is just code or a design note.
4. Can it be said without naming a file, type or function, so it stays true after a refactor? If not, it is a decision, not a principle.
5. Can it widen an existing principle? Propose that wording, or else a new principle. The user approves the words.

## Working rules

- Inspect the branch and dirty state before editing. Preserve unrelated work and running sessions.
- Work in small, complete, user-visible increments. Verify the intended interaction and one relevant failure.
- Keep observed, inferred, proposed and unproved claims separate. A source or unit check does not establish native behavior, Linux evidence does not establish another platform, and a merge is not release acceptance.
- Put mechanisms, invariants and unsafe reasoning in the owning technical document, not in source.
- Prefer explicit types and few modules. Add a dependency only for a primitive required now, and do not import upstream lint presets or dependencies because a skill lists them.
- Bind the caller outside the request payload and check state at the effect owner.
- Keep user-visible answers apart from private reasoning, credentials and account data.
- Keep runtime profiles, screenshots, transcripts, credentials, private task documents and evidence out of Git.
- Use the words in [docs/glossary.md](docs/glossary.md) in code, docs and UI. [docs/context-map.md](docs/context-map.md) says which context owns each word and file. Keep a Vessel's identity, its placement and its terminal address separate.
- Use the beautiful-rust `rust-best-practices` skill for Rust, and its `rust-review` skill alongside pstack's `thermos` for Rust review.
- Voyager inspects, arranges, delegates and verifies. Working Vessels change code, prose, configuration, skills and extension source.

## Proportionate safeguards

Establish the intended user-visible behavior before designing recovery or protection. Preserve the user's agreed interactions. Do not add prompts, fallback movement, reduced capabilities or recovery machinery for a speculative concern. Ask a focused question only when a consequential interaction is unspecified, and do not re-ask settled choices.

Name concrete risks reachable through supported user, content, client, provider or process actions. Distinguish an observed failure, a reachable risk and a speculative contingency. Use the smallest sufficient safeguard that keeps the agreed workflow, and state its UX cost. If a fix needs a change to an agreed interaction, explain the scenario to the user before choosing.

## Branches and integration

Use `feature/<name>` or `experiment/<name>` branches in `.worktrees/feature-<name>` or `.worktrees/experiment-<name>`. Never use an admin bypass or merge without the owner's approval. Keep exploratory source under `experiments/<name>/`.

Keep selected source committed, pushed and on a PR path to main. Report uncommitted, unpushed or PR-uncovered work at handoff, and never call a build from that state canonical. CONTRIBUTING.md gives the integration sequence.

For foundation specifications, plans, builds and reviews, read the selected initiative context and [Who owns what](docs/README.md#who-owns-what). The full architecture walkthrough and the original service architecture review are in the project's private notes, as reference patterns rather than the current implementation. Carry these references into subagent briefs.

Do not modify voyagershellapp's sources, profiles or processes. Human-facing documentation stays in the project's private notes and their single collaboration walkthrough until the user moves it. Do not create a second copy of that guide.

## Learn from Herdr first

Before designing runtime integration, extension APIs, agent guides, repository checks or release procedures, read the matching Herdr Core and Herdr App implementation and guidance. Start with their AGENTS.md, agent guides, schemas, tests and release recipes, and pin the revisions you read. Record what we adopt and why, and where Voyager's UX needs a different choice. Upstream approval rules, formatting and release machinery stay upstream, and the user owns decisions here. Do not copy upstream implementation as a shortcut.

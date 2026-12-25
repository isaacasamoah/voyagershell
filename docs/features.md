# Feature map

Generated from `tests/native/features.toml`, `architecture/atlas-features.yaml` and the context owners in `tests/architecture/vocabulary.yaml` by `npm run features:generate`. Edit those inputs, then regenerate. The complete map with code paths and state is `architecture/features.yaml`.

The feature map ties each feature of the app to its source files and the journeys that prove it. A journey is a test that drives the real app.

The `proof` column says how a feature is proven. It is `native` when a native journey covers the feature. It is `tests` when the feature has no journey and a CI step named in `architecture/atlas-features.yaml` is its proof. Such a feature is shown as proven by its tests. Only a feature with no journey may take such a step.

## Before merge

A pull request that changes any file the app is built or tested from needs a `journeys/merge` status on its head commit. `voyager-verification status --folder <verdict folder>` posts it after the journeys that `voyager-verification features --changed <base>..HEAD --journeys` lists have passed on that commit. A pull request that changes only files outside the app, as `OUTSIDE_APP` in `tests/native/src/features.rs` lists them, gets the status from CI. [How a change is verified](../tests/native/README.md#how-a-change-is-verified) has the steps.

| Feature | Group | Owner | Proof | Native journeys | Docs |
| --- | --- | --- | --- | --- | --- |
| Voyages | Workspace layout | desktop-presentation | native | workspace | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Fleets | Workspace layout | desktop-presentation | native | workspace | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Fleet arrangement | Workspace layout | desktop-presentation | native | arrangement | [docs/arrangement.md](arrangement.md), [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Vessels | Workspace layout | application-queue | native | workspace | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Agent Vessels | Terminal agents | desktop-presentation | native | terminal-agent | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Portals | Workspace layout | content | native | portals | [.agents/skills/verify/features/portals.md](../.agents/skills/verify/features/portals.md), [docs/content.md](content.md), [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Split / resize / maximize | Workspace layout | desktop-presentation | native | arrangement | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Terminal I/O | Terminals | desktop-presentation | native | terminal-input | [docs/terminal.md](terminal.md) |
| Terminal scroll | Terminals | desktop-presentation | native | terminal-scrolling | [.agents/skills/verify/features/terminal-scrolling.md](../.agents/skills/verify/features/terminal-scrolling.md), [docs/terminal.md](terminal.md) |
| Selection | Terminals | desktop-presentation | native | terminal-input | [docs/terminal.md](terminal.md) |
| Clipboard | Platform | desktop-presentation | native | terminal-input | [docs/terminal.md](terminal.md) |
| Avatar docking / drag | Avatar | desktop-presentation | native | avatar-drag, socket-dock | [docs/terminal.md](terminal.md) |
| Chat | Voyager | conversation-provider | native | chat | [.agents/skills/verify/features/chat.md](../.agents/skills/verify/features/chat.md), [docs/terminal.md](terminal.md), [docs/voice.md](voice.md) |
| Voice | Voice | conversation-provider | native | voice, voice-talk-over | [docs/terminal.md](terminal.md), [docs/voice.md](voice.md), [docs/workspace.md](workspace.md) |
| Layouts / Home | Workspace layout | desktop-presentation | native | arrangement | [docs/layouts.md](layouts.md), [docs/terminal.md](terminal.md) |
| Worktrees | Worktrees | application-queue | native | worktrees | [.agents/skills/verify/features/worktrees.md](../.agents/skills/verify/features/worktrees.md), [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Close Voyage / quit / restore | Start-up and quit | application-queue | native | quit-restore, voyage-close, daily-start, release-update | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Window drag bar | Workspace layout | desktop-presentation | native | workspace | [docs/terminal.md](terminal.md) |
| Profile theme | Script host | desktop-presentation | native | profile | [docs/terminal.md](terminal.md) |
| Profile updates | Content model | content | native | profile-updates | [docs/content.md](content.md), [docs/terminal.md](terminal.md) |
| Manifest Vessels | Content model | content | native | manifest-vessel | [docs/content.md](content.md), [docs/terminal.md](terminal.md) |
| Scripts live edit | Script host | desktop-presentation | native | canvas-stack | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Stored layout across builds | Workspace layout | application-queue | native | layout-compat, layout-refused, layout-corrupt | [docs/workspace.md](workspace.md) |
| Front door | Shared contract | application-queue | native | slow-save | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Refused and uncertain results | Shared contract | desktop-presentation | native | outcomes | [.agents/skills/verify/features/outcomes.md](../.agents/skills/verify/features/outcomes.md), [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Core reports and slow reads | Core adapter | application-queue | native | core-events, slow-list | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Labelled programs as Vessels | Content model | application-queue | native | adopt-by-label, socket-dock, agent-split, home-create | [docs/terminal.md](terminal.md), [docs/voyager-command.md](voyager-command.md), [docs/workspace.md](workspace.md) |
| Voyager without its command | Voyager | application-queue | native | voyager-command | [docs/voice.md](voice.md), [docs/workspace.md](workspace.md) |
| Settings | Voyager | application-queue | native | settings | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Codex Voyager | Voyager | application-queue | native | codex-voyager | [docs/voice.md](voice.md), [docs/workspace.md](workspace.md), [tests/native/README.md](../tests/native/README.md) |
| Claude Voyager | Voyager | verification | native | claude-voyager | [docs/workspace.md](workspace.md), [tests/native/README.md](../tests/native/README.md) |
| Voyager keeps its conversation across an agent switch | Voyager | application-queue | native | agent-switch | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md), [tests/native/README.md](../tests/native/README.md) |
| Verification environment | Diagnostics | verification | tests | - | [tests/native/README.md](../tests/native/README.md) |

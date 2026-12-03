# Feature map

Generated from `tests/native/features.toml`, `architecture/atlas-features.yaml`, the declared invariants in `tests/native/declared-invariants.toml` and the context owners in `tests/architecture/vocabulary.yaml` and the doc map in `tests/native/doc-map.toml` by `npm run features:generate`. Edit those inputs, then regenerate. The complete map with code paths and state is `architecture/features.yaml`. For each feature it lists the declared invariants that name the feature, and for each invariant its guards, checks, formal properties and the journeys its checks run.

The feature map ties each feature of the app to its source files, its declared invariants and the journeys that prove it. A journey is a test that drives the real app.

The `proof` column says how a feature is proven. It is `native` when a native journey covers the feature, and `python-only` when only a retained Python journey does. It is `tests` when the feature has no journey and a CI step named in `architecture/atlas-features.yaml` is its proof. Such a feature is shown as proven by its tests. Only a feature with no journey may take such a step.

## The change gate

On a pull request, `npm run features:check -- --base <base>` fails when a change touches a feature's source paths with no change to its map entry and no recorded run. Record the run by adding a line `Journeys run: <journey>, <journey>` to the PR description, then push a new commit, because editing the description does not rerun CI. Every such line counts. A feature needs all of its native journeys, or one Python journey when it has no native journey. Another way through is to change the feature's entry in `tests/native/features.toml` and run `npm run features:generate`. A change to a declared invariant alone does not count, because the gate compares each entry without its invariants. A feature proven by its tests needs no record, because that CI step runs on the same pull request.

| Feature | Group | Owner | Proof | Native journeys | Python journeys | Declared invariants | Docs |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Voyages | Workspace layout | desktop-presentation | native | workspace | demo-feedback | placement-survives-relaunch, fresh-profile-home-has-one-terminal, rename-and-drag-everything, drag-never-moves-window, switch-gives-the-keyboard | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Fleets | Workspace layout | desktop-presentation | native | workspace | - | views-never-start-or-stop-programs, placement-survives-relaunch, rename-and-drag-everything, drag-never-moves-window, user-placement-is-kept, fleets-stay-readable, switch-gives-the-keyboard | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Fleet arrangement | Workspace layout | desktop-presentation | native | arrangement | layouts, arrangement | placement-survives-relaunch, rename-and-drag-everything, loading-a-layout-keeps-programs, drag-never-moves-window, user-placement-is-kept | [docs/arrangement.md](arrangement.md), [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Vessels | Workspace layout | application-queue | native | workspace | - | views-never-start-or-stop-programs, live-vessel-attaches, rename-and-drag-everything, voyager-is-a-hidden-vessel, conversation-acts-through-operations, terminals-never-run-out, new-vessel-shows-its-folder | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Agent Vessels | Terminal agents | desktop-presentation | native | terminal-agent | arrangement | restart-reopens-plain-shells, user-placement-is-kept, adopted-agents-follow-their-label, authority-comes-from-assignment, any-agent-splits-a-placement, agents-start-plain-unless-they-name-permissions, person-keeps-the-table-default, agents-run-under-their-own-program, agent-splits-keep-the-maximize, typing-feels-immediate, wheel-scrolls-full-screen-programs, status-is-reported-or-unknown, agent-setup-untouched, any-agent-works | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Portals | Workspace layout | content | native | portals | portal-terminal | views-never-start-or-stop-programs, placement-survives-relaunch, portal-belongs-to-voyage, rename-and-drag-everything, context-follows-dock, voyager-is-a-hidden-vessel | [.agents/skills/verify/features/portals.md](../.agents/skills/verify/features/portals.md), [docs/content.md](content.md), [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Split / resize / maximize | Workspace layout | desktop-presentation | native | arrangement | workspace-ux | placement-survives-relaunch, split-resize-maximize, fleets-stay-readable, agent-splits-keep-the-maximize | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Terminal I/O | Terminals | desktop-presentation | native | terminal-input | terminal-grid, portal-terminal | switch-gives-the-keyboard, terminal-output-is-kept, terminals-wait-for-the-drag, typing-feels-immediate, terminal-input-arrives-intact, terminals-never-run-out | [docs/terminal.md](terminal.md) |
| Terminal scroll | Terminals | desktop-presentation | native | terminal-scrolling | terminal-scrolling | wheel-scrolls-full-screen-programs | [.agents/skills/verify/features/terminal-scrolling.md](../.agents/skills/verify/features/terminal-scrolling.md), [docs/terminal.md](terminal.md) |
| Selection | Terminals | desktop-presentation | native | terminal-input | - | drag-never-moves-window, terminal-input-arrives-intact | [docs/terminal.md](terminal.md) |
| Clipboard | Platform | desktop-presentation | native | terminal-input | conversation-ux | terminal-input-arrives-intact | [docs/terminal.md](terminal.md) |
| Avatar docking / drag | Avatar | desktop-presentation | native | avatar-drag, socket-dock | avatar, portal-avatar | context-follows-dock, avatar-stays-put, avatar-click-opens-home, authority-comes-from-assignment, avatar-stays-fast, avatar-drag-follows-pointer, terminal-output-is-kept, terminals-wait-for-the-drag, any-agent-works | [docs/terminal.md](terminal.md) |
| Chat / conversation | Private assistant | conversation-provider | native | chat | conversation, conversation-interrupt, conversation-administrator, conversation-workspace-refresh, conversation-process, conversation-ux, conversation-scroll, conversation-stop | context-follows-dock, conversation-acts-through-operations, conversation-ends-on-quit, reports-wait-for-the-user, waiting-never-blocks-app | [.agents/skills/verify/features/chat.md](../.agents/skills/verify/features/chat.md), [docs/conversation.md](conversation.md), [docs/terminal.md](terminal.md) |
| Voice | Voice | conversation-provider | native | voice, voice-talk-over | conversation-voice | context-follows-dock, voice-is-audible, voice-long-reply-is-clear, voice-speaker-waits-only-for-rendering, voice-engine-memory-stays-flat, voice-is-click-to-talk, voice-mic-stays-off-after-a-click-off, voice-waits-for-the-speaker, voice-one-reply-for-one-thought, voice-every-word-reaches-voyager, voice-reaches-voyager-through-its-adapter, approval-wait-is-never-written, the-rest-of-a-cut-request-goes-the-agents-way, voice-replies-in-plain-words, voyager-is-a-hidden-vessel, voice-hears-verbatim, voice-silence-makes-no-turn, voice-chat-replies-never-take-the-work, voice-first-sound-is-the-answer-or-the-chosen-line | [docs/conversation.md](conversation.md), [docs/terminal.md](terminal.md), [docs/voice.md](voice.md), [docs/workspace.md](workspace.md) |
| Layouts / Home | Workspace layout | desktop-presentation | native | arrangement | layouts, workspace-ux | loading-a-layout-keeps-programs, status-is-reported-or-unknown | [docs/layouts.md](layouts.md), [docs/terminal.md](terminal.md) |
| Worktrees | Worktrees | application-queue | native | worktrees | - | new-shell-starts-in-its-folder | [.agents/skills/verify/features/worktrees.md](../.agents/skills/verify/features/worktrees.md), [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Close Voyage / quit / restore | Start-up and quit | application-queue | native | quit-restore, voyage-close, daily-start, release-update | - | quit-keeps-programs, failed-start-touches-nothing, one-app-per-profile, rollback-runs-the-previous-build, update-waits-for-restart, failed-update-changes-nothing, restart-card-clears-the-avatar, stop-is-explicit, restart-reopens-plain-shells, window-controls-work, one-window-by-default, irreversible-needs-the-user | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Window drag bar | Workspace layout | desktop-presentation | native | workspace | - | drag-never-moves-window, window-controls-work | [docs/terminal.md](terminal.md) |
| Profile theme | Script host | desktop-presentation | native | profile | - | personal-edits-kept, live-edit-keeps-last-good, pass-means-observed | [docs/terminal.md](terminal.md) |
| Profile updates | Content model | content | native | profile-updates | - | personal-edits-kept, kept-edit-never-blanks-workspace, pass-means-observed | [docs/content.md](content.md), [docs/terminal.md](terminal.md) |
| Manifest Vessels | Content model | content | native | manifest-vessel | - | - | [docs/content.md](content.md), [docs/terminal.md](terminal.md) |
| Scripts live edit | Script host | desktop-presentation | native | canvas-stack | - | views-never-start-or-stop-programs, placement-survives-relaunch, conversation-acts-through-operations, conversation-ends-on-quit, refusal-says-why, canvas-applied-as-proposed, request-takes-effect-once, change-carries-inspected-version, new-shell-starts-in-its-folder, kept-edit-never-blanks-workspace, live-edit-keeps-last-good | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Stored layout across builds | Workspace layout | application-queue | native | layout-compat, layout-refused, layout-corrupt | - | layout-is-never-lost, pass-means-observed | [docs/workspace.md](workspace.md) |
| Front door | Shared contract | application-queue | native | slow-save | - | waiting-never-blocks-app, one-operation-list | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Refused and uncertain results | Shared contract | desktop-presentation | native | outcomes | - | uncertain-settled-by-reading, refusal-says-why | [.agents/skills/verify/features/outcomes.md](../.agents/skills/verify/features/outcomes.md), [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Core reports and slow reads | Core adapter | application-queue | native | core-events, slow-list | - | status-is-reported-or-unknown, waiting-never-blocks-app | [docs/terminal.md](terminal.md), [docs/workspace.md](workspace.md) |
| Labelled programs as Vessels | Content model | application-queue | native | adopt-by-label, socket-dock, agent-split, home-create | - | restart-reopens-plain-shells, fresh-profile-home-has-one-terminal, dock-gives-the-keyboard, created-while-preparing-is-drawn, adopted-agents-follow-their-label, only-the-bound-voyager-is-offered-voyager-only-operations, any-agent-splits-a-placement, agents-start-plain-unless-they-name-permissions, person-keeps-the-table-default, agents-run-under-their-own-program, agent-splits-keep-the-maximize | [docs/terminal.md](terminal.md), [docs/voyager-command.md](voyager-command.md), [docs/workspace.md](workspace.md) |
| Voyager without its command | Private assistant | application-queue | native | voyager-command | - | refusal-says-why | [docs/voice.md](voice.md), [docs/workspace.md](workspace.md) |
| Codex Voyager | Private assistant | application-queue | native | codex-voyager | - | a-new-request-to-a-working-codex-voyager-waits-its-turn, voyager-keeps-one-conversation | [docs/conversation.md](conversation.md), [docs/workspace.md](workspace.md), [tests/native/README.md](../tests/native/README.md) |
| Verification environment | Diagnostics | verification | tests | - | - | pass-means-observed, verification-leaves-nothing-behind, every-journey-has-a-control | [tests/native/README.md](../tests/native/README.md) |

## The doc map

`tests/native/doc-map.toml` names the code that each section of the README, `tests/native/README.md` and the guides in `docs/` describes. Generated guides are left out, because their generators keep them true. On a pull request, the review policy's `docs-drift` rule names every section whose code the pull request changes. The pull request then changes that section, or its description has a line that says why the section is still true:

```
Docs unchanged: docs/voice.md#the-seam, #the-omni-engine The adapter still sends each reply through the same seam.
```

One line may name several sections of one doc, with one reason that holds for all of them. "No change" is not a reason. Say what the section claims and why the new code still does it.

`npm run features:check` fails when a section has no entry, an entry names a section that is gone, or a glob matches no file. It also fails when a file in `app/`, `contract/`, `desktop/`, `content/`, `scripts/` or `distribution/` is in no section and not listed as undocumented. Test files are left out.

| Section | Sources |
| --- | --- |
| [README.md](../README.md) | - |
| [README.md#how-your-work-is-laid-out](../README.md#how-your-work-is-laid-out) | `app/src/workspace.rs`, `app/src/workspace/home.rs`, `app/src/panels.rs`, `desktop/src/split.rs` |
| [README.md#build-and-run](../README.md#build-and-run) | `desktop/prepare-sdk.py`, `distribution/core-version`, `app/src/core_hello.rs`, `desktop/src/main.rs`, `app/src/session_name.rs`, `app/src/app_start.rs`, `app/src/workspace.rs`, `app/src/layout_store.rs`, `.github/workflows/checks.yml` |
| [README.md#start-each-day-from-an-install](../README.md#start-each-day-from-an-install) | `app/src/bin/voyager.rs`, `app/src/app_start.rs`, `app/src/install.rs`, `app/src/release.rs`, `desktop/src/banner.rs`, `desktop/src/quit.rs` |
| [README.md#install-a-release](../README.md#install-a-release) | `distribution/install.sh`, `scripts/release-data.cjs` |
| [README.md#dock-the-avatar](../README.md#dock-the-avatar) | `desktop/src/avatar.rs`, `app/src/context.rs`, `app/src/scope.rs` |
| [README.md#talk-to-voyager](../README.md#talk-to-voyager) | `app/src/voice_layer.rs`, `app/src/voice_layer_join.rs`, `app/src/voice_route.rs`, `desktop/src/speech.rs`, `app/src/voyager_start.rs`, `app/src/workspace/voyager.rs`, `app/src/voyager_adapter/**` |
| [README.md#what-voyager-can-do](../README.md#what-voyager-can-do) | `app/src/voyager_agent/claude.rs`, `app/src/voyager_agent/codex.rs` |
| [README.md#choose-voyagers-agent](../README.md#choose-voyagers-agent) | `app/src/voyager_agent/codex.rs`, `app/src/voyager_agent.rs`, `app/src/voyager_start.rs`, `app/src/launch.rs`, `app/src/agent_programs.rs` |
| [README.md#use-the-chat-window](../README.md#use-the-chat-window) | `desktop/canvas/chat.ts`, `app/src/conversation_client.rs`, `app/src/provider_settings.rs`, `app/src/voyager_adapter/**`, `app/src/voyager_agent/codex.rs`, `app/src/voyager_agent/codex_link.rs`, `app/src/voyager_agent/codex_run.rs`, `app/src/voyager_agent/codex_standin.rs`, `app/src/voice_speaker.rs` |
| [README.md#set-up-local-voice](../README.md#set-up-local-voice) | `app/src/omni.rs`, `app/src/audio_io.rs`, `app/src/voice_settings.rs`, `app/src/folders.rs` |
| [README.md#watch-your-agents-from-home](../README.md#watch-your-agents-from-home) | `desktop/canvas/agents.ts`, `desktop/canvas/creation.ts`, `app/src/agent_programs.rs`, `app/src/workspace.rs`, `desktop/canvas/processes.ts` |
| [README.md#work-in-git-worktrees](../README.md#work-in-git-worktrees) | `app/src/families/worktree.rs`, `app/src/families/worktree/**`, `app/src/client_worktree.rs`, `desktop/canvas/worktrees.ts` |
| [README.md#let-agents-arrange-the-workspace](../README.md#let-agents-arrange-the-workspace) | `app/src/bin/voyager.rs`, `app/src/adoption.rs` |
| [README.md#make-your-own-vessel-type](../README.md#make-your-own-vessel-type) | `app/src/content/manifest.rs`, `app/src/content/manifest/**` |
| [README.md#change-the-interface-while-it-runs](../README.md#change-the-interface-while-it-runs) | `desktop/src/shipped.rs`, `desktop/src/source_snapshot.rs`, `desktop/src/notice_listener.rs`, `app/src/content/install.rs`, `app/src/content/install/diff.rs` |
| [README.md#quit-close-a-voyage-or-stop-the-session](../README.md#quit-close-a-voyage-or-stop-the-session) | `desktop/src/quit.rs`, `desktop/src/lifecycle.rs`, `app/src/families/voyage_close.rs`, `app/src/families/terminal/lifecycle.rs`, `desktop/canvas/stop-session.ts`, `desktop/canvas/voyage-close.ts`, `app/src/layout_store.rs`, `app/src/voyager_start.rs`, `app/src/workspace/discard.rs` |
| [README.md#which-platforms-are-supported](../README.md#which-platforms-are-supported) | `.github/workflows/release.yml` |
| [README.md#how-it-works](../README.md#how-it-works) | `contract/build.cjs`, `app/src/administrator.rs`, `content/ui.js` |
| [README.md#documentation](../README.md#documentation) | - |
| [README.md#release-a-version](../README.md#release-a-version) | `scripts/release`, `scripts/release-data.cjs`, `scripts/package`, `scripts/ci-steps-local.cjs`, `.github/workflows/release.yml` |
| [README.md#contributing](../README.md#contributing) | - |
| [README.md#license](../README.md#license) | - |
| [docs/README.md](README.md) | - |
| [docs/README.md#before-you-start](README.md#before-you-start) | `distribution/core-version`, `app/src/core_hello.rs`, `app/core-schema.cjs`, `desktop/prepare-sdk.py` |
| [docs/README.md#step-1-build-the-app](README.md#step-1-build-the-app) | `desktop/prepare-sdk.py`, `desktop/Cargo.toml`, `app/Cargo.toml`, `desktop/build.rs` |
| [docs/README.md#step-2-start-a-throwaway-workspace](README.md#step-2-start-a-throwaway-workspace) | `desktop/src/main.rs`, `app/src/session_name.rs`, `app/src/workspace/home.rs`, `desktop/src/avatar.rs` |
| [docs/README.md#step-3-reach-the-program-from-outside-the-app](README.md#step-3-reach-the-program-from-outside-the-app) | `desktop/src/terminal.rs` |
| [docs/README.md#step-4-split-a-fleet-and-open-agents](README.md#step-4-split-a-fleet-and-open-agents) | `desktop/canvas/creation.ts`, `desktop/canvas/panel-view.ts`, `desktop/canvas/agents.ts` |
| [docs/README.md#step-5-add-a-fleet-and-a-portal](README.md#step-5-add-a-fleet-and-a-portal) | `desktop/canvas/navigation-view.ts`, `desktop/canvas/creation.ts`, `app/src/panels.rs` |
| [docs/README.md#step-6-dock-the-avatar](README.md#step-6-dock-the-avatar) | `desktop/src/avatar.rs`, `desktop/src/avatar/drag.rs`, `app/src/context.rs` |
| [docs/README.md#step-7-quit-and-restore](README.md#step-7-quit-and-restore) | `desktop/src/quit.rs`, `desktop/src/lifecycle.rs`, `desktop/canvas/stop-session.ts`, `app/src/layout_store.rs` |
| [docs/README.md#step-8-edit-the-interface-while-it-runs](README.md#step-8-edit-the-interface-while-it-runs) | `desktop/src/banner.rs`, `desktop/src/shipped.rs`, `desktop/src/source_snapshot.rs`, `app/src/content/install.rs` |
| [docs/README.md#step-9-follow-one-click-through-the-code](README.md#step-9-follow-one-click-through-the-code) | `desktop/canvas/creation.ts`, `contract/generated/workspace.ts`, `desktop/src/host.rs`, `contract/src/lib.rs`, `app/src/client.rs`, `app/src/scope.rs`, `app/src/workspace.rs`, `app/src/panels.rs`, `app/src/core.rs`, `app/src/administrator.rs`, `app/src/client_terminal.rs`, `desktop/src/terminal.rs` |
| [docs/README.md#step-10-run-the-checks](README.md#step-10-run-the-checks) | `package.json`, `.github/workflows/checks.yml` |
| [docs/README.md#step-11-clean-up](README.md#step-11-clean-up) | - |
| [docs/README.md#who-owns-what](README.md#who-owns-what) | `contract/src/lib.rs`, `contract/src/content.rs`, `app/src/content/description.rs`, `app/src/content/manifest/registry.rs`, `app/src/content/package.rs`, `app/src/administrator.rs`, `app/src/scope.rs` |
| [docs/README.md#next-steps](README.md#next-steps) | - |
| [docs/agent-launch.md](agent-launch.md) | `desktop/canvas/creation.ts`, `desktop/canvas/menu.ts`, `app/src/launch.rs`, `content/agent-programs.json` |
| [docs/agent-launch.md#personal-defaults](agent-launch.md#personal-defaults) | `app/src/launch.rs`, `contract/src/launch.rs`, `app/src/agent_programs.rs`, `content/agent-programs.json` |
| [docs/agent-launch.md#voyagers-entry](agent-launch.md#voyagers-entry) | `app/src/voyager_start.rs`, `app/src/voyager_agent.rs`, `app/src/voyager_agent/claude.rs`, `app/src/voyager_agent/claude_focus.rs`, `app/src/voyager_agent/claude_reply.rs`, `app/src/voyager_agent/codex.rs`, `app/src/voyager_agent/codex_link.rs`, `app/src/voyager_agent/codex_run.rs`, `app/src/voyager_adapter/codex.rs` |
| [docs/agent-launch.md#one-application-and-process-owner](agent-launch.md#one-application-and-process-owner) | `app/src/launch.rs`, `app/src/client_terminal.rs`, `app/src/families/terminal.rs`, `app/src/families/terminal/lifecycle.rs`, `contract/src/launch.rs` |
| [docs/agent-launch.md#checks](agent-launch.md#checks) | `app/tests/launch.rs`, `app/src/agent_programs.rs` |
| [docs/agent-launch.md#agent-program-table](agent-launch.md#agent-program-table) | `content/agent-programs.json`, `app/src/agent_programs.rs`, `desktop/canvas/process-icons.ts`, `desktop/canvas/agents.ts`, `desktop/src/shipped.rs`, `app/src/layout_store.rs`, `contract/src/launch.rs` |
| [docs/agent-launch.md#returning-from-an-agent](agent-launch.md#returning-from-an-agent) | `app/src/launch.rs`, `app/src/agent_programs.rs` |
| [docs/architecture-gate.md](architecture-gate.md) | `tests/architecture/gate.cjs` |
| [docs/architecture-gate.md#read-the-result](architecture-gate.md#read-the-result) | `tests/architecture/gate.cjs`, `tests/architecture/known-violations.yaml` |
| [docs/architecture-gate.md#rule-kinds](architecture-gate.md#rule-kinds) | `tests/architecture/gate.cjs`, `tests/architecture/literals.cjs`, `tests/architecture/texts.cjs`, `tests/architecture/owners.cjs`, `tests/architecture/vocabulary.cjs` |
| [docs/architecture-gate.md#module-cycles](architecture-gate.md#module-cycles) | `tests/architecture/gate.cjs`, `tests/architecture/observe-rust.cjs` |
| [docs/architecture-gate.md#one-home-for-a-literal](architecture-gate.md#one-home-for-a-literal) | `tests/architecture/literals.cjs`, `tests/architecture/gate.cjs` |
| [docs/architecture-gate.md#families](architecture-gate.md#families) | `app/src/families.rs`, `app/src/families/**`, `tests/architecture/rules.yaml`, `tests/architecture/observe-rust.cjs`, `tests/architecture/texts.cjs` |
| [docs/architecture-gate.md#record-a-violation](architecture-gate.md#record-a-violation) | `tests/architecture/known-violations.yaml`, `tests/architecture/gate.cjs` |
| [docs/architecture-gate.md#report-a-range](architecture-gate.md#report-a-range) | `tests/architecture/delta.cjs` |
| [docs/architecture-gate.md#test-the-gate](architecture-gate.md#test-the-gate) | - |
| [docs/arrangement.md](arrangement.md) | - |
| [docs/arrangement.md#moves-and-reorders](arrangement.md#moves-and-reorders) | `app/src/workspace.rs`, `app/src/panels.rs`, `contract/src/panels.rs` |
| [docs/arrangement.md#dragging](arrangement.md#dragging) | `desktop/src/arrangement.rs`, `desktop/canvas/main.ts` |
| [docs/arrangement.md#splits-maximize-and-shortcuts](arrangement.md#splits-maximize-and-shortcuts) | `desktop/canvas/main.ts`, `desktop/canvas/panel-view.ts`, `desktop/canvas/menu.ts`, `desktop/canvas/creation.ts` |
| [docs/arrangement.md#how-it-is-checked](arrangement.md#how-it-is-checked) | - |
| [docs/avatar.md](avatar.md) | `desktop/src/avatar.rs`, `desktop/src/avatar/**`, `desktop/src/avatar_pack.rs`, `desktop/src/avatar_pack/**`, `desktop/src/avatar_motion.rs`, `desktop/src/platform.rs`, `desktop/src/terminal.rs`, `contract/src/avatar_animation.rs` |
| [docs/avatar.md#sharp-drawing](avatar.md#sharp-drawing) | `desktop/src/avatar_sharp.rs`, `desktop/src/avatar_pack.rs`, `desktop/src/avatar_pack/**`, `desktop/src/avatar_motion.rs`, `desktop/src/avatar/paint.rs`, `desktop/src/avatar.rs`, `desktop/src/platform.rs`, `desktop/src/status.rs` |
| [docs/avatar.md#working-core-integration](avatar.md#working-core-integration) | `desktop/src/avatar.rs`, `desktop/src/avatar/click.rs` |
| [docs/avatar.md#voice-control-placement](avatar.md#voice-control-placement) | `desktop/src/speech.rs`, `desktop/src/avatar/view.rs`, `desktop/src/avatar.rs`, `desktop/canvas/navigation-view.ts`, `desktop/src/text.rs` |
| [docs/avatar.md#archived-pixel-identical-idle-redraw-experiment](avatar.md#archived-pixel-identical-idle-redraw-experiment) | - |
| [docs/content.md](content.md) | `contract/src/content.rs`, `app/src/content/description.rs` |
| [docs/content.md#the-vessel-catalogue](content.md#the-vessel-catalogue) | `app/src/content/description.rs`, `app/src/content/manifest/registry.rs`, `desktop/src/content_host.rs`, `desktop/src/manifest_view.rs`, `desktop/canvas/creation.ts` |
| [docs/content.md#package-removal-and-restore](content.md#package-removal-and-restore) | `app/src/content/package.rs`, `app/src/client_structure.rs`, `app/src/scope.rs`, `desktop/canvas/status.ts` |
| [docs/content.md#content-envelope-and-retention-bounds](content.md#content-envelope-and-retention-bounds) | `app/src/content.rs`, `app/src/content/requests.rs`, `app/src/codex.rs`, `app/src/conversation_client.rs`, `app/src/conversation.rs`, `app/src/front_door.rs` |
| [docs/content.md#first-party-profile-files](content.md#first-party-profile-files) | `app/src/content/install.rs`, `app/src/content/install/diff.rs`, `app/src/content/pre-record-history.tsv`, `desktop/src/shipped.rs`, `desktop/src/banner.rs` |
| [docs/content.md#saved-notes-placements](content.md#saved-notes-placements) | `app/src/content/install.rs`, `desktop/src/manifest_view.rs`, `desktop/src/content_host.rs`, `app/src/content/manifest/registry.rs` |
| [docs/content.md#vessel-engine-limits](content.md#vessel-engine-limits) | `desktop/patches/gpui-shell-engine-limits.patch`, `desktop/src/host.rs`, `desktop/src/content_host.rs` |
| [docs/content.md#vessel-type-manifests](content.md#vessel-type-manifests) | `contract/src/content.rs`, `contract/generated/contentManifest.schema.json`, `app/src/content/manifest/effect.rs` |
| [docs/content.md#expressions](content.md#expressions) | `app/src/content/manifest/expression.rs`, `app/src/content/manifest/eval.rs` |
| [docs/content.md#the-checker](content.md#the-checker) | `app/src/content/manifest/check.rs`, `app/src/content/manifest/problem.rs`, `app/src/content/manifest/read.rs` |
| [docs/content.md#last-good-manifest](content.md#last-good-manifest) | `app/src/content/manifest/registry.rs` |
| [docs/content.md#admission-and-removal](content.md#admission-and-removal) | `app/src/content.rs`, `app/src/content/package.rs` |
| [docs/content.md#running-a-declared-action](content.md#running-a-declared-action) | `app/src/content/manifest/invoke.rs`, `app/src/content/manifest/effect.rs`, `app/src/content/manifest/instance.rs`, `app/src/content/manifest/expression.rs` |
| [docs/content.md#the-terminal-and-agent-types](content.md#the-terminal-and-agent-types) | `content/types/terminal.json`, `content/types/agent.json`, `app/src/content/manifest/builtin.rs` |
| [docs/conversation.md](conversation.md) | `app/src/conversation.rs`, `app/src/conversation_client.rs`, `app/src/provider.rs`, `app/src/provider_settings.rs`, `app/src/codex.rs`, `app/src/codex_protocol.rs`, `app/src/administrator.rs`, `app/src/administrator/**`, `app/src/families/terminal.rs`, `app/src/context.rs`, `app/core-schema.cjs`, `desktop/src/conversation.rs`, `desktop/canvas/chat.ts`, `contract/src/administrator.rs`, `contract/src/conversation.rs` |
| [docs/conversation.md#typed-provider-conversion](conversation.md#typed-provider-conversion) | `app/src/provider.rs`, `app/src/provider_settings.rs`, `app/src/codex.rs`, `app/src/codex_protocol.rs`, `app/src/conversation_client.rs` |
| [docs/conversation.md#native-speech-integration](conversation.md#native-speech-integration) | `app/src/codex.rs`, `app/src/codex_protocol.rs`, `app/src/voice_host.rs`, `app/src/voice_session.rs`, `app/src/voice_wire.rs`, `app/src/voice_transcript.rs`, `app/src/voice.rs`, `app/src/conversation_audio.rs`, `desktop/src/speech.rs`, `desktop/src/platform.rs`, `contract/src/voice.rs` |
| [docs/conversation.md#messaging-and-dock-context-investigation](conversation.md#messaging-and-dock-context-investigation) | `app/src/administrator.rs`, `app/src/administrator/**`, `app/src/context.rs`, `app/src/families/terminal.rs`, `app/src/conversation_client.rs`, `app/src/client_structure.rs` |
| [docs/inspection.md](inspection.md) | `desktop/src/inspect.rs`, `desktop/src/main.rs` |
| [docs/inspection.md#start-the-app-with-inspection](inspection.md#start-the-app-with-inspection) | `desktop/src/main.rs`, `desktop/src/inspect.rs` |
| [docs/inspection.md#the-frame](inspection.md#the-frame) | `contract/src/inspection.rs`, `desktop/src/inspect.rs`, `desktop/src/avatar/view.rs`, `desktop/canvas/main.ts` |
| [docs/inspection.md#roles](inspection.md#roles) | `contract/src/inspection.rs`, `desktop/canvas/navigation-view.ts`, `desktop/canvas/panel-view.ts`, `desktop/canvas/creation.ts`, `desktop/canvas/menu.ts`, `desktop/canvas/voyage-close.ts`, `desktop/canvas/stop-session.ts`, `desktop/canvas/chat.ts`, `desktop/canvas/agents.ts`, `desktop/canvas/worktrees.ts`, `desktop/canvas/status.ts`, `desktop/canvas/main.ts`, `desktop/src/manifest_view.rs`, `desktop/src/banner.rs`, `desktop/src/split.rs`, `desktop/src/avatar/view.rs`, `desktop/src/speech.rs` |
| [docs/inspection.md#mark-a-control](inspection.md#mark-a-control) | `desktop/src/inspect.rs`, `desktop/canvas/menu.ts` |
| [docs/inspection.md#mechanism-and-invariants](inspection.md#mechanism-and-invariants) | `desktop/src/inspect.rs`, `desktop/src/main.rs`, `desktop/src/avatar/view.rs`, `desktop/canvas/main.ts` |
| [docs/inspection.md#checks](inspection.md#checks) | `desktop/src/inspect.rs` |
| [docs/layouts.md](layouts.md) | `app/src/workspace/home.rs`, `app/src/panels.rs`, `app/src/scope.rs`, `app/src/client_structure.rs`, `app/src/client_terminal.rs`, `desktop/canvas/menu.ts` |
| [docs/native-content.md](native-content.md) | - |
| [docs/native-content.md#what-the-host-provides](native-content.md#what-the-host-provides) | `desktop/src/shipped.rs`, `desktop/src/host.rs`, `desktop/themes/voyager.json`, `desktop/canvas/canvas.json` |
| [docs/native-content.md#build-and-run](native-content.md#build-and-run) | `desktop/Cargo.toml`, `desktop/src/main.rs` |
| [docs/native-content.md#recovering-from-a-failed-first-load](native-content.md#recovering-from-a-failed-first-load) | `desktop/src/source_snapshot.rs`, `desktop/src/host.rs` |
| [docs/native-content.md#status](native-content.md#status) | - |
| [docs/terminal.md](terminal.md) | `app/src/core.rs`, `app/src/core_viewer.rs` |
| [docs/terminal.md#wheel-input](terminal.md#wheel-input) | `desktop/src/terminal_scroll.rs`, `desktop/src/terminal_input.rs`, `desktop/src/terminal_view.rs` |
| [docs/terminal.md#tab-and-focus](terminal.md#tab-and-focus) | `desktop/src/terminal_input.rs` |
| [docs/terminal.md#attachment-geometry](terminal.md#attachment-geometry) | `app/src/core.rs`, `app/src/core_viewer.rs`, `app/src/client_terminal.rs` |
| [docs/terminal.md#lifecycle](terminal.md#lifecycle) | `app/src/families/terminal/lifecycle.rs`, `app/src/families/terminal.rs`, `app/src/client_structure.rs`, `app/src/client_core.rs`, `desktop/src/quit.rs`, `desktop/src/avatar/click.rs`, `desktop/canvas/stop-session.ts`, `desktop/canvas/navigation-view.ts` |
| [docs/terminal.md#program-reported-activity](terminal.md#program-reported-activity) | `app/src/activity.rs`, `app/src/core_reader.rs`, `app/src/client_core.rs` |
| [docs/terminal.md#stop-session-transaction](terminal.md#stop-session-transaction) | `desktop/src/quit.rs`, `app/src/core_session.rs`, `app/src/core_viewer.rs`, `app/src/core_reader.rs`, `app/src/core.rs`, `app/src/client_terminal.rs`, `app/src/conversation_client.rs`, `desktop/src/terminal.rs`, `desktop/src/terminal_screen.rs`, `desktop/src/terminal_view.rs`, `desktop/src/terminal_input.rs`, `desktop/src/terminal_click.rs`, `desktop/src/avatar/drag.rs` |
| [docs/terminal.md#core-adapter](terminal.md#core-adapter) | `app/core-schema.cjs`, `app/core-schema.json`, `app/src/core.rs`, `app/src/core_hello.rs`, `app/src/core_pending.rs`, `app/src/core_endpoint.rs`, `app/src/core_reader.rs`, `app/src/client_owner.rs`, `app/src/families/terminal.rs`, `app/src/activity.rs`, `desktop/src/terminal_font.rs`, `desktop/src/terminal_view.rs`, `desktop/src/terminal_screen.rs`, `app/src/wire.rs` |
| [docs/terminal.md#earlier-explicit-new-shell-mechanism](terminal.md#earlier-explicit-new-shell-mechanism) | `desktop/canvas/terminal-open.ts`, `desktop/canvas/panel-view.ts`, `app/src/client_terminal.rs`, `app/src/client_structure.rs`, `app/src/families/terminal/lifecycle.rs`, `app/src/families/terminal.rs` |
| [docs/terminal.md#exit-and-reopen](terminal.md#exit-and-reopen) | `app/src/families/terminal/lifecycle.rs`, `app/src/client_structure.rs`, `app/src/launch.rs`, `app/src/workspace/discard.rs` |
| [docs/terminal.md#terminal-state-words](terminal.md#terminal-state-words) | `app/src/core_state.rs` |
| [docs/terminal.md#agent-display-names](terminal.md#agent-display-names) | `app/src/observation.rs`, `app/src/families/terminal.rs` |
| [docs/terminal.md#conservative-background-span-experiment](terminal.md#conservative-background-span-experiment) | `desktop/src/terminal_background.rs`, `desktop/src/terminal_view.rs` |
| [docs/terminal.md#rejected-row-drawing-experiment](terminal.md#rejected-row-drawing-experiment) | `desktop/src/terminal_background.rs` |
| [docs/terminal.md#isolated-typing-trace](terminal.md#isolated-typing-trace) | `app/src/diagnostics.rs`, `desktop/src/diagnostics.rs`, `desktop/src/diagnostics_glyph.rs` |
| [docs/terminal.md#cpu-contention-transport-observations](terminal.md#cpu-contention-transport-observations) | `app/src/diagnostics.rs`, `desktop/src/diagnostics.rs`, `app/src/core.rs`, `app/src/core_reader.rs` |
| [docs/terminal.md#diagnostics-seam](terminal.md#diagnostics-seam) | `app/src/diagnostics.rs`, `desktop/src/diagnostics*.rs` |
| [docs/terminal.md#foreground-frame-work-profile](terminal.md#foreground-frame-work-profile) | `desktop/src/diagnostics_frame.rs`, `desktop/Cargo.toml` |
| [docs/terminal.md#native-presentation-preference](terminal.md#native-presentation-preference) | `desktop/prepare-sdk.py`, `desktop/patches/gpui-linux-mailbox.patch`, `desktop/patches/gpui-linux-monitor-clock.patch` |
| [docs/terminal.md#terminal-input-invalidation](terminal.md#terminal-input-invalidation) | `desktop/src/terminal_screen.rs`, `desktop/src/terminal_input.rs`, `desktop/src/terminal.rs` |
| [docs/terminal.md#retained-terminal-rows](terminal.md#retained-terminal-rows) | `desktop/src/terminal_rows.rs`, `desktop/src/terminal_view.rs` |
| [docs/voice.md](voice.md) | `desktop/src/speech.rs` |
| [docs/voice.md#one-spoken-exchange](voice.md#one-spoken-exchange) | `app/src/audio_io.rs`, `app/src/voice_layer.rs`, `app/src/voice_layer_join.rs`, `app/src/voice_speaker.rs`, `app/src/voice_route.rs`, `app/src/speech.rs`, `app/src/spoken.rs`, `app/src/client_voyager.rs`, `app/src/voyager_adapter/**` |
| [docs/voice.md#without-the-voyager-command](voice.md#without-the-voyager-command) | `app/src/voyager_start.rs`, `app/src/voyager_binding.rs`, `desktop/canvas/status.ts` |
| [docs/voice.md#small-talk](voice.md#small-talk) | `app/src/voice_route.rs`, `app/src/spoken.rs`, `app/src/spoken_talk.md`, `app/src/voice_layer.rs` |
| [docs/voice.md#the-speech-detector](voice.md#the-speech-detector) | `app/src/silero.rs`, `app/src/audio_io.rs`, `app/models/**` |
| [docs/voice.md#speaking-the-reply](voice.md#speaking-the-reply) | `app/src/voice_reply.rs`, `app/src/replies.rs`, `app/src/speech.rs`, `app/src/voice_layer.rs`, `app/src/voice_parts.rs`, `app/src/voyager_adapter/**` |
| [docs/voice.md#one-piece-at-a-time](voice.md#one-piece-at-a-time) | `app/src/speech.rs`, `app/src/voice_parts.rs`, `app/src/voice_speaker.rs` |
| [docs/voice.md#talking-over-voyager](voice.md#talking-over-voyager) | `app/src/voice_settings.rs`, `app/src/voice_talk_over.rs`, `app/src/audio_io.rs`, `app/src/voice_layer.rs`, `app/src/voice_parts.rs`, `app/src/voice_adapter.rs`, `app/src/spoken.rs` |
| [docs/voice.md#a-long-request](voice.md#a-long-request) | `app/src/voice_pieces.rs`, `app/src/voice_layer.rs`, `app/src/voice_layer_join.rs` |
| [docs/voice.md#a-request-said-in-two-parts](voice.md#a-request-said-in-two-parts) | `app/src/spoken.rs`, `app/src/voice_layer_join.rs`, `app/src/voice_layer.rs`, `app/src/voyager_agent/claude_focus.rs`, `app/src/voyager_adapter/**` |
| [docs/voice.md#how-voyager-talks](voice.md#how-voyager-talks) | `app/src/spoken.rs`, `app/src/spoken_talk.md`, `app/src/spoken_who.md`, `app/src/voyager_agent/claude_focus.rs`, `app/src/speech.rs`, `app/src/conversation_audio.rs` |
| [docs/voice.md#the-seam](voice.md#the-seam) | `app/src/voice_adapter.rs`, `app/src/voice_layer.rs`, `app/src/speech.rs`, `app/src/voice_route.rs`, `app/src/voice_parts.rs`, `app/src/audio_io.rs`, `app/src/voyager_adapter.rs`, `app/src/voyager_adapter/**`, `app/src/voyager_agent.rs`, `app/src/voyager_agent/**` |
| [docs/voice.md#the-omni-engine](voice.md#the-omni-engine) | `app/src/omni.rs`, `app/src/client_service.rs` |
| [docs/voice.md#where-the-files-are-found](voice.md#where-the-files-are-found) | `app/src/omni.rs`, `app/src/voice_settings.rs` |
| [docs/voice.md#acknowledgement-clips](voice.md#acknowledgement-clips) | `app/src/omni.rs`, `app/src/voice_speaker.rs`, `app/src/speech.rs` |
| [docs/voice.md#host-requirements](voice.md#host-requirements) | `app/src/audio_io.rs` |
| [docs/voice.md#cost-when-idle](voice.md#cost-when-idle) | `app/src/omni.rs`, `app/src/client_service.rs` |
| [docs/voice.md#privacy](voice.md#privacy) | `app/src/audio_io.rs`, `app/src/voice_parts.rs` |
| [docs/voice.md#how-it-is-checked](voice.md#how-it-is-checked) | - |
| [docs/voyager-command.md](voyager-command.md) | - |
| [docs/voyager-command.md#find-the-command](voyager-command.md#find-the-command) | `app/src/bin/voyager.rs`, `app/src/launch.rs` |
| [docs/voyager-command.md#find-where-you-are](voyager-command.md#find-where-you-are) | `app/src/vessel_socket.rs`, `app/src/vessel_overview.rs`, `contract/src/socket.rs` |
| [docs/voyager-command.md#start-a-program-as-a-vessel](voyager-command.md#start-a-program-as-a-vessel) | `app/src/adoption.rs`, `contract/src/place.rs`, `app/src/panels.rs` |
| [docs/voyager-command.md#read-the-dock](voyager-command.md#read-the-dock) | `app/src/voyager_agent/claude_focus.rs`, `contract/src/context.rs` |
| [docs/voyager-command.md#carry-a-reply-to-the-app](voyager-command.md#carry-a-reply-to-the-app) | `app/src/voyager_agent/claude_reply.rs`, `app/src/replies.rs` |
| [docs/voyager-command.md#load-the-plain-words-skills](voyager-command.md#load-the-plain-words-skills) | `app/src/voyager_agent/claude_focus.rs`, `app/src/voyager_agent/claude.rs` |
| [docs/voyager-command.md#if-you-are-voyager](voyager-command.md#if-you-are-voyager) | `app/src/spoken.rs`, `app/src/voyager_agent/claude.rs`, `app/src/voyager_agent/claude_focus.rs`, `app/src/voyager_agent/claude_reply.rs`, `app/src/replies.rs` |
| [docs/voyager-command.md#change-the-workspace](voyager-command.md#change-the-workspace) | `app/src/vessel_socket.rs`, `contract/src/lib.rs`, `app/src/families/structure.rs`, `app/src/change_sentence.rs`, `app/src/bin/voyager.rs`, `app/src/panels.rs` |
| [docs/voyager-command.md#create-and-navigate-vessels](voyager-command.md#create-and-navigate-vessels) | `app/src/vessel_socket.rs`, `contract/src/lib.rs`, `app/src/adoption.rs` |
| [docs/voyager-command.md#make-a-vessel-type](voyager-command.md#make-a-vessel-type) | `app/src/content/manifest/check.rs`, `contract/src/content.rs`, `contract/generated/contentManifest.schema.json`, `desktop/src/manifest_view.rs`, `app/src/content/manifest/registry.rs` |
| [docs/voyager-command.md#see-problems-and-keep-the-last-good-version](voyager-command.md#see-problems-and-keep-the-last-good-version) | `app/src/content/manifest/registry.rs`, `app/src/content/manifest/problem.rs` |
| [docs/voyager-command.md#look-without-moving-the-person](voyager-command.md#look-without-moving-the-person) | `app/src/vessel_socket.rs`, `app/src/context.rs` |
| [docs/voyager-command.md#use-a-vessels-content](voyager-command.md#use-a-vessels-content) | `app/src/vessel_socket.rs`, `app/src/content/manifest/operations.rs`, `contract/src/content.rs`, `app/src/bin/voyager.rs` |
| [docs/voyager-command.md#manage-git-worktrees](voyager-command.md#manage-git-worktrees) | `app/src/families/worktree.rs`, `app/src/families/worktree/git.rs`, `contract/src/worktree.rs`, `app/src/client_worktree.rs`, `app/src/bin/voyager.rs` |
| [docs/voyager-command.md#authority](voyager-command.md#authority) | `app/src/vessel_socket.rs`, `app/src/app_socket.rs`, `app/src/voyager_binding.rs` |
| [docs/workspace.md](workspace.md) | - |
| [docs/workspace.md#libraries-and-entry-points](workspace.md#libraries-and-entry-points) | `desktop/src/main.rs`, `desktop/src/shipped.rs`, `contract/src/bin/export.rs` |
| [docs/workspace.md#the-front-door](workspace.md#the-front-door) | `app/src/front_door.rs` |
| [docs/workspace.md#labelled-terminals-become-vessels](workspace.md#labelled-terminals-become-vessels) | `contract/src/place.rs`, `contract/src/caller.rs`, `app/src/activity.rs`, `app/src/adoption.rs`, `app/src/launch.rs`, `app/src/client_reply.rs`, `app/src/families/terminal/lifecycle.rs` |
| [docs/workspace.md#the-voyager-command](workspace.md#the-voyager-command) | `app/src/bin/voyager.rs`, `app/src/vessel_socket.rs`, `contract/src/socket.rs`, `app/src/change_sentence.rs`, `app/src/families/structure.rs`, `app/src/workspace.rs`, `app/src/launch.rs` |
| [docs/workspace.md#voyagers-binding](workspace.md#voyagers-binding) | `app/src/voyager_binding.rs`, `app/src/vessel_socket.rs`, `app/src/families/structure.rs`, `app/src/client_structure.rs` |
| [docs/workspace.md#voyagers-start](workspace.md#voyagers-start) | `app/src/client_voyager.rs`, `app/src/voyager_start.rs`, `app/src/voyager_agent.rs`, `app/src/voyager_agent/contract.rs`, `app/src/voyager_agent/claude.rs`, `app/src/voyager_agent/claude_focus.rs`, `app/src/voyager_agent/codex.rs`, `app/src/voyager_agent/codex_link.rs`, `app/src/voyager_agent/codex_run.rs`, `app/src/voyager_agent/codex_standin.rs`, `app/src/agent_programs.rs`, `app/src/spoken.rs`, `desktop/canvas/panel-view.ts` |
| [docs/workspace.md#voyagers-replies](workspace.md#voyagers-replies) | `app/src/replies.rs`, `app/src/spoken.rs`, `app/src/vessel_socket.rs`, `contract/src/reply.rs`, `app/src/voyager_agent/claude.rs`, `app/src/voyager_agent/claude_reply.rs`, `app/src/voyager_agent/codex_link.rs`, `app/src/voyager_agent/codex_run.rs` |
| [docs/workspace.md#how-a-turn-is-marked-spoken](workspace.md#how-a-turn-is-marked-spoken) | `app/src/spoken.rs`, `app/src/replies.rs`, `app/src/vessel_socket.rs`, `contract/src/socket.rs`, `app/src/voyager_agent/claude.rs`, `app/src/voyager_agent/claude_focus.rs`, `app/src/voyager_agent/codex.rs`, `app/src/voyager_agent/codex_link.rs`, `app/src/voyager_agent/codex_run.rs`, `app/src/voyager_start.rs` |
| [docs/workspace.md#what-the-caller-is-told](workspace.md#what-the-caller-is-told) | `app/src/client_reply.rs`, `app/src/client.rs`, `contract/src/lib.rs`, `desktop/canvas/status.ts` |
| [docs/workspace.md#settling-an-uncertain-result](workspace.md#settling-an-uncertain-result) | `app/src/layout_store.rs`, `app/src/client_terminal.rs`, `app/src/families/terminal.rs`, `app/src/client_reply.rs`, `app/src/front_door.rs` |
| [docs/workspace.md#structure-handling](workspace.md#structure-handling) | `app/src/families/structure.rs`, `app/src/client_owner.rs`, `app/src/client_structure.rs`, `app/src/client_worktree.rs` |
| [docs/workspace.md#a-save-in-flight](workspace.md#a-save-in-flight) | `app/src/client_structure.rs`, `app/src/client_owner.rs` |
| [docs/workspace.md#shared-panel-arrangements](workspace.md#shared-panel-arrangements) | `app/src/panels.rs`, `contract/src/panels.rs`, `app/src/workspace.rs`, `app/src/workspace/home.rs`, `app/src/scope.rs`, `app/src/families/terminal/lifecycle.rs`, `desktop/canvas/creation.ts` |
| [docs/workspace.md#pane-maximize-and-restore](workspace.md#pane-maximize-and-restore) | `app/src/panels.rs`, `contract/src/panels.rs`, `app/src/adoption.rs`, `desktop/canvas/panel-view.ts`, `desktop/canvas/main.ts` |
| [docs/workspace.md#outer-canvas](workspace.md#outer-canvas) | `contract/src/canvas.rs`, `app/src/canvas.rs`, `app/src/panels.rs`, `desktop/src/split.rs`, `desktop/canvas/canvas.json`, `desktop/canvas/main.ts`, `desktop/canvas/navigation-view.ts`, `desktop/canvas/panels.ts`, `desktop/canvas/regions.ts` |
| [docs/workspace.md#native-overlay-input](workspace.md#native-overlay-input) | `desktop/src/occluding.rs`, `desktop/src/split.rs`, `desktop/src/avatar.rs`, `desktop/patches/gpui-shell-native-overlay.patch`, `desktop/canvas/main.ts` |
| [docs/workspace.md#dock-context-metadata](workspace.md#dock-context-metadata) | `app/src/context.rs`, `app/src/observation.rs`, `desktop/canvas/observation.ts`, `desktop/src/split.rs`, `contract/build.cjs`, `contract/src/operations.rs`, `desktop/src/bridge.rs`, `desktop/typecheck.cjs`, `app/src/client_owner.rs`, `desktop/src/notice_listener.rs`, `desktop/canvas/panel-view.ts`, `desktop/canvas/main.ts`, `contract/src/observation.rs`, `desktop/src/bin/export-script-types.rs` |
| [docs/workspace.md#script-authoring-and-checking](workspace.md#script-authoring-and-checking) | `contract/build.cjs`, `contract/src/bin/export.rs`, `desktop/typecheck.cjs`, `desktop/src/text.rs`, `desktop/src/occluding.rs`, `desktop/canvas/chat.ts`, `app/src/panels.rs`, `desktop/src/avatar/click.rs` |
| [docs/workspace.md#sidebar-disclosure-and-content-menus](workspace.md#sidebar-disclosure-and-content-menus) | `desktop/canvas/chat.ts`, `desktop/canvas/navigation-view.ts`, `desktop/canvas/menu.ts`, `desktop/canvas/creation.ts`, `desktop/src/measure.rs`, `desktop/src/split.rs` |
| [docs/workspace.md#worktrees-and-home](workspace.md#worktrees-and-home) | `app/src/families/worktree.rs`, `app/src/families/worktree/git.rs`, `app/src/client_worktree.rs`, `desktop/canvas/worktrees.ts`, `desktop/canvas/menu.ts`, `desktop/canvas/navigation-view.ts`, `desktop/canvas/activity.ts`, `desktop/canvas/voyage-colours.ts` |
| [docs/workspace.md#confirmed-voyage-shutdown](workspace.md#confirmed-voyage-shutdown) | `app/src/families/voyage_close.rs`, `app/src/families/terminal/lifecycle.rs`, `app/src/client_reply.rs`, `app/src/client_structure.rs`, `contract/src/voyage_close.rs`, `desktop/canvas/voyage-close.ts`, `content/ui.ts` |
| [docs/workspace.md#activity-scope-and-portal-closure](workspace.md#activity-scope-and-portal-closure) | `desktop/canvas/activity.ts`, `desktop/canvas/agents.ts`, `contract/src/activity.rs`, `app/src/scope.rs`, `app/src/panels.rs`, `app/src/workspace.rs`, `app/src/context.rs`, `app/src/families/worktree.rs`, `desktop/canvas/creation.ts` |
| [docs/workspace.md#delayed-process-effects](workspace.md#delayed-process-effects) | `app/src/core_pending.rs`, `app/src/families/terminal.rs`, `app/src/front_door.rs` |
| [docs/workspace.md#restoring-a-decorated-linux-window](workspace.md#restoring-a-decorated-linux-window) | `desktop/canvas/navigation-view.ts`, `desktop/src/window_frame.rs`, `desktop/patches/gpui-shell-window-drag.patch` |
| [docs/workspace.md#restoring-the-window-position](workspace.md#restoring-the-window-position) | `desktop/src/platform.rs`, `desktop/src/lifecycle.rs` |
| [docs/workspace.md#tested-core-upgrade](workspace.md#tested-core-upgrade) | `app/src/core_hello.rs`, `app/src/client_ready.rs`, `distribution/core-version` |
| [docs/workspace.md#install-and-daily-start](workspace.md#install-and-daily-start) | `app/src/install.rs`, `app/src/release.rs`, `app/src/app_start.rs`, `app/src/launch.rs`, `app/src/bin/voyager.rs`, `desktop/src/banner.rs`, `desktop/src/avatar.rs`, `desktop/src/quit.rs`, `distribution/install.sh` |
| [docs/workspace.md#the-ready-gate](workspace.md#the-ready-gate) | `app/src/profile_lock.rs`, `app/src/client_ready.rs`, `app/src/app_socket.rs`, `app/src/client_service.rs`, `app/src/client_owner.rs`, `app/src/core_hello.rs`, `desktop/src/lib.rs`, `desktop/src/main.rs` |
| [docs/workspace.md#navigation-and-the-structure-revision](workspace.md#navigation-and-the-structure-revision) | `contract/src/lib.rs`, `app/src/layout_store.rs`, `app/src/families/structure.rs`, `app/src/workspace.rs`, `app/src/client_structure.rs`, `app/src/administrator.rs`, `desktop/canvas/panel-view.ts`, `desktop/canvas/panels.ts` |
| [docs/workspace.md#each-part-has-its-own-revision](workspace.md#each-part-has-its-own-revision) | `app/src/layout_parts.rs`, `app/src/layout_store.rs`, `app/src/client_structure.rs`, `app/src/families/structure.rs` |
| [docs/workspace.md#the-stored-layout-across-builds](workspace.md#the-stored-layout-across-builds) | `app/src/layout_store.rs`, `contract/src/layout_document.rs` |
| [tests/native/README.md](../tests/native/README.md) | - |
| [tests/native/README.md#how-a-change-is-verified](../tests/native/README.md#how-a-change-is-verified) | `tests/native/src/declared_invariants.rs`, `tests/native/src/features.rs`, `tests/architecture/features.cjs`, `tests/architecture/gate.cjs`, `tests/architecture/vocabulary.cjs`, `scripts/ci-steps-local.cjs` |
| [tests/native/README.md#environment-scope-and-maintenance](../tests/native/README.md#environment-scope-and-maintenance) | `tests/native/src/lifecycle.rs` |
| [tests/native/README.md#feature-registry](../tests/native/README.md#feature-registry) | `tests/native/src/features.rs` |
| [tests/native/README.md#declared-invariants](../tests/native/README.md#declared-invariants) | `tests/native/src/declared_invariants.rs` |
| [tests/native/README.md#journeys](../tests/native/README.md#journeys) | `tests/native/src/journey.rs`, `tests/native/src/journey/core_events.rs`, `tests/native/src/journey/adopt_by_label.rs`, `tests/native/src/journey/agent_split.rs`, `tests/native/src/journey/terminal_agent.rs`, `tests/native/src/journey/worktrees.rs`, `tests/native/src/journey/outcomes.rs`, `tests/native/src/journey/avatar_drag.rs`, `tests/native/src/native.rs`, `tests/native/src/native/**`, `tests/native/src/main.rs`, `tests/native/src/request_relay.rs`, `tests/native/src/x11.rs` |
| [tests/native/README.md#profile-fixtures-live-edits-and-a-second-build](../tests/native/README.md#profile-fixtures-live-edits-and-a-second-build) | `tests/native/src/native.rs`, `tests/native/src/profile.rs`, `tests/native/src/journey/profile.rs`, `tests/native/src/main.rs` |
| [tests/native/README.md#battery](../tests/native/README.md#battery) | `tests/native/src/battery.rs` |
| [tests/native/README.md#manifest-vessels](../tests/native/README.md#manifest-vessels) | `tests/native/src/journey/manifest_vessel.rs` |
| [tests/native/README.md#canvas-stack](../tests/native/README.md#canvas-stack) | `tests/native/src/journey/canvas_stack.rs` |
| [tests/native/README.md#profile-updates](../tests/native/README.md#profile-updates) | `tests/native/src/journey/profile_updates.rs` |
| [tests/native/README.md#client-decorations-and-window-requests](../tests/native/README.md#client-decorations-and-window-requests) | `tests/native/src/x11.rs`, `tests/native/src/x11/requests.rs`, `tests/native/src/x11/compositor.rs` |
| [tests/native/README.md#stand-in-provider](../tests/native/README.md#stand-in-provider) | `tests/native/src/provider.rs`, `tests/native/src/journey/chat.rs`, `app/src/codex_protocol.rs` |
| [tests/native/README.md#codex-stand-in](../tests/native/README.md#codex-stand-in) | `tests/native/src/model.rs`, `tests/native/src/codex.rs`, `tests/native/src/codex/**`, `tests/native/src/journey/codex_voyager.rs` |
| [tests/native/README.md#core-reply-relay](../tests/native/README.md#core-reply-relay) | `tests/native/src/core_relay.rs`, `tests/native/src/journey/slow_save.rs`, `tests/native/src/journey/slow_list.rs`, `tests/native/src/journey/home_create.rs`, `tests/native/src/journey/chat.rs` |
| [tests/native/README.md#audio](../tests/native/README.md#audio) | `tests/native/src/audio.rs`, `tests/native/src/audio/exchange.rs`, `tests/native/src/audio/judge.rs`, `tests/native/src/audio/speech.rs`, `tests/native/src/audio/selftest.rs` |
| [tests/native/README.md#the-voice-journey](../tests/native/README.md#the-voice-journey) | `tests/native/src/journey/voice.rs`, `tests/native/src/audio/voice.rs`, `tests/native/src/audio/engine.rs`, `tests/native/src/audio/room.rs` |
| [tests/native/README.md#talking-over-a-reply](../tests/native/README.md#talking-over-a-reply) | `tests/native/src/journey/voice_talk_over.rs`, `tests/native/src/audio/voice.rs` |
| [tests/native/README.md#daily-start](../tests/native/README.md#daily-start) | `tests/native/src/journey/daily_start.rs`, `tests/native/src/native/install.rs` |
| [tests/native/README.md#release-update](../tests/native/README.md#release-update) | `tests/native/src/journey/release_update.rs`, `tests/native/src/native/install.rs`, `tests/native/src/native/loopback.rs` |
| [tests/native/README.md#negative-controls](../tests/native/README.md#negative-controls) | `tests/native/src/journey/arrangement.rs`, `tests/native/src/journey/chat.rs`, `tests/native/src/journey/home_create.rs`, `tests/native/src/journey/portals.rs`, `tests/native/src/journey/quit_restore.rs`, `tests/native/src/journey/slow_list.rs`, `tests/native/src/journey/slow_save.rs`, `tests/native/src/journey/input.rs`, `tests/native/src/journey/scrolling.rs`, `tests/native/src/journey/voyage_close.rs`, `tests/native/src/journey/voyager_command.rs`, `tests/native/src/journey/adopt_by_label.rs`, `tests/native/src/journey/agent_split.rs`, `tests/native/src/journey/core_events.rs`, `tests/native/src/journey/outcomes.rs`, `tests/native/src/journey/workspace.rs`, `tests/native/src/journey/worktrees.rs`, `tests/native/src/journey/socket_dock.rs`, `tests/native/src/journey/workspace/**` |
| [tests/native/README.md#frame-probe](../tests/native/README.md#frame-probe) | `tests/native/src/frames.rs`, `tests/native/src/journey/input.rs` |
| [tests/native/README.md#build-and-inspect](../tests/native/README.md#build-and-inspect) | `tests/native/src/system.rs`, `tests/native/src/scratch.rs` |
| [tests/native/README.md#hermetic-runs](../tests/native/README.md#hermetic-runs) | `tests/native/src/sandbox.rs`, `tests/native/src/system.rs` |
| [tests/native/README.md#one-implementation-and-one-result-contract](../tests/native/README.md#one-implementation-and-one-result-contract) | `tests/native/src/native.rs`, `tests/native/src/native/**`, `tests/native/src/system.rs`, `tests/native/src/x11.rs`, `tests/native/src/x11/**`, `tests/native/src/inspection.rs`, `tests/native/src/journey/layout.rs`, `tests/native/src/journey/input.rs`, `tests/native/src/journey/workspace.rs`, `app/src/core_pending.rs`, `app/src/release.rs` |
| [tests/native/README.md#running-chosen-cases](../tests/native/README.md#running-chosen-cases) | `tests/native/src/journey.rs`, `tests/native/src/manifest.rs` |
| [tests/native/README.md#run-roles-and-the-verdict-manifest](../tests/native/README.md#run-roles-and-the-verdict-manifest) | `tests/native/src/main.rs`, `tests/native/src/manifest.rs`, `tests/native/src/native.rs`, `tests/native/src/diagnosis.rs` |
| [tests/native/README.md#finite-verification](../tests/native/README.md#finite-verification) | `tests/native/src/proof.rs`, `tests/native/src/lifecycle.rs` |
| [tests/native/README.md#etc-orthogonality-and-dry](../tests/native/README.md#etc-orthogonality-and-dry) | - |
| [tests/native/README.md#inspected-sources](../tests/native/README.md#inspected-sources) | `tests/native/src/journey/scrolling.rs`, `tests/native/src/journey/input.rs`, `tests/native/src/probe.rs`, `tests/native/src/native/terminal.rs` |
| [tests/native/README.md#retained-python-journey-reference](../tests/native/README.md#retained-python-journey-reference) | `prove.py` |

These paths are described by no doc:

| Path | Why |
| --- | --- |
| `app/src/alone.rs` | Runs one unit test again in a process of its own. CONTRIBUTING.md describes it, and the doc map covers the README and the guides only. |
| `app/skills/LICENSE-pstack` | The licence of the skill files the app ships, copied as published. |
| `app/src/http1.rs` | A small HTTP/1.1 client for the local voice engine. docs/voice.md describes the engine's requests, not the client. |
| `app/src/lib.rs` | Declares the app crate's modules. |
| `app/src/vessel_type.rs` | One constant, the Agents page's Vessel type name. |
| `contract/Cargo.toml` | The contract crate's manifest. |
| `contract/generated/**` | npm run contract:generate writes these from contract/src, and contract:check keeps them equal to it. |
| `desktop/*-fixture.cjs` | Fixtures for the desktop Node tests. |
| `desktop/assets/**` | Images drawn by the app. docs/avatar.md describes the avatar's frames by what they show, not by file. |
| `desktop/canvas/*.js` | The TypeScript compiler writes each one from the .ts file of the same name, which the doc sections name. |
| `desktop/canvas/*.svg` | Icons. No doc describes an icon's drawing. |
| `desktop/canvas/icons-*.txt` | The icons' licence and notice text, copied as published. |
| `desktop/script-types.json` | npm run scripts:generate writes it from the native registrations, and npm test fails when it differs. |
| `desktop/src/brand.rs` | Loads the brand images that desktop/assets holds. |
| `desktop/tsconfig.json` | TypeScript compiler settings for the canvas scripts. |
| `scripts/changed.cjs` | Lists the files a branch changes for the comment and prose checks, which CONTRIBUTING.md describes. |
| `scripts/comments-check.cjs` | The comment check. CONTRIBUTING.md describes it, and the doc map covers the README and the guides only. |
| `scripts/notices*` | Builds THIRD-PARTY-NOTICES. CONTRIBUTING.md describes it, and the doc map covers the README and the guides only. |
| `scripts/prose-check.cjs` | The prose check. CONTRIBUTING.md describes it, and the doc map covers the README and the guides only. |

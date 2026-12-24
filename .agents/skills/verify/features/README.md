# Feature map

Generated from [tests/native/features.toml](../../../../tests/native/features.toml).
Edit the registry, then run `voyager-verification features --write`. The `--check`
mode fails when this table is stale. `covered` means a native journey proves the
tier. `none` means nothing does.

<!-- features:begin -->
| Feature | Behavior | Performance | Visual | Debug | Native journeys | Platforms |
| --- | --- | --- | --- | --- | --- | --- |
| Voyages | covered | none | none | covered | workspace | linux |
| Fleets | covered | none | none | covered | workspace | linux |
| Fleet arrangement | covered | none | none | covered | arrangement | linux |
| Vessels | covered | none | none | covered | workspace | linux |
| Agent Vessels | covered | none | none | none | terminal-agent | linux |
| Portals | covered | none | none | covered | portals | linux |
| Split / resize / maximize | covered | none | none | covered | arrangement | linux |
| Terminal I/O | covered | none | covered | covered | terminal-input | linux |
| Terminal scroll | covered | none | covered | covered | terminal-scrolling | linux |
| Selection | covered | none | covered | covered | terminal-input | linux |
| Clipboard | covered | none | none | covered | terminal-input | linux |
| Avatar docking / drag | none | none | none | none | avatar-drag, socket-dock | linux |
| Chat | covered | none | covered | covered | chat | linux |
| Voice | covered | none | none | covered | voice, voice-talk-over | linux |
| Layouts / Home | covered | none | none | none | arrangement | linux |
| Worktrees | covered | none | none | covered | worktrees | linux |
| Close Voyage / quit / restore | covered | none | none | covered | quit-restore, voyage-close, daily-start, release-update | linux |
| Window drag bar | covered | none | none | covered | workspace | linux |
| Profile theme | covered | none | none | covered | profile | linux |
| Profile updates | covered | none | none | covered | profile-updates | linux |
| Manifest Vessels | covered | none | none | none | manifest-vessel | linux |
| Scripts live edit | covered | none | covered | none | canvas-stack | linux |
| Stored layout across builds | covered | none | none | covered | layout-compat, layout-refused, layout-corrupt | linux |
| Front door | covered | none | none | covered | slow-save | linux |
| Refused and uncertain results | covered | none | none | covered | outcomes | linux |
| Core reports and slow reads | covered | none | none | covered | core-events, slow-list | linux |
| Labelled programs as Vessels | covered | none | none | covered | adopt-by-label, socket-dock, agent-split, home-create | linux |
| Voyager without its command | covered | none | none | covered | voyager-command | linux |
| Settings | covered | none | none | covered | settings | linux |
| Codex Voyager | covered | none | none | covered | codex-voyager | linux |
| Claude Voyager | covered | none | none | covered | claude-voyager | linux |
| Voyager keeps its conversation across an agent switch | covered | none | none | covered | agent-switch | linux |
| Verification environment | none | none | none | none | - | linux |
<!-- features:end -->

The recipes are [terminal-scrolling.md](terminal-scrolling.md),
[workspace.md](workspace.md), [quit-restore.md](quit-restore.md) and
[terminal-input.md](terminal-input.md).

The table says which features a native journey covers. `terminal-scrolling`
proves Terminal scroll. `workspace` proves Voyages, Fleets and Vessels, and
only the actions that its recipe lists. Those are create, switch and rename a
Voyage or a Fleet, and split and rename a terminal Vessel. `terminal-input`
proves Terminal I/O and Selection, and only the checks that its recipe lists.
It also drives copy and paste in a terminal. A tier the table marks `none` has
no journey. Add a mapped feature only with
source entry points, prerequisites, actual actions and observable success. No
fixture-private design or hidden pass criterion belongs in another feature's
script.

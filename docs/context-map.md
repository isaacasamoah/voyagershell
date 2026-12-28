# Context map

Generated from `tests/architecture/vocabulary.yaml` by `npm run vocabulary:generate`. Edit the table, then regenerate.

The app is split into bounded contexts. A bounded context is one area of the
app with its own files and its own words. Each context below owns the files
and the words listed with it. A context defines its own words and may use the
words of another context that it lists.

## Core adapter

Connects the application to Herdr Core. Core owns terminals, screens and processes.

Owns files:

- `app/src/core.rs`
- `app/src/core/connection.rs`
- `app/src/core_endpoint.rs`
- `app/src/core/hello.rs`
- `app/src/core/pending.rs`
- `app/src/core/reader.rs`
- `app/src/core_state.rs`
- `app/src/core/viewer.rs`
- `app/src/wire.rs`
- `app/src/core/adapter_tests.rs`
- `app/src/core/scripted.rs`
- `app/src/core/slot_tests.rs`
- `app/tests/core_slots.rs`
- `app/tests/viewer_streams.rs`
- `app/tests/wire.rs`

It owns the words Core, Core session, Core terminal, Program.

It uses no words.

## Application queue and front door

Takes every request from a view, a Vessel or an agent, orders the effects and reports each outcome.

Owns files:

- `app/src/client.rs`
- `app/src/voyager.rs`
- `app/src/voyager/agent.rs`
- `app/src/voyager/agent/claude.rs`
- `app/src/voyager/agent/claude_focus.rs`
- `app/src/voyager/agent/claude_reply.rs`
- `app/src/voyager/agent/contract.rs`
- `app/src/voyager/agent/tests.rs`
- `app/src/voyager/agent/codex.rs`
- `app/src/voyager/agent/codex/tests.rs`
- `app/src/voyager/agent/codex_link.rs`
- `app/src/voyager/agent/codex_link/tests.rs`
- `app/src/voyager/agent/codex_run.rs`
- `app/src/voyager/agent/codex_run/tests.rs`
- `app/src/voyager/agent/codex_standin.rs`
- `app/src/client/core_calls.rs`
- `app/src/client/owner.rs`
- `app/src/client/owner/tests.rs`
- `app/src/client/owner/scripted_tests.rs`
- `app/src/core_session.rs`
- `app/src/client/owner/structure_calls.rs`
- `app/src/client/owner/worktree_calls.rs`
- `app/src/client/reply.rs`
- `app/src/client/service.rs`
- `app/src/client/terminal_start.rs`
- `app/src/client/content_admission_tests.rs`
- `app/src/adoption.rs`
- `app/src/vessel_socket.rs`
- `app/src/vessel_socket/tests.rs`
- `app/src/vessel_socket/wiring_tests.rs`
- `app/src/vessel_socket/authority_tests.rs`
- `app/src/offered.rs`
- `app/src/voyager/cli.rs`
- `app/src/voyager/cli/tests.rs`
- `app/src/vessel_overview.rs`
- `app/src/voyager/binding.rs`
- `app/src/voyager/start.rs`
- `app/src/client/owner/voyager_calls.rs`
- `app/src/client/owner/voyager_calls/tests.rs`
- `app/src/voyager/agent/transcript.rs`
- `app/src/voyager/agent/transcript_tests.rs`
- `app/src/voyager/handoff.rs`
- `app/src/voyager/handoff/tests.rs`
- `app/tests/voyager_start.rs`
- `app/src/replies.rs`
- `app/tests/voyager_reply.rs`
- `app/tests/voyager_unbound.rs`
- `app/tests/voyager_install.rs`
- `app/src/spoken.rs`
- `app/src/bin/voyager.rs`
- `app/src/change_sentence.rs`
- `app/src/change_sentence/tests.rs`
- `contract/src/socket.rs`
- `contract/src/reply.rs`
- `app/src/front_door.rs`
- `app/src/layout_store.rs`
- `app/src/families.rs`
- `app/src/families/terminal.rs`
- `app/src/launch.rs`
- `app/src/install.rs`
- `app/src/install/tests.rs`
- `app/src/release.rs`
- `app/src/release/tests.rs`
- `app/src/session_name.rs`
- `app/src/app_socket.rs`
- `app/src/app_start.rs`
- `app/src/profile_agents.rs`
- `app/src/profile_lock.rs`
- `app/src/alone.rs`
- `app/src/folders.rs`
- `app/src/client/ready.rs`
- `app/tests/ready_gate.rs`
- `app/tests/profile_open.rs`
- `app/src/agent_programs.rs`
- `app/src/activity.rs`
- `app/src/activity/fact.rs`
- `app/src/diagnostics.rs`
- `app/src/observation.rs`
- `app/src/lib.rs`
- `app/src/families/terminal/lifecycle.rs`
- `app/src/families/structure.rs`
- `app/src/families/voyage_close.rs`
- `app/src/families/worktree.rs`
- `app/src/families/worktree/git.rs`
- `app/src/tests.rs`
- `app/src/dock_tests.rs`
- `app/tests/exit_events.rs`
- `app/tests/front_door.rs`
- `app/tests/launch.rs`
- `app/tests/quit.rs`
- `app/tests/selected_stop.rs`
- `contract/src/activity.rs`
- `contract/src/caller.rs`
- `contract/src/launch.rs`
- `contract/src/observation.rs`
- `contract/src/operations.rs`
- `app/src/client/restart.rs`
- `app/src/client/owner/restart_calls.rs`
- `app/src/client/restart/tests.rs`
- `contract/src/settings.rs`
- `app/src/settings.rs`
- `app/src/settings/choices.rs`
- `app/src/settings/live.rs`
- `app/src/settings/splice.rs`
- `app/src/prompts.rs`
- `app/src/prompts/tests.rs`

It owns the words Queue, Operation, Refusal, Uncertain effect, Reply marker, VOYAGER_BACKGROUND, Settings.

It uses the words Placement, Vessel, Context, Core terminal, Program.

## Placement

Decides where each Vessel sits and which Context a request carries.

Owns files:

- `app/src/workspace.rs`
- `app/src/workspace/`
- `app/src/layout_parts.rs`
- `app/src/scope.rs`
- `app/src/context.rs`
- `app/src/panels.rs`
- `app/src/panels/tests.rs`
- `app/src/canvas.rs`
- `contract/src/lib.rs`
- `contract/src/place.rs`
- `contract/src/layout_document.rs`
- `contract/tests/layout_compat.rs`
- `contract/tests/handoff.rs`
- `contract/tests/layout_document.rs`
- `contract/tests/reply.rs`
- `contract/src/panels.rs`
- `contract/src/canvas.rs`
- `contract/src/context.rs`
- `contract/src/voyage_close.rs`
- `contract/src/worktree.rs`
- `app/tests/canvas.rs`
- `app/tests/maximize.rs`
- `app/tests/shared_panels.rs`
- `app/tests/navigation.rs`
- `app/tests/revisions.rs`
- `app/tests/voyage_close.rs`
- `contract/src/bin/export.rs`
- `contract/tests/panels.rs`
- `contract/generated/workspace.ts`

It owns the words Voyage, Fleet, Placement, Portal, Arrangement, Layout, Context, Overwatch, Region.

It uses the words Vessel.

## Content

Owns Vessel types, Vessel packages, Vessel data and the link from a Vessel to its backend.

Owns files:

- `app/src/content.rs`
- `app/src/content/`
- `app/src/vessel_type.rs`
- `contract/src/content.rs`
- `content/`
- `app/tests/content.rs`
- `app/tests/vessel_packages.rs`

It owns the words Vessel, Vessel type, Vessel package, Backend, Description.

It uses the words Placement, Core terminal.

## Voice and Voyager adapters

Hears and speaks for the person and carries their words to Voyager through its adapter. The chat window's record lives here too.

Owns files:

- `app/src/chat.rs`
- `app/src/chat/tests.rs`
- `app/src/voice.rs`
- `app/src/voice/speech.rs`
- `app/src/voice/speech/ack_tests.rs`
- `app/src/voice/omni.rs`
- `app/src/voice/omni/tests.rs`
- `app/src/voice/audio_io.rs`
- `app/src/voice/audio_io/tests.rs`
- `app/src/voice/silero.rs`
- `app/src/voice/http1.rs`
- `app/src/voice/adapter.rs`
- `app/src/voice/layer.rs`
- `app/src/voice/layer/decide.rs`
- `app/src/voice/layer/tests/busy.rs`
- `app/src/voice/layer/tests.rs`
- `app/src/voice/layer/tests/talk_over.rs`
- `app/src/voice/layer/tests/pieces.rs`
- `app/src/voice/layer/tests/lines.rs`
- `app/src/voice/pieces.rs`
- `app/src/voyager_adapter.rs`
- `app/src/voyager_adapter/claude.rs`
- `app/src/voyager_adapter/codex.rs`
- `app/src/voyager_adapter/codex_tests.rs`
- `app/src/voyager_adapter/contract.rs`
- `app/src/voyager_adapter/tests.rs`
- `app/src/voyager_adapter/tests/program.rs`
- `app/src/voice/reply.rs`
- `app/src/voice/parts.rs`
- `app/src/voice/speaker.rs`
- `app/src/voice/talk_over.rs`
- `app/tests/voice_engine.rs`
- `contract/src/administrator.rs`
- `contract/src/conversation.rs`
- `contract/generated/conversation.ts`

It owns no words.

It uses the words Context, Operation, Vessel, Placement.

## Desktop presentation

Draws the Canvas and the Avatar and binds the native window to the application owners.

Owns files:

- `desktop/build.rs`
- `desktop/sdk/`
- `desktop/src/`
- `desktop/canvas/`
- `contract/src/avatar_animation.rs`
- `contract/src/inspection.rs`

It owns the words Canvas, Panel, Avatar, Dock, Profile.

It uses the words Placement, Portal, Vessel, Context, Operation, Core terminal, Region.

## Verification

Drives the real app on an owned display and keeps the architecture checks.

Owns files:

- `tests/native/`
- `tests/architecture/`

It owns the words Journey, Fixture, Control, Evidence.

It uses the words Voyage, Fleet, Vessel, Placement, Portal, Canvas.

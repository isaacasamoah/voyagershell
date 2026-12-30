# Context map

Generated from `tests/architecture/vocabulary.yaml` by `npm run vocabulary:generate`. Edit the table, then regenerate.

The app is split into bounded contexts. A bounded context is one area of the
app with its own files and its own words. Each context below owns the files
and the words listed with it. A context defines its own words and may use the
words of another context that it lists. A path that ends in neither a slash nor
an extension is a Rust module, which is its file and its folder. The architecture
check fails when code in one context uses a context it may not use.

## Shared contract

The types that views, Vessels, agents and the voyager command exchange with the application, and the files generated from them.

Its code may use no other context.

Owns files:

- `contract/src/`
- `contract/generated/`

It owns no words.

It uses the words Voyage, Fleet, Placement, Portal, Layout, Context, Region, Vessel, Vessel type, Operation, Entry, Plan, Settings, Core terminal, Program.

## Core adapter

Connects the application to Herdr Core. Core owns terminals, screens and processes.

Its code may use Shared contract.

Owns files:

- `app/src/core`
- `app/src/core_endpoint`
- `app/src/core_shapes`
- `app/src/core_state`
- `app/src/wire`
- `app/src/activity`
- `app/src/agent_programs`
- `app/src/diagnostics`

It owns the words Core, Core session, Core terminal, Program.

It uses no words.

## Application queue and front door

Takes every request from a view, a Vessel or an agent, orders the effects and reports each outcome.

Its code may use Core adapter, Placement, Content, Shared contract.

Owns files:

- `app/src/lib`
- `app/src/bin`
- `app/src/client`
- `app/src/front_door`
- `app/src/families`
- `app/src/replies`
- `app/src/spoken`
- `app/src/change_sentence`
- `app/src/observation`
- `app/src/offered`
- `app/src/adoption`
- `app/src/layout_store`
- `app/src/voyager`
- `app/src/vessel_socket`
- `app/src/vessel_overview`
- `app/src/settings`
- `app/src/prompts`
- `app/src/launch`
- `app/src/install`
- `app/src/release`
- `app/src/folders`
- `app/src/session_name`
- `app/src/app_socket`
- `app/src/app_start`
- `app/src/profile_agents`
- `app/src/profile_lock`
- `app/src/core_session`
- `app/src/alone`
- `app/src/bus`
- `app/src/tests`
- `app/src/dock_tests`

It owns the words Queue, Bus, Entry, Record, Plan, Operation, Refusal, Uncertain effect, Reply marker, Read-aloud mark, Joined mark, VOYAGER_BACKGROUND, Settings.

It uses the words Placement, Vessel, Context, Core terminal, Program.

## Placement

Decides where each Vessel sits and which Context a request carries.

Its code may use Core adapter, Content, Shared contract.

Owns files:

- `app/src/workspace`
- `app/src/layout_parts`
- `app/src/scope`
- `app/src/context`
- `app/src/panels`
- `app/src/canvas`

It owns the words Voyage, Fleet, Placement, Portal, Arrangement, Layout, Context, Overwatch, Region.

It uses the words Vessel.

## Content

Owns Vessel types, Vessel packages, Vessel data and the link from a Vessel to its backend.

Its code may use Placement, Shared contract.

Owns files:

- `app/src/content`
- `app/src/vessel_type`
- `content/`

It owns the words Vessel, Vessel type, Vessel package, Backend, Description.

It uses the words Placement, Core terminal.

## Voice and Voyager adapters

Hears and speaks for the person and carries their words to Voyager through its adapter. The chat window's record lives here too.

Its code may use Application queue and front door, Core adapter, Placement, Shared contract.

Owns files:

- `app/src/chat`
- `app/src/voice`
- `app/src/voyager_adapter`

It owns no words.

It uses the words Context, Operation, Vessel, Placement.

## Desktop presentation

Draws the Canvas and the Avatar and binds the native window to the application owners.

Its code may use Application queue and front door, Voice and Voyager adapters, Core adapter, Placement, Content, Shared contract.

Owns files:

- `desktop/`

It owns the words Canvas, Panel, Avatar, Dock, Profile.

It uses the words Placement, Portal, Vessel, Context, Operation, Core terminal, Region.

## Verification

Drives the real app on an owned display, tests each crate from outside and keeps the architecture checks.

Its code may use no other context.

Owns files:

- `tests/`
- `app/tests/`
- `contract/tests/`

It owns the words Journey, Fixture, Control, Evidence.

It uses the words Voyage, Fleet, Vessel, Placement, Portal, Canvas.

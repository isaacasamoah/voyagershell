# Front door under a slow save

## Sub-features

Every request to the app passes one front door. A request that changes nothing
is answered while Core is slow to confirm a layout save. A request that changes
something waits its turn behind that save and is then judged against the saved
layout.

## How to get to it (user POV)

Open the isolated fixture app with Core's `doc.set` replies held. Create a
Fleet from the Fleet strip. While the app waits for Core, Voyager inspects the
workspace, or renames a Fleet, with `voyager do workspace`.

## Driving it with the maintained fixture

Follow the exact doctor and run commands in ../SKILL.md with
`--journey slow-core-save`. The Rust journey in
tests/native/src/journey/slow_save.rs owns the recipe. The journey declares
`doc.set=1500`, so no `--core-delay` is needed. A `--core-delay` that holds
`doc.set` for at least 1000 ms replaces it. The app admits requests in
app/src/front_door.rs and sends the save from the owner in app/src/client/owner/structure_calls.rs.

- `a-voyager-inspect-is-answered-while-core-holds-a-fleet-save` creates a Fleet from the canvas and reads
  Core directly until Core holds it. The relay still holds Core's reply, so the
  app's save is in flight. The journey then runs one inspect from Voyager's
  terminal with `voyager do workspace`. The app must return Applied, and the
  driver must have that reply before the relay's `releasedAtMs` for the save
  and in under a quarter of the hold. `inspect` records the round trip.
- `a-voyager-rename-waits-for-the-held-fleet-save-then-applies` inspects first, creates a second Fleet the
  same way, then sends Voyager's rename of the inspected Fleet with the version
  from that inspect. The driver must have the reply at or after
  `releasedAtMs`. The rename must apply, because the new Fleet changed only its
  Voyage, and Core must hold the Fleet under the new name and exactly one new
  Fleet.

## What a failure means

A product failure in the first case means that the app's owner waited for Core
before it took the inspect. A product failure in the second case means that a
change ran during the save, or ran against a layout the app had not saved yet.

The run ends `inconclusive`, blamed on the verifier, when `doc.set` is held for
under 1000 ms, or when the driver sent Voyager's call after the save was
released. In both the two never overlapped, so the app was not tested.

## Known gaps

- Only the layout save of a canvas Fleet create is held in flight. The saves
  that open the new Fleet's terminal still block the app's owner.
- One call from Voyager is sent during each held save. The app's list of waiting
  changes is never filled, so the busy refusal is not reached.
- Quit during a held save is not driven.

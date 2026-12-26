use super::chat::saved_name;
use super::voyager_do::Voyager;
use super::{Cases, Verdict, cases};
use crate::inspection::Target;
use crate::native::{Native, fleets};
use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use std::fs;
use voyager_contract::FleetId;

cases! {
    InspectDuringSave serves Principle::ResponsiveAtAnyLoad => "a-voyager-inspect-is-answered-while-core-holds-a-fleet-save",
    EffectAfterSave => "a-voyager-rename-waits-for-the-held-fleet-save-then-applies",
}

pub const CONTROL: Case = Case::InspectDuringSave;
pub const HOLD: &str = "doc.set=1500";

const METHOD: &str = "doc.set";
const LEAST_HOLD_MS: u64 = 1000;
const LEDGER: &str = "core-relay.jsonl";
const RENAMED: &str = "Renamed During Save";

struct Held {
    line: Value,
    released: u64,
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let hold = native
        .system
        .held(METHOD)
        .map_or(0, |hold| hold.as_millis() as u64);
    ensure!(
        hold >= LEAST_HOLD_MS,
        "The slow-core-save journey needs Core's {METHOD} replies held for at least {LEAST_HOLD_MS} ms, and this run holds them for {hold} ms"
    );
    let voyager = Voyager::bound(native, "slow-core-save")?;
    let inspected = cases.make(native, Case::InspectDuringSave, |native| {
        let before = fleet_count(native)?;
        let born = create_fleet(native)?;
        let inspect = voyager.inspect(native)?;
        let asked = inspect.sent_at_ms;
        let answered = asked + inspect.round_trip_ms;
        rest(native, &born)?;
        let held = held_save(native, asked)?;
        let verdict = Verdict::new()
            .expect(
                "one inspect from Voyager's voyager command returned Applied",
                inspect.applied(),
            )
            .expect(
                "the inspect was answered before Core's held reply to the Fleet's save was released",
                answered < held.released,
            )
            .expect(
                "the inspect's round trip is under a quarter of the hold",
                inspect.round_trip_ms * 4 < hold,
            )
            .expect(
                "Core holds exactly one new Fleet",
                fleet_count(native)? == before + 1,
            )
            .observed("inspect", &inspect)?
            .observed("heldSave", &held.line)?
            .observed("askedAtMs", asked)?
            .observed("answeredAtMs", answered)?;
        Ok((verdict, Some(())))
    })?;
    if inspected.is_none() {
        return Ok(());
    }
    cases.check(native, Case::EffectAfterSave, |native| {
        let seen = voyager.inspect(native)?;
        let fleet = seen
            .layout()?
            .selected_fleet
            .context("The inspected layout has no selected Fleet")?;
        let named = saved_name(native, &fleet)?;
        let before = fleet_count(native)?;
        let born = create_fleet(native)?;
        let renamed = voyager.workspace(
            native,
            seen.version(),
            json!({"operation":"rename","target":{"kind":"fleet","id":fleet.0},"name":RENAMED}),
        )?;
        let asked = renamed.sent_at_ms;
        let answered = asked + renamed.round_trip_ms;
        rest(native, &born)?;
        let held = held_save(native, asked)?;
        Verdict::new()
            .expect(
                "Voyager's rename was answered only after Core's held reply to the Fleet's save was released",
                answered >= held.released,
            )
            .expect(
                "the rename of the inspected Fleet applied, because the new Fleet changed only its Voyage",
                renamed.applied(),
            )
            .expect(
                "Core holds the inspected Fleet under the scripted name and exactly one new Fleet",
                saved_name(native, &fleet)?.as_deref() == Some(RENAMED)
                    && fleet_count(native)? == before + 1,
            )
            .observed("named", &named)?
            .observed("renamed", &renamed)?
            .observed("heldSave", &held.line)?
            .observed("askedAtMs", asked)?
            .observed("answeredAtMs", answered)
    })
}

fn fleet_count(native: &Native) -> Result<usize> {
    let (_, layout) = native
        .document()?
        .context("The layout document is missing")?;
    Ok(fleets(&layout).count())
}

fn create_fleet(native: &Native) -> Result<FleetId> {
    let (_, before) = native
        .document()?
        .context("The layout document is missing")?;
    let voyage = before
        .voyages
        .first()
        .context("The layout has no Voyage")?
        .id
        .clone();
    let known: Vec<FleetId> = fleets(&before).map(|fleet| fleet.id.clone()).collect();
    native.click(&Target::create_fleet(&voyage))?;
    native.click(&Target::worker("terminal"))?;
    native
        .watch(|native| {
            Ok(native.document()?.and_then(|(_, layout)| {
                fleets(&layout)
                    .find(|fleet| !known.contains(&fleet.id))
                    .map(|fleet| fleet.id.clone())
            }))
        })?
        .context("Core never held the new Fleet")
}

fn rest(native: &Native, fleet: &FleetId) -> Result<()> {
    native.settle(
        "the new Fleet's terminal started and drawn",
        |seen| {
            let placement = fleets(seen.document)
                .find(|item| &item.id == fleet)?
                .placements
                .first()?;
            let vessel = seen
                .document
                .vessels
                .iter()
                .find(|vessel| vessel.id == placement.vessel)?;
            Some(
                vessel.backend.is_some()
                    && vessel.start_pending.is_none()
                    && seen.shows(&Target::terminal(&placement.id)),
            )
        },
        |rested| *rested,
    )?;
    Ok(())
}

fn held_save(native: &Native, asked: u64) -> Result<Held> {
    let ledger = fs::read_to_string(native.system.evidence.join(LEDGER))
        .context("The Core relay ledger is missing")?;
    let line = ledger
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|line| {
            line["method"] == METHOD
                && line["releasedAtMs"].is_u64()
                && line["requestedAtMs"]
                    .as_u64()
                    .is_some_and(|requested| requested <= asked)
        })
        .max_by_key(|line| line["requestedAtMs"].as_u64())
        .context("The Core relay held no save before Voyager's call")?;
    let released = line["releasedAtMs"]
        .as_u64()
        .context("The held save has no release time")?;
    ensure!(
        asked < released,
        "The verifier sent Voyager's call after the held save was released, so the two never overlapped"
    );
    Ok(Held { line, released })
}

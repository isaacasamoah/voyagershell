use super::layout::agents_beside;
use super::voyager_do::{Called, Voyager};
use super::{Cases, Verdict, cases};
use crate::native::{Native, Stopwatch, Terminal, now_millis};
use crate::system::until;
use anyhow::{Context as _, Result, ensure};
use serde_json::Value;
use std::fs;
use voyager_contract::{Layout, PlacementId};

cases! {
    InspectDuringList serves Principle::ResponsiveAtAnyLoad => "every-voyager-inspect-is-answered-while-core-holds-the-terminal-list",
    ExitClosesDuringList => "an-exited-shell-closes-its-vessel-while-core-holds-the-terminal-list",
}

pub const CONTROL: Case = Case::ExitClosesDuringList;
pub const HOLD: &str = "terminal.list=2000";

const METHOD: &str = "terminal.list";
const LEAST_HOLD_MS: u64 = 1000;
const LEDGER: &str = "core-relay.jsonl";
const INSPECTS: u64 = 16;
const SPACING_MS: u64 = 500;

fn inspects(native: &Native, voyager: &Voyager) -> Result<Vec<Called>> {
    let began = now_millis();
    (0..INSPECTS)
        .map(|index| {
            let due = began + index * SPACING_MS;
            until("the next inspect's turn", || {
                Ok((now_millis() >= due).then_some(()))
            })?;
            voyager.inspect(native)
        })
        .collect()
}

fn placed(layout: &Layout, placement: &PlacementId) -> bool {
    layout
        .voyages
        .iter()
        .chain(layout.home.iter())
        .flat_map(|voyage| {
            voyage
                .fleets
                .iter()
                .flat_map(|fleet| fleet.placements.iter())
                .chain(voyage.portals.iter())
        })
        .any(|placed| placed.id == *placement)
}

fn held_lists(native: &Native) -> Result<Vec<(u64, u64)>> {
    let ledger = fs::read_to_string(native.system.evidence.join(LEDGER))
        .context("The Core relay ledger is missing")?;
    Ok(ledger
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|line| line["method"] == METHOD)
        .filter_map(|line| {
            Some((
                line["requestedAtMs"].as_u64()?,
                line["releasedAtMs"].as_u64()?,
            ))
        })
        .collect())
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let hold = native
        .system
        .held(METHOD)
        .map_or(0, |hold| hold.as_millis() as u64);
    ensure!(
        hold >= LEAST_HOLD_MS,
        "The slow-core-terminal-list journey needs Core's {METHOD} replies held for at least {LEAST_HOLD_MS} ms, and this run holds them for {hold} ms"
    );
    let terminal = Terminal::first(native)?;
    let voyager = Voyager::bound(native, "slow-core-terminal-list")?;
    cases.check(native, Case::InspectDuringList, |native| {
        agents_beside(native, terminal.placement())?;
        let called = inspects(native, &voyager)?;
        native.keep_window("list-off-owner")?;
        let lists = held_lists(native)?;
        let during = called
            .iter()
            .filter(|call| {
                lists.iter().any(|(requested, released)| {
                    *requested <= call.sent_at_ms && call.sent_at_ms < *released
                })
            })
            .count();
        ensure!(
            during > 0,
            "The verifier sent no inspect from Voyager while Core's reply to a {METHOD} was held, so the app was not tested"
        );
        let trips: Vec<u64> = called.iter().map(|call| call.round_trip_ms).collect();
        let slowest = trips.iter().copied().max().unwrap_or(0);
        Verdict::new()
            .expect(
                "every inspect from Voyager's voyager command returned Applied",
                called.len() as u64 == INSPECTS && called.iter().all(Called::applied),
            )
            .expect(
                "every inspect's round trip is under a quarter of the hold on Core's terminal list replies",
                slowest * 4 < hold,
            )
            .observed("round trips ms", &trips)?
            .observed("slowest round trip ms", slowest)?
            .observed("inspects sent while a list reply was held", during)
    })?;
    cases.check(native, Case::ExitClosesDuringList, |native| {
        let (before, _) = native.document()?.context("Missing saved layout")?;
        terminal.line(native, "exit")?;
        let exited = Stopwatch::start();
        until("a saved layout without the exited shell's Vessel", || {
            Ok(native
                .document()?
                .is_some_and(|(version, layout)| {
                    version > before && !placed(&layout, terminal.placement())
                })
                .then_some(()))
        })?;
        let saved = exited.lap();
        native.observe("the exited shell's Vessel closed", |seen| {
            (!seen.shows(&terminal.target()) && seen.version > before).then_some(())
        })?;
        let closed = exited.lap();
        native.keep_window("exit-event")?;
        Verdict::new()
            .expect(
                "the exited shell's Vessel was saved closed in under half of the hold on Core's terminal list replies",
                saved.under_share_of(hold, 2),
            )
            .observed("exit to saved ms", saved)?
            .observed("exit to closed ms", closed)
    })
}

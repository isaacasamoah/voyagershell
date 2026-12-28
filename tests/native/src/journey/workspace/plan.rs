use super::super::voyager_do::{Called, Voyager};
use super::super::{Cases, Verdict};
use super::Case;
use crate::inspection::Target;
use crate::native::{Native, fleets, vessels, voyages};
use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use voyager_contract::{FleetId, Layout, PlacementId, RenameTarget, VoyageId};

const PLANNED: &str = "Planned Vessel";
const STALE_NAME: &str = "Stale Vessel";
const CHANGED: &str = "Layout changed";

struct Plan {
    version: Value,
    voyage: VoyageId,
    fleet: FleetId,
    vessel: PlacementId,
}

pub(super) fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let voyager = Voyager::bound(native, "workspace-plan")?;
    let planned = cases.make(native, Case::AgentPlanSurvivesClick, |native| {
        let plan = inspect(native, &voyager)?;
        native.keep_window("plan-inspected")?;
        let known: Vec<FleetId> = fleets(&document(native)?.1).map(|fleet| fleet.id.clone()).collect();
        native.click(&Target::create_fleet(&plan.voyage))?;
        native.click(&Target::worker("terminal"))?;
        let created = native.watch(|native| {
            Ok(native.document()?.and_then(|(version, layout)| {
                fleets(&layout)
                    .find(|fleet| !known.contains(&fleet.id))
                    .map(|fleet| (version, fleet.id.clone()))
            }))
        })?;
        let born = created.as_ref().map(|(_, fleet)| fleet.clone());
        native.settle(
            "the new Fleet selected with its terminal started and drawn",
            |seen| {
                let fleet = fleets(seen.document).find(|fleet| Some(&fleet.id) == born.as_ref())?;
                let placement = fleet.placements.first()?;
                let started = seen.document.vessels.iter().any(|vessel| {
                    vessel.id == placement.vessel
                        && vessel.backend.is_some()
                        && vessel.start_pending.is_none()
                });
                Some(
                    seen.document.selected_fleet.as_ref() == Some(&fleet.id)
                        && started
                        && seen.shows(&Target::terminal(&placement.id)),
                )
            },
            |rested| *rested,
        )?;
        native.keep_window("plan-fleet-created")?;
        let subject = RenameTarget::Vessel {
            id: plan.vessel.clone(),
        };
        native.click(&Target::name(&RenameTarget::Fleet {
            id: plan.fleet.clone(),
        }))?;
        let back = native.settle(
            "the planned Fleet selected again with its Vessel drawn",
            |seen| {
                Some(
                    seen.document.selected_fleet.as_ref() == Some(&plan.fleet)
                        && seen.shows(&Target::name(&subject)),
                )
            },
            |back| *back,
        )?;
        native.keep_window("plan-fleet-clicked")?;
        let renamed = rename(native, &voyager, &plan, PLANNED)?;
        let drawn = native.settle(
            "the planned Vessel under its new name",
            |seen| {
                let saved = vessels(seen.document)
                    .find(|vessel| vessel.id == plan.vessel)
                    .map(|vessel| vessel.name.clone());
                let label = seen.label(&Target::name(&subject)).map(str::to_owned);
                Some((saved, label))
            },
            |(saved, label)| {
                saved.as_deref() == Some(PLANNED)
                    && label
                        .as_deref()
                        .is_some_and(|label| label.rsplit(" · ").next() == Some(PLANNED))
            },
        )?;
        native.keep_window("a-voyager-rename-from-an-older-inspect-applies-after-a-persons-clicks")?;
        let inspected = plan.version.as_str().and_then(|version| version.parse::<u64>().ok());
        let verdict = Verdict::new()
            .expect(
                "the human's click created a Fleet after the inspect and moved the layout's version",
                created
                    .as_ref()
                    .zip(inspected)
                    .is_some_and(|((created, _), inspected)| *created > inspected),
            )
            .expect(
                "the human's click selected the planned Fleet again and the window draws its Vessel",
                back,
            )
            .expect(
                "Voyager's rename through the voyager command, carrying the inspected version, returned Applied",
                renamed.applied(),
            )
            .expect(
                "the app's saved layout holds the Vessel under the planned name and the window draws it",
                drawn.0.as_deref() == Some(PLANNED)
                    && drawn
                        .1
                        .as_deref()
                        .is_some_and(|label| label.rsplit(" · ").next() == Some(PLANNED)),
            )
            .observed("inspectedVersion", &plan.version)?
            .observed("created", &created)?
            .observed("renamed", &renamed)?
            .observed("drawn", &drawn)?;
        Ok((verdict, Some(plan)))
    })?;
    let Some(plan) = planned else {
        return Ok(());
    };
    cases.check(native, Case::StaleAgentEditRefused, |native| {
        let stale = rename(native, &voyager, &plan, STALE_NAME)?;
        native.keep_window("a-second-voyager-rename-from-the-same-inspect-is-refused")?;
        let returned = stale.layout().ok().and_then(|layout| {
            vessels(&layout)
                .find(|vessel| vessel.id == plan.vessel)
                .map(|vessel| vessel.name.clone())
        });
        let saved = vessels(&document(native)?.1)
            .find(|vessel| vessel.id == plan.vessel)
            .map(|vessel| vessel.name.clone());
        Verdict::new()
            .expect(
                "a second rename of the same Vessel from the old inspect was refused because the layout changed",
                stale.refused_because(CHANGED),
            )
            .expect(
                "the refusal returned the Vessel's current name",
                returned.as_deref() == Some(PLANNED),
            )
            .expect(
                "the app's saved layout still holds the Vessel under the planned name",
                saved.as_deref() == Some(PLANNED),
            )
            .observed("stale", &stale)?
            .observed("saved", &saved)
    })
}

fn inspect(native: &Native, voyager: &Voyager) -> Result<Plan> {
    let seen = voyager.inspect(native)?;
    let inspected = seen.layout()?;
    let fleet = inspected
        .voyages
        .iter()
        .flat_map(|voyage| &voyage.fleets)
        .find(|fleet| !fleet.closed && !fleet.placements.is_empty())
        .context("The inspected layout has no open Fleet with a Vessel")?;
    let (_, layout) = document(native)?;
    let voyage = voyages(&layout)
        .find(|voyage| voyage.fleets.iter().any(|item| item.id == fleet.id))
        .context("Core holds no Voyage for the inspected Fleet")?;
    Ok(Plan {
        version: seen.version().clone(),
        voyage: voyage.id.clone(),
        fleet: fleet.id.clone(),
        vessel: fleet.placements[0].id.clone(),
    })
}

fn document(native: &Native) -> Result<(u64, Layout)> {
    native.document()?.context("The layout document is missing")
}

fn rename(native: &Native, voyager: &Voyager, plan: &Plan, name: &str) -> Result<Called> {
    voyager.workspace(
        native,
        &plan.version,
        json!({"operation":"rename","target":{"kind":"vessel","id":plan.vessel.0},"name":name}),
    )
}

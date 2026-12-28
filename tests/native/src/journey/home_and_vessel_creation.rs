use super::docking_and_keyboard_focus::{
    render_error, request_line, send_line, show_fleet, voyager_caller,
};
use super::{Cases, Verdict, cases};
use crate::core_relay::Fault;
use crate::inspection::Target;
use crate::native::{Native, STATUS_AFTER_CLICK, Terminal, bound_terminal, now_millis};
use anyhow::{Context as _, Result};
use voyager_contract::{
    Action, ContentDestination, Context, Layout, PlacementId, PlacementInsertion, PlacementOwner,
    Side, Split, VesselId, WorkspaceView, launch::Launch,
};

cases! {
    FreshProfileStartsHomeWithOneTerminal => "a-fresh-profile-starts-home-with-one-plain-terminal",
    CreatedWhilePreparingIsDrawn serves Principle::ResponsiveAtAnyLoad => "a-vessel-voyager-creates-while-home-is-opening-is-drawn",
    HomeClickThenCreateDrawsTheVessel serves Principle::ResponsiveAtAnyLoad => "a-vessel-voyager-creates-right-after-a-home-click-is-drawn",
    CreatedDuringAvatarHomeClickIsDrawn serves Principle::ResponsiveAtAnyLoad => "a-vessel-created-while-an-avatar-click-opens-home-is-drawn",
}

pub const CONTROL: Case = Case::CreatedWhilePreparingIsDrawn;
pub const HOLD: &str = "arm";

const ATTACH: &str = "terminal.attach";
const HELD_MS: u64 = 1500;

#[derive(Debug, PartialEq)]
enum Reading {
    Product,
    Fixture,
}

struct Evidence {
    ready: bool,
    drawn: bool,
}

fn reading(evidence: &Evidence) -> Reading {
    if evidence.ready && evidence.drawn {
        Reading::Product
    } else {
        Reading::Fixture
    }
}

fn home_ids(native: &Native) -> Result<Vec<PlacementId>> {
    let (_, layout) = native.document()?.context("Missing saved layout")?;
    Ok(layout
        .home
        .iter()
        .flat_map(|home| &home.fleets)
        .flat_map(|fleet| fleet.placements.iter().map(|panel| panel.id.clone()))
        .collect())
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
struct HomeTerminal {
    placement: PlacementId,
    vessel: VesselId,
}

fn home_terminals(layout: &Layout) -> Vec<HomeTerminal> {
    layout
        .home
        .iter()
        .flat_map(|home| &home.fleets)
        .flat_map(|fleet| &fleet.placements)
        .filter(|placement| {
            layout
                .vessels
                .iter()
                .any(|vessel| vessel.id == placement.vessel && vessel.type_id == "terminal")
        })
        .map(|placement| HomeTerminal {
            placement: placement.id.clone(),
            vessel: placement.vessel.clone(),
        })
        .collect()
}

fn agents_with_terminal_beside(layout: &Layout, terminal: &HomeTerminal) -> bool {
    let Some(fleet) = layout.home.iter().flat_map(|home| &home.fleets).next() else {
        return false;
    };
    let agents: Vec<_> = fleet
        .placements
        .iter()
        .filter(|placement| {
            layout
                .vessels
                .iter()
                .any(|vessel| vessel.id == placement.vessel && vessel.type_id == "agents")
        })
        .collect();
    let [agents] = agents.as_slice() else {
        return false;
    };
    fleet.placements.len() == 2
        && matches!(
            &fleet.root,
            Some(Split::Branch { first, second, .. })
                if matches!(&**first, Split::Leaf { placement } if placement == &agents.id)
                    && matches!(&**second, Split::Leaf { placement } if placement == &terminal.placement)
        )
}

fn home_request(native: &mut Native, id: &str) -> Result<(String, String, Vec<PlacementId>)> {
    Terminal::first(native)?;
    let voyager = bound_terminal(native).context("voyager.json names no terminal")?;
    let (_, layout) = native.document()?.context("Missing saved layout")?;
    let fleet = layout
        .home
        .as_ref()
        .and_then(|home| home.fleets.first())
        .context("The layout has no Home Fleet")?;
    let agents = fleet
        .placements
        .first()
        .context("The Home Fleet has no placement")?
        .id
        .clone();
    let caller = voyager_caller(&voyager);
    let request = request_line(
        native,
        &caller,
        id,
        Action::CreateVessel {
            type_id: "terminal".into(),
            destination: ContentDestination::Placement {
                owner: PlacementOwner::Fleet {
                    id: fleet.id.clone(),
                },
                insertion: PlacementInsertion::Beside {
                    id: agents,
                    side: Side::Right,
                },
            },
            launch: None,
        },
    )?;
    let before = home_ids(native)?;
    Ok((caller, request, before))
}

fn create_during(
    native: &mut Native,
    id: &str,
    status_after_open: bool,
    open: impl FnOnce(&mut Native) -> Result<()>,
) -> Result<Verdict> {
    let (caller, request, before) = home_request(native, id)?;
    let arm = native
        .system
        .arm_core(ATTACH, Fault::Hold { ms: HELD_MS })?;
    let ready = native
        .observe("the app prepared before the click", |_| Some(()))
        .is_ok();
    open(native)?;
    let status = if status_after_open {
        Some(native.drawn_labels(&Target::STATUS, STATUS_AFTER_CLICK)?)
    } else {
        None
    };
    let Some(held) = native.watch(|native| native.system.arm_spent(&arm))? else {
        let homes = home_ids(native)?;
        let drawn = native
            .observe("the Home view drawn after the click", |seen| {
                (seen.document.view == WorkspaceView::Home
                    && homes.iter().any(|id| seen.shows(&Target::split_right(id))))
                .then_some(())
            })
            .is_ok();
        let evidence = Evidence { ready, drawn };
        anyhow::ensure!(
            reading(&evidence) == Reading::Product,
            "Opening Home never opened a terminal through {ATTACH}, so this case did not reach the state it judges"
        );
        return Verdict::new()
            .expect(
                "a click on the avatar that the app accepted and drew, with the app prepared before it, opened the Home Vessels through terminal.attach",
                false,
            )
            .observed("preparedBeforeTheClick", ready)?
            .observed("homeDrawnAfterTheClick", drawn);
    };
    let sent = now_millis();
    let created = send_line(native, &caller, &request)?;
    let added = native
        .observe(
            "the Vessel created during the Home preparation drawn",
            |seen| {
                let fresh = seen
                    .document
                    .home
                    .iter()
                    .flat_map(|home| &home.fleets)
                    .flat_map(|fleet| &fleet.placements)
                    .map(|panel| &panel.id)
                    .find(|id| !before.contains(id))?;
                (seen.document.view == WorkspaceView::Home && seen.shows(&Target::terminal(fresh)))
                    .then(|| fresh.clone())
            },
        )
        .ok();
    let released = native.watch(|native| {
        let ledger =
            std::fs::read_to_string(native.system.evidence.join(crate::core_relay::LEDGER))
                .unwrap_or_default();
        Ok(ledger
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .find(|line| line["arm"].as_u64() == Some(arm.id) && line["event"] == "released")
            .and_then(|line| line["releasedAtMs"].as_u64()))
    })?;
    let verdict = Verdict::new()
        .expect(
            "the create was sent while the Home preparation's terminal attach was held",
            released.is_some_and(|at| at > sent),
        )
        .expect(
            "voyager do workspace applied the create-vessel from Voyager's terminal",
            created["reply"]["status"] == "applied",
        )
        .expect(
            "the Vessel created during the Home preparation is drawn with its terminal",
            added.is_some(),
        );
    let verdict = match &status {
        Some(labels) => verdict
            .expect(
                "the click left no render error in the status line",
                !render_error(labels),
            )
            .observed("statusLabels", labels)?,
        None => verdict,
    };
    verdict
        .observed("held", &held)?
        .observed("sentAtMs", sent)?
        .observed("releasedAtMs", released)?
        .observed("added", &added)
}

fn create_at_once(native: &mut Native, id: &str) -> Result<Verdict> {
    let (caller, request, before) = home_request(native, id)?;
    native.click(&Target::HOME)?;
    native.observe("the Home view saved", |seen| {
        (seen.document.view == WorkspaceView::Home).then_some(())
    })?;
    let created = send_line(native, &caller, &request)?;
    let added = native
        .observe(
            "the Vessel created right after the click on Home drawn",
            |seen| {
                let fresh = seen
                    .document
                    .home
                    .iter()
                    .flat_map(|home| &home.fleets)
                    .flat_map(|fleet| &fleet.placements)
                    .map(|panel| &panel.id)
                    .find(|id| !before.contains(id))?;
                (seen.document.view == WorkspaceView::Home && seen.shows(&Target::terminal(fresh)))
                    .then(|| fresh.clone())
            },
        )
        .ok();
    Verdict::new()
        .expect(
            "voyager do workspace applied the create-vessel from Voyager's terminal",
            created["reply"]["status"] == "applied",
        )
        .expect(
            "the Vessel created right after a click on Home from a Fleet view is drawn with its terminal",
            added.is_some(),
        )
        .observed("added", &added)
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    cases.check(native, Case::FreshProfileStartsHomeWithOneTerminal, |native| {
        let (_, layout) = native.document()?.context("Missing saved layout")?;
        let first = home_terminals(&layout);
        let voyager_placed = layout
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
            .any(|placement| placement.vessel.0 == "voyager");
        let only = match first.as_slice() {
            [only] => Some(only.clone()),
            _ => None,
        };
        let plain = only.as_ref().is_some_and(|only| {
            layout.vessels.iter().any(|vessel| {
                vessel.id == only.vessel
                    && vessel.id.0 != "voyager"
                    && matches!(vessel.launch, None | Some(Launch::Terminal))
            })
        });
        let backend = match &only {
            Some(only) => native
                .observe("the Home terminal bound to a Core terminal before Home is opened", |seen| {
                    seen.document
                        .vessels
                        .iter()
                        .find(|vessel| vessel.id == only.vessel)
                        .and_then(|vessel| vessel.backend.clone())
                })
                .ok(),
            None => None,
        };
        let live = native.live_terminals()?;
        let drawn = match &only {
            Some(only) => {
                native.click(&Target::HOME)?;
                native
                    .observe("Home shown with its terminal drawn", |seen| {
                        (seen.document.view == WorkspaceView::Home
                            && seen.shows(&Target::terminal(&only.placement)))
                        .then_some(())
                    })
                    .is_ok()
            }
            None => false,
        };
        show_fleet(native)?;
        native.close()?;
        native.launch()?;
        let (_, relaunched) = native.document()?.context("Missing saved layout")?;
        let after = home_terminals(&relaunched);
        if relaunched.view == WorkspaceView::Home {
            show_fleet(native)?;
        }
        let backend_after = match &only {
            Some(only) => native
                .observe("the Home terminal bound to a Core terminal after the relaunch", |seen| {
                    seen.document
                        .vessels
                        .iter()
                        .find(|vessel| vessel.id == only.vessel)
                        .and_then(|vessel| vessel.backend.clone())
                })
                .ok(),
            None => None,
        };
        let live_after = native.live_terminals()?;
        Verdict::new()
            .expect(
                "a fresh profile's Home Fleet holds exactly one terminal Vessel",
                only.is_some(),
            )
            .expect(
                "it is a plain terminal Vessel with no Voyager binding, and Voyager has no placement anywhere",
                plain && !voyager_placed,
            )
            .expect(
                "the Agents page stays on Home and the terminal sits beside it",
                only.as_ref()
                    .is_some_and(|only| agents_with_terminal_beside(&layout, only)),
            )
            .expect(
                "it is shown in the Home arrangement when Home opens",
                drawn,
            )
            .expect(
                "it runs as a live Core terminal without Home having been opened",
                backend.as_ref().is_some_and(|backend| live.contains(&backend.0)),
            )
            .expect(
                "after a relaunch Home still holds that one placement and no other terminal",
                only.as_ref().is_some_and(|only| after == vec![only.clone()]),
            )
            .expect(
                "after a relaunch the same shell is still running in Core",
                backend_after.is_some()
                    && backend_after == backend
                    && backend_after
                        .as_ref()
                        .is_some_and(|backend| live_after.contains(&backend.0)),
            )
            .observed("first", &first)?
            .observed("after", &after)
    })?;
    cases.check(native, Case::CreatedWhilePreparingIsDrawn, |native| {
        create_during(
            native,
            "home-and-vessel-creation-while-preparing",
            false,
            |native| native.click(&Target::HOME),
        )
    })?;
    cases.check(native, Case::HomeClickThenCreateDrawsTheVessel, |native| {
        show_fleet(native)?;
        create_at_once(native, "home-and-vessel-creation-at-once")
    })?;
    cases.check(
        native,
        Case::CreatedDuringAvatarHomeClickIsDrawn,
        |native| {
            if native
                .document()?
                .context("Missing saved layout")?
                .1
                .context
                != Context::Workspace
            {
                native.drag(&Target::AVATAR, &Target::WORKSPACE_DOCK)?;
            }
            show_fleet(native)?;
            native.close()?;
            native.launch()?;
            create_during(
                native,
                "home-and-vessel-creation-during-avatar-click",
                true,
                |native| native.click(&Target::AVATAR),
            )
        },
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_the_app_took_after_it_was_ready_that_opens_no_terminal_is_the_product() {
        assert_eq!(
            reading(&Evidence {
                ready: true,
                drawn: true
            }),
            Reading::Product
        );
    }

    #[test]
    fn a_click_the_app_never_took_or_took_before_it_was_ready_blames_the_fixture() {
        for (ready, drawn) in [(true, false), (false, true), (false, false)] {
            assert_eq!(reading(&Evidence { ready, drawn }), Reading::Fixture);
        }
    }
}

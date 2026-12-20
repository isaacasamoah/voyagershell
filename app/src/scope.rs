use std::sync::Arc;
use voyager_contract::{
    Action, ContentDestination, Context, Fleet, FleetId, Layout, PlacementInsertion,
    PlacementOwner, RenameTarget, Split, VesselId, Voyage, caller::Caller,
};

pub(crate) fn project(layout: &Arc<Layout>, scope: Option<&Context>) -> Arc<Layout> {
    let Some(scope) = scope.filter(|scope| **scope != Context::Workspace) else {
        return Arc::clone(layout);
    };
    let mut scoped = Layout {
        context: scope.clone(),
        canvas: layout.canvas.clone(),
        next_id: layout.next_id,
        view: layout.view.clone(),
        ..Layout::default()
    };
    for voyage in layout.containers() {
        if matches!(scope, Context::Voyage { id } if id == &voyage.id) {
            if layout
                .home
                .as_ref()
                .is_some_and(|home| home.id == voyage.id)
            {
                scoped.home = Some(voyage.clone());
            } else {
                scoped.voyages.push(voyage.clone());
            }
            break;
        }
        let mut selected = Voyage {
            id: voyage.id.clone(),
            name: voyage.name.clone(),
            name_origin: voyage.name_origin,
            primary_placement: None,
            closed: voyage.closed,
            closed_order: voyage.closed_order,
            fleets: Vec::new(),
            portals: Vec::new(),
            portal_layout: None,
            cwd: None,
        };
        for fleet in &voyage.fleets {
            if matches!(scope, Context::Fleet { id } if id == &fleet.id) {
                selected.fleets.push(fleet.clone());
            }
            if let Context::Vessel { id } = scope
                && let Some(vessel) = fleet.placements.iter().find(|vessel| &vessel.id == id)
            {
                selected.fleets.push(Fleet {
                    id: fleet.id.clone(),
                    name: fleet.name.clone(),
                    closed: fleet.closed,
                    placements: vec![vessel.clone()],
                    maximized_placement: fleet
                        .maximized_placement
                        .as_ref()
                        .filter(|selected| *selected == id)
                        .cloned(),
                    state: fleet.state.clone(),
                    root: crate::panels::Group::of_fleet(fleet)
                        .placed(id)
                        .then(|| Split::Leaf {
                            placement: id.clone(),
                        }),
                });
            }
        }
        selected.primary_placement = voyage
            .primary_placement
            .as_ref()
            .filter(|id| {
                selected
                    .fleets
                    .iter()
                    .flat_map(|fleet| &fleet.placements)
                    .any(|panel| &panel.id == *id)
            })
            .cloned();
        if let Context::Portal { id } = scope
            && let Some(portal) = voyage.portals.iter().find(|portal| &portal.id == id)
        {
            selected.portals.push(portal.clone());
        }
        if !selected.fleets.is_empty() || !selected.portals.is_empty() {
            if layout
                .home
                .as_ref()
                .is_some_and(|home| home.id == selected.id)
            {
                scoped.home = Some(selected);
            } else {
                scoped.voyages.push(selected);
            }
            break;
        }
    }
    scoped.vessels = layout
        .vessels
        .iter()
        .filter(|content| {
            scoped.containers().any(|voyage| {
                voyage
                    .fleets
                    .iter()
                    .flat_map(|fleet| &fleet.placements)
                    .chain(&voyage.portals)
                    .any(|vessel| vessel.vessel == content.id)
            })
        })
        .cloned()
        .collect();
    if matches!(scope, Context::Voyage { .. } | Context::Fleet { .. }) {
        scoped.arrangements = layout
            .arrangements
            .iter()
            .filter(|saved| match &saved.owner {
                PlacementOwner::Fleet { id } => scoped
                    .containers()
                    .any(|voyage| voyage.fleets.iter().any(|fleet| &fleet.id == id)),
                PlacementOwner::Portals { voyage: id } => {
                    matches!(scope, Context::Voyage { id: visible } if visible == id)
                }
            })
            .cloned()
            .collect();
    }
    scoped.selected_voyage = layout
        .selected_voyage
        .as_ref()
        .filter(|id| scoped.voyages.iter().any(|voyage| &voyage.id == *id))
        .cloned();
    scoped.selected_fleet = layout
        .selected_fleet
        .as_ref()
        .filter(|id| {
            scoped
                .containers()
                .flat_map(|voyage| &voyage.fleets)
                .any(|fleet| &fleet.id == *id)
        })
        .cloned();
    Arc::new(scoped)
}

pub(crate) fn placed_in(
    layout: &Layout,
    caller: Caller,
    program: Option<&VesselId>,
    fleet: &FleetId,
) -> Result<(), String> {
    if caller != Caller::Agent {
        return Ok(());
    }
    let placed = program.is_some_and(|program| {
        layout
            .containers()
            .flat_map(|voyage| &voyage.fleets)
            .filter(|item| &item.id == fleet)
            .flat_map(|item| &item.placements)
            .any(|placement| &placement.vessel == program)
    });
    if placed {
        Ok(())
    } else {
        Err("An agent sets the state of a Fleet it is placed in; this Vessel is not placed in that Fleet. Nothing was changed".into())
    }
}

pub(crate) fn check(
    layout: &Arc<Layout>,
    scope: Option<&Context>,
    action: &Action,
) -> Result<(), String> {
    let Some(scope) = scope.filter(|scope| **scope != Context::Workspace) else {
        return Ok(());
    };
    let scoped = project(layout, Some(scope));
    if scoped.containers().next().is_none() {
        return Err("The request's captured focus no longer exists".into());
    }
    let fleet = |id: &voyager_contract::FleetId| {
        scoped
            .containers()
            .flat_map(|voyage| &voyage.fleets)
            .find(|fleet| &fleet.id == id)
    };
    let allowed = match action {
        Action::Inspect | Action::Dock { .. } | Action::Home => true,
        Action::FocusVessel { id } => scoped.containers().any(|voyage| {
            voyage
                .fleets
                .iter()
                .flat_map(|fleet| &fleet.placements)
                .chain(&voyage.portals)
                .any(|placement| &placement.id == id)
        }),
        Action::SaveArrangement { owner, .. }
        | Action::LoadArrangement { owner, .. }
        | Action::RemoveArrangement { owner, .. }
        | Action::ResizePlacementSplit { owner, .. } => match owner {
            PlacementOwner::Fleet { id } => {
                matches!(scope, Context::Voyage { .. } | Context::Fleet { .. })
                    && fleet(id).is_some()
            }
            PlacementOwner::Portals { voyage } => {
                matches!(scope, Context::Voyage { id } if id == voyage)
            }
        },
        Action::SetPortalPresentation { voyage, .. } => {
            matches!(scope, Context::Voyage { id } if id == voyage)
        }
        Action::CreateVoyage { .. } | Action::CreateVoyageFromSource { .. } => false,
        Action::UpdateCanvas { .. } | Action::SetSidebar { .. } => false,
        Action::RemoveVesselPackage { .. } | Action::RestoreVesselPackage { .. } => false,
        Action::StartNewShell { vessel_id, .. } => {
            scoped.vessels.iter().any(|item| &item.id == vessel_id)
        }
        Action::MoveVoyage { .. } => false,
        Action::CloseVoyage { id }
        | Action::ReopenVoyage { id }
        | Action::ConfirmVoyageClose { id, .. }
        | Action::CancelVoyageClose { id, .. } => {
            matches!(scope, Context::Voyage { id: selected } if selected == id)
        }
        Action::CloseFleet { id } | Action::ReopenFleet { id } => {
            matches!(scope, Context::Voyage { .. } | Context::Fleet { .. }) && fleet(id).is_some()
        }
        Action::MoveFleet { id, target, .. } => {
            matches!(scope, Context::Voyage { .. })
                && fleet(id).is_some()
                && fleet(target).is_some()
        }
        Action::MovePlacement { id, target, .. } => scoped.containers().any(|voyage| {
            voyage
                .fleets
                .iter()
                .map(|fleet| fleet.placements.as_slice())
                .chain(std::iter::once(voyage.portals.as_slice()))
                .any(|members| {
                    members.iter().any(|panel| &panel.id == id)
                        && members.iter().any(|panel| &panel.id == target)
                })
        }),
        Action::CreateFleet { voyage, .. }
        | Action::CreateFleetWithVessel { voyage, .. }
        | Action::SelectVoyage { id: voyage } => {
            matches!(scope, Context::Voyage { id } if id == voyage)
        }
        Action::CreateVessel {
            destination: ContentDestination::Placement { owner, insertion },
            ..
        }
        | Action::ReopenPlacement {
            destination: ContentDestination::Placement { owner, insertion },
            ..
        } => {
            let members = scoped.containers().find_map(|voyage| match owner {
                PlacementOwner::Fleet { id } => voyage
                    .fleets
                    .iter()
                    .find(|fleet| &fleet.id == id)
                    .map(|fleet| fleet.placements.as_slice()),
                PlacementOwner::Portals { voyage: id } if &voyage.id == id => {
                    Some(voyage.portals.as_slice())
                }
                _ => None,
            });
            members.is_some_and(|members| match insertion {
                PlacementInsertion::Beside { id, .. } => {
                    members.iter().any(|panel| &panel.id == id)
                }
                PlacementInsertion::Empty => match owner {
                    PlacementOwner::Fleet { .. } => {
                        matches!(scope, Context::Voyage { .. } | Context::Fleet { .. })
                    }
                    PlacementOwner::Portals { voyage } => {
                        matches!(scope, Context::Voyage { id } if id == voyage)
                    }
                },
            })
        }
        Action::Rename { target, .. } => match target {
            RenameTarget::Voyage { id } => {
                matches!(scope, Context::Voyage { id: visible } if visible == id)
            }
            RenameTarget::Fleet { id } => {
                matches!(scope, Context::Voyage { .. } | Context::Fleet { .. })
                    && fleet(id).is_some()
            }
            RenameTarget::Vessel { id } => scoped
                .containers()
                .flat_map(|voyage| &voyage.fleets)
                .flat_map(|fleet| &fleet.placements)
                .any(|vessel| &vessel.id == id),
            RenameTarget::Portal { id } => scoped
                .containers()
                .flat_map(|voyage| &voyage.portals)
                .any(|portal| &portal.id == id),
        },
        Action::RevealPlacement { id }
        | Action::SetPlacementMaximized { id, .. }
        | Action::SetPlacementHidden { id, .. }
        | Action::RemovePlacement { id } => scoped.containers().any(|voyage| {
            voyage
                .fleets
                .iter()
                .flat_map(|fleet| &fleet.placements)
                .chain(&voyage.portals)
                .any(|panel| &panel.id == id)
        }),
        Action::SelectFleet { id } => fleet(id).is_some(),
        Action::SetFleetState { fleet: id, .. } => fleet(id).is_some(),
    };
    let retained_in_scope = !matches!(action, Action::ReopenPlacement { id, .. }
        if crate::panels::owner_of(&scoped, id).is_err());
    if allowed && retained_in_scope {
        Ok(())
    } else {
        Err("That target is outside this request's captured avatar focus. Ask the human before changing focus.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Model;

    #[test]
    fn shared_panels_home_names_and_scopes_are_owned_not_rendered() {
        let mut model = Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "Work".into(),
                cwd: "/tmp".into(),
            })
            .unwrap();
        let ordinary = model.layout.voyages[0].id.clone();
        let home = model.layout.home.as_ref().unwrap();
        let owner = PlacementOwner::Fleet {
            id: home.fleets[0].id.clone(),
        };
        model
            .apply(Action::RemovePlacement {
                id: home.fleets[0].placements[0].id.clone(),
            })
            .unwrap();
        model
            .apply(Action::CreateVessel {
                type_id: "terminal".into(),
                destination: ContentDestination::Placement {
                    owner,
                    insertion: PlacementInsertion::Empty,
                },
                launch: None,
            })
            .unwrap();
        let panel = model.layout.home.as_ref().unwrap().fleets[0].placements[1].clone();
        model
            .apply(Action::Dock {
                context: Context::Vessel {
                    id: panel.id.clone(),
                },
            })
            .unwrap();
        assert_eq!(
            crate::context::focus(&model.layout, 1).unwrap().path,
            ["Home", "Terminal 1"]
        );
        let snapshot = Arc::new(model.layout.clone());
        let normal = project(
            &snapshot,
            Some(&Context::Voyage {
                id: ordinary.clone(),
            }),
        );
        assert!(normal.home.is_none());
        assert!(
            !normal
                .vessels
                .iter()
                .any(|content| content.id == panel.vessel)
        );
        let narrow = project(
            &snapshot,
            Some(&Context::Vessel {
                id: panel.id.clone(),
            }),
        );
        assert!(narrow.voyages.is_empty());
        assert_eq!(narrow.vessels.len(), 1);
        assert_eq!(
            narrow.home.as_ref().unwrap().fleets[0]
                .placements
                .as_slice(),
            std::slice::from_ref(&panel)
        );
        assert!(
            check(
                &snapshot,
                Some(&Context::Voyage { id: ordinary }),
                &Action::RemovePlacement {
                    id: panel.id.clone()
                }
            )
            .is_err()
        );
        model
            .apply(Action::RemovePlacement {
                id: panel.id.clone(),
            })
            .unwrap();
        let removed = project(
            &Arc::new(model.layout),
            Some(&Context::Vessel { id: panel.id }),
        );
        assert!(removed.home.as_ref().unwrap().fleets[0].root.is_none());
    }
}

#[cfg(test)]
mod state_tests {
    use super::*;
    use crate::workspace::Model;
    use voyager_contract::orchestration::StateWord;

    fn action(fleet: &FleetId) -> Action {
        Action::SetFleetState {
            fleet: fleet.clone(),
            word: StateWord::try_from("build".to_owned()).unwrap(),
            line: String::new(),
        }
    }

    #[test]
    fn a_scoped_caller_sets_only_a_fleet_its_context_shows() {
        let mut model = Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "Crew".into(),
                cwd: "/tmp".into(),
            })
            .unwrap();
        model
            .apply(Action::CreateFleet {
                voyage: model.layout.voyages[0].id.clone(),
                name: "Other".into(),
            })
            .unwrap();
        let (first, second) = (
            model.layout.voyages[0].fleets[0].clone(),
            model.layout.voyages[0].fleets[1].id.clone(),
        );
        let layout = Arc::new(model.layout);
        let mine = Context::Fleet {
            id: first.id.clone(),
        };
        assert!(check(&layout, Some(&mine), &action(&first.id)).is_ok());
        assert!(check(&layout, Some(&mine), &action(&second)).is_err());
        let vessel = Context::Vessel {
            id: first.placements[0].id.clone(),
        };
        assert!(check(&layout, Some(&vessel), &action(&first.id)).is_ok());
        assert!(check(&layout, Some(&vessel), &action(&second)).is_err());
    }

    #[test]
    fn only_an_agent_must_be_placed_in_the_fleet() {
        let mut model = Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "Crew".into(),
                cwd: "/tmp".into(),
            })
            .unwrap();
        let fleet = &model.layout.voyages[0].fleets[0];
        let placed = fleet.placements[0].vessel.clone();
        let stranger = VesselId("vessel-elsewhere".into());
        let layout = &model.layout;
        assert!(placed_in(layout, Caller::Agent, Some(&placed), &fleet.id).is_ok());
        assert!(placed_in(layout, Caller::Agent, Some(&stranger), &fleet.id).is_err());
        assert!(placed_in(layout, Caller::Agent, None, &fleet.id).is_err());
        assert!(placed_in(layout, Caller::Voyager, Some(&stranger), &fleet.id).is_ok());
        assert!(placed_in(layout, Caller::Person, None, &fleet.id).is_ok());
    }
}

use super::*;
use crate::workspace::Model;
use voyager_contract::{Action, ContentDestination};

#[test]
fn reopen_transfers_only_the_retained_panel_inside_its_voyage() {
    let mut model = Model::default();
    model
        .apply(Action::CreateVoyage {
            name: "Work".into(),
            cwd: "/tmp".into(),
        })
        .unwrap();
    let voyage = model.layout.voyages[0].id.clone();
    let first = model.layout.voyages[0].fleets[0].placements[0].clone();
    model
        .apply(Action::CreateVessel {
            type_id: "dashboard".into(),
            destination: ContentDestination::Placement {
                owner: PlacementOwner::Fleet {
                    id: model.layout.voyages[0].fleets[0].id.clone(),
                },
                insertion: PlacementInsertion::Beside {
                    id: first.id.clone(),
                    side: Side::Right,
                },
            },
            launch: None,
        })
        .unwrap();
    let source = model.layout.voyages[0].fleets[0].clone();
    let panel = source.placements[0].clone();
    let retained = source.placements[1].clone();
    model
        .apply(Action::SaveArrangement {
            owner: PlacementOwner::Fleet {
                id: source.id.clone(),
            },
            name: "Original".into(),
        })
        .unwrap();
    model
        .apply(Action::RemovePlacement {
            id: panel.id.clone(),
        })
        .unwrap();
    model
        .apply(Action::CreateFleet {
            voyage,
            name: "Next".into(),
        })
        .unwrap();
    let target = &mut model.layout.voyages[0].fleets[1];
    let owner = PlacementOwner::Fleet {
        id: target.id.clone(),
    };
    let insertion = PlacementInsertion::Beside {
        id: target.placements[0].id.clone(),
        side: Side::Left,
    };
    let action = Action::ReopenPlacement {
        id: panel.id.clone(),
        destination: ContentDestination::Placement {
            owner: owner.clone(),
            insertion: insertion.clone(),
        },
    };
    let snapshot = std::sync::Arc::new(model.layout.clone());
    crate::scope::check(
        &snapshot,
        Some(&voyager_contract::Context::Voyage {
            id: model.layout.voyages[0].id.clone(),
        }),
        &action,
    )
    .unwrap();
    for scope in [
        voyager_contract::Context::Fleet {
            id: source.id.clone(),
        },
        voyager_contract::Context::Fleet {
            id: model.layout.voyages[0].fleets[1].id.clone(),
        },
        voyager_contract::Context::Vessel {
            id: panel.id.clone(),
        },
    ] {
        assert!(crate::scope::check(&snapshot, Some(&scope), &action).is_err());
    }
    for destination in [
        PlacementOwner::Portals {
            voyage: model.layout.voyages[0].id.clone(),
        },
        PlacementOwner::Fleet {
            id: model.layout.home.as_ref().unwrap().fleets[0].id.clone(),
        },
    ] {
        let before = model.layout.clone();
        assert!(
            model
                .apply(Action::ReopenPlacement {
                    id: panel.id.clone(),
                    destination: ContentDestination::Placement {
                        owner: destination,
                        insertion: PlacementInsertion::Empty
                    }
                })
                .is_err()
        );
        assert_eq!(model.layout, before);
    }
    let contents = model.layout.vessels.clone();
    let context = model.layout.context.clone();
    let selected = model.layout.selected_fleet.clone();
    model.apply(action).unwrap();
    assert_eq!(model.layout.vessels, contents);
    assert_eq!(model.layout.context, context);
    assert_eq!(model.layout.selected_fleet, selected);
    assert_eq!(
        model.layout.voyages[0].fleets[0].placements.as_slice(),
        std::slice::from_ref(&retained)
    );
    let target = group(&model.layout, &owner).unwrap();
    assert_eq!(target.members[0].name, "Terminal 1");
    assert_eq!(target.members[1].name, "Terminal 1");
    assert_ne!(target.members[0].id, target.members[1].id);
    assert_eq!(
        group(&model.layout, &owner).unwrap().members.last(),
        Some(&panel)
    );
    assert!(contains(
        group(&model.layout, &owner).unwrap().root,
        &panel.id
    ));
    assert_eq!(
        model.layout.arrangements[0].root,
        Some(Split::Leaf {
            placement: retained.id
        })
    );
    let before = model.layout.clone();
    assert!(
        model
            .apply(Action::ReopenPlacement {
                id: panel.id.clone(),
                destination: ContentDestination::Placement { owner, insertion }
            })
            .is_err()
    );
    assert_eq!(model.layout, before);
}

fn placement(id: &str, hidden: bool) -> Placement {
    Placement {
        id: PlacementId(id.into()),
        vessel: voyager_contract::VesselId(id.into()),
        name: id.into(),
        name_origin: Default::default(),
        hidden,
    }
}

fn leaf(id: &str) -> Split {
    Split::Leaf {
        placement: PlacementId(id.into()),
    }
}

fn pair(first: &str, second: &str) -> Option<Split> {
    Some(Split::Branch {
        axis: Axis::Horizontal,
        share: Default::default(),
        first: Box::new(leaf(first)),
        second: Box::new(leaf(second)),
    })
}

fn fleet() -> Fleet {
    Fleet {
        id: voyager_contract::FleetId("fleet".into()),
        name: "Fleet".into(),
        closed: false,
        placements: vec![
            placement("shown", false),
            placement("hidden", true),
            placement("closed", false),
        ],
        root: pair("shown", "hidden"),
        maximized_placement: None,
    }
}

fn portals(layout: Option<PortalLayout>) -> Voyage {
    let mut model = Model::default();
    model
        .apply(Action::CreateVoyage {
            name: "Work".into(),
            cwd: "/tmp".into(),
        })
        .unwrap();
    let mut voyage = model.layout.voyages.remove(0);
    voyage.portals = vec![
        placement("portal", false),
        placement("tucked", true),
        placement("other", false),
    ];
    voyage.portal_layout = layout;
    voyage
}

fn id(id: &str) -> PlacementId {
    PlacementId(id.into())
}

#[test]
fn a_fleet_placement_is_placed_while_in_the_tree_and_shown_unless_hidden() {
    let fleet = fleet();
    let group = Group::of_fleet(&fleet);
    for (name, placed, shown) in [
        ("shown", true, true),
        ("hidden", true, false),
        ("closed", false, false),
        ("missing", false, false),
    ] {
        assert_eq!(group.placed(&id(name)), placed, "{name} placed");
        assert_eq!(group.shown(&id(name)), shown, "{name} shown");
        assert_eq!(group.on_screen(&id(name)), shown, "{name} on screen");
    }
}

#[test]
fn a_maximized_placement_leaves_only_itself_on_screen() {
    let mut fleet = fleet();
    fleet.placements.push(placement("beside", false));
    fleet.root = Some(Split::Branch {
        axis: Axis::Vertical,
        share: Default::default(),
        first: Box::new(pair("shown", "hidden").unwrap()),
        second: Box::new(leaf("beside")),
    });
    fleet.maximized_placement = Some(id("beside"));
    let group = Group::of_fleet(&fleet);
    assert!(group.on_screen(&id("beside")));
    assert!(!group.on_screen(&id("shown")));
    assert!(group.shown(&id("shown")));
    assert!(group.placed(&id("hidden")));
}

#[test]
fn portals_answer_the_same_questions_and_have_none_without_an_arrangement() {
    assert!(Group::of_portals(&portals(None)).is_none());
    let mut voyage = portals(Some(PortalLayout {
        root: Some(Split::Branch {
            axis: Axis::Vertical,
            share: Default::default(),
            first: Box::new(pair("portal", "tucked").unwrap()),
            second: Box::new(leaf("other")),
        }),
        ..PortalLayout::default()
    }));
    let group = Group::of_portals(&voyage).unwrap();
    assert!(group.placed(&id("portal")) && group.on_screen(&id("portal")));
    assert!(group.placed(&id("tucked")) && !group.shown(&id("tucked")));
    assert!(!group.placed(&id("closed")));
    voyage.portal_layout.as_mut().unwrap().maximized_placement = Some(id("other"));
    let group = Group::of_portals(&voyage).unwrap();
    assert!(group.on_screen(&id("other")));
    assert!(group.shown(&id("portal")) && !group.on_screen(&id("portal")));
}

#[test]
fn a_vessel_stays_open_until_no_open_voyage_has_it_in_a_split() {
    let mut model = Model::default();
    model
        .apply(Action::CreateVoyage {
            name: "Work".into(),
            cwd: "/tmp".into(),
        })
        .unwrap();
    let voyage = model.layout.voyages[0].id.clone();
    let fleet = model.layout.voyages[0].fleets[0].id.clone();
    let terminal = model.layout.voyages[0].fleets[0].placements[0].id.clone();
    let made = |owner, insertion| Action::CreateVessel {
        type_id: "dashboard".into(),
        destination: ContentDestination::Placement { owner, insertion },
        launch: None,
    };
    let beside = |id: PlacementId| PlacementInsertion::Beside {
        id,
        side: Side::Right,
    };
    let fleet_owner = PlacementOwner::Fleet { id: fleet.clone() };
    let portals = PlacementOwner::Portals {
        voyage: voyage.clone(),
    };
    model
        .apply(made(fleet_owner, beside(terminal.clone())))
        .unwrap();
    model
        .apply(made(portals.clone(), PlacementInsertion::Empty))
        .unwrap();
    let panel = model.layout.voyages[0].fleets[0].placements[1].clone();
    let portal = model.layout.voyages[0].portals[0].clone();
    let asked = vec![panel.vessel.clone(), portal.vessel.clone()];
    let closed = |model: &Model| closed_among(&model.layout, asked.clone());
    assert_eq!(closed(&model), []);

    for out_of_sight in [
        Action::SetPlacementMaximized {
            id: terminal,
            maximized: true,
        },
        Action::SetPlacementHidden {
            id: panel.id.clone(),
            hidden: true,
        },
        Action::SetPortalPresentation {
            voyage: voyage.clone(),
            visible: Some(false),
            mode: None,
            width: None,
        },
        Action::CreateFleet {
            voyage: voyage.clone(),
            name: "Next".into(),
        },
        Action::CreateVoyage {
            name: "Other".into(),
            cwd: "/tmp".into(),
        },
    ] {
        model.apply(out_of_sight.clone()).unwrap();
        assert_eq!(closed(&model), [], "{out_of_sight:?}");
    }

    model
        .apply(Action::CloseFleet { id: fleet.clone() })
        .unwrap();
    assert_eq!(closed(&model), std::slice::from_ref(&panel.vessel));
    model.apply(Action::ReopenFleet { id: fleet }).unwrap();
    assert_eq!(closed(&model), []);

    model
        .apply(Action::RemovePlacement {
            id: panel.id.clone(),
        })
        .unwrap();
    assert_eq!(closed(&model), std::slice::from_ref(&panel.vessel));
    assert_eq!(
        closed_among(&model.layout, vec![portal.vessel.clone()]),
        [],
        "the answer names a Vessel that was not asked about"
    );

    let next = model.layout.voyages[0].fleets[1].clone();
    model
        .apply(Action::ReopenPlacement {
            id: panel.id,
            destination: ContentDestination::Placement {
                owner: PlacementOwner::Fleet { id: next.id },
                insertion: beside(next.placements[0].id.clone()),
            },
        })
        .unwrap();
    assert_eq!(closed(&model), []);

    model
        .apply(Action::RemovePlacement {
            id: portal.id.clone(),
        })
        .unwrap();
    assert_eq!(closed(&model), std::slice::from_ref(&portal.vessel));
    model
        .apply(Action::ReopenPlacement {
            id: portal.id,
            destination: ContentDestination::Placement {
                owner: portals,
                insertion: PlacementInsertion::Empty,
            },
        })
        .unwrap();
    assert_eq!(closed(&model), []);

    model
        .apply(Action::CloseVoyage { id: voyage.clone() })
        .unwrap();
    assert_eq!(closed(&model), asked);
    model.apply(Action::ReopenVoyage { id: voyage }).unwrap();
    assert_eq!(closed(&model), []);
}

fn voyage_with_two_fleets_and_a_portal() -> (Model, PlacementId) {
    let mut model = Model {
        layout: Model::prepare(Layout::default(), "/tmp").unwrap(),
    };
    let create = |name: &str| Action::CreateVoyage {
        name: name.into(),
        cwd: "/tmp".into(),
    };
    model.apply(create("Work")).unwrap();
    let voyage = model.layout.voyages[0].id.clone();
    let second = Action::CreateFleet {
        voyage: voyage.clone(),
        name: "Second".into(),
    };
    model.apply(second).unwrap();
    let portal = Action::CreateVessel {
        type_id: "terminal".into(),
        destination: ContentDestination::Placement {
            owner: PlacementOwner::Portals { voyage },
            insertion: PlacementInsertion::Empty,
        },
        launch: None,
    };
    model.apply(portal).unwrap();
    let id = model.layout.voyages[0].portals[0].id.clone();
    (model, id)
}

fn where_the_person_is(model: &Model) -> (WorkspaceView, Option<&str>, Option<&str>) {
    let layout = &model.layout;
    let voyage = layout
        .voyages
        .iter()
        .find(|voyage| Some(&voyage.id) == layout.selected_voyage.as_ref());
    let fleet = voyage.and_then(|voyage| {
        let mut fleets = voyage.fleets.iter();
        fleets.find(|fleet| Some(&fleet.id) == layout.selected_fleet.as_ref())
    });
    (
        layout.view.clone(),
        voyage.map(|voyage| voyage.name.as_str()),
        fleet.map(|fleet| fleet.name.as_str()),
    )
}

#[test]
fn revealing_a_vessel_of_a_closed_voyage_opens_the_voyage_and_goes_there() {
    let (mut model, _) = voyage_with_two_fleets_and_a_portal();
    let voyage = model.layout.voyages[0].id.clone();
    let id = model.layout.voyages[0].fleets[0].placements[0].id.clone();
    model.apply(Action::CloseVoyage { id: voyage }).unwrap();
    model.apply(Action::RevealPlacement { id }).unwrap();
    assert!(!model.layout.voyages[0].closed);
    let there = (WorkspaceView::Fleet, Some("Work"), Some("Fleet 1"));
    assert_eq!(where_the_person_is(&model), there);
}

#[test]
fn revealing_a_portal_goes_to_an_open_fleet_when_the_last_one_is_closed() {
    let (mut model, id) = voyage_with_two_fleets_and_a_portal();
    let second = model.layout.voyages[0].fleets[1].id.clone();
    model.apply(Action::Home).unwrap();
    model.apply(Action::CloseFleet { id: second }).unwrap();
    model.apply(Action::RevealPlacement { id }).unwrap();
    let there = (WorkspaceView::Fleet, Some("Work"), Some("Fleet 1"));
    assert_eq!(where_the_person_is(&model), there);
    assert!(model.layout.voyages[0].fleets[1].closed);
}

#[test]
fn revealing_a_vessel_in_home_goes_home() {
    let (mut model, _) = voyage_with_two_fleets_and_a_portal();
    let home = model.layout.home.as_ref().unwrap();
    let id = home.fleets[0].placements[0].id.clone();
    model.apply(Action::RevealPlacement { id }).unwrap();
    assert_eq!(model.layout.view, WorkspaceView::Home);
}

#[test]
fn revealing_a_portal_shows_its_hidden_column() {
    let (mut model, id) = voyage_with_two_fleets_and_a_portal();
    let hide = Action::SetPortalPresentation {
        voyage: model.layout.voyages[0].id.clone(),
        visible: Some(false),
        mode: None,
        width: None,
    };
    model.apply(hide).unwrap();
    model.apply(Action::RevealPlacement { id }).unwrap();
    let column = model.layout.voyages[0].portal_layout.as_ref().unwrap();
    assert!(column.visible);
}

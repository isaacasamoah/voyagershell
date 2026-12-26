use super::*;

fn docked(model: &mut Model, context: Context) -> Result<(), String> {
    model.apply(Action::Dock { context })
}

#[test]
fn docking_on_a_vessel_in_another_voyage_takes_the_user_there() {
    let (mut model, a, first, _, b) = two_voyages();
    assert_eq!(model.layout.selected_voyage.as_ref(), Some(&b));
    let vessel = model.layout.voyages[0].fleets[0].placements[0].id.clone();
    let before = model.layout.clone();
    docked(&mut model, Context::Vessel { id: vessel.clone() }).unwrap();
    assert_eq!(model.layout.selected_voyage.as_ref(), Some(&a));
    assert_eq!(model.layout.selected_fleet.as_ref(), Some(&first));
    assert_eq!(model.layout.view, WorkspaceView::Fleet);
    assert_eq!(model.layout.context, Context::Vessel { id: vessel.clone() });
    assert_eq!(model.layout.last_vessels.len(), 1);
    assert_eq!(model.layout.last_vessels[0].fleet, first);
    assert_eq!(model.layout.last_vessels[0].vessel, vessel);
    assert!(before.same_structure(&model.layout));
}

#[test]
fn docking_on_a_fleet_or_voyage_opens_its_last_vessel() {
    let (mut model, a, first, second, b) = two_voyages();
    model.apply(Action::SelectVoyage { id: a.clone() }).unwrap();
    model
        .apply(Action::SelectFleet { id: first.clone() })
        .unwrap();
    let in_first = model.layout.voyages[0].fleets[0].placements[0].id.clone();
    model
        .apply(Action::FocusVessel {
            id: in_first.clone(),
        })
        .unwrap();
    model.apply(Action::SelectFleet { id: second }).unwrap();
    docked(&mut model, Context::Fleet { id: first.clone() }).unwrap();
    assert_eq!(model.layout.selected_fleet.as_ref(), Some(&first));
    assert_eq!(model.layout.last_vessels[0].vessel, in_first);
    model.apply(Action::SelectVoyage { id: b }).unwrap();
    docked(&mut model, Context::Voyage { id: a.clone() }).unwrap();
    assert_eq!(model.layout.selected_voyage.as_ref(), Some(&a));
    assert_eq!(model.layout.selected_fleet.as_ref(), Some(&first));
    assert_eq!(model.layout.context, Context::Voyage { id: a });
}

#[test]
fn docking_on_the_workspace_leaves_the_view_and_docking_on_a_home_target_goes_home() {
    let (mut model, _, _, _, _) = two_voyages();
    model
        .apply(Action::SelectVoyage {
            id: model.layout.voyages[0].id.clone(),
        })
        .unwrap();
    assert_eq!(model.layout.view, WorkspaceView::Fleet);
    docked(&mut model, Context::Workspace).unwrap();
    assert_eq!(model.layout.view, WorkspaceView::Fleet);
    let home = model.layout.home.as_ref().unwrap();
    let on_home = home.fleets[0].placements[0].id.clone();
    let home_voyage = home.id.clone();
    docked(&mut model, Context::Vessel { id: on_home }).unwrap();
    assert_eq!(model.layout.view, WorkspaceView::Home);
    model
        .apply(Action::SelectVoyage {
            id: model.layout.voyages[0].id.clone(),
        })
        .unwrap();
    docked(&mut model, Context::Voyage { id: home_voyage }).unwrap();
    assert_eq!(model.layout.view, WorkspaceView::Home);
}

#[test]
fn docking_on_a_closed_fleet_or_voyage_is_refused_and_changes_nothing() {
    let (mut model, a, first, _, b) = two_voyages();
    let vessel = model.layout.voyages[0].fleets[0].placements[0].id.clone();
    model
        .apply(Action::CloseFleet { id: first.clone() })
        .unwrap();
    let before = model.layout.clone();
    for context in [
        Context::Fleet { id: first.clone() },
        Context::Vessel { id: vessel },
    ] {
        let error = docked(&mut model, context).unwrap_err();
        assert!(error.starts_with("Fleet 1 is closed"), "{error}");
        assert_eq!(before, model.layout);
    }
    model.apply(Action::SelectVoyage { id: a.clone() }).unwrap();
    model.apply(Action::SelectVoyage { id: b.clone() }).unwrap();
    model.apply(Action::CloseVoyage { id: a.clone() }).unwrap();
    let before = model.layout.clone();
    let error = docked(&mut model, Context::Voyage { id: a }).unwrap_err();
    assert!(error.starts_with("A is closed"), "{error}");
    assert_eq!(before, model.layout);
}

#[test]
fn docking_on_a_hidden_vessel_lands_on_its_fleet_without_revealing_it() {
    let (mut model, a, first, _, b) = two_voyages();
    let vessel = model.layout.voyages[0].fleets[0].placements[0].id.clone();
    model
        .apply(Action::SetPlacementHidden {
            id: vessel.clone(),
            hidden: true,
        })
        .unwrap();
    model.apply(Action::SelectVoyage { id: b }).unwrap();
    docked(&mut model, Context::Vessel { id: vessel.clone() }).unwrap();
    assert_eq!(model.layout.selected_voyage.as_ref(), Some(&a));
    assert_eq!(model.layout.selected_fleet.as_ref(), Some(&first));
    assert!(model.layout.last_vessels.is_empty());
    assert!(model.layout.voyages[0].fleets[0].placements[0].hidden);
}

#[test]
fn docking_on_a_portal_opens_its_voyage_and_focuses_the_portal() {
    let (mut model, a, _, second, b) = two_voyages();
    let portal = PlacementOwner::Portals { voyage: a.clone() };
    model
        .adopt(
            empty(&portal),
            &CoreTerminalId("t9".into()),
            "/work".into(),
            Launch::Terminal,
            None,
            Caller::Agent,
        )
        .unwrap();
    let id = model.layout.voyages[0].portals[0].id.clone();
    model.apply(Action::SelectVoyage { id: b }).unwrap();
    docked(&mut model, Context::Portal { id: id.clone() }).unwrap();
    assert_eq!(model.layout.selected_voyage.as_ref(), Some(&a));
    assert_eq!(model.layout.selected_fleet.as_ref(), Some(&second));
    assert_eq!(model.layout.last_vessels[0].vessel, id);
}

#[test]
fn docking_on_a_hidden_portal_or_a_hidden_portal_column_lands_on_the_fleet_without_revealing_it() {
    for column in [false, true] {
        let (mut model, a, _, second, b) = two_voyages();
        let portals = PlacementOwner::Portals { voyage: a.clone() };
        model
            .adopt(
                empty(&portals),
                &CoreTerminalId("t9".into()),
                "/work".into(),
                Launch::Terminal,
                None,
                Caller::Agent,
            )
            .unwrap();
        let id = model.layout.voyages[0].portals[0].id.clone();
        let hiding = if column {
            Action::SetPortalPresentation {
                voyage: a.clone(),
                visible: Some(false),
                mode: None,
                width: None,
            }
        } else {
            Action::SetPlacementHidden {
                id: id.clone(),
                hidden: true,
            }
        };
        model.apply(hiding).unwrap();
        model.apply(Action::SelectVoyage { id: b }).unwrap();
        let before = model.layout.voyages[0].clone();
        docked(&mut model, Context::Portal { id }).unwrap();
        assert_eq!(
            model.layout.selected_voyage.as_ref(),
            Some(&a),
            "column hidden: {column}"
        );
        assert_eq!(
            model.layout.selected_fleet.as_ref(),
            Some(&second),
            "column hidden: {column}"
        );
        assert!(
            model.layout.last_vessels.is_empty(),
            "column hidden: {column}"
        );
        assert_eq!(model.layout.voyages[0], before, "column hidden: {column}");
    }
}

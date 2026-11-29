use super::*;

#[test]
fn a_fresh_profile_gives_voyager_no_portal() {
    let mut model = Model {
        layout: Model::prepare(Layout::default(), "/tmp").unwrap(),
    };
    assert!(
        model
            .ensure_voyager("/tmp", crate::focus_hook::saved_launch("session-1"))
            .unwrap()
    );
    assert!(
        !model
            .ensure_voyager("/tmp", crate::focus_hook::saved_launch("session-2"))
            .unwrap()
    );
    let home = model.layout.home.as_ref().unwrap();
    assert!(home.portals.is_empty(), "Voyager has no Portal on Home");
    assert!(
        model
            .layout
            .voyages
            .iter()
            .chain(model.layout.home.iter())
            .flat_map(|voyage| voyage.fleets.iter())
            .flat_map(|fleet| fleet.placements.iter())
            .all(|placement| placement.vessel.0 != VOYAGER_VESSEL),
        "Voyager has no placement in any Fleet"
    );
    let vessel = model
        .layout
        .vessels
        .iter()
        .find(|item| is_voyager(item))
        .unwrap();
    assert_eq!(crate::focus_hook::session(vessel), Some("session-1"));
    let saved = model.layout.clone();
    assert_eq!(Model::prepare(saved.clone(), "/elsewhere").unwrap(), saved);

    let mut ended = saved;
    let vessel = ended
        .vessels
        .iter_mut()
        .find(|item| is_voyager(item))
        .unwrap();
    vessel.backend = Some(CoreTerminalId("t1".into()));
    let gone: Vec<crate::core_shapes::Terminal> = Vec::new();
    let (ready, closed) = crate::families::terminal::prepare_reopen(&mut ended, &gone);
    assert!(ready.is_empty() && !closed);
    let vessel = ended.vessels.iter().find(|item| is_voyager(item)).unwrap();
    assert_eq!(vessel.backend, Some(CoreTerminalId("t1".into())));
    assert_eq!(crate::focus_hook::session(vessel), Some("session-1"));
}

fn older_layout_with_voyager_on_home() -> (Layout, PlacementId, PlacementId) {
    let mut model = Model {
        layout: Model::prepare(Layout::default(), "/tmp").unwrap(),
    };
    model
        .apply(Action::CreateVoyage {
            name: "A".into(),
            cwd: "/tmp".into(),
        })
        .unwrap();
    model
        .ensure_voyager("/tmp", crate::focus_hook::saved_launch("session-1"))
        .unwrap();
    let voyager = model
        .layout
        .vessels
        .iter_mut()
        .find(|item| is_voyager(item))
        .unwrap();
    voyager.backend = Some(CoreTerminalId("t5".into()));
    let home = PlacementOwner::Portals {
        voyage: model.layout.home.as_ref().unwrap().id.clone(),
    };
    let old = PlacementId(model.id("placement").unwrap());
    model
        .insert(
            &home,
            PlacementInsertion::Empty,
            Placement {
                id: old.clone(),
                vessel: VesselId(VOYAGER_VESSEL.into()),
                name: "Voyager".into(),
                name_origin: voyager_contract::NameOrigin::Deliberate,
                hidden: false,
            },
            Caller::Person,
        )
        .unwrap();
    let other = model
        .placement("/tmp".into(), "terminal".into(), "Notes".into(), None)
        .unwrap();
    let kept = other.id.clone();
    model
        .insert(&home, PlacementInsertion::Empty, other, Caller::Person)
        .unwrap();
    (model.layout, old, kept)
}

#[test]
fn loading_an_older_layout_removes_the_voyager_home_portal_and_keeps_everything_else() {
    let (older, old, kept) = older_layout_with_voyager_on_home();
    let home = older.home.as_ref().unwrap();
    assert_eq!(home.portals.len(), 2);
    assert!(panels::Group::of_portals(home).unwrap().placed(&old));
    let loaded = Model::prepare(older.clone(), "/tmp").unwrap();
    let after = loaded.home.as_ref().unwrap();
    assert_eq!(
        after
            .portals
            .iter()
            .map(|portal| portal.id.clone())
            .collect::<Vec<_>>(),
        vec![kept.clone()]
    );
    let column = panels::Group::of_portals(after).unwrap();
    assert!(!column.placed(&old) && column.placed(&kept));
    assert_eq!(
        loaded.vessels, older.vessels,
        "every Vessel, Voyager's backend and saved session included, is unchanged"
    );
    assert_eq!(loaded.voyages, older.voyages);
    assert_eq!(after.fleets, home.fleets);
    assert_eq!(loaded.context, older.context);
    assert_eq!(loaded.selected_voyage, older.selected_voyage);
    assert_eq!(loaded.selected_fleet, older.selected_fleet);
}

#[test]
fn a_closed_voyager_home_portal_is_removed_too_and_the_column_stays_hidden() {
    let (older, old, kept) = older_layout_with_voyager_on_home();
    let mut closed = Model { layout: older };
    closed
        .apply(Action::RemovePlacement { id: kept.clone() })
        .unwrap();
    crate::panels::discard(&mut closed.layout, &kept).unwrap();
    closed
        .apply(Action::RemovePlacement { id: old.clone() })
        .unwrap();
    let home = closed.layout.home.as_ref().unwrap();
    assert!(home.portals.iter().any(|portal| portal.id == old));
    assert!(
        home.portal_layout
            .as_ref()
            .is_some_and(|column| column.root.is_none() && !column.visible)
    );
    let loaded = Model::prepare(closed.layout.clone(), "/tmp").unwrap();
    let after = loaded.home.as_ref().unwrap();
    assert!(after.portals.is_empty());
    assert!(
        after
            .portal_layout
            .as_ref()
            .is_some_and(|column| column.root.is_none() && !column.visible)
    );
    assert_eq!(loaded.vessels, closed.layout.vessels);
}

#[test]
fn a_dock_on_the_removed_voyager_portal_moves_to_home() {
    let (mut older, old, _) = older_layout_with_voyager_on_home();
    older.context = voyager_contract::Context::Portal { id: old };
    let loaded = Model::prepare(older, "/tmp").unwrap();
    assert_eq!(
        loaded.context,
        voyager_contract::Context::Voyage {
            id: loaded.home.as_ref().unwrap().id.clone()
        }
    );
}

#[test]
fn removing_the_voyager_home_portal_is_done_once() {
    let (older, _, _) = older_layout_with_voyager_on_home();
    let first = Model::prepare(older, "/tmp").unwrap();
    let second = Model::prepare(first.clone(), "/tmp").unwrap();
    assert_eq!(second, first, "the second start changes nothing");
}

#[test]
fn a_layout_without_the_voyager_portal_loads_untouched() {
    let (older, old, _) = older_layout_with_voyager_on_home();
    let mut without = Model { layout: older };
    without
        .apply(Action::RemovePlacement { id: old.clone() })
        .unwrap();
    crate::panels::discard(&mut without.layout, &old).unwrap();
    let saved = Model::prepare(without.layout, "/tmp").unwrap();
    assert_eq!(Model::prepare(saved.clone(), "/tmp").unwrap(), saved);
}

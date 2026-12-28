use super::*;
use voyager_principles::serves;

#[test]
fn a_fresh_profile_gives_voyager_no_portal() {
    let mut model = Model {
        layout: Model::prepare(Layout::default(), "/tmp").unwrap(),
    };
    assert!(
        model
            .ensure_voyager("/tmp", crate::voyager::agent::agent().fresh("session-1"))
            .unwrap()
    );
    assert!(
        !model
            .ensure_voyager("/tmp", crate::voyager::agent::agent().fresh("session-2"))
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
    assert_eq!(
        crate::voyager::agent::agent().session(vessel),
        Some("session-1")
    );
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
    assert_eq!(
        crate::voyager::agent::agent().session(vessel),
        Some("session-1")
    );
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
        .ensure_voyager("/tmp", crate::voyager::agent::agent().fresh("session-1"))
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
    model.layout.migrations.clear();
    (model.layout, old, kept)
}

fn add_voyager_home_portal(layout: Layout) -> (Layout, PlacementId) {
    let mut model = Model { layout };
    let home = PlacementOwner::Portals {
        voyage: model.layout.home.as_ref().unwrap().id.clone(),
    };
    let id = PlacementId(model.id("placement").unwrap());
    model
        .insert(
            &home,
            PlacementInsertion::Empty,
            Placement {
                id: id.clone(),
                vessel: VesselId(VOYAGER_VESSEL.into()),
                name: "Voyager".into(),
                name_origin: voyager_contract::NameOrigin::Deliberate,
                hidden: false,
            },
            Caller::Person,
        )
        .unwrap();
    (model.layout, id)
}

#[test]
fn an_older_layout_loses_the_voyager_home_portal_on_first_load_and_keeps_everything_else() {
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
    assert_eq!(
        loaded.migrations,
        vec![voyager::VOYAGER_HOME_PORTAL_REMOVED.to_owned()]
    );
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
fn a_voyager_portal_added_on_purpose_after_the_upgrade_is_kept_on_every_load() {
    let (older, _, _) = older_layout_with_voyager_on_home();
    let upgraded = Model::prepare(older, "/tmp").unwrap();
    let (chosen, portal) = add_voyager_home_portal(upgraded);
    let first = Model::prepare(chosen.clone(), "/tmp").unwrap();
    let second = Model::prepare(first.clone(), "/tmp").unwrap();
    assert_eq!(
        first, chosen,
        "the next load keeps the Portal the person added"
    );
    assert_eq!(second, chosen, "every later load keeps it too");
    assert!(
        second
            .home
            .as_ref()
            .unwrap()
            .portals
            .iter()
            .any(|placement| placement.id == portal)
    );
}

#[test]
fn a_fresh_profile_records_the_removal_at_its_first_load() {
    let created = crate::families::structure::first_voyage(Layout::default(), "/tmp", "home-op")
        .unwrap()
        .0;
    assert!(
        created
            .migrations
            .iter()
            .any(|name| name == voyager::VOYAGER_HOME_PORTAL_REMOVED)
    );
    let mut prepared = Model {
        layout: Model::prepare(Layout::default(), "/tmp").unwrap(),
    };
    prepared
        .ensure_voyager("/tmp", crate::voyager::agent::agent().fresh("session-1"))
        .unwrap();
    let prepared = prepared.layout;
    assert!(
        prepared
            .migrations
            .iter()
            .any(|name| name == voyager::VOYAGER_HOME_PORTAL_REMOVED)
    );
    let (chosen, _) = add_voyager_home_portal(prepared);
    assert_eq!(Model::prepare(chosen.clone(), "/tmp").unwrap(), chosen);
}

#[test]
fn an_unknown_migration_name_is_kept_and_is_not_an_error() {
    let (mut older, old, _) = older_layout_with_voyager_on_home();
    older.migrations.push("a-later-migration".to_owned());
    let loaded = Model::prepare(older, "/tmp").unwrap();
    assert_eq!(
        loaded.migrations,
        vec![
            "a-later-migration".to_owned(),
            voyager::VOYAGER_HOME_PORTAL_REMOVED.to_owned(),
        ]
    );
    assert!(
        loaded
            .home
            .as_ref()
            .unwrap()
            .portals
            .iter()
            .all(|placement| placement.id != old)
    );
    assert_eq!(Model::prepare(loaded.clone(), "/tmp").unwrap(), loaded);
}

fn loaded_from_core(layout: &Layout) -> Result<Layout, String> {
    let mut value = voyager_contract::layout_document::write(
        layout,
        &voyager_contract::layout_document::Kept::default(),
    )
    .unwrap();
    crate::agent_programs::upgrade_stored_launches(&mut value);
    let voyager_contract::layout_document::Reading::Open { layout, .. } =
        voyager_contract::layout_document::read(value)
    else {
        panic!("the older layout document is readable");
    };
    crate::layout_store::prepared(*layout, "/tmp")
}

#[test]
fn an_older_layout_showing_only_the_voyager_home_portal_loads_with_the_column_left_empty() {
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
        .ensure_voyager("/tmp", crate::voyager::agent::agent().fresh("session-1"))
        .unwrap();
    model
        .layout
        .vessels
        .iter_mut()
        .find(|item| is_voyager(item))
        .unwrap()
        .backend = Some(CoreTerminalId("t5".into()));
    model.layout.migrations.clear();
    let (older, old) = add_voyager_home_portal(model.layout);
    let owner = PlacementOwner::Portals {
        voyage: older.home.as_ref().unwrap().id.clone(),
    };
    let mut saving = Model { layout: older };
    saving
        .apply(Action::SaveArrangement {
            owner: owner.clone(),
            name: "Older".into(),
        })
        .unwrap();
    let older = saving.layout;
    let saved = |layout: &Layout| {
        layout
            .arrangements
            .iter()
            .find(|saved| saved.owner == owner && saved.name == "Older")
            .map(|saved| saved.root.clone())
    };
    assert!(
        saved(&older).is_some_and(|root| panels::contains(&root, &old)),
        "the older build saved a Home arrangement naming the Voyager Portal"
    );
    let home = older.home.as_ref().unwrap();
    assert_eq!(
        home.portal_layout
            .as_ref()
            .and_then(|column| column.root.clone()),
        Some(Split::Leaf {
            placement: old.clone()
        }),
        "the older Home arrangement shows the Voyager Portal as its root"
    );
    let mut closed = Model {
        layout: older.clone(),
    };
    closed
        .apply(Action::RemovePlacement { id: old.clone() })
        .unwrap();
    let rule = closed.layout.home.as_ref().unwrap().portal_layout.clone();

    let loaded = loaded_from_core(&older).expect("the older layout is not refused");
    let after = loaded.home.as_ref().unwrap();
    assert!(after.portals.is_empty(), "the Voyager Portal is removed");
    assert!(
        after
            .portal_layout
            .as_ref()
            .is_some_and(|column| column.root.is_none())
    );
    assert_eq!(
        after.portal_layout, rule,
        "the column is what removing that placement leaves"
    );
    assert!(
        saved(&loaded).is_some_and(|root| !panels::contains(&root, &old)),
        "the saved Home arrangement is kept and no longer names the Voyager Portal"
    );
    assert_eq!(loaded.vessels, older.vessels);
    assert_eq!(loaded.voyages, older.voyages);
    assert_eq!(after.fleets, home.fleets);
    assert_eq!(loaded.context, older.context);
    assert_eq!(loaded.selected_voyage, older.selected_voyage);
    assert_eq!(loaded.selected_fleet, older.selected_fleet);
    assert_eq!(
        loaded.migrations,
        vec![voyager::VOYAGER_HOME_PORTAL_REMOVED.to_owned()]
    );
    assert_eq!(
        loaded_from_core(&loaded).unwrap(),
        loaded,
        "the next load changes nothing"
    );
}

fn model_with_voyager() -> Model {
    let mut model = Model {
        layout: Model::prepare(Layout::default(), "/tmp").unwrap(),
    };
    model
        .ensure_voyager("/tmp", crate::voyager::agent::agent().fresh("session-1"))
        .unwrap();
    model
}

fn voyager_of(model: &Model) -> &Vessel {
    model
        .layout
        .vessels
        .iter()
        .find(|item| is_voyager(item))
        .unwrap()
}

fn handoff() -> voyager_contract::Handoff {
    voyager_contract::Handoff {
        from: "claude".into(),
        id: "session-1".into(),
        transcript: voyager_contract::Transcript::Found {
            path: "/scratch/session-1.jsonl".into(),
        },
    }
}

#[test]
fn a_switch_saves_the_fresh_record_and_the_handoff_in_one_change_and_keeps_no_other_copy_of_the_old_id()
 {
    let mut model = model_with_voyager();
    let fresh = crate::voyager::agent::named("codex")
        .unwrap()
        .fresh("ignored");
    model
        .switch_voyager(fresh.clone(), Some(handoff()))
        .unwrap();
    let vessel = voyager_of(&model);
    assert_eq!(vessel.launch, Some(fresh));
    assert_eq!(vessel.handoff, Some(handoff()));
    assert_eq!(vessel.backend, None);
    assert_eq!(crate::voyager::agent::agent().session(vessel), None);
}

#[test]
fn a_switch_during_an_unconfirmed_start_saves_neither_the_record_nor_the_handoff() {
    let mut model = model_with_voyager();
    let before = model.layout.clone();
    model
        .layout
        .vessels
        .iter_mut()
        .find(|item| is_voyager(item))
        .unwrap()
        .start_pending = Some("voyager-start-1".into());
    let pending = model.layout.clone();
    let fresh = crate::voyager::agent::named("codex")
        .unwrap()
        .fresh("ignored");
    assert!(model.switch_voyager(fresh, Some(handoff())).is_err());
    assert_eq!(model.layout, pending);
    assert_ne!(model.layout, before);
    assert_eq!(voyager_of(&model).handoff, None);
}

#[test]
fn recording_the_thread_of_the_first_start_clears_the_handoff_in_the_same_change() {
    let mut model = model_with_voyager();
    let fresh = crate::voyager::agent::named("codex")
        .unwrap()
        .fresh("ignored");
    model
        .switch_voyager(fresh.clone(), Some(handoff()))
        .unwrap();
    let recorded = crate::voyager::agent::with_thread(&fresh, "th-1").unwrap();
    model.record_voyager_thread(Some(recorded.clone())).unwrap();
    let vessel = voyager_of(&model);
    assert_eq!(vessel.launch, Some(recorded));
    assert_eq!(vessel.handoff, None);
}

#[test]
fn recording_with_no_new_thread_still_clears_a_handoff_that_was_delivered() {
    let mut model = model_with_voyager();
    let fresh = crate::voyager::agent::named("codex")
        .unwrap()
        .fresh("ignored");
    model
        .switch_voyager(fresh.clone(), Some(handoff()))
        .unwrap();
    model.record_voyager_thread(None).unwrap();
    let vessel = voyager_of(&model);
    assert_eq!(vessel.launch, Some(fresh));
    assert_eq!(vessel.handoff, None);
}

serves!(
    Principle::AgnosticOfAgentAndWorkflow,
    a_fresh_profile_gives_voyager_no_portal,
    a_voyager_portal_added_on_purpose_after_the_upgrade_is_kept_on_every_load,
    an_older_layout_loses_the_voyager_home_portal_on_first_load_and_keeps_everything_else
);

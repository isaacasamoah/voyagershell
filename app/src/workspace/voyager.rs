use crate::panels;
use voyager_contract::{Context, Handoff, Layout, PlacementId, Vessel, VesselId, launch::Launch};

pub(crate) const VOYAGER_VESSEL: &str = "voyager";

pub(crate) fn is_voyager(vessel: &Vessel) -> bool {
    vessel.id.0 == VOYAGER_VESSEL
}

pub(crate) fn ensure_voyager(
    layout: &mut Layout,
    cwd: &str,
    launch: Launch,
) -> Result<bool, String> {
    if layout.vessels.iter().any(is_voyager) {
        return Ok(false);
    }
    layout.vessels.push(Vessel {
        id: VesselId(VOYAGER_VESSEL.into()),
        type_id: "terminal".into(),
        cwd: cwd.into(),
        backend: None,
        configuration: None,
        start_pending: None,
        launch: Some(launch),
        shell_intent: None,
        adopted: false,
        handoff: None,
    });
    Ok(true)
}

pub(crate) fn set_voyager_launch(
    layout: &mut Layout,
    launch: Launch,
    keep: bool,
) -> Result<(), String> {
    let found = layout.vessels.iter_mut().find(|item| is_voyager(item));
    let content = found.ok_or("Voyager's Vessel is missing")?;
    if content.start_pending.is_some() {
        return Err("Voyager's start is unconfirmed".into());
    }
    content.launch = Some(launch);
    if !keep {
        (content.backend, content.shell_intent) = (None, None);
    }
    Ok(())
}

fn set_voyager_handoff(layout: &mut Layout, handoff: Option<Handoff>) -> Result<(), String> {
    let found = layout.vessels.iter_mut().find(|item| is_voyager(item));
    found.ok_or("Voyager's Vessel is missing")?.handoff = handoff;
    Ok(())
}

pub(crate) fn switch_voyager(
    layout: &mut Layout,
    fresh: Launch,
    handoff: Option<Handoff>,
) -> Result<(), String> {
    set_voyager_launch(layout, fresh, false)?;
    set_voyager_handoff(layout, handoff)
}

pub(crate) fn record_voyager_thread(
    layout: &mut Layout,
    launch: Option<Launch>,
) -> Result<(), String> {
    if let Some(launch) = launch {
        set_voyager_launch(layout, launch, true)?;
    }
    set_voyager_handoff(layout, None)
}

pub(crate) const VOYAGER_HOME_PORTAL_REMOVED: &str = "voyager-home-portal-removed";

pub(crate) fn drop_voyager_home_portal(layout: &mut Layout) -> Result<(), String> {
    if layout
        .migrations
        .iter()
        .any(|name| name == VOYAGER_HOME_PORTAL_REMOVED)
    {
        return Ok(());
    }
    layout
        .migrations
        .push(VOYAGER_HOME_PORTAL_REMOVED.to_owned());
    let shown: Vec<PlacementId> = layout
        .home
        .iter()
        .flat_map(|home| home.portals.iter())
        .filter(|portal| portal.vessel.0 == VOYAGER_VESSEL)
        .map(|portal| portal.id.clone())
        .collect();
    for id in &shown {
        panels::discard(layout, id)?;
    }
    if let (Context::Portal { id }, Some(home)) = (&layout.context, &layout.home)
        && shown.contains(id)
    {
        layout.context = Context::Voyage {
            id: home.id.clone(),
        };
    }
    Ok(())
}

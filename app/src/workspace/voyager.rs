use crate::panels;
use voyager_contract::{Context, Layout, PlacementId, Vessel};

pub(crate) const VOYAGER_VESSEL: &str = "voyager";

pub(crate) fn is_voyager(vessel: &Vessel) -> bool {
    vessel.id.0 == VOYAGER_VESSEL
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

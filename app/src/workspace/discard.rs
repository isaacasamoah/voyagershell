use crate::panels;
use voyager_contract::{Context, Layout, PlacementId, VesselId};

pub(crate) fn discard_vessels(layout: &mut Layout, vessels: &[VesselId]) -> Result<bool, String> {
    if vessels.is_empty() {
        return Ok(false);
    }
    let mut candidate = layout.clone();
    let placements: Vec<_> = layout
        .containers()
        .flat_map(|voyage| {
            voyage
                .fleets
                .iter()
                .flat_map(|fleet| fleet.placements.iter())
                .chain(voyage.portals.iter())
        })
        .filter(|panel| vessels.contains(&panel.vessel))
        .map(|panel| panel.id.clone())
        .collect();
    for id in &placements {
        panels::discard(&mut candidate, id)?;
    }
    candidate
        .vessels
        .retain(|content| !vessels.contains(&content.id));
    let changed = candidate != *layout;
    *layout = candidate;
    Ok(changed)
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
        .filter(|portal| portal.vessel.0 == super::VOYAGER_VESSEL)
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

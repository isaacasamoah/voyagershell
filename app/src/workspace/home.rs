use super::Model;
use crate::panels;
use voyager_contract::{PlacementInsertion, PlacementOwner, Side, VesselId, caller::Caller};

impl Model {
    pub(crate) fn add_first_home_terminal(
        &mut self,
        cwd: &str,
        operation: &str,
    ) -> Result<VesselId, String> {
        let home = self.layout.home.as_ref().ok_or("Home not found")?;
        let fleet = home.fleets.first().ok_or("Home has no Fleet")?;
        let owner = PlacementOwner::Fleet {
            id: fleet.id.clone(),
        };
        let beside = fleet
            .placements
            .first()
            .ok_or("Home has no placement to sit beside")?
            .id
            .clone();
        let name = panels::default_name(&fleet.placements, "terminal");
        let panel = self.placement(cwd.into(), "terminal".into(), name, None)?;
        let vessel = panel.vessel.clone();
        self.layout
            .vessels
            .iter_mut()
            .find(|item| item.id == vessel)
            .ok_or("The Home terminal's Vessel was not made")?
            .start_pending = Some(operation.into());
        let insertion = PlacementInsertion::Beside {
            id: beside,
            side: Side::Right,
        };
        self.insert(&owner, insertion, panel, Caller::Person)?;
        Ok(vessel)
    }
}

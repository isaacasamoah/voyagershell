use gpui_shell::{HostError, HostValue};
use voyager_app::client::{Client, TurnRead};

use crate::bridge::Bridge;

fn view(client: &Client) -> Result<HostValue, HostError> {
    serde_json::to_string(&client.settings_view())
        .map(HostValue::from)
        .map_err(|error| HostError::new(error.to_string()))
}

pub(crate) fn register(bridge: Bridge, client: &Client, turn: &TurnRead) -> Bridge {
    let reader = client.clone();
    let writer = client.clone();
    let restarter = client.clone();
    let canceller = client.clone();
    let lister = client.clone();
    let turn = turn.clone();
    bridge
        .function("settings", move |_| view(&reader))
        .function("settings_change", move |arguments| {
            writer
                .settings_change(
                    arguments.string(0)?,
                    arguments.string(1)?,
                    arguments.string(2)?,
                )
                .map_err(HostError::new)?;
            view(&writer)
        })
        .function("fleet_states", move |_| {
            serde_json::to_string(&lister.fleet_states())
                .map(HostValue::from)
                .map_err(|error| HostError::new(error.to_string()))
        })
        .function("restart_voyager", move |_| {
            restarter
                .restart_voyager(turn.clone())
                .map_err(HostError::new)?;
            Ok(HostValue::Null)
        })
        .function("cancel_restart", move |_| {
            canceller.cancel_restart().map_err(HostError::new)?;
            Ok(HostValue::Null)
        })
}

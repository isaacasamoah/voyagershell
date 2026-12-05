use gpui_shell::{HostError, HostValue};
use voyager_app::client::Client;

use crate::bridge::Bridge;

fn view(client: &Client) -> Result<HostValue, HostError> {
    serde_json::to_string(&client.settings_view())
        .map(HostValue::from)
        .map_err(|error| HostError::new(error.to_string()))
}

pub(crate) fn register(bridge: Bridge, client: &Client) -> Bridge {
    let reader = client.clone();
    let writer = client.clone();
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
}

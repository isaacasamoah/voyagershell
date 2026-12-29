use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use gpui::{AnyView, App, AppContext as _, IntoElement as _, ParentElement as _, div};
use gpui_shell::{HostError, HostModule, HostValue};
use voyager_app::{client::Client, content::InstalledType};
use voyager_contract::{VesselId, operations};

use crate::{bridge::Bridge, manifest_view::ManifestView, script_vessel::ScriptVessel};

#[derive(Clone)]
pub struct Host {
    client: Client,
    opened: Rc<RefCell<HashMap<String, AnyView>>>,
    asking: Rc<Cell<bool>>,
}

impl Host {
    pub fn new(client: Client) -> Self {
        Self {
            client,
            opened: Rc::default(),
            asking: Rc::default(),
        }
    }

    pub(crate) fn drop_closed(&self, cx: &mut App) {
        if self.opened.borrow().is_empty() || self.asking.replace(true) {
            return;
        }
        let host = self.clone();
        cx.spawn(async move |cx| {
            host.asking.set(false);
            let drawn = host.opened.borrow().keys().cloned().map(VesselId).collect();
            let Ok(closed) = host.client.closed_among(drawn).await else {
                return;
            };
            cx.update(|_| {
                let mut opened = host.opened.borrow_mut();
                for vessel in closed {
                    opened.remove(&vessel.0);
                }
            });
        })
        .detach();
    }

    fn view(&self, vessel: VesselId, type_id: &str, cx: &mut App) -> AnyView {
        if let Some(view) = self.opened.borrow().get(&vessel.0) {
            return view.clone();
        }
        let id = vessel.0.clone();
        let client = self.client.clone();
        let view: AnyView = match self.client.vessel_types().installed(type_id) {
            Ok(InstalledType::Script(package)) => cx
                .new(|cx| ScriptVessel::new(vessel, package.folder, cx))
                .into(),
            Ok(InstalledType::Manifest(manifest)) => cx
                .new(|cx| ManifestView::new(vessel, Ok(*manifest), client, cx))
                .into(),
            Err(name) => cx
                .new(|cx| ManifestView::new(vessel, Err(name), client, cx))
                .into(),
        };
        self.opened.borrow_mut().insert(id, view.clone());
        self.drop_closed(cx);
        view
    }

    pub fn module(&self) -> Result<HostModule, HostError> {
        let catalog = self.client.clone();
        let host = self.clone();
        Bridge::new(&operations::CONTENT_VIEW)
            .async_function("descriptions", move |_| {
                let client = catalog.clone();
                Ok(async move {
                    let catalog = client.vessel_types().catalog().map_err(HostError::new)?;
                    let raw = serde_json::to_string(&catalog)
                        .map_err(|error| HostError::new(error.to_string()))?;
                    if raw.len() > voyager_app::content::ENVELOPE_LIMIT {
                        return Err(HostError::new(
                            "Content descriptions exceed the envelope limit",
                        ));
                    }
                    Ok(HostValue::from(raw))
                })
            })
            .component("Vessel", move |args, _, cx| {
                let prop = |name: &str| match args.props() {
                    HostValue::Object(fields) => fields.iter().find_map(|(key, value)| {
                        (key == name)
                            .then(|| value.as_str())
                            .flatten()
                            .map(str::to_owned)
                    }),
                    _ => None,
                };
                let (Some(id), Some(type_id)) = (prop("vesselId"), prop("typeId")) else {
                    return div()
                        .child("A Vessel needs an identity and a type")
                        .into_any_element();
                };
                host.view(VesselId(id), &type_id, cx).into_any_element()
            })
            .finish()
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests;

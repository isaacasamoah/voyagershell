use std::{cell::RefCell, collections::HashMap, rc::Rc};

use gpui::{AnyView, AppContext as _, IntoElement as _, ParentElement as _, div};
use gpui_shell::{HostError, HostModule, HostValue};
use voyager_app::{client::Client, content::InstalledType};
use voyager_contract::{VesselId, operations};

use crate::{bridge::Bridge, manifest_view::ManifestView, script_vessel::ScriptVessel};

#[derive(Clone)]
pub struct Host {
    client: Client,
}

impl Host {
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    pub fn module(&self) -> Result<HostModule, HostError> {
        let catalog = self.client.clone();
        let client = self.client.clone();
        let opened: Rc<RefCell<HashMap<String, AnyView>>> = Rc::new(RefCell::new(HashMap::new()));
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
                let cached = opened.borrow().get(&id).cloned();
                if let Some(view) = cached {
                    return view.into_any_element();
                }
                let vessel = VesselId(id.clone());
                let view: AnyView = match client.vessel_types().installed(&type_id) {
                    Ok(InstalledType::Script(package)) => cx
                        .new(|cx| ScriptVessel::new(vessel, package.folder, cx))
                        .into(),
                    Ok(InstalledType::Manifest(manifest)) => cx
                        .new(|cx| ManifestView::new(vessel, Ok(*manifest), client.clone(), cx))
                        .into(),
                    Err(name) => cx
                        .new(|cx| ManifestView::new(vessel, Err(name), client.clone(), cx))
                        .into(),
                };
                opened.borrow_mut().insert(id, view.clone());
                view.into_any_element()
            })
            .finish()
    }
}

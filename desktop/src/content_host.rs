use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
};

use gpui::{
    AnyElement, AnyView, App, AppContext as _, ElementId, IntoElement as _, ParentElement as _,
    StyleRefinement, Styled as _, Window, div,
};
use gpui_shell::{HostError, HostModule, HostValue};
use voyager_app::{client::Client, content::InstalledType};
use voyager_contract::{VesselId, operations};

use crate::{bridge::Bridge, manifest_view::ManifestView, script_vessel::ScriptVessel};

#[derive(Clone, Copy, PartialEq)]
enum Found {
    Script,
    Manifest,
    Nothing,
}

impl Found {
    fn of(installed: &Result<InstalledType, Option<String>>) -> Self {
        match installed {
            Ok(InstalledType::Script(_)) => Self::Script,
            Ok(InstalledType::Manifest(_)) => Self::Manifest,
            Err(_) => Self::Nothing,
        }
    }
}

struct Opened {
    type_id: String,
    found: Found,
    view: AnyView,
    shown: Rc<()>,
}

pub(crate) fn kept(view: AnyView, window: &Window) -> AnyElement {
    kept_unless(window.is_a11y_active(), view)
}

fn kept_unless(accessibility: bool, view: AnyView) -> AnyElement {
    if accessibility {
        view.into_any_element()
    } else {
        view.cached(StyleRefinement::default().size_full())
            .into_any_element()
    }
}

pub(crate) fn mark_drawn(id: String, shown: &Rc<()>, window: &mut Window) {
    window.with_global_id(ElementId::Name(id.into()), |element, window| {
        window.with_element_state(element, |_: Option<Rc<()>>, _| ((), shown.clone()));
    });
}

pub(crate) fn is_drawn(shown: &Weak<()>) -> bool {
    shown.strong_count() > 1
}

#[derive(Clone)]
pub struct Host {
    client: Client,
    opened: Rc<RefCell<HashMap<String, Opened>>>,
}

impl Host {
    pub fn new(client: Client) -> Self {
        Self {
            client,
            opened: Rc::default(),
        }
    }

    pub(crate) fn drop_closed(&self, cx: &mut App) {
        let drawn: Vec<_> = self.opened.borrow().keys().cloned().map(VesselId).collect();
        if drawn.is_empty() {
            return;
        }
        let host = self.clone();
        cx.spawn(async move |cx| {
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

    pub(crate) fn shows_a_script(&self) -> bool {
        self.opened
            .borrow()
            .values()
            .any(|opened| opened.found == Found::Script && is_drawn(&Rc::downgrade(&opened.shown)))
    }

    pub(crate) fn look_up_again(&self) {
        let types = self.client.vessel_types();
        self.opened.borrow_mut().retain(|_, opened| {
            opened.found == Found::Manifest
                || opened.found == Found::of(&types.installed(&opened.type_id))
        });
    }

    fn draw(
        &self,
        vessel: VesselId,
        type_id: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let id = vessel.0.clone();
        let drawn_before = self.opened.borrow().contains_key(&id);
        if !drawn_before {
            self.open(vessel, type_id, cx);
        }
        let opened = self.opened.borrow();
        let Opened {
            found, view, shown, ..
        } = &opened[&id];
        mark_drawn(id, shown, window);
        if drawn_before && *found == Found::Script {
            kept(view.clone(), window)
        } else {
            view.clone().into_any_element()
        }
    }

    fn open(&self, vessel: VesselId, type_id: &str, cx: &mut App) {
        let id = vessel.0.clone();
        let client = self.client.clone();
        let installed = self.client.vessel_types().installed(type_id);
        let found = Found::of(&installed);
        let shown = Rc::<()>::default();
        let view: AnyView = match installed {
            Ok(InstalledType::Script(folder)) => {
                let workspace = client.clone();
                let of = vessel.clone();
                let cwd = async move { workspace.vessel_cwd(of).await.unwrap_or_default() };
                let shown = Rc::downgrade(&shown);
                cx.new(|cx| ScriptVessel::new(vessel, folder, cwd, shown, cx))
                    .into()
            }
            Ok(InstalledType::Manifest(manifest)) => cx
                .new(|cx| ManifestView::new(vessel, Ok(*manifest), client, cx))
                .into(),
            Err(name) => cx
                .new(|cx| ManifestView::new(vessel, Err(name), client, cx))
                .into(),
        };
        let opened = Opened {
            type_id: type_id.to_owned(),
            found,
            view,
            shown,
        };
        self.opened.borrow_mut().insert(id, opened);
        self.drop_closed(cx);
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
            .component("Vessel", move |args, window, cx| {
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
                host.draw(VesselId(id), &type_id, window, cx)
            })
            .finish()
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests;

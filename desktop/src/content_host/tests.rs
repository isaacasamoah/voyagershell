use super::Host;
use crate::script_vessel::ScriptVessel;
use gpui::{
    AnyWindowHandle, AppContext as _, AsyncApp, Context, Entity, IntoElement, ParentElement as _,
    Render, Styled as _, WeakEntity, Window, WindowOptions, div,
};
use gpui_shell::ShellRuntime;
use std::{
    cell::Cell,
    fs,
    path::Path,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};
use voyager_app::{client::Client, core::Core};
use voyager_contract::{Action, Outcome, Request, VesselId};

const PATIENCE: Duration = Duration::from_secs(10);
const SCRIPT: &str = r#"
import { View, div } from "gpui-kit";
export default class extends View { render() { return div(); } }
"#;

struct Session(String);

impl Drop for Session {
    fn drop(&mut self) {
        let stopped = Core::connect(&self.0).and_then(|mut core| {
            core.server_stop()?;
            core.close()
        });
        if let Err(error) = stopped {
            eprintln!("The test's Core session was not stopped: {error:?}");
        }
    }
}

struct Stage(Host);

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .children(self.0.opened.borrow().values().cloned())
    }
}

struct Script {
    view: WeakEntity<ScriptVessel>,
    engine: Weak<ShellRuntime>,
}

impl Script {
    fn gone(&self) -> bool {
        self.view.upgrade().is_none() && self.engine.upgrade().is_none()
    }

    fn running(&self) -> bool {
        self.view.upgrade().is_some() && self.engine.upgrade().is_some()
    }
}

async fn until(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    what: &str,
    done: impl Fn(&mut AsyncApp) -> bool,
) {
    let started = Instant::now();
    while !done(cx) {
        assert!(started.elapsed() < PATIENCE, "{what} never happened");
        cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
}

async fn opened(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    host: &Host,
    vessel: &VesselId,
    folder: &Path,
) -> Script {
    let view: Entity<ScriptVessel> =
        cx.update(|cx| cx.new(|cx| ScriptVessel::new(vessel.clone(), folder.to_owned(), cx)));
    host.opened
        .borrow_mut()
        .insert(vessel.0.clone(), view.clone().into());
    let weak = view.downgrade();
    drop(view);
    until(cx, window, "the script starting", |cx| {
        weak.read_with(cx, |view, _| view.engine().is_some())
            .unwrap_or_default()
    })
    .await;
    let engine = weak
        .read_with(cx, |view, _| view.engine())
        .unwrap()
        .unwrap();
    Script { view: weak, engine }
}

#[test]
fn only_a_closed_vessel_loses_its_view_and_its_script_engine() {
    let session = Session(format!("voyager-content-host-{}", std::process::id()));
    let client = Client::open(session.0.clone(), "/tmp".into());
    let inspect = {
        let client = client.clone();
        move || {
            client
                .call(Request {
                    request_id: client.request_id(),
                    expected_version: 0,
                    action: Action::Inspect,
                })
                .unwrap()
        }
    };
    let placement = inspect().layout.voyages[0].fleets[0].placements[0].clone();
    let folder = std::env::temp_dir().join(&session.0);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("vessel.json"), r#"{"name": "Still"}"#).unwrap();
    fs::write(folder.join("main.js"), SCRIPT).unwrap();
    let finished = Rc::new(Cell::new(false));
    let done = finished.clone();
    let used = folder.clone();
    gpui_platform::headless()
        .with_quit_mode(gpui::QuitMode::Explicit)
        .run(move |cx| {
            gpui_shell::init_with_components(
                cx,
                &crate::native_registry(Default::default()).unwrap(),
            );
            let host = Host::new(client.clone());
            let staged = host.clone();
            let window: AnyWindowHandle = cx
                .open_window(
                    WindowOptions {
                        focus: false,
                        show: false,
                        ..Default::default()
                    },
                    move |_, cx| cx.new(|_| Stage(staged)),
                )
                .unwrap()
                .into();
            cx.spawn(async move |cx| {
                let placed = opened(cx, window, &host, &placement.vessel, &used).await;
                let unplaced = VesselId("never-placed".into());
                let unplaced = opened(cx, window, &host, &unplaced, &used).await;

                cx.update(|cx| host.drop_closed(cx));
                until(cx, window, "the unplaced Vessel being dropped", |_| {
                    unplaced.gone()
                })
                .await;
                assert!(placed.running(), "a placed Vessel was dropped");

                let version = inspect().version;
                let removed = client
                    .call(Request {
                        request_id: client.request_id(),
                        expected_version: version,
                        action: Action::RemovePlacement { id: placement.id },
                    })
                    .unwrap();
                assert_eq!(removed.status, Outcome::Applied, "{:?}", removed.message);
                cx.update(|cx| host.drop_closed(cx));
                until(cx, window, "the closed Vessel being dropped", |_| {
                    placed.gone()
                })
                .await;

                let late =
                    cx.update(|cx| host.view(placement.vessel.clone(), "still", cx).downgrade());
                until(cx, window, "a late drawing of it being dropped", |_| {
                    late.upgrade().is_none()
                })
                .await;
                done.set(true);
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    assert!(finished.get(), "the steps did not finish");
    fs::remove_dir_all(folder).unwrap();
}

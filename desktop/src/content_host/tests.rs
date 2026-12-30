use super::{Host, kept_unless};
use gpui::{
    AnyWindowHandle, AppContext as _, AsyncApp, Context, Entity, IntoElement, ParentElement as _,
    Render, Styled as _, Window, WindowOptions, div,
};
use gpui_shell::ShellRuntime;
use std::{
    cell::Cell,
    fs,
    path::PathBuf,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};
use voyager_app::{client::Client, content::Owner, core::Core};
use voyager_contract::{
    Action, Outcome, Placement, Request, Response, VesselId,
    inspection::{Frame, Role},
};

use crate::{inspect, script_vessel::ScriptVessel};

const PATIENCE: Duration = Duration::from_secs(10);
const SCRIPT: &str = r#"
import { View, div } from "gpui-kit";
import { Marker } from "voyager_native";
export default class extends View {
  render() { return div().size_full().child(Marker.new("vessel-part", "still", "drawn")); }
}
"#;

const NAMES_ITS_FOLDER: &str = r#"
import { View, div } from "gpui-kit";
import { Marker } from "voyager_native";
import { folder } from "vessel";
export default class extends View {
  render() { return div().size_full().child(Marker.new("vessel-part", "still", folder())); }
}
"#;

const TELLS_IT_WAS_HIDDEN: &str = r#"
import { View, div } from "gpui-kit";
import { Marker } from "voyager_native";
import { visible } from "vessel";
export default class extends View {
  init(_props, cx) {
    this.said = "never hidden";
    this.hidden = false;
    cx.spawn(async (cx) => {
      for (;;) {
        await cx.sleep(20);
        if (!visible()) this.hidden = true;
        else if (this.hidden) {
          this.said = "hidden, then shown";
          cx.notify();
        }
      }
    });
  }
  render() { return div().size_full().child(Marker.new("vessel-part", "still", this.said)); }
}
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

struct Stage {
    host: Host,
    vessels: Vec<VesselId>,
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        inspect::stage(&voyager_contract::Context::Workspace, None, window, cx);
        div().size_full().flex().children(
            self.vessels
                .clone()
                .into_iter()
                .map(|vessel| self.host.draw(vessel, "still", window, cx)),
        )
    }
}

struct Scene {
    client: Client,
    profile: PathBuf,
    placement: Placement,
    host: Host,
    window: AnyWindowHandle,
    stage: Entity<Stage>,
}

impl Scene {
    fn engine(&self, vessel: &VesselId, cx: &mut AsyncApp) -> Option<Weak<ShellRuntime>> {
        let opened = self.host.opened.borrow();
        let view = opened.get(&vessel.0)?.view.clone();
        let view = view.downcast::<ScriptVessel>().ok()?;
        view.read_with(cx, |view, _| view.engine())
    }

    fn says(&self, role: Role, words: &str) -> bool {
        fs::read(self.profile.join("frame.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Frame>(&bytes).ok())
            .is_some_and(|frame| {
                frame
                    .elements
                    .iter()
                    .any(|element| element.role == role && element.label.as_deref() == Some(words))
            })
    }

    async fn until(&self, cx: &mut AsyncApp, what: &str, done: impl Fn(&mut AsyncApp) -> bool) {
        let started = Instant::now();
        while !done(cx) {
            assert!(started.elapsed() < PATIENCE, "{what} never happened");
            cx.update_window(self.window, |_, window, cx| window.draw(cx).clear(cx))
                .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
        }
    }

    async fn started(&self, vessel: &VesselId, cx: &mut AsyncApp) -> Weak<ShellRuntime> {
        self.stage.update(cx, |stage, _| {
            if !stage.vessels.contains(vessel) {
                stage.vessels.push(vessel.clone());
            }
        });
        self.until(cx, "the script starting", |cx| {
            self.engine(vessel, cx).is_some()
        })
        .await;
        self.engine(vessel, cx).unwrap()
    }

    fn no_longer_drawn(&self, vessel: &VesselId, cx: &mut AsyncApp) {
        self.stage.update(cx, |stage, _| {
            stage.vessels.retain(|drawn| drawn != vessel);
        });
    }

    async fn drawn_once_is_dropped(&self, vessel: &VesselId, cx: &mut AsyncApp) {
        self.stage
            .update(cx, |stage, _| stage.vessels.push(vessel.clone()));
        cx.update_window(self.window, |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
        self.no_longer_drawn(vessel, cx);
        assert!(self.host.opened.borrow().contains_key(&vessel.0));
        self.until(cx, "a late drawing being dropped", |_| {
            !self.host.opened.borrow().contains_key(&vessel.0)
        })
        .await;
    }

    fn close_placement(&self) {
        applied(
            &self.client,
            Action::RemovePlacement {
                id: self.placement.id.clone(),
            },
        );
    }
}

fn call(client: &Client, expected_version: u64, action: Action) -> Response {
    client
        .call(Request {
            request_id: client.request_id(),
            expected_version,
            action,
        })
        .unwrap()
}

fn applied(client: &Client, action: Action) {
    let version = call(client, 0, Action::Inspect).version;
    let response = call(client, version, action);
    assert_eq!(response.status, Outcome::Applied, "{:?}", response.message);
}

fn run(name: &str, steps: impl AsyncFnOnce(&Scene, &mut AsyncApp) + 'static) {
    let session = Session(format!(
        "voyager-content-host-{name}-{}",
        std::process::id()
    ));
    let profile = std::env::temp_dir().join(&session.0);
    let package = profile.join("vessels/still");
    fs::create_dir_all(&package).unwrap();
    fs::write(package.join("vessel.json"), r#"{"name": "Still"}"#).unwrap();
    fs::write(package.join("main.js"), SCRIPT).unwrap();
    let client = Client::with_content(
        session.0.clone(),
        "/tmp".into(),
        Owner::open(&profile).unwrap(),
    );
    let layout = call(&client, 0, Action::Inspect).layout;
    let placement = layout.voyages[0].fleets[0].placements[0].clone();
    let finished = Rc::new(Cell::new(false));
    let done = finished.clone();
    let used = profile.clone();
    gpui_platform::headless()
        .with_quit_mode(gpui::QuitMode::Explicit)
        .run(move |cx| {
            gpui_shell::init_with_components(
                cx,
                &crate::native_registry(Default::default()).unwrap(),
            );
            let host = Host::new(client.clone());
            let staged = host.clone();
            let frames = used.join("frame.json");
            let window = cx
                .open_window(
                    WindowOptions {
                        focus: false,
                        show: false,
                        ..Default::default()
                    },
                    move |window, cx| {
                        inspect::install(Some(frames), window, cx);
                        cx.new(|_| Stage {
                            host: staged,
                            vessels: Vec::new(),
                        })
                    },
                )
                .unwrap();
            let scene = Scene {
                client,
                profile: used,
                placement,
                host,
                window: window.into(),
                stage: window.entity(cx).unwrap(),
            };
            cx.spawn(async move |cx| {
                steps(&scene, cx).await;
                done.set(true);
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    assert!(finished.get(), "{name} did not finish");
    fs::remove_dir_all(profile).unwrap();
}

#[test]
fn only_a_closed_vessel_loses_its_view_and_its_script_engine() {
    run("closed", async |scene, cx| {
        let vessel = scene.placement.vessel.clone();
        let engine = scene.started(&vessel, cx).await;
        scene
            .drawn_once_is_dropped(&VesselId("never-placed".into()), cx)
            .await;
        assert!(engine.upgrade().is_some(), "a placed Vessel was dropped");

        scene.no_longer_drawn(&vessel, cx);
        scene.close_placement();
        cx.update(|cx| scene.host.drop_closed(cx));
        scene
            .until(cx, "the closed Vessel being dropped", |_| {
                engine.upgrade().is_none()
            })
            .await;
        scene.drawn_once_is_dropped(&vessel, cx).await;
    });
}

struct Drawn(Rc<Cell<u32>>);

impl Render for Drawn {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.set(self.0.get() + 1);
        div()
    }
}

struct Holder {
    accessibility: bool,
    drawn: Entity<Drawn>,
}

impl Render for Holder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(kept_unless(self.accessibility, self.drawn.clone().into()))
    }
}

#[test]
fn a_drawing_is_kept_unless_accessibility_needs_it_again() {
    let draws = Rc::new(Cell::new((0, 0)));
    let seen = draws.clone();
    let count = async |accessibility: bool, cx: &mut AsyncApp| {
        let count = Rc::new(Cell::new(0));
        let drawn = count.clone();
        let window = cx
            .open_window(WindowOptions::default(), |_, cx| {
                let drawn = cx.new(|_| Drawn(drawn));
                cx.new(|_| Holder {
                    accessibility,
                    drawn,
                })
            })
            .unwrap();
        for _ in 0..4 {
            window.update(cx, |_, _, cx| cx.notify()).unwrap();
            cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
                .unwrap();
        }
        count.get()
    };
    gpui_platform::headless()
        .with_quit_mode(gpui::QuitMode::Explicit)
        .run(move |cx| {
            cx.spawn(async move |cx| {
                seen.set((count(false, cx).await, count(true, cx).await));
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    let (kept, accessible) = draws.get();
    assert!(kept < 4 && accessible >= 4, "{kept} and {accessible} draws");
}

#[test]
fn a_script_vessel_counts_as_shown_only_while_it_is_drawn() {
    run("shown", async |scene, cx| {
        let vessel = scene.placement.vessel.clone();
        let engine = scene.started(&vessel, cx).await;
        assert!(scene.host.shows_a_script());
        scene.no_longer_drawn(&vessel, cx);
        scene
            .until(cx, "the script Vessel going out of sight", |_| {
                !scene.host.shows_a_script()
            })
            .await;
        assert!(engine.upgrade().is_some(), "a placed Vessel was dropped");
        scene.started(&vessel, cx).await;
        scene
            .until(cx, "the script Vessel coming back", |_| {
                scene.host.shows_a_script()
            })
            .await;
    });
}

#[test]
fn a_script_is_told_that_it_is_out_of_sight_and_that_it_is_back() {
    run("visible", async |scene, cx| {
        let vessel = scene.placement.vessel.clone();
        fs::write(
            scene.profile.join("vessels/still/main.js"),
            TELLS_IT_WAS_HIDDEN,
        )
        .unwrap();
        scene.started(&vessel, cx).await;
        let drawing = async |cx: &mut AsyncApp| {
            let began = Instant::now();
            scene
                .until(cx, "a while passing", |_| {
                    began.elapsed() >= Duration::from_millis(200)
                })
                .await;
        };
        drawing(cx).await;
        assert!(scene.says(Role::VesselPart, "never hidden"));
        scene.no_longer_drawn(&vessel, cx);
        drawing(cx).await;
        scene.started(&vessel, cx).await;
        scene
            .until(cx, "the script hearing that it is back", |_| {
                scene.says(Role::VesselPart, "hidden, then shown")
            })
            .await;
    });
}

#[test]
fn a_vessel_that_closes_while_a_question_is_out_is_dropped() {
    run("asked", async |scene, cx| {
        let vessel = scene.placement.vessel.clone();
        let engine = scene.started(&vessel, cx).await;
        scene.no_longer_drawn(&vessel, cx);
        let client = scene.client.clone();
        let host = scene.host.clone();
        let id = scene.placement.id.clone();
        cx.update(|cx| host.drop_closed(cx));
        cx.spawn(async move |cx| {
            applied(&client, Action::RemovePlacement { id });
            cx.update(|cx| host.drop_closed(cx));
        })
        .await;
        scene
            .until(cx, "the closed Vessel being dropped", |_| {
                engine.upgrade().is_none()
            })
            .await;
    });
}

#[test]
fn a_vessel_follows_its_package_out_and_back() {
    run("packages", async |scene, cx| {
        let vessel = scene.placement.vessel.clone();
        let type_id = || "still".to_owned();
        let engine = scene.started(&vessel, cx).await;
        scene
            .until(cx, "the script drawing", |_| {
                scene.says(Role::VesselPart, "drawn")
            })
            .await;

        scene.host.look_up_again();
        assert!(engine.upgrade().is_some(), "an installed type was dropped");

        applied(
            &scene.client,
            Action::RemoveVesselPackage { type_id: type_id() },
        );
        scene.host.look_up_again();
        scene
            .until(cx, "the script ending", |_| {
                engine.upgrade().is_none()
                    && scene.says(
                        Role::VesselProblem,
                        "Still isn't installed. Anything it saved is still there.",
                    )
            })
            .await;

        applied(
            &scene.client,
            Action::RestoreVesselPackage { type_id: type_id() },
        );
        scene.host.look_up_again();
        scene
            .until(cx, "the script drawing again", |_| {
                scene.says(Role::VesselPart, "drawn")
            })
            .await;
    });
}

#[test]
fn a_script_vessels_folder_is_the_one_the_workspace_holds_for_it() {
    run("folder", async |scene, cx| {
        let vessel = scene.placement.vessel.clone();
        let layout = call(&scene.client, 0, Action::Inspect).layout;
        let held = layout.vessels.iter().find(|held| held.id == vessel);
        let cwd = held.unwrap().cwd.clone();
        assert!(!cwd.is_empty());
        fs::write(
            scene.profile.join("vessels/still/main.js"),
            NAMES_ITS_FOLDER,
        )
        .unwrap();
        scene.started(&vessel, cx).await;
        scene
            .until(cx, "the script naming its folder", |_| {
                scene.says(Role::VesselPart, &cwd)
            })
            .await;
    });
}

use super::{STRUCK, ScriptVessel, components};
use crate::inspect;
use gpui::{
    AnyWindowHandle, AppContext as _, AsyncApp, Bounds, Context, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, ParentElement as _, Pixels, PlatformInput, Point, Render, Styled as _, Window,
    WindowBounds, WindowOptions, div, point, px, size,
};
use std::{
    cell::Cell,
    fs,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
use voyager_contract::{
    Context as Scope, VesselId,
    inspection::{Frame, Rect, Role},
};

const PATIENCE: Duration = Duration::from_secs(10);
const STOPPED: &str = "This Vessel was stopped because its script ran too long.";

#[derive(Clone, Copy)]
struct Script {
    folder: &'static str,
    word: &'static str,
    top: &'static str,
    init: &'static str,
    render: &'static str,
    click: &'static str,
}

const BROKEN: Script = Script {
    word: "broken",
    ..COUNTER
};

const COUNTER: Script = Script {
    folder: "counter",
    word: "one",
    top: "",
    init: "",
    render: "",
    click: "this.count += 1; cx.notify();",
};

impl Script {
    fn source(&self) -> String {
        let Self {
            folder,
            word,
            top,
            init,
            render,
            click,
        } = self;
        format!(
            r#"
import {{ View, div }} from "gpui-kit";
import {{ Button }} from "gpui-base";
import {{ Marker }} from "voyager_native";
import {{ data }} from "vessel";
{top}
export default class extends View {{
  init(_props, cx) {{ this.count = 0; {init} }}
  render() {{
    {render}
    const shown = `{word} ${{this.count}} ${{JSON.parse(data()).step}}`;
    return div().flex().flex_col()
      .child(div().w(200).h(20).child(Marker.new("vessel-part", "{folder}", shown)))
      .child(Button.new("press").w(80).h(24).child("Press")
        .child(Marker.new("vessel-part", "{folder}-press"))
        .on_click((_event, cx) => {{ {click} }}));
  }}
}}
"#
        )
    }
}

struct Stage {
    vessels: Vec<Entity<ScriptVessel>>,
    terminal: FocusHandle,
    typed: Rc<Cell<u32>>,
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        inspect::stage(&Scope::Workspace, None, window, cx);
        let typed = self.typed.clone();
        div()
            .size_full()
            .flex()
            .children(self.vessels.iter().map(|vessel| {
                div()
                    .w(px(400.))
                    .h_full()
                    .flex_shrink_0()
                    .child(vessel.clone())
            }))
            .child(
                div()
                    .track_focus(&self.terminal)
                    .on_key_down(move |_, _, _| typed.set(typed.get() + 1)),
            )
    }
}

struct Scene {
    root: PathBuf,
    window: AnyWindowHandle,
    stage: Entity<Stage>,
    typed: Rc<Cell<u32>>,
}

impl Scene {
    fn save(&self, script: Script) {
        fs::write(
            self.root.join(script.folder).join("main.js"),
            script.source(),
        )
        .unwrap();
    }

    fn save_json(&self, folder: &str, text: &str) {
        fs::write(self.root.join(folder).join("vessel.json"), text).unwrap();
    }

    fn vessel(&self, index: usize, cx: &mut AsyncApp) -> Entity<ScriptVessel> {
        self.stage
            .read_with(cx, |stage, _| stage.vessels[index].clone())
    }

    async fn until(
        &self,
        cx: &mut AsyncApp,
        what: &str,
        reached: impl Fn(&Frame) -> bool,
    ) -> Frame {
        let started = Instant::now();
        let mut last = None;
        while started.elapsed() < PATIENCE {
            cx.update_window(self.window, |_, window, cx| window.draw(cx).clear(cx))
                .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(30))
                .await;
            last = fs::read(self.root.join("frame.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Frame>(&bytes).ok());
            if let Some(frame) = last.clone().filter(&reached) {
                return frame;
            }
        }
        panic!("{what} never happened; the last frame was {last:#?}");
    }

    async fn shows(&self, cx: &mut AsyncApp, folder: &str, word: &str) -> Frame {
        self.until(cx, &format!("{folder} drawing {word}"), |frame| {
            label(frame, Role::VesselPart, folder).is_some_and(|shown| shown.starts_with(word))
        })
        .await
    }

    async fn says(&self, cx: &mut AsyncApp, folder: &str, words: &str) -> Frame {
        self.until(cx, &format!("{folder} saying {words}"), |frame| {
            label(frame, Role::VesselProblem, folder).is_some_and(|shown| shown.contains(words))
        })
        .await
    }

    fn press(&self, cx: &mut AsyncApp, frame: &Frame, role: Role, key: &str) {
        let Rect {
            x,
            y,
            width,
            height,
        } = frame
            .elements
            .iter()
            .find(|element| element.role == role && element.key == key)
            .unwrap_or_else(|| panic!("{role:?} {key} is not drawn"))
            .bounds;
        self.click(cx, point(px(x + width / 2.), px(y + height / 2.)));
    }

    fn focus_terminal(&self, cx: &mut AsyncApp) {
        let terminal = self.stage.read_with(cx, |stage, _| stage.terminal.clone());
        cx.update_window(self.window, |_, window, cx| {
            window.focus(&terminal, cx);
            window.draw(cx).clear(cx);
        })
        .unwrap();
    }

    fn key(&self, cx: &mut AsyncApp) {
        cx.update_window(self.window, |_, window, cx| {
            window.dispatch_keystroke(Keystroke::parse("a").unwrap(), cx);
        })
        .unwrap();
    }

    fn click(&self, cx: &mut AsyncApp, position: Point<Pixels>) {
        cx.update_window(self.window, |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }),
                cx,
            );
        })
        .unwrap();
    }
}

fn label<'a>(frame: &'a Frame, role: Role, key: &str) -> Option<&'a str> {
    frame
        .elements
        .iter()
        .find(|element| element.role == role && element.key == key)
        .and_then(|element| element.label.as_deref())
}

fn run(name: &str, scripts: &[Script], steps: impl AsyncFnOnce(Scene, &mut AsyncApp) + 'static) {
    let root = std::env::temp_dir().join(format!(
        "voyager-script-vessel-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    for script in scripts {
        let folder = root.join(script.folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("vessel.json"),
            r#"{"name": "Counter", "data": {"step": 2}}"#,
        )
        .unwrap();
        fs::write(folder.join("main.js"), script.source()).unwrap();
    }
    let folders: Vec<&'static str> = scripts.iter().map(|script| script.folder).collect();
    let finished = Rc::new(Cell::new(false));
    let done = finished.clone();
    let used = root.clone();
    gpui_platform::headless()
        .with_quit_mode(gpui::QuitMode::Explicit)
        .run(move |cx| {
            gpui_shell::init_with_components(cx, &components().unwrap());
            let frames = used.join("frame.json");
            let typed = Rc::new(Cell::new(0));
            let seen = typed.clone();
            let folder_root = used.clone();
            let window = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            point(px(0.), px(0.)),
                            size(px(800.), px(600.)),
                        ))),
                        focus: false,
                        show: false,
                        ..Default::default()
                    },
                    move |window, cx| {
                        inspect::install(Some(frames), window, cx);
                        let vessels = folders
                            .iter()
                            .map(|folder| {
                                let id = VesselId((*folder).into());
                                let path = folder_root.join(folder);
                                cx.new(|cx| ScriptVessel::new(id, path, cx))
                            })
                            .collect();
                        cx.new(|cx| Stage {
                            vessels,
                            terminal: cx.focus_handle(),
                            typed: seen,
                        })
                    },
                )
                .unwrap();
            let scene = Scene {
                root: used,
                window: window.into(),
                stage: window.entity(cx).unwrap(),
                typed,
            };
            cx.spawn(async move |cx| {
                steps(scene, cx).await;
                done.set(true);
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    assert!(finished.get(), "{name} did not finish");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_package_draws_with_its_starting_data_and_answers_a_click() {
    run("draws", &[COUNTER], async |scene, cx| {
        let frame = scene.shows(cx, "counter", "one 0 2").await;
        scene.press(cx, &frame, Role::VesselPart, "counter-press");
        scene.shows(cx, "counter", "one 1 2").await;
    });
}

#[test]
fn a_saved_edit_of_the_script_or_its_data_replaces_the_running_version() {
    run("replaces", &[COUNTER], async |scene, cx| {
        scene.shows(cx, "counter", "one 0 2").await;
        scene.save(Script {
            word: "two",
            ..COUNTER
        });
        scene.shows(cx, "counter", "two 0 2").await;
        scene.save_json("counter", r#"{"name": "Counter", "data": {"step": 7}}"#);
        scene.shows(cx, "counter", "two 0 7").await;
    });
}

#[test]
fn a_version_that_cannot_start_leaves_the_running_one_and_says_why() {
    run("candidates", &[COUNTER], async |scene, cx| {
        scene.shows(cx, "counter", "one").await;
        let broken = [
            (
                Script {
                    top: "const unfinished = ;",
                    ..BROKEN
                },
                "main.js:",
            ),
            (
                Script {
                    top: "for (;;) {}",
                    ..BROKEN
                },
                "Loading the script ran for 60 ms",
            ),
            (
                Script {
                    init: "throw Error('broken in init');",
                    ..BROKEN
                },
                "broken in init",
            ),
            (
                Script {
                    render: "throw Error('broken in render');",
                    ..BROKEN
                },
                "broken in render",
            ),
            (
                Script {
                    render: "for (;;) {}",
                    ..BROKEN
                },
                "render() ran for 30 ms",
            ),
            (
                Script {
                    init: "cx.spawn(async () => { for (;;) {} });",
                    ..BROKEN
                },
                STRUCK,
            ),
            (
                Script {
                    init: "window.toggle_fullscreen();",
                    ..BROKEN
                },
                "does not grant window control",
            ),
            (
                Script {
                    top: "import { call } from 'voyager_workspace';",
                    ..BROKEN
                },
                "voyager_workspace",
            ),
            (
                Script {
                    top: "import { Terminal } from 'voyager_native';",
                    ..BROKEN
                },
                "Terminal",
            ),
        ];
        for (script, words) in broken {
            scene.save(script);
            let frame = scene.says(cx, "counter", words).await;
            assert_eq!(
                label(&frame, Role::VesselPart, "counter"),
                Some("one 0 2"),
                "{words}"
            );
            scene.save(Script {
                word: "one",
                top: "const fixed = true;",
                ..COUNTER
            });
            scene
                .until(cx, "the problem clearing", |frame| {
                    label(frame, Role::VesselProblem, "counter").is_none()
                })
                .await;
        }
        scene.save_json("counter", r#"{"name": 3}"#);
        let frame = scene
            .says(cx, "counter", "name: invalid type: integer `3`")
            .await;
        assert_eq!(label(&frame, Role::VesselPart, "counter"), Some("one 0 2"));
        scene.press(cx, &frame, Role::VesselPart, "counter-press");
        scene.shows(cx, "counter", "one 1 2").await;
        scene.save_json("counter", r#"{"name": "Counter", "data": {"step": 2}}"#);
        fs::create_dir_all(scene.root.join("counter/a/b/c/d/e/f/g/h/i/j")).unwrap();
        scene.says(cx, "counter", "directory depth").await;
    });
}

#[test]
fn a_call_stopped_while_nothing_else_changes_asks_for_a_redraw() {
    let script = Script {
        init: "cx.timer.after(1500, () => { for (;;) {} });",
        ..COUNTER
    };
    run("quiet", &[script], async |scene, cx| {
        scene.shows(cx, "counter", "one").await;
        let asked = Rc::new(Cell::new(false));
        let seen = asked.clone();
        let vessel = scene.vessel(0, cx);
        let _watching = cx.update(|cx| cx.observe(&vessel, move |_, _| seen.set(true)));
        let started = Instant::now();
        while !asked.get() {
            assert!(started.elapsed() < PATIENCE, "no redraw was asked for");
            cx.background_executor()
                .timer(Duration::from_millis(30))
                .await;
        }
        scene.says(cx, "counter", STRUCK).await;
    });
}

#[test]
fn a_vessel_fills_its_frame_and_keeps_its_clicks_and_keys_inside() {
    let overflowing = Script {
        render: "if (true) return div().size_full()
          .child(Marker.new('vessel-part', 'counter', `${this.count}`))
          .child(Button.new('outside').absolute().left(450).top(100).w(80).h(40).child('Outside')
            .on_click((_event, cx) => { this.count += 100; cx.notify(); }))
          .child(Button.new('inside').absolute().left(50).top(100).w(80).h(40).child('Inside')
            .on_click((_event, cx) => { this.count += 1; cx.notify(); }));",
        ..COUNTER
    };
    run("framed", &[overflowing], async |scene, cx| {
        let frame = scene.shows(cx, "counter", "0").await;
        let part = frame
            .elements
            .iter()
            .find(|element| element.role == Role::VesselPart)
            .unwrap();
        assert_eq!((part.bounds.width, part.bounds.height), (400., 600.));
        scene.focus_terminal(cx);
        scene.key(cx);
        assert_eq!(scene.typed.get(), 1);
        scene.click(cx, point(px(490.), px(120.)));
        scene.click(cx, point(px(300.), px(500.)));
        scene.key(cx);
        assert_eq!(scene.typed.get(), 1, "a key reached the neighbour");
        scene.click(cx, point(px(90.), px(120.)));
        let frame = scene
            .until(cx, "a click landing", |frame| {
                label(frame, Role::VesselPart, "counter") != Some("0")
            })
            .await;
        assert_eq!(label(&frame, Role::VesselPart, "counter"), Some("1"));
    });
}

#[test]
fn a_long_problem_leaves_the_running_version_in_sight_and_reload_in_reach() {
    run("long", &[COUNTER], async |scene, cx| {
        scene.shows(cx, "counter", "one").await;
        scene.save(Script {
            init: r"throw Error('very long\n'.repeat(200));",
            ..BROKEN
        });
        let frame = scene.says(cx, "counter", "very long").await;
        assert_eq!(label(&frame, Role::VesselPart, "counter"), Some("one 0 2"));
        scene.press(cx, &frame, Role::VesselReload, "counter");
    });
}

#[test]
fn one_stopped_call_is_said_at_once_and_the_view_stays() {
    let script = Script {
        click: "for (;;) {}",
        ..COUNTER
    };
    run("struck", &[script], async |scene, cx| {
        let frame = scene.shows(cx, "counter", "one").await;
        scene.press(cx, &frame, Role::VesselPart, "counter-press");
        let frame = scene.says(cx, "counter", STRUCK).await;
        assert!(label(&frame, Role::VesselPart, "counter").is_some());
    });
}

#[test]
fn a_stuck_click_stops_its_engine_alone_and_reload_starts_a_fresh_one() {
    let stuck = Script {
        click: "for (;;) {}",
        ..COUNTER
    };
    let neighbour = Script {
        folder: "neighbour",
        ..COUNTER
    };
    run("retired", &[stuck, neighbour], async |scene, cx| {
        let mut frame = scene.shows(cx, "counter", "one").await;
        scene.shows(cx, "neighbour", "one").await;
        let vessel = scene.vessel(0, cx);
        let first = vessel.read_with(cx, |vessel, _| {
            Rc::downgrade(&vessel.running.as_ref().unwrap().engine)
        });
        for _ in 0..3 {
            scene.press(cx, &frame, Role::VesselPart, "counter-press");
            frame = scene.until(cx, "the next frame", |_| true).await;
        }
        let frame = scene.says(cx, "counter", STOPPED).await;
        assert_eq!(label(&frame, Role::VesselPart, "counter"), None);
        scene.press(cx, &frame, Role::VesselPart, "neighbour-press");
        let frame = scene.shows(cx, "neighbour", "one 1").await;
        scene.press(cx, &frame, Role::VesselReload, "counter");
        let frame = scene.shows(cx, "counter", "one 0").await;
        assert_eq!(label(&frame, Role::VesselProblem, "counter"), None);
        assert!(first.upgrade().is_none());
    });
}

#[test]
fn a_stuck_task_stops_the_engine_and_a_saved_fix_brings_the_view_back() {
    let stuck = Script {
        init: "cx.timer.every(10, () => { for (;;) {} });",
        ..COUNTER
    };
    run("task", &[stuck], async |scene, cx| {
        let frame = scene.says(cx, "counter", STOPPED).await;
        assert_eq!(label(&frame, Role::VesselPart, "counter"), None);
        scene.save(Script {
            word: "fixed",
            ..COUNTER
        });
        let frame = scene.shows(cx, "counter", "fixed").await;
        assert_eq!(label(&frame, Role::VesselProblem, "counter"), None);
    });
}

#[test]
fn an_engine_goes_with_its_version_and_with_its_vessel() {
    run("dropped", &[COUNTER], async |scene, cx| {
        scene.shows(cx, "counter", "one").await;
        let engine = |scene: &Scene, cx: &mut AsyncApp| {
            scene.vessel(0, cx).read_with(cx, |vessel, _| {
                Rc::downgrade(&vessel.running.as_ref().unwrap().engine)
            })
        };
        let first = engine(&scene, cx);
        scene.save(Script {
            word: "two",
            ..COUNTER
        });
        scene.shows(cx, "counter", "two").await;
        assert!(first.upgrade().is_none());
        let second = engine(&scene, cx);
        scene.stage.update(cx, |stage, cx| {
            stage.vessels.clear();
            cx.notify();
        });
        scene
            .until(cx, "the Vessel leaving", |frame| {
                label(frame, Role::VesselPart, "counter").is_none()
            })
            .await;
        scene.until(cx, "the next frame", |_| true).await;
        assert!(second.upgrade().is_none());
    });
}

use super::{STRUCK, ScriptVessel, components};
use crate::{
    content_host::kept,
    inspect,
    theme_file::{apply_theme, theme},
};
use gpui::{
    AnyWindowHandle, AppContext as _, AsyncApp, Bounds, Context, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, PlatformInput, Point, Render,
    Styled as _, Window, WindowBounds, WindowOptions, div, point, px, size,
};
use std::{
    cell::Cell,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::mpsc::{self, RecvTimeoutError},
    thread,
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
    width: f32,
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
                    .w(px(self.width))
                    .h_full()
                    .flex_shrink_0()
                    .child(kept(vessel.clone().into(), window))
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

    fn hover(&self, cx: &mut AsyncApp, position: Point<Pixels>) {
        cx.update_window(self.window, |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
        })
        .unwrap();
    }

    fn click(&self, cx: &mut AsyncApp, position: Point<Pixels>) {
        self.click_with(cx, MouseButton::Left, position);
    }

    fn click_with(&self, cx: &mut AsyncApp, button: MouseButton, position: Point<Pixels>) {
        cx.update_window(self.window, |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button,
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
    let (over, watched) = mpsc::channel::<()>();
    let hung = format!("{name} held the window for a minute");
    let watchdog = thread::spawn(move || {
        if watched.recv_timeout(6 * PATIENCE) == Err(RecvTimeoutError::Timeout) {
            eprintln!("{hung}");
            std::process::abort();
        }
    });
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
                            width: 400.,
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
    drop(over);
    watchdog.join().unwrap();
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
fn the_guide_example_starts_and_draws() {
    run("guide", &[COUNTER], async |scene, cx| {
        scene.shows(cx, "counter", "one").await;
        scene.save_json(
            "counter",
            include_str!("../../../content/examples/tally/vessel.json"),
        );
        fs::write(
            scene.root.join("counter/main.js"),
            include_str!("../../../content/examples/tally/main.js"),
        )
        .unwrap();
        let frame = scene
            .until(cx, "the example drawing", |frame| {
                label(frame, Role::VesselPart, "counter").is_none()
            })
            .await;
        assert_eq!(label(&frame, Role::VesselProblem, "counter"), None);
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
fn a_file_that_is_still_being_written_waits() {
    run("writing", &[COUNTER], async |scene, cx| {
        scene.shows(cx, "counter", "one").await;
        let path = scene.root.join("counter/main.js");
        let whole = Script {
            word: "two",
            ..COUNTER
        }
        .source();
        let writer = thread::spawn(move || {
            for part in 1..=100 {
                fs::write(&path, &whole[..whole.len() * part / 100]).unwrap();
                thread::sleep(Duration::from_millis(20));
            }
        });
        while !writer.is_finished() {
            let frame = scene.until(cx, "the next frame", |_| true).await;
            assert_eq!(label(&frame, Role::VesselProblem, "counter"), None);
            assert_eq!(label(&frame, Role::VesselPart, "counter"), Some("one 0 2"));
        }
        scene.shows(cx, "counter", "two").await;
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
                "Loading the script ran for 1 s",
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
                "render() ran for 1 s",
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
fn a_slow_script_is_left_to_finish() {
    let slow = Script {
        top: "const work = (ms) => { const end = Date.now() + ms; while (Date.now() < end); };
          work(400);",
        init: "work(400); cx.spawn(async () => { work(400); this.count += 1; cx.notify(); });",
        render: "if (this.count === 1) work(400);",
        click: "work(400); this.count += 1; cx.notify();",
        ..COUNTER
    };
    run("slow", &[slow], async |scene, cx| {
        let frame = scene.shows(cx, "counter", "one 1").await;
        scene.press(cx, &frame, Role::VesselPart, "counter-press");
        let frame = scene.shows(cx, "counter", "one 2").await;
        assert_eq!(label(&frame, Role::VesselProblem, "counter"), None);
        let strikes = scene.vessel(0, cx).read_with(cx, |vessel, _| {
            vessel.running.as_ref().unwrap().engine.strikes()
        });
        assert_eq!(strikes, 0);
    });
}

#[test]
fn a_script_that_holds_a_hundred_mebibytes_runs() {
    let large = Script {
        init: "this.held = Array.from({ length: 100 }, () => new Uint8Array(1 << 20).fill(1));
          this.count = this.held.reduce((sum, part) => sum + part.length, 0) >> 20;",
        ..COUNTER
    };
    run("large", &[large], async |scene, cx| {
        let frame = scene.shows(cx, "counter", "one 100").await;
        assert_eq!(label(&frame, Role::VesselProblem, "counter"), None);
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

#[test]
fn a_timer_with_no_delay_leaves_the_window_running() {
    let ticking = Script {
        init: "cx.timer.every(0, () => { this.count += 1; cx.notify(); });
          cx.spawn(async (cx) => { for (;;) await cx.sleep(0); });",
        ..COUNTER
    };
    run("ticking", &[ticking], async |scene, cx| {
        scene
            .until(cx, "the count passing 20", |frame| {
                label(frame, Role::VesselPart, "counter")
                    .and_then(|shown| shown.split(' ').nth(1)?.parse::<u32>().ok())
                    .is_some_and(|count| count > 20)
            })
            .await;
    });
}

#[test]
fn a_window_starts_one_vessel_at_a_time_and_rests_as_long_after_it() {
    let slow = Script {
        top: "const end = Date.now() + 12; while (Date.now() < end);",
        ..COUNTER
    };
    let neighbour = Script {
        folder: "neighbour",
        ..slow
    };
    run("turns", &[slow, neighbour], async |scene, cx| {
        scene.shows(cx, "counter", "one").await;
        scene.shows(cx, "neighbour", "one").await;
        let vessels = [scene.vessel(0, cx), scene.vessel(1, cx)];
        for vessel in &vessels {
            vessel.update(cx, |vessel, cx| vessel.reload(cx));
        }
        let began = Instant::now();
        let mut draws: Vec<(usize, Instant, Instant)> = Vec::new();
        while draws.last().is_none_or(|(waiting, ..)| *waiting > 0) {
            assert!(began.elapsed() < PATIENCE, "still waiting: {draws:?}");
            let from = Instant::now();
            cx.update_window(scene.window, |_, window, cx| window.draw(cx).clear(cx))
                .unwrap();
            let due = vessels
                .iter()
                .filter(|vessel| vessel.read_with(cx, |vessel, _| vessel.waiting));
            draws.push((due.count(), from, Instant::now()));
            cx.background_executor()
                .timer(Duration::from_millis(1))
                .await;
        }
        let (_, _, first_ended) = draws
            .iter()
            .find(|(waiting, ..)| *waiting == 1)
            .expect("both started in one frame");
        let (_, second_began, _) = draws.last().unwrap();
        let rest = second_began.duration_since(*first_ended);
        assert!(rest >= Duration::from_millis(12), "rested for {rest:?}");
    });
}

#[test]
fn a_warning_goes_after_ten_quiet_seconds_and_the_count_stays() {
    let script = Script {
        click: "this.count += 1; cx.notify(); if (this.count === 2) for (;;) {}",
        ..COUNTER
    };
    run("forgiven", &[script], async |scene, cx| {
        let frame = scene.shows(cx, "counter", "one 0").await;
        scene.press(cx, &frame, Role::VesselPart, "counter-press");
        let frame = scene.shows(cx, "counter", "one 1").await;
        scene.press(cx, &frame, Role::VesselPart, "counter-press");
        scene.says(cx, "counter", STRUCK).await;
        cx.background_executor().timer(PATIENCE / 2).await;
        scene.says(cx, "counter", STRUCK).await;
        let frame = scene
            .until(cx, "the warning going", |frame| {
                label(frame, Role::VesselProblem, "counter").is_none()
            })
            .await;
        assert_eq!(label(&frame, Role::VesselPart, "counter"), Some("one 2 2"));
        let strikes = scene.vessel(0, cx).read_with(cx, |vessel, _| {
            vessel.running.as_ref().unwrap().engine.strikes()
        });
        assert_eq!(strikes, 0);
    });
}

const SEARCH: Script = Script {
    init: "this.field = cx.focus_handle();",
    render: "if (true) return div().flex().flex_col().size_full()
      .child(div().h(20).child(Marker.new('vessel-part', 'counter', `${this.count}`)))
      .child(div().id('open').h(20).on_click(() => this.field.focus()))
      .child(div().id('field').h(20).track_focus(this.field)
        .on_key_down((_event, cx) => { this.count += 1; cx.notify(); }));",
    ..COUNTER
};

#[test]
fn a_script_takes_the_keyboard_only_when_the_person_is_in_its_vessel() {
    let script = Script {
        init: "this.field = cx.focus_handle(); this.field.focus();
          cx.timer.every(20, () => { this.field.focus(); this.ticks = (this.ticks ?? 0) + 1; });
          cx.timer.after(300, () => { this.count = 100; cx.notify(); });",
        ..SEARCH
    };
    run("keyboard", &[script], async |scene, cx| {
        scene.focus_terminal(cx);
        scene.shows(cx, "counter", "100").await;
        scene.key(cx);
        assert_eq!(scene.typed.get(), 1);
        scene.click(cx, point(px(50.), px(300.)));
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
        scene.key(cx);
        scene.shows(cx, "counter", "101").await;
        scene.focus_terminal(cx);
        scene.click(cx, point(px(50.), px(30.)));
        scene.key(cx);
        scene.shows(cx, "counter", "102").await;
        assert_eq!(scene.typed.get(), 1);
    });
}

#[test]
fn what_a_script_opens_by_itself_leaves_the_keyboard_where_it_was() {
    let popup = "track_focus(this.a).content_focus_handle(this.b).child(
      Popup.new('list', div().child('open')).when(this.count === 100,
        (popup) => popup.content(div().track_focus(this.b).w(50).h(50).child('choice'))))";
    let popover = "trigger(div().child('open')).content(div().w(50).h(50).child('choice'))";
    for (name, surface) in [
        (
            "later",
            format!("Popover.new('p').open(this.count === 100).{popover}"),
        ),
        ("at-once", format!("Popover.new('p').open(true).{popover}")),
        (
            "added",
            format!("this.count === 100 ? Popover.new('p').default_open(true).{popover} : div()"),
        ),
        (
            "select",
            format!("Select.new('p').open(this.count === 100).{popup}"),
        ),
        (
            "combobox",
            format!("Combobox.new('p').open(this.count === 100).{popup}"),
        ),
    ] {
        let script = Script {
            top: "import { Combobox, Popover, Popup, Select } from 'gpui-base';",
            init: "this.a = cx.focus_handle(); this.b = cx.focus_handle();
              cx.timer.after(300, () => { this.count = 100; cx.notify(); });",
            render: format!(
                "if (true) return div().size_full()
                  .child(div().h(20).child(Marker.new('vessel-part', 'counter', `${{this.count}}`)))
                  .child({surface});"
            )
            .leak(),
            ..COUNTER
        };
        run(name, &[script], async move |scene, cx| {
            scene.focus_terminal(cx);
            scene.shows(cx, "counter", "100").await;
            for _ in 0..3 {
                scene.until(cx, "the next frame", |_| true).await;
            }
            scene.key(cx);
            assert_eq!(scene.typed.get(), 1, "{name} took the keyboard");
        });
    }
}

#[test]
fn a_popover_the_person_opens_takes_the_keyboard() {
    let script = Script {
        top: "import { Popover } from 'gpui-base';",
        init: "this.open = false;",
        render: "const surface = () => div().w(50).h(50).child('choice');
          if (true) return div().flex().flex_col().size_full()
          .child(div().h(20).child(Marker.new('vessel-part', 'counter', `${this.count}`)))
          .child(div().h(40).child(Popover.new('own').trigger(Button.new('t').w(80).h(40).child('own'))
            .content(surface())))
          .child(div().h(40).child(Popover.new('asked').open(this.open)
            .on_open_change((open, cx) => { this.open = open; cx.notify(); })
            .trigger(div().child('asked')).content(surface())))
          .child(Button.new('ask').w(80).h(40).child('ask')
            .on_click((_event, cx) => { this.open = true; cx.notify(); }));",
        ..COUNTER
    };
    run("opened", &[script], async move |scene, cx| {
        for height in [40., 120.] {
            scene.shows(cx, "counter", "0").await;
            scene.focus_terminal(cx);
            scene.click(cx, point(px(20.), px(height)));
            for _ in 0..3 {
                scene.until(cx, "the next frame", |_| true).await;
            }
            let frame = scene
                .vessel(0, cx)
                .read_with(cx, |vessel, _| vessel.focus.clone());
            let inside = cx
                .update_window(scene.window, |_, window, cx| {
                    frame.contains_focused(window, cx) && !frame.is_focused(window)
                })
                .unwrap();
            assert!(inside, "the popover opened at {height} has no keyboard");
            scene.save(script);
        }
    });
}

#[test]
fn a_press_gives_the_keyboard_to_the_field_its_script_names() {
    let script = Script {
        top: "import { Input, InputState, v_virtual_list } from 'gpui-base';",
        init: "this.field = cx.focus_handle(); this.text = InputState.new();
          cx.timer.every(50, () => cx.notify());",
        render: "const field = () => this.field.focus();
          if (true) return div().flex().flex_col().size_full()
          .child(div().h(20).child(
            Marker.new('vessel-part', 'counter', `${this.count} [${this.text.value()}]`)))
          .child(div().id('press').h(20).on_mouse_down('left', field))
          .child(div().id('field').h(20).track_focus(this.field)
            .on_key_down((_event, cx) => { this.count += 1; cx.notify(); }))
          .child(Input.new(this.text).h(60).p(20))
          .child(div().h(100).child(v_virtual_list('rows', 5, 20, (index) => `${index}`,
            (range) => Array.from({ length: range.end - range.start },
              (_, index) => div().h(20).child(`row ${index}`)))
            .on_item_click(field).on_item_secondary_click(field)));",
        ..COUNTER
    };
    run("pressed", &[script], async |scene, cx| {
        scene.shows(cx, "counter", "0 []").await;
        for (button, height, heard) in [
            (MouseButton::Left, 30., "1 []"),
            (MouseButton::Left, 130., "2 []"),
            (MouseButton::Right, 130., "3 []"),
            (MouseButton::Left, 65., "3 [a]"),
        ] {
            scene.focus_terminal(cx);
            scene.until(cx, "the next frame", |_| true).await;
            scene.click_with(cx, button, point(px(8.), px(height)));
            scene.key(cx);
            scene.shows(cx, "counter", heard).await;
        }
        assert_eq!(scene.typed.get(), 0);
    });
}

#[test]
fn a_toolkit_file_put_in_after_the_last_look_is_refused() {
    run("late-file", &[COUNTER], async |scene, cx| {
        scene.shows(cx, "counter", "one").await;
        let vessel = scene.vessel(0, cx);
        fs::write(scene.root.join("counter/gpui-shell.json"), "{}").unwrap();
        vessel.update(cx, |vessel, cx| vessel.reload(cx));
        while vessel.read_with(cx, |vessel, _| vessel.waiting) {
            cx.update_window(scene.window, |_, window, cx| window.draw(cx).clear(cx))
                .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(1))
                .await;
        }
        let problem = vessel.read_with(cx, |vessel, _| vessel.problem.clone());
        assert!(
            problem.is_some_and(|problem| problem.starts_with("gpui-shell.json: ")),
            "the script started beside a toolkit file"
        );
    });
}

#[test]
fn a_kept_drawing_follows_the_theme() {
    let script = Script {
        top: "let drawn = 0;",
        render: "if (true) return div().child(div().h(20)
          .child(Marker.new('vessel-part', 'counter', `drawn ${drawn += 1}`)));",
        ..COUNTER
    };
    run("theme", &[script], async |scene, cx| {
        let drawn = async |cx: &mut AsyncApp| {
            for _ in 0..3 {
                scene.until(cx, "the next frame", |_| true).await;
            }
            let frame = scene.shows(cx, "counter", "drawn").await;
            label(&frame, Role::VesselPart, "counter").map(str::to_owned)
        };
        let before = drawn(cx).await;
        assert_eq!(drawn(cx).await, before);
        let theme =
            theme(br##"{"background": "#102030", "foreground": "#ffffff", "muted": "#908caa"}"##)
                .unwrap();
        cx.update_window(scene.window, |_, window, cx| {
            apply_theme(&theme, window, cx)
        })
        .unwrap()
        .unwrap();
        assert_ne!(drawn(cx).await, before, "it kept the old colours");
    });
}

#[test]
fn an_unchanged_vessel_is_not_laid_out_again() {
    let script = Script {
        top: "import { v_virtual_list } from 'gpui-base'; let laid = 0;",
        render: "if (true) return div().flex().flex_col().size_full()
          .child(div().h(20).child(Marker.new('vessel-part', 'counter', `${this.count} ${laid}`)))
          .child(div().id('ask').h(20).on_click((_event, cx) => { this.count += 1; cx.notify(); }))
          .child(div().h(200).child(v_virtual_list('rows', 40, 20, (index) => `${index}`,
            (range) => { laid += 1; return Array.from({ length: range.end - range.start },
              (_, index) => div().h(20).child(`row ${index}`)); })));",
        ..COUNTER
    };
    run("unchanged", &[script], async |scene, cx| {
        let laid = |frame: &Frame| {
            let shown = label(frame, Role::VesselPart, "counter").unwrap();
            shown.split(' ').nth(1).unwrap().parse::<u32>().unwrap()
        };
        scene.shows(cx, "counter", "0").await;
        scene.click(cx, point(px(50.), px(30.)));
        let before = laid(&scene.shows(cx, "counter", "1").await);
        for _ in 0..20 {
            scene.stage.update(cx, |_, cx| cx.notify());
            scene.until(cx, "the next frame", |_| true).await;
        }
        scene.click(cx, point(px(50.), px(30.)));
        let after = laid(&scene.shows(cx, "counter", "2").await);
        assert!(after - before < 10, "laid out {} times", after - before);
    });
}

#[test]
fn a_kept_drawing_still_follows_the_pointer_the_timers_and_the_frame() {
    let script = Script {
        init: "this.over = false; cx.timer.after(600, () => { this.count = 5; cx.notify(); });",
        render: "if (true) return div().flex().flex_col().size_full()
          .child(Marker.new('vessel-part', 'counter', `${this.count} ${this.over}`))
          .child(div().id('over').absolute().top(100).left(0).w(80).h(40)
            .on_hover((over, cx) => { this.over = over; cx.notify(); }));",
        ..COUNTER
    };
    run("kept", &[script], async |scene, cx| {
        scene.shows(cx, "counter", "0 false").await;
        scene.shows(cx, "counter", "5 false").await;
        scene.hover(cx, point(px(20.), px(120.)));
        scene.shows(cx, "counter", "5 true").await;
        scene.hover(cx, point(px(300.), px(300.)));
        scene.shows(cx, "counter", "5 false").await;
        scene.stage.update(cx, |stage, cx| {
            stage.width = 250.;
            cx.notify();
        });
        scene
            .until(cx, "the Vessel narrowing", |frame| {
                frame
                    .elements
                    .iter()
                    .any(|element| element.role == Role::VesselPart && element.bounds.width == 250.)
            })
            .await;
    });
}

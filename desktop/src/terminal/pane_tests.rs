use super::{Pane, Screen, Select};
use gpui::{
    AppContext as _, AsyncApp, Context, Entity, EntityInputHandler as _, IntoElement, KeyDownEvent,
    Keystroke, ParentElement as _, PlatformInput, Render, Styled as _, Window, WindowHandle,
    WindowOptions, div, point, px, size,
};
use libghostty_vt::{selection::gesture::Geometry, terminal::PointCoordinate};
use std::{cell::RefCell, rc::Rc, time::Duration};
use voyager_app::{
    client::Client,
    core::{Core, MAX_INPUT_BYTES, Viewer},
};
use voyager_contract::{Action, Request};

struct Stage {
    pane: Entity<Pane>,
    drawn: bool,
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .children(self.drawn.then(|| self.pane.clone()))
    }
}

struct Stand {
    window: WindowHandle<Stage>,
    pane: Entity<Pane>,
}

impl Stand {
    fn with<R>(
        &self,
        cx: &mut AsyncApp,
        act: impl FnOnce(&mut Pane, &mut Window, &mut Context<Pane>) -> R,
    ) -> R {
        cx.update_window(self.window.into(), |_, window, cx| {
            self.pane.update(cx, |pane, cx| act(pane, window, cx))
        })
        .unwrap()
    }

    fn draw(&self, cx: &mut AsyncApp) {
        cx.update_window(self.window.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
        })
        .unwrap();
    }

    fn focus(&self, cx: &mut AsyncApp) {
        cx.update_window(self.window.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
            window.focus(&self.pane.read(cx).focus.clone(), cx);
            window.draw(cx).clear(cx);
        })
        .unwrap();
    }

    fn press(&self, cx: &mut AsyncApp, key: &'static str) {
        cx.update_window(self.window.into(), |_, window, cx| {
            window.dispatch_event(
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke: Keystroke::parse(key).unwrap(),
                    is_held: false,
                    prefer_character_input: false,
                }),
                cx,
            );
        })
        .unwrap();
    }

    async fn shows(&self, cx: &mut AsyncApp, wanted: impl Fn(&str) -> bool) -> String {
        let mut text = String::new();
        for _ in 0..400 {
            text = self.with(cx, |pane, _, _| pane.screen.lines().unwrap().join("\n"));
            if wanted(&text) {
                return text;
            }
            cx.background_executor()
                .timer(Duration::from_millis(25))
                .await;
        }
        panic!("The terminal never showed the awaited text: {text}");
    }
}

fn attached(session: &str) -> Viewer {
    let client = Client::open(session.into(), "/tmp".into());
    let inspected = client
        .call(Request {
            request_id: client.request_id(),
            expected_version: 0,
            action: Action::Inspect,
        })
        .unwrap();
    client
        .terminal(
            inspected.layout.vessels[0].id.clone(),
            client.request_id(),
            inspected.version,
        )
        .unwrap()
}

fn staged(name: &str, drawn: bool, steps: impl AsyncFnOnce(Stand, &mut AsyncApp) + 'static) {
    let session = format!("voyager-pane-{name}-{}", std::process::id());
    let viewer = attached(&session);
    let finished = Rc::new(RefCell::new(false));
    let done = Rc::clone(&finished);
    gpui_platform::headless()
        .with_quit_mode(gpui::QuitMode::Explicit)
        .run(move |cx| {
            let mut made = None;
            let window = cx
                .open_window(
                    WindowOptions {
                        focus: false,
                        show: false,
                        ..Default::default()
                    },
                    |window, cx| {
                        let (cols, rows) = viewer.initial_size();
                        let screen = Screen::new(cols, rows).unwrap();
                        let pane = cx.new(|cx| {
                            Pane::new(screen, viewer, "monospace".into(), px(8.), window, cx)
                        });
                        made = Some(pane.clone());
                        cx.new(|_| Stage { pane, drawn })
                    },
                )
                .unwrap();
            let stand = Stand {
                window,
                pane: made.unwrap(),
            };
            cx.spawn(async move |cx| {
                stand.shows(cx, |text| !text.trim().is_empty()).await;
                steps(stand, cx).await;
                *done.borrow_mut() = true;
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    let mut core = Core::connect(&session).unwrap();
    let stopped = core.server_stop();
    core.close().unwrap();
    assert!(stopped.is_ok());
    assert!(*finished.borrow(), "Headless steps did not finish");
}

fn select_in_a_scrolled_view(pane: &mut Pane) -> String {
    for line in 0..200 {
        pane.screen.write(format!("\r\nline-{line}").as_bytes());
    }
    pane.screen.scroll(-20);
    let geometry = Geometry {
        columns: 80,
        cell_width: 8,
        padding_left: 0,
        screen_height: 24 * 18,
    };
    for (step, x) in [(Select::Press, 0), (Select::Drag, 6), (Select::Release, 6)] {
        pane.screen
            .select(
                step,
                PointCoordinate { x, y: 3 },
                (f64::from(x) * 8. + 6., 3. * 18. + 9.),
                geometry,
            )
            .unwrap();
    }
    assert!(!pane.screen.terminal.viewport_active().unwrap());
    let selected = pane.screen.selection_text().unwrap().unwrap();
    assert!(selected.contains("ine-"), "{selected}");
    selected
}

fn at_rest(pane: &Pane) -> bool {
    pane.screen.selection_text().unwrap().is_none()
        && pane.screen.terminal.viewport_active().unwrap()
}

#[test]
fn a_preview_and_the_keys_behind_it_never_reach_the_program_and_the_committed_text_does() {
    staged("preview", true, async move |stand, cx| {
        stand.focus(cx);
        stand.with(cx, |pane, window, cx| {
            pane.replace_and_mark_text_in_range(None, "zqpreview", None, window, cx);
            assert_eq!(pane.composition.text, "zqpreview");
        });
        stand.draw(cx);
        stand.press(cx, "k");
        stand.with(cx, |pane, window, cx| {
            pane.replace_and_mark_text_in_range(None, "two\nlines", None, window, cx);
            assert_eq!(pane.composition.text, "zqpreview");
            pane.replace_text_in_range(None, "printf 'pane_%s\\n' ok\r", window, cx);
            assert_eq!(pane.composition.text, "");
        });
        let text = stand.shows(cx, |text| text.contains("pane_ok")).await;
        assert!(!text.contains("zqpreview"), "{text}");
        assert!(!text.contains("kprintf"), "{text}");
    });
}

#[test]
fn refused_input_keeps_the_selection_and_the_scrolled_view_and_accepted_input_ends_both() {
    staged("refused", false, async move |stand, cx| {
        stand.with(cx, |pane, _, _| {
            let selected = select_in_a_scrolled_view(pane);
            assert!(pane.send(vec![b' '; MAX_INPUT_BYTES + 1]).is_err());
            assert_eq!(pane.screen.selection_text().unwrap(), Some(selected));
            assert!(!pane.screen.terminal.viewport_active().unwrap());
            pane.send(b" ".to_vec()).unwrap();
            assert!(at_rest(pane));
            select_in_a_scrolled_view(pane);
            pane.paste_text(" ").unwrap();
            assert!(at_rest(pane));
        });
    });
}

#[test]
fn a_wheel_report_to_the_program_keeps_the_selection_the_preview_and_the_scrolled_view() {
    staged("wheel", false, async move |stand, cx| {
        stand.with(cx, |pane, window, cx| {
            let selected = select_in_a_scrolled_view(pane);
            pane.screen.write(b"\x1b[?1000h\x1b[?1006h");
            pane.bounds.set(Some(gpui::Bounds::new(
                point(px(0.), px(0.)),
                size(px(640.), px(432.)),
            )));
            pane.replace_and_mark_text_in_range(None, "zqpreview", None, window, cx);
            let before = pane.screen.lines().unwrap();
            let wheel = gpui::ScrollEvent {
                position: point(px(12.), px(12.)),
                delta: gpui::ScrollDelta::Lines(point(0., 3.)),
                ..Default::default()
            };
            pane.scroll(&wheel, 1.).unwrap();
            assert_eq!(pane.screen.lines().unwrap(), before);
            assert_eq!(pane.screen.selection_text().unwrap(), Some(selected));
            assert!(!pane.screen.terminal.viewport_active().unwrap());
            assert_eq!(pane.composition.text, "zqpreview");
            pane.screen.write(b"\x1b[?1000l");
            pane.scroll(&wheel, 1.).unwrap();
            assert_ne!(pane.screen.lines().unwrap(), before);
        });
    });
}

#[test]
fn a_pane_that_is_never_drawn_still_takes_its_programs_output() {
    staged("undrawn", false, async move |stand, cx| {
        stand.with(cx, |pane, _, _| {
            pane.send(b"seq 1000001 1002000\r".to_vec()).unwrap();
        });
        stand.shows(cx, |text| text.contains("\n1002000")).await;
        stand.with(cx, |pane, _, _| {
            assert!(pane.grid.is_none());
            assert_eq!(pane.status, "");
        });
    });
}

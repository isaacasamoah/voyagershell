use gpui::KeyBinding;
use libghostty_vt::key::Key;
use std::ops::Range;

pub(super) const KEY_CONTEXT: &str = "Terminal";

pub(crate) fn key_bindings() -> Vec<KeyBinding> {
    let context = Some(KEY_CONTEXT);
    vec![
        KeyBinding::new("tab", gpui::NoAction, context),
        KeyBinding::new("shift-tab", gpui::NoAction, context),
        KeyBinding::new("ctrl-tab", gpui_shell::root::Tab, context),
        KeyBinding::new("ctrl-shift-tab", gpui_shell::root::TabPrev, context),
    ]
}

pub(super) fn workspace_shortcut(key: &gpui::Keystroke) -> bool {
    let modifiers = key.modifiers;
    if !modifiers.function
        && modifiers.alt
        && (modifiers.control ^ modifiers.platform)
        && key.key.eq_ignore_ascii_case("p")
    {
        return true;
    }
    if !modifiers.function
        && !modifiers.alt
        && !modifiers.shift
        && (modifiers.control ^ modifiers.platform)
        && key.key == ","
    {
        return true;
    }
    if !modifiers.shift || modifiers.alt || modifiers.function {
        return false;
    }
    let name = key.key.to_ascii_lowercase();
    ((modifiers.control ^ modifiers.platform) && matches!(name.as_str(), "o" | "e" | "t"))
        || if cfg!(target_os = "macos") {
            modifiers.platform && !modifiers.control && name == "enter"
        } else {
            modifiers.control && !modifiers.platform && name == "z"
        }
}

#[derive(Default)]
pub(super) struct Composition {
    pub(super) text: String,
    pub(super) selection: Range<usize>,
}

impl Composition {
    pub(super) fn clear(&mut self) {
        self.text.clear();
        self.selection = 0..0;
    }

    pub(super) fn range(&self, range: Range<usize>) -> (Range<usize>, Range<usize>) {
        let boundary = |offset: usize, end: bool| {
            let mut units = 0;
            for (byte, character) in self.text.char_indices() {
                if units >= offset || (!end && units + character.len_utf16() > offset) {
                    return (byte, units);
                }
                units += character.len_utf16();
            }
            (self.text.len(), units)
        };
        let start = boundary(range.start, false);
        let end = if range.start == range.end {
            start
        } else {
            boundary(range.end.max(range.start), true)
        };
        (start.0..end.0, start.1..end.1)
    }

    pub(super) fn mark(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
    ) -> anyhow::Result<()> {
        let (bytes, units) = self.range(range.unwrap_or(0..self.text.encode_utf16().count()));
        anyhow::ensure!(
            !text.contains(['\n', '\r']),
            "Composition preview must be one line"
        );
        anyhow::ensure!(
            self.text.len() - bytes.len() + text.len() <= voyager_app::core::MAX_INPUT_BYTES,
            "Composition exceeds 64 KiB"
        );
        self.text.replace_range(bytes, text);
        let length = text.encode_utf16().count();
        let selected = selected.unwrap_or(length..length);
        self.selection = self
            .range(
                (units.start + selected.start.min(length))
                    ..(units.start + selected.end.min(length)),
            )
            .1;
        Ok(())
    }
}

pub(super) fn key_code(key: &str) -> Key {
    match key {
        "enter" => Key::Enter,
        "backspace" => Key::Backspace,
        "tab" => Key::Tab,
        "escape" => Key::Escape,
        "up" => Key::ArrowUp,
        "down" => Key::ArrowDown,
        "left" => Key::ArrowLeft,
        "right" => Key::ArrowRight,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "delete" => Key::Delete,
        "insert" => Key::Insert,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        "0" => Key::Digit0,
        "1" => Key::Digit1,
        "2" => Key::Digit2,
        "3" => Key::Digit3,
        "4" => Key::Digit4,
        "5" => Key::Digit5,
        "6" => Key::Digit6,
        "7" => Key::Digit7,
        "8" => Key::Digit8,
        "9" => Key::Digit9,
        "`" => Key::Backquote,
        "\\" => Key::Backslash,
        "[" => Key::BracketLeft,
        "]" => Key::BracketRight,
        "," => Key::Comma,
        "=" => Key::Equal,
        "-" => Key::Minus,
        "." => Key::Period,
        "'" => Key::Quote,
        ";" => Key::Semicolon,
        "/" => Key::Slash,
        "space" => Key::Space,
        "a" => Key::A,
        "b" => Key::B,
        "c" => Key::C,
        "d" => Key::D,
        "e" => Key::E,
        "f" => Key::F,
        "g" => Key::G,
        "h" => Key::H,
        "i" => Key::I,
        "j" => Key::J,
        "k" => Key::K,
        "l" => Key::L,
        "m" => Key::M,
        "n" => Key::N,
        "o" => Key::O,
        "p" => Key::P,
        "q" => Key::Q,
        "r" => Key::R,
        "s" => Key::S,
        "t" => Key::T,
        "u" => Key::U,
        "v" => Key::V,
        "w" => Key::W,
        "x" => Key::X,
        "y" => Key::Y,
        "z" => Key::Z,
        _ => Key::Unidentified,
    }
}

#[cfg(test)]
mod tests {
    use super::Composition;
    use gpui::{
        AppContext as _, FocusHandle, InteractiveElement as _, IntoElement, Keystroke,
        ParentElement as _, Render, Styled as _, div, px,
    };
    use std::{cell::RefCell, rc::Rc};

    struct Panes {
        terminal: FocusHandle,
        other: FocusHandle,
        received: Rc<RefCell<Vec<String>>>,
    }

    impl Render for Panes {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let received = Rc::clone(&self.received);
            div()
                .size_full()
                .child(div().id("other").track_focus(&self.other).size(px(20.)))
                .child(
                    div()
                        .id("terminal")
                        .key_context(super::KEY_CONTEXT)
                        .track_focus(&self.terminal)
                        .size(px(20.))
                        .on_key_down(move |event, _, cx| {
                            let pressed = &event.keystroke;
                            let ctrl = if pressed.modifiers.control {
                                "ctrl-"
                            } else {
                                ""
                            };
                            let shift = if pressed.modifiers.shift {
                                "shift-"
                            } else {
                                ""
                            };
                            received
                                .borrow_mut()
                                .push(format!("{ctrl}{shift}{}", pressed.key));
                            cx.stop_propagation();
                        }),
                )
        }
    }

    #[derive(Debug, PartialEq)]
    struct Pressed {
        key: &'static str,
        received: Vec<String>,
        terminal_focused: bool,
    }

    fn press_all(start_in_terminal: bool, keys: &'static [&'static str]) -> Vec<Pressed> {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let record = Rc::clone(&seen);
        gpui_platform::headless()
            .with_quit_mode(gpui::QuitMode::Explicit)
            .run(move |cx| {
                let registry = gpui_shell::ComponentRegistry::new(
                    gpui_shell::COMPONENT_REGISTRY_API_VERSION,
                    "voyager_native",
                )
                .unwrap()
                .freeze()
                .unwrap();
                gpui_shell::init_with_components(cx, &registry);
                cx.bind_keys(super::key_bindings());
                let received = Rc::new(RefCell::new(Vec::new()));
                let probe = Rc::clone(&received);
                let mut panes = None;
                let window = cx
                    .open_window(gpui::WindowOptions::default(), |window, cx| {
                        let view = cx.new(|cx| Panes {
                            terminal: cx.focus_handle().tab_stop(true),
                            other: cx.focus_handle().tab_stop(true),
                            received: probe,
                        });
                        panes = Some(view.clone());
                        cx.new(|cx| gpui_shell::ShellRoot::new(view.into(), window, cx))
                    })
                    .unwrap();
                let panes = panes.unwrap();
                cx.spawn(async move |cx| {
                    cx.update_window(window.into(), |_, window, cx| {
                        let (terminal, other) = {
                            let panes = panes.read(cx);
                            (panes.terminal.clone(), panes.other.clone())
                        };
                        window.draw(cx).clear(cx);
                        for key in keys {
                            let start = if start_in_terminal { &terminal } else { &other };
                            window.focus(start, cx);
                            window.draw(cx).clear(cx);
                            received.borrow_mut().clear();
                            window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                            window.draw(cx).clear(cx);
                            record.borrow_mut().push(Pressed {
                                key,
                                received: received.borrow().clone(),
                                terminal_focused: terminal.is_focused(window),
                            });
                        }
                    })
                    .unwrap();
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
        seen.take()
    }

    #[test]
    fn a_focused_terminal_receives_tab_and_shift_tab_and_keeps_focus() {
        let pressed = press_all(true, &["tab", "shift-tab"]);
        assert_eq!(
            pressed,
            [
                Pressed {
                    key: "tab",
                    received: vec!["tab".into()],
                    terminal_focused: true,
                },
                Pressed {
                    key: "shift-tab",
                    received: vec!["shift-tab".into()],
                    terminal_focused: true,
                },
            ]
        );
    }

    #[test]
    fn ctrl_tab_leaves_the_terminal_and_tab_still_moves_focus_elsewhere() {
        let from_terminal = press_all(true, &["ctrl-tab", "ctrl-shift-tab"]);
        assert!(
            from_terminal
                .iter()
                .all(|pressed| pressed.received.is_empty() && !pressed.terminal_focused),
            "{from_terminal:?}"
        );
        let elsewhere = press_all(false, &["tab"]);
        assert_eq!(
            elsewhere,
            [Pressed {
                key: "tab",
                received: Vec::new(),
                terminal_focused: true,
            }]
        );
    }

    #[test]
    fn workspace_shortcuts_leave_normal_terminal_input_alone() {
        for key in [
            "ctrl-shift-o",
            "ctrl-shift-e",
            "ctrl-shift-t",
            "ctrl-alt-p",
            "ctrl-alt-shift-p",
            if cfg!(target_os = "macos") {
                "cmd-,"
            } else {
                "ctrl-,"
            },
            if cfg!(target_os = "macos") {
                "cmd-shift-enter"
            } else {
                "ctrl-shift-z"
            },
        ] {
            assert!(
                super::workspace_shortcut(&gpui::Keystroke::parse(key).unwrap()),
                "{key}"
            );
        }
        for key in [
            "z",
            "ctrl-z",
            "ctrl-alt-shift-z",
            "enter",
            "shift-enter",
            "alt-p",
            "ctrl-p",
            "ctrl-alt-o",
            ",",
            "ctrl-shift-,",
            "ctrl-alt-,",
        ] {
            assert!(
                !super::workspace_shortcut(&gpui::Keystroke::parse(key).unwrap()),
                "{key}"
            );
        }
    }

    #[test]
    fn composition_tracks_utf16_without_splitting_surrogate_pairs() {
        let mut composition = Composition::default();
        composition.mark(None, "a😀界", Some(1..3)).unwrap();
        assert_eq!(composition.selection, 1..3);
        assert_eq!(composition.range(2..3), (1..5, 1..3));
        composition.mark(Some(1..3), "é", Some(1..1)).unwrap();
        assert_eq!(composition.text, "aé界");
        assert_eq!(composition.selection, 2..2);
        composition.clear();
        assert!(composition.text.is_empty());
        assert_eq!(composition.selection, 0..0);
    }

    #[test]
    fn oversized_composition_preserves_the_previous_preview() {
        let mut composition = Composition::default();
        composition.mark(None, "preview", None).unwrap();
        assert!(composition.mark(None, &"x".repeat(65537), None).is_err());
        assert_eq!(composition.text, "preview");
    }

    struct Holders {
        first: FocusHandle,
        second: FocusHandle,
    }

    impl Render for Holders {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            div()
                .child(div().track_focus(&self.first))
                .child(div().track_focus(&self.second))
        }
    }

    #[test]
    fn a_focus_change_is_visible_to_the_very_next_read() {
        let observed = Rc::new(std::cell::Cell::new(false));
        let result = observed.clone();
        gpui_platform::headless()
            .with_quit_mode(gpui::QuitMode::Explicit)
            .run(move |cx| {
                let first = cx.focus_handle();
                let second = cx.focus_handle();
                let held = (first.clone(), second.clone());
                let window = cx
                    .open_window(
                        gpui::WindowOptions {
                            focus: false,
                            show: false,
                            ..Default::default()
                        },
                        move |_, cx| cx.new(|_| Holders { first, second }),
                    )
                    .unwrap();
                cx.spawn(async move |cx| {
                    cx.update_window(window.into(), |_, window, cx| {
                        window.draw(cx).clear(cx);
                        let (first, second) = held;
                        let holds = crate::terminal::holds_keyboard;
                        window.focus(&first, cx);
                        let one = holds(&first, window) && !holds(&second, window);
                        window.focus(&second, cx);
                        let two = holds(&second, window) && !holds(&first, window);
                        result.set(one && two);
                    })
                    .unwrap();
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
        assert!(observed.get());
    }
}

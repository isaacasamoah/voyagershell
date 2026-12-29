use super::*;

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
        top: "import { Input, InputState, OtpInput, OtpState, Textarea, TextareaState, v_virtual_list }
            from 'gpui-base';
          import { Composer, ComposerState, Name, NameState } from 'voyager_native';",
        init: "this.field = cx.focus_handle();
          this.texts = [InputState.new(), TextareaState.new({ rows: 1 }), OtpState.new(2),
            ComposerState.new('Find'), NameState.new('')];
          cx.timer.every(50, () => cx.notify());",
        render: "const field = () => this.field.focus();
          const [text, area, code, composer, name] = this.texts;
          const held = this.texts.map((text) => text.value()).join('|');
          if (true) return div().flex().flex_col().size_full()
          .child(div().h(20).child(Marker.new('vessel-part', 'counter', `${this.count} [${held}]`)))
          .child(div().id('press').h(20).on_mouse_down('left', field))
          .child(div().id('field').h(20).track_focus(this.field)
            .on_key_down((_event, cx) => { this.count += 1; cx.notify(); }))
          .child(Input.new(text).h(60).p(20))
          .child(div().h(100).child(v_virtual_list('rows', 5, 20, (index) => `${index}`,
            (range) => Array.from({ length: range.end - range.start },
              (_, index) => div().h(20).child(`row ${index}`)))
            .on_item_click(field).on_item_secondary_click(field)))
          .child(Textarea.new(area).h(60).p(20))
          .child(OtpInput.new(code).h(60).p(20))
          .child(Composer.new(composer))
          .child(Name.new(name));",
        ..COUNTER
    };
    run("pressed", &[script], async |scene, cx| {
        scene.shows(cx, "counter", "0 [||||]").await;
        for (button, height, key, heard) in [
            (MouseButton::Left, 30., "a", "1 [||||]"),
            (MouseButton::Left, 130., "a", "2 [||||]"),
            (MouseButton::Right, 130., "a", "3 [||||]"),
            (MouseButton::Left, 65., "a", "3 [a||||]"),
            (MouseButton::Left, 225., "a", "3 [a|a|||]"),
            (MouseButton::Left, 285., "1", "3 [a|a|1||]"),
            (MouseButton::Left, 356., "a", "3 [a|a|1|a|]"),
            (MouseButton::Left, 380., "a", "3 [a|a|1|a|a]"),
        ] {
            scene.focus_terminal(cx);
            scene.until(cx, "the next frame", |_| true).await;
            scene.click_with(cx, button, point(px(4.), px(height)));
            scene.stroke(cx, key);
            scene.shows(cx, "counter", heard).await;
        }
        assert_eq!(scene.typed.get(), 0);
    });
}

#[test]
fn the_apps_own_text_fields_leave_the_keyboard_where_the_person_types() {
    for kind in ["Name", "Composer"] {
        let vessel = Script {
            top: format!("import {{ {kind}, {kind}State }} from 'voyager_native';").leak(),
            render: format!(
                "if (true) return div().flex().flex_col().size_full()
                  .child(div().h(20).child(
                    Marker.new('vessel-part', 'counter', `search ${{this.count}} [${{this.text.value()}}]`)))
                  .child(div().id('find').h(20).on_click((_event, cx) => {{
                    this.text.set_value(''); this.text.focus(); cx.notify(); }}))
                  .child({kind}.new(this.text));"
            )
            .leak(),
            ..COUNTER
        };
        let starts = format!(
            "this.text = {kind}State.new('Find'); this.text.set_value('');
             cx.timer.every(50, () => cx.notify());"
        );
        for (name, moment) in [
            ("saved", "this.text.focus(); this.count = 100;"),
            (
                "timer",
                "cx.timer.after(300, () => { this.text.focus(); this.count = 100; });",
            ),
        ] {
            let vessel = Script {
                init: format!("{starts} {moment}").leak(),
                ..vessel
            };
            run(
                &format!("{name}-{kind}"),
                &[COUNTER],
                async move |scene, cx| {
                    scene.shows(cx, "counter", "one").await;
                    scene.focus_terminal(cx);
                    scene.key(cx);
                    scene.save(vessel);
                    scene.shows(cx, "counter", "search 100 []").await;
                    scene.key(cx);
                    assert_eq!(scene.typed.get(), 2, "{kind} took the keyboard when {name}");
                    scene.click(cx, point(px(50.), px(30.)));
                    scene.key(cx);
                    scene.shows(cx, "counter", "search 100 [a]").await;
                    assert_eq!(scene.typed.get(), 2);
                },
            );
        }
    }
}

const TURNS: &str = "if (true) return div().flex().flex_col().size_full()
  .child(div().h(20).child(Marker.new('vessel-part', 'counter', `one ${this.count} ${this.editing}`)))
  .child(this.editing
    ? div().id('field').h(20).track_focus(this.field)
        .on_key_down((_event, cx) => { this.count += 1; cx.notify(); })
    : Button.new('edit').h(20).child('edit').on_click(async (_event, cx) => {
        this.editing = true;
        cx.notify();
        await cx.sleep(100);
        this.count = 100;
        this.field.focus();
      }));";

const TURNING: Script = Script {
    init: "this.field = cx.focus_handle(); this.editing = false;
      cx.timer.every(50, () => cx.notify());",
    render: TURNS,
    ..COUNTER
};

#[test]
fn a_script_keeps_the_keyboard_when_its_pressed_button_becomes_a_field() {
    run("replaced", &[TURNING], async |scene, cx| {
        scene.shows(cx, "counter", "one 0 false").await;
        scene.focus_terminal(cx);
        scene.click(cx, point(px(50.), px(30.)));
        scene.shows(cx, "counter", "one 100 true").await;
        scene.key(cx);
        scene.shows(cx, "counter", "one 101").await;
        assert_eq!(scene.typed.get(), 0);
    });
}

#[test]
fn a_script_keeps_the_keyboard_when_it_is_saved_while_the_person_types_in_it() {
    let typing = Script {
        init: "this.field = cx.focus_handle(); this.editing = true;",
        ..TURNING
    };
    let saved = Script {
        init: "this.field = cx.focus_handle(); this.editing = true;
          cx.timer.after(300, () => { this.field.focus(); this.count = 200; cx.notify(); });",
        ..TURNING
    };
    let soon = Script {
        init: "this.field = cx.focus_handle(); this.editing = false; this.field.focus();
          cx.timer.after(300, () => { this.editing = true; cx.notify(); });",
        ..TURNING
    };
    run("saved-under", &[typing], async move |scene, cx| {
        scene.shows(cx, "counter", "one 0 true").await;
        scene.click(cx, point(px(50.), px(30.)));
        scene.key(cx);
        scene.shows(cx, "counter", "one 1 true").await;
        scene.save(saved);
        scene.shows(cx, "counter", "one 200").await;
        scene.key(cx);
        scene.shows(cx, "counter", "one 201").await;
        scene.save(soon);
        scene.shows(cx, "counter", "one 0 false").await;
        scene.shows(cx, "counter", "one 0 true").await;
        scene.key(cx);
        scene.shows(cx, "counter", "one 1 true").await;
        assert_eq!(scene.typed.get(), 0);
    });
}

#[test]
fn a_vessel_never_takes_the_keyboard_from_somewhere_else() {
    let typing = Script {
        init: "this.field = cx.focus_handle(); this.editing = true;",
        ..TURNING
    };
    run("elsewhere", &[typing], async |scene, cx| {
        scene.shows(cx, "counter", "one 0 true").await;
        let vessel = scene.vessel(0, cx);
        let frame = vessel.read_with(cx, |vessel, _| vessel.focus.clone());
        let draws = async |cx: &mut AsyncApp| {
            for _ in 0..3 {
                scene.until(cx, "the next frame", |_| true).await;
            }
        };
        let types_in_the_vessel = async |cx: &mut AsyncApp| {
            scene.click(cx, point(px(50.), px(30.)));
            draws(cx).await;
            assert!(scene.has_the_keyboard(cx, &frame));
        };

        types_in_the_vessel(cx).await;
        let soon = cx.update(|cx| cx.focus_handle());
        cx.update_window(scene.window, |_, window, cx| window.focus(&soon, cx))
            .unwrap();
        draws(cx).await;
        assert!(
            scene.has_the_keyboard(cx, &soon),
            "a field that is about to be drawn lost the keyboard"
        );

        scene.focus_terminal(cx);
        let closed = scene.stage.update(cx, |stage, cx| {
            cx.notify();
            std::mem::replace(&mut stage.terminal, cx.focus_handle())
        });
        draws(cx).await;
        assert!(
            scene.has_the_keyboard(cx, &closed),
            "the keyboard of a closed terminal went to the Vessel"
        );

        types_in_the_vessel(cx).await;
        for vessels in [vec![], vec![vessel]] {
            scene.stage.update(cx, |stage, cx| {
                stage.vessels = vessels;
                cx.notify();
            });
            draws(cx).await;
            let on_frame = cx
                .update_window(scene.window, |_, window, _| frame.is_focused(window))
                .unwrap();
            assert!(!on_frame, "a Vessel out of sight took the keyboard");
        }
    });
}

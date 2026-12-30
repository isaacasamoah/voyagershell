use super::*;
use crate::theme_file::{apply_theme, theme};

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

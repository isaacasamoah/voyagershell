use super::{Avatar, Binding, Restore};
use crate::avatar_pack;
use gpui::{
    AppContext as _, AsyncApp, Context, Entity, IntoElement, Render, Window, WindowBounds,
    WindowOptions, div,
};
use std::{cell::RefCell, fs, rc::Rc, time::Duration};
use voyager_app::{client::Client, core::Core};
use voyager_contract::{Context as Scope, Outcome, PlacementId, Reply};

struct Backdrop;

impl Render for Backdrop {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn controlled(name: &str, steps: impl AsyncFnOnce(Entity<Avatar>, &mut AsyncApp) + 'static) {
    let session = format!("voyager-avatar-{name}-{}", std::process::id());
    let directory = std::env::temp_dir().join(format!("{session}-pack"));
    let _ = fs::remove_dir_all(&directory);
    let finished = Rc::new(RefCell::new(false));
    let done = Rc::clone(&finished);
    let opened = session.clone();
    gpui_platform::headless()
        .with_quit_mode(gpui::QuitMode::Explicit)
        .run(move |cx| {
            let prepared = avatar_pack::prepare(&directory).unwrap();
            let client = Client::open(opened, "/tmp".into());
            let binding = Rc::new(RefCell::new(None));
            let made = Rc::clone(&binding);
            cx.open_window(
                WindowOptions {
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                move |window, cx| {
                    made.replace(Some(Binding::new(client, prepared, window, cx)));
                    cx.new(|_| Backdrop)
                },
            )
            .unwrap();
            let avatar = binding.take().unwrap().avatar;
            cx.spawn(async move |cx| {
                steps(avatar, cx).await;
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

async fn until(avatar: &Entity<Avatar>, cx: &mut AsyncApp, ready: impl Fn(&Avatar) -> bool) {
    for _ in 0..400 {
        if avatar.read_with(cx, |avatar, _| ready(avatar)) {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
    panic!("The avatar never reached the awaited state");
}

#[test]
fn a_refused_dock_leaves_the_avatars_scope_where_it_was() {
    controlled("refused-dock", async move |avatar, cx| {
        let missing = Scope::Vessel {
            id: PlacementId("missing".into()),
        };
        avatar.update(cx, |avatar, cx| avatar.dock(missing, cx));
        avatar.read_with(cx, |avatar, _| {
            assert!(avatar.pending.is_some());
            assert_eq!(avatar.scope, Scope::Workspace);
        });
        until(&avatar, cx, |avatar| {
            avatar.pending.is_none() && avatar.result.borrow().is_some()
        })
        .await;
        avatar.read_with(cx, |avatar, _| {
            assert_eq!(avatar.scope, Scope::Workspace);
            assert!(matches!(
                &*avatar.result.borrow(),
                Some(Ok(Reply::Answered(response))) if response.status == Outcome::Refused
            ));
        });
    });
}

#[test]
fn a_restore_for_another_window_never_becomes_pending() {
    controlled("restore-identity", async move |avatar, cx| {
        avatar.update(cx, |avatar, cx| {
            avatar.restore = Some(Restore {
                native: 42,
                bounds: WindowBounds::default(),
                scale: 1.,
                requested: false,
            });
            avatar.restore_workspace(cx);
        });
        avatar.read_with(cx, |avatar, _| {
            assert!(!avatar.restore.as_ref().unwrap().requested);
            assert!(avatar.position.is_none());
            assert!(avatar.position_task.is_none());
            assert!(matches!(
                &*avatar.result.borrow(),
                Some(Err(message)) if message == "The saved workspace window no longer matches"
            ));
        });
    });
}

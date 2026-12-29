use std::{
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

use anyhow::{Result, bail, ensure};
use gpui::{
    App, Context, Entity, FocusHandle, Global, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Task, Window, div,
    px, relative, rgb,
};
use gpui_shell::{
    ComponentRegistry, EngineLimits, FrozenComponentRegistry, HostValue, Refusal, ScriptView,
    ShellRuntime, policy::Policy,
};
use voyager_app::content::{ENTRY, VesselPackage, read_script_package};
use voyager_contract::{VesselId, inspection::Role, operations};

use crate::{bridge::Bridge, inspect, load_guard::LoadGuard, source_snapshot::source_snapshot};

const WATCH_EVERY: Duration = Duration::from_millis(250);
const CALL_LIMIT: Duration = Duration::from_secs(1);
const STRIKES: u32 = 3;
const FORGIVEN_AFTER: Duration = Duration::from_secs(10);
const STRUCK: &str =
    "A call in this Vessel was stopped for running too long or using too much memory.";

fn limits(strikes: u32) -> EngineLimits {
    EngineLimits::new()
        .with_heap_bytes(512 << 20)
        .with_call_limit(CALL_LIMIT)
        .with_strike_limit(strikes)
}

#[derive(Clone, PartialEq)]
struct Source {
    package: Result<VesselPackage, String>,
    files: Result<Vec<(PathBuf, u64)>, String>,
}

impl Source {
    fn read(folder: &Path) -> Self {
        Self {
            package: read_script_package(folder),
            files: source_snapshot(folder).map_err(|error| format!("{error:#}")),
        }
    }
}

struct Running {
    view: Entity<ScriptView>,
    engine: Rc<ShellRuntime>,
    struck: u32,
    struck_at: Instant,
}

#[derive(Default)]
struct RestingFromStart(bool);

impl Global for RestingFromStart {}

fn components() -> Result<FrozenComponentRegistry> {
    let mut registry =
        ComponentRegistry::new(gpui_shell::COMPONENT_REGISTRY_API_VERSION, "voyager_native")?;
    crate::text::register(&mut registry)?;
    inspect::register(&mut registry)?;
    Ok(registry.freeze()?)
}

fn policy(package: &VesselPackage, focus: &FocusHandle) -> Result<Policy> {
    let data = serde_json::to_string(&package.data)?;
    let vessel = Bridge::new(&operations::VESSEL)
        .function("data", move |_| Ok(HostValue::from(data.clone())))
        .finish()?;
    Ok(Policy::new()
        .with_focus_scope(focus.clone())
        .with_host_module(vessel)?)
}

impl Running {
    fn start(
        folder: &Path,
        source: &Source,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self, String> {
        source.files.as_ref().map_err(Clone::clone)?;
        let engine = components()
            .and_then(ShellRuntime::new_isolated_with_components)
            .map_err(|error| format!("{error:#}"))?;
        engine.set_limits(limits(1));
        engine.set_editor_files(false);
        let view = read_script_package(folder)
            .map_err(anyhow::Error::msg)
            .and_then(|package| policy(&package, focus))
            .and_then(|policy| Self::mount(&engine, folder, policy, window, cx))
            .map_err(|error| format!("{error:#}"))?;
        engine.set_limits(limits(STRIKES));
        Ok(Self {
            view,
            engine,
            struck: 0,
            struck_at: Instant::now(),
        })
    }

    fn mount(
        engine: &Rc<ShellRuntime>,
        folder: &Path,
        policy: Policy,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<ScriptView>> {
        let view = {
            let _guard = LoadGuard::enter(policy)?;
            let application = engine.load_application(folder, ENTRY)?;
            engine.mount_application(&application, window, cx)?
        };
        ensure!(engine.strikes() == 0, STRUCK);
        view.update(cx, |view, cx| {
            view.render(window, cx).into_any_element();
        });
        if let Some(error) = view.read(cx).build_error() {
            bail!("{error}");
        }
        ensure!(engine.strikes() == 0, STRUCK);
        Ok(view)
    }

    fn recount(&mut self) -> bool {
        let struck = self.engine.strikes();
        if struck != self.struck {
            self.struck = struck;
            self.struck_at = Instant::now();
            return true;
        }
        let forgiven = struck > 0
            && self.engine.retirement().is_none()
            && self.struck_at.elapsed() >= FORGIVEN_AFTER;
        if forgiven {
            self.engine.set_limits(limits(STRIKES));
            self.struck = 0;
        }
        forgiven
    }
}

pub(crate) struct ScriptVessel {
    id: VesselId,
    folder: PathBuf,
    focus: FocusHandle,
    running: Option<Running>,
    latest: Option<Source>,
    waiting: bool,
    problem: Option<String>,
    _watch: Task<()>,
}

fn watch(folder: PathBuf, cx: &mut Context<ScriptVessel>) -> Task<()> {
    cx.spawn(async move |vessel, cx| {
        let mut previous = None;
        loop {
            let read = {
                let folder = folder.clone();
                cx.background_executor()
                    .spawn(async move { Source::read(&folder) })
                    .await
            };
            let settled = previous.as_ref() == Some(&read);
            if vessel
                .update(cx, |vessel, cx| {
                    vessel.observe(settled.then_some(&read), cx);
                })
                .is_err()
            {
                return;
            }
            previous = Some(read);
            cx.background_executor().timer(WATCH_EVERY).await;
        }
    })
}

fn stopped_words(last: Refusal, problem: Option<&str>) -> String {
    let reason = match last {
        Refusal::Budget => "ran too long",
        Refusal::OutOfMemory => "used too much memory",
        _ => "passed its limits",
    };
    let words = format!("This Vessel was stopped because its script {reason}.");
    match problem {
        Some(problem) => format!("{words} {problem}"),
        None => words,
    }
}

impl ScriptVessel {
    pub(crate) fn new(id: VesselId, folder: PathBuf, cx: &mut Context<Self>) -> Self {
        Self {
            id,
            folder: folder.clone(),
            focus: cx.focus_handle(),
            running: None,
            latest: None,
            waiting: false,
            problem: None,
            _watch: watch(folder, cx),
        }
    }

    fn observe(&mut self, settled: Option<&Source>, cx: &mut Context<Self>) {
        if let Some(source) = settled
            && self.latest.as_ref() != Some(source)
        {
            self.latest = Some(source.clone());
            self.reload(cx);
        }
        if self.running.as_mut().is_some_and(Running::recount) {
            cx.notify();
        }
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = self.latest.as_ref().filter(|_| self.waiting) else {
            return;
        };
        if std::mem::replace(&mut cx.default_global::<RestingFromStart>().0, true) {
            let vessel = cx.entity();
            cx.defer(move |cx| vessel.update(cx, |_, cx| cx.notify()));
            return;
        }
        self.waiting = false;
        let began = Instant::now();
        match Running::start(&self.folder, source, &self.focus, window, cx) {
            Ok(running) => {
                self.running = Some(running);
                self.problem = None;
            }
            Err(words) => self.problem = Some(words),
        }
        let took = began.elapsed();
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(took).await;
            cx.update(|cx| cx.set_global(RestingFromStart(false)));
        })
        .detach();
    }

    #[cfg(test)]
    pub(crate) fn engine(&self) -> Option<std::rc::Weak<ShellRuntime>> {
        self.running
            .as_ref()
            .map(|running| Rc::downgrade(&running.engine))
    }

    fn keep_the_keyboard(&self, window: &mut Window, cx: &mut App) {
        let vessel = self.focus.clone();
        let Some(typed_in) = window
            .focused(cx)
            .filter(|focused| vessel.contains(focused, window))
            .map(|focused| focused.downgrade())
        else {
            return;
        };
        window.defer(cx, move |window, cx| {
            let typed_in = typed_in.upgrade();
            let still_drawn = typed_in
                .as_ref()
                .is_some_and(|typed_in| vessel.contains(typed_in, window));
            if !still_drawn && window.focused(cx) == typed_in {
                window.focus(&vessel, cx);
            }
        });
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.waiting = true;
        cx.notify();
    }

    fn notice(&self, words: String, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .max_h(relative(0.5))
            .items_start()
            .gap(px(6.))
            .p(px(8.))
            .bg(rgb(0x3a2228))
            .child(inspect::labelled(
                Role::VesselProblem,
                self.id.0.clone(),
                words.clone(),
            ))
            .child(
                div()
                    .id("vessel-reload")
                    .px(px(8.))
                    .py(px(4.))
                    .bg(rgb(0x2f3b4a))
                    .child(inspect::control(Role::VesselReload, self.id.0.clone()))
                    .child("Reload")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|vessel, _, _, cx| vessel.reload(cx)),
                    ),
            )
            .child(
                div()
                    .id("vessel-problem-words")
                    .w_full()
                    .min_h_0()
                    .overflow_y_scroll()
                    .text_color(rgb(0xffcad3))
                    .child(words),
            )
    }
}

impl Render for ScriptVessel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.keep_the_keyboard(window, cx);
        self.start(window, cx);
        let frame = div()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .size_full()
            .text_color(rgb(0xe6e6e6));
        let running = self.running.as_ref();
        if let Some(retirement) = running.and_then(|running| running.engine.retirement()) {
            let words = stopped_words(retirement.last(), self.problem.as_deref());
            return frame.child(self.notice(words, cx));
        }
        let warning = self.problem.clone().or_else(|| {
            running
                .filter(|running| running.engine.strikes() > 0)
                .map(|_| STRUCK.to_owned())
        });
        frame
            .children(warning.map(|words| self.notice(words, cx)))
            .children(running.map(|running| {
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(running.view.clone())
            }))
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests;

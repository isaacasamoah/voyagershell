use std::{
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use anyhow::{Result, bail, ensure};
use gpui::{
    App, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Task, Window, div,
    px, relative, rgb,
};
use gpui_shell::{
    ComponentRegistry, EngineLimits, FrozenComponentRegistry, HostValue, Refusal, ScriptView,
    ShellRuntime, policy::Policy,
};
use serde_json::{Map, Value};
use voyager_app::content::{ENTRY, ScriptPackage, read_script_package};
use voyager_contract::{VesselId, inspection::Role, operations};

use crate::{bridge::Bridge, inspect, load_guard::LoadGuard, source_snapshot::source_snapshot};

const WATCH_EVERY: Duration = Duration::from_millis(250);
const STRUCK: &str =
    "A call in this Vessel was stopped for running too long or using too much memory.";

struct Limits {
    heap_bytes: usize,
    render: Duration,
    event: Duration,
    load: Duration,
    share_per_second: Duration,
    strikes: u32,
}

const LIMITS: Limits = Limits {
    heap_bytes: 32 << 20,
    render: Duration::from_millis(30),
    event: Duration::from_millis(30),
    load: Duration::from_millis(60),
    share_per_second: Duration::from_millis(200),
    strikes: 3,
};

impl Limits {
    fn engine(&self) -> EngineLimits {
        EngineLimits::new()
            .with_heap_bytes(self.heap_bytes)
            .with_render_budget(self.render)
            .with_event_budget(self.event)
            .with_load_budget(self.load)
            .with_share_per_second(self.share_per_second)
            .with_strike_limit(self.strikes)
    }
}

#[derive(Clone, PartialEq)]
struct Source {
    package: ScriptPackage,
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
}

fn components() -> Result<FrozenComponentRegistry> {
    let mut registry =
        ComponentRegistry::new(gpui_shell::COMPONENT_REGISTRY_API_VERSION, "voyager_native")?;
    crate::text::register(&mut registry)?;
    inspect::register(&mut registry)?;
    Ok(registry.freeze()?)
}

fn policy(data: String) -> Result<Policy> {
    let vessel = Bridge::new(&operations::VESSEL)
        .function("data", move |_| Ok(HostValue::from(data.clone())))
        .finish()?;
    Ok(Policy::new().with_host_module(vessel)?)
}

impl Running {
    fn start(source: &Source, window: &mut Window, cx: &mut App) -> Result<Self, String> {
        let package = source.package.read.as_ref().map_err(Clone::clone)?;
        source.files.as_ref().map_err(Clone::clone)?;
        Self::mount(&source.package.folder, &package.data, window, cx)
            .map_err(|error| format!("{error:#}"))
    }

    fn mount(
        folder: &Path,
        data: &Map<String, Value>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self> {
        let engine = ShellRuntime::new_isolated_with_components(components()?)?;
        engine.set_limits(LIMITS.engine());
        engine.set_editor_files(false);
        let view = {
            let _guard = LoadGuard::enter(policy(serde_json::to_string(data)?)?)?;
            let application = engine.load_application(folder, ENTRY)?;
            engine.mount_application(&application, window, cx)?
        };
        view.update(cx, |view, cx| {
            view.render(window, cx).into_any_element();
        });
        if let Some(error) = view.read(cx).build_error() {
            bail!("{error}");
        }
        ensure!(engine.strikes() == 0, STRUCK);
        Ok(Self { view, engine })
    }
}

pub(crate) struct ScriptVessel {
    id: VesselId,
    focus: FocusHandle,
    running: Option<Running>,
    latest: Option<Source>,
    waiting: Option<Source>,
    problem: Option<String>,
    struck: u32,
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
        Refusal::Share => "kept the window busy",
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
            focus: cx.focus_handle(),
            running: None,
            latest: None,
            waiting: None,
            problem: None,
            struck: 0,
            _watch: watch(folder, cx),
        }
    }

    fn observe(&mut self, settled: Option<&Source>, cx: &mut Context<Self>) {
        if let Some(source) = settled
            && self.latest.as_ref() != Some(source)
        {
            self.latest = Some(source.clone());
            self.waiting = self.latest.clone();
            cx.notify();
        }
        let struck = self
            .running
            .as_ref()
            .map_or(0, |running| running.engine.strikes());
        if struck != self.struck {
            self.struck = struck;
            cx.notify();
        }
    }

    #[cfg(test)]
    pub(crate) fn engine(&self) -> Option<std::rc::Weak<ShellRuntime>> {
        self.running
            .as_ref()
            .map(|running| Rc::downgrade(&running.engine))
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.waiting = self.latest.clone();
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
        if let Some(source) = self.waiting.take() {
            match Running::start(&source, window, cx) {
                Ok(running) => {
                    self.running = Some(running);
                    self.problem = None;
                    self.struck = 0;
                }
                Err(problem) => self.problem = Some(problem),
            }
        }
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

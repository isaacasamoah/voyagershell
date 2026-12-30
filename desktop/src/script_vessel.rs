use std::{
    future::Future,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

use anyhow::{Result, bail, ensure};
use gpui::{
    App, Context, Entity, FocusHandle, Global, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Task,
    WeakFocusHandle, Window, div, px, relative, rgb,
};
use gpui_shell::{
    ComponentRegistry, EngineLimits, FrozenComponentRegistry, HostError, HostModule, HostValue,
    Refusal, ScriptView, ShellRuntime, policy::Policy,
};
use voyager_app::{
    client::Client,
    content::{ENTRY, VesselPackage, read_script_package},
    launch::reading::Reads,
};
use voyager_contract::{VesselId, inspection::Role, operations};

use crate::{
    bridge::{Bridge, object},
    inspect,
    load_guard::LoadGuard,
    on_screen::OnScreenWatch,
    source_snapshot::source_snapshot,
};

use programs::Programs;
use readings::Readings;

mod programs;
mod readings;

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
    readings: Option<Rc<Readings>>,
    _programs: Rc<Programs>,
    struck: u32,
    struck_at: Instant,
}

#[derive(Default)]
struct RestingFromStart(bool);

impl Global for RestingFromStart {}

struct AppReads(Reads);

impl Global for AppReads {}

fn app_reads(cx: &mut App) -> Reads {
    if !cx.has_global::<AppReads>() {
        let reads = Reads::default();
        let quitting = reads.clone();
        cx.on_app_quit(move |_| {
            quitting.end();
            std::future::ready(())
        })
        .detach();
        cx.set_global(AppReads(reads));
    }
    cx.global::<AppReads>().0.clone()
}

fn components() -> Result<FrozenComponentRegistry> {
    let mut registry =
        ComponentRegistry::new(gpui_shell::COMPONENT_REGISTRY_API_VERSION, "voyager_native")?;
    crate::text::register(&mut registry)?;
    inspect::register(&mut registry)?;
    Ok(registry.freeze()?)
}

fn vessel_module(
    of: &ScriptVessel,
    package: &VesselPackage,
    readings: &Rc<Readings>,
    programs: &Rc<Programs>,
) -> Result<HostModule, HostError> {
    let data = object(&package.data);
    let folder = of.cwd.clone();
    let shown = of.shown.clone();
    let vessel = Bridge::new(&operations::VESSEL)
        .function("data", move |_| Ok(data.clone()))
        .function("folder", move |_| Ok(HostValue::from(folder.as_str())))
        .function("visible", move |_| Ok(HostValue::from(shown.now())));
    let vessel = readings::bind(vessel, readings);
    programs::bind(vessel, programs).finish()
}

fn policy(vessel: HostModule, focus: &FocusHandle) -> Result<Policy> {
    Ok(Policy::new()
        .with_focus_scope(focus.clone())
        .with_host_module(vessel)?)
}

impl Running {
    fn start(
        of: &ScriptVessel,
        source: &Source,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self, String> {
        source.files.as_ref().map_err(Clone::clone)?;
        let engine = components()
            .and_then(ShellRuntime::new_isolated_with_components)
            .map_err(|error| format!("{error:#}"))?;
        engine.set_limits(limits(1));
        engine.set_editor_files(false);
        let readings = Rc::new(Readings::new(app_reads(cx)));
        let programs = Rc::new(Programs::new(of.client.clone(), of.id.clone()));
        let view = read_script_package(&of.folder)
            .map_err(anyhow::Error::msg)
            .and_then(|package| Ok(vessel_module(of, &package, &readings, &programs)?))
            .and_then(|vessel| policy(vessel, &of.focus))
            .and_then(|policy| Self::mount(&engine, &of.folder, policy, window, cx))
            .map_err(|error| format!("{error:#}"))?;
        engine.set_limits(limits(STRIKES));
        Ok(Self {
            view,
            engine,
            readings: Some(readings),
            _programs: programs,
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
        if self.engine.retirement().is_some() {
            drop(self.readings.take());
        }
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
    client: Client,
    folder: PathBuf,
    cwd: String,
    shown: OnScreenWatch,
    focus: FocusHandle,
    standing_in_for: Option<WeakFocusHandle>,
    running: Option<Running>,
    latest: Option<Source>,
    waiting: bool,
    problem: Option<String>,
    _watch: Task<()>,
}

fn watch(
    folder: PathBuf,
    cwd: impl Future<Output = String> + 'static,
    cx: &mut Context<ScriptVessel>,
) -> Task<()> {
    cx.spawn(async move |vessel, cx| {
        let cwd = cwd.await;
        if vessel.update(cx, |vessel, _| vessel.cwd = cwd).is_err() {
            return;
        }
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
    };
    let words = format!("This Vessel was stopped because its script {reason}.");
    match problem {
        Some(problem) => format!("{words} {problem}"),
        None => words,
    }
}

impl ScriptVessel {
    pub(crate) fn new(
        id: VesselId,
        folder: PathBuf,
        cwd: impl Future<Output = String> + 'static,
        shown: OnScreenWatch,
        client: Client,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            id,
            client,
            folder: folder.clone(),
            cwd: String::new(),
            shown,
            focus: cx.focus_handle(),
            standing_in_for: None,
            running: None,
            latest: None,
            waiting: false,
            problem: None,
            _watch: watch(folder, cwd, cx),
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
        let typed_in = window.focused(cx);
        match Running::start(self, source, window, cx) {
            Ok(running) => {
                self.running = Some(running);
                self.problem = None;
            }
            Err(words) => {
                self.problem = Some(words);
                if let Some(typed_in) = typed_in {
                    window.focus(&typed_in, cx);
                }
            }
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

    fn keep_the_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let standing_in_for = self.standing_in_for.take();
        let Some(focused) = window
            .focused(cx)
            .filter(|focused| self.focus.contains(focused, window))
        else {
            return;
        };
        let typed_in = if focused == self.focus {
            standing_in_for
        } else {
            Some(focused.downgrade())
        };
        let Some(typed_in) = typed_in else {
            return;
        };
        let focused = focused.downgrade();
        cx.defer_in(window, move |vessel, window, cx| {
            if window.focused(cx) != focused.upgrade() {
                return;
            }
            let element = typed_in.upgrade();
            if let Some(element) = element.filter(|element| vessel.focus.contains(element, window))
            {
                window.focus(&element, cx);
            } else {
                vessel.standing_in_for = Some(typed_in);
                window.focus(&vessel.focus, cx);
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

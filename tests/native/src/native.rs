mod avatar;
mod input;
mod install;
mod loopback;
mod settle;
mod terminal;

#[cfg(test)]
pub use avatar::artwork;
pub use avatar::{Reference, Sharpness};
pub use input::{Held, Moved, SIGHT_MOVES, Sight, Wheel};
pub use install::{Build, InstallLayout, Linked, STAND_IN_LINE, Site};
pub use settle::{
    AGENTS_ROW, CALL_LIMIT, CANVAS_REFRESH, CHAT_FOLLOW_LOOK, CLICK_INTO_SPEECH, CLIPS_KEPT,
    CORE_DEADLINE, CORE_SILENT, DOCK_FOLLOW_MARGIN, DRAG_REST, ECHO_CEILING, ECHO_LIMIT,
    ENGINE_START, Elapsed, FLOAT_SPACING, FLOOR_WAIT, FOLDER_SHOWN, GRAB_AFTER_SWITCH, KEY_SPACING,
    LONG_REPLY_WAIT, LONG_SILENCE, Owed, PAST_CANVAS_REFRESH, PAST_CORE_DEADLINE, PIECE_LOOK,
    POPOVER_AFTER_HOVER, PRINT_AT_REST, PROBE_AFTER_DOCK, PROBE_LATEST, QUIET_MIC, REPLY_WAIT,
    ROOM_FEED, SEND_WAIT, SLOW_TURN_ENDED, STATUS_AFTER_CLICK, STRIPS_AT_REST, Stopwatch,
    UNHEARD_PIECE_MARKED, VESSEL_CLOSED, after_entry, clock, epoch_millis, hold, now_millis,
};
pub use settle::{MODEL_WORK_WAIT, PAST_FIRST_CHECK};
pub use settle::{PAST_ONE_GRAPH_CHECK, PAST_TWO_GRAPH_CHECKS};
pub use terminal::{EXPECTATION, LOOK, Lines, Patch, Program, Terminal, boxes, changed, repainted};

pub use settle::AVATAR_AT_REST;

use crate::audio::Stack;
use crate::frames;
use crate::inspection::{self, Target, Unseen, drawn_for};
use crate::profile;
use crate::sandbox;
use crate::system::{
    Identity, Owned, PATIENCE, Pinned, Stopped, System, TimedOut, digest, interrupted, poll, save,
    settle, stamp, until, until_cleanup,
};
use crate::x11::{
    Clipboard, Compositor, Display, Geometry, Key, Observed, Pixels, Request, Requests, Window,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};
use voyager_contract::inspection::{Frame, Role};
use voyager_contract::layout_document::{DOCUMENT, Reading, read};
use voyager_contract::{Fleet, Layout, Placement, Voyage};

const REQUEST_PATIENCE: Duration = Duration::from_secs(5);
const REQUEST_QUIET: Duration = Duration::from_millis(750);

const GLANCE: Duration = Duration::from_millis(80);
pub const FRAME_POLL: Duration = Duration::from_millis(5);

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
pub struct Surface {
    pub window: Option<(u16, u16)>,
    pub sidebar: Option<Sidebar>,
    pub decorations: Decorations,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Decorations {
    #[default]
    Server,
    Client,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TalkOver {
    On,
}

impl TalkOver {
    pub const VARIABLE: &str = "VOYAGER_VOICE_TALK_OVER";

    pub fn value(self) -> &'static str {
        match self {
            TalkOver::On => "on",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sidebar {
    Open,
    Collapsed,
}

impl fmt::Display for Sidebar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Sidebar::Open => "open",
            Sidebar::Collapsed => "collapsed",
        })
    }
}

impl Surface {
    pub fn parse(
        window: Option<&str>,
        sidebar: Option<&str>,
        decorations: Option<&str>,
    ) -> Result<Self> {
        let window = window
            .map(|text| -> Result<(u16, u16)> {
                let (width, height) = text.split_once('x').context("Window is WIDTHxHEIGHT")?;
                Ok((width.parse()?, height.parse()?))
            })
            .transpose()
            .context("Window size")?;
        let sidebar = sidebar
            .map(|text| match text {
                "open" => Ok(Sidebar::Open),
                "collapsed" => Ok(Sidebar::Collapsed),
                _ => anyhow::bail!("Sidebar is open or collapsed"),
            })
            .transpose()?;
        let decorations = match decorations {
            None | Some("server") => Decorations::Server,
            Some("client") => Decorations::Client,
            Some(_) => anyhow::bail!("Decorations are server or client"),
        };
        Ok(Self {
            window,
            sidebar,
            decorations,
        })
    }

    pub fn fitting(mut self, sidebar: Option<Sidebar>, least: Option<(u16, u16)>) -> Result<Self> {
        if let Some(required) = sidebar {
            ensure!(
                self.sidebar.is_none_or(|chosen| chosen == required),
                "The journey needs the sidebar {required}"
            );
            self.sidebar = Some(required);
        }
        if let (Some((width, height)), Some((least_width, least_height))) = (self.window, least) {
            ensure!(
                width >= least_width && height >= least_height,
                "The journey needs a window of at least {least_width}x{least_height}"
            );
        }
        Ok(self)
    }
}

pub struct Seen<'a> {
    pub document: &'a Layout,
    pub version: u64,
    pub frame: &'a Frame,
}

impl Seen<'_> {
    pub fn shows(&self, target: &Target) -> bool {
        target.find(self.frame).is_some()
    }

    pub fn label(&self, target: &Target) -> Option<&str> {
        target.find(self.frame)?.label.as_deref()
    }

    pub fn left_edge(&self, target: &Target) -> Option<f32> {
        Some(target.find(self.frame)?.bounds.x)
    }
}

enum Glance<T> {
    Absent,
    Preparing,
    Ready(T),
}

impl<T> Glance<T> {
    fn ready(self) -> Option<T> {
        match self {
            Glance::Ready(value) => Some(value),
            Glance::Absent | Glance::Preparing => None,
        }
    }
}

fn glance<T>(
    frame: Option<&Frame>,
    saved: Option<&(u64, Layout)>,
    check: impl FnOnce(&Seen) -> Option<T>,
) -> Glance<T> {
    let (Some(frame), Some((version, document))) = (frame, saved) else {
        return Glance::Absent;
    };
    let seen = Seen {
        document,
        version: *version,
        frame,
    };
    match check(&seen) {
        None => Glance::Absent,
        Some(_) if !frame.prepared => Glance::Preparing,
        Some(value) => Glance::Ready(value),
    }
}

pub fn voyages(layout: &Layout) -> impl Iterator<Item = &Voyage> {
    layout.voyages.iter().chain(&layout.home)
}

pub fn fleets(layout: &Layout) -> impl Iterator<Item = &Fleet> {
    voyages(layout).flat_map(|voyage| &voyage.fleets)
}

pub fn vessels(layout: &Layout) -> impl Iterator<Item = &Placement> {
    fleets(layout).flat_map(|fleet| &fleet.placements)
}

pub fn bound_terminal(native: &Native) -> Option<String> {
    let stored: Value =
        serde_json::from_slice(&fs::read(native.profile_path("voyager.json")).ok()?).ok()?;
    stored["terminal"].as_str().map(str::to_owned)
}

fn placed(layout: &Layout) -> impl Iterator<Item = &Placement> {
    vessels(layout).chain(voyages(layout).flat_map(|voyage| &voyage.portals))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Folder {
    Absent,
    At(u64, u64),
}

impl Folder {
    fn of(path: &Path) -> Self {
        fs::metadata(path).map_or(Self::Absent, |found| Self::At(found.dev(), found.ino()))
    }
}

const RECORDING: &str = "recording.webm";

pub struct Native {
    pub system: System,
    pub candidate: Pinned,
    second: Option<Pinned>,
    builds: Vec<Pinned>,
    documents: Vec<(String, Value)>,
    seeded_documents: BTreeMap<String, (u64, Value)>,
    quit_folder: Option<Folder>,
    seeded_at: Option<u128>,
    pub hc: Pinned,
    pub probe_frames: bool,
    pub trace_tools: bool,
    pub audio_requested: bool,
    pub video: bool,
    recorder: Option<Owned>,
    pub audio: Option<Stack>,
    pub voice_engine: Option<PathBuf>,
    pub codex: bool,
    pub codex_model: Option<crate::codex::voyager::Model>,
    pub claude: bool,
    pub claude_version: Option<String>,
    pub claude_default_mode: bool,
    pub claude_model: Option<crate::claude::voyager::Model>,
    pub talk_over: Option<TalkOver>,
    pub installs: Option<InstallLayout>,
    install: Option<install::Install>,
    pub install_path: Option<String>,
    surface: Surface,
    display: Option<Owned>,
    x11: Option<Display>,
    clipboard: Option<Clipboard>,
    compositor: Option<Compositor>,
    requests: Option<Requests>,
    requests_ledgered: usize,
    ledgered: usize,
    viewer: Option<Owned>,
    core: Option<Identity>,
    core_id: Value,
    stopped: Vec<Identity>,
    first: Option<Value>,
    adopted: Vec<(String, Identity)>,
    window: Window,
    launches: u32,
    aim: Arc<Mutex<Aim>>,
}

#[derive(Default)]
struct Aim {
    candidate: Option<Identity>,
    injection: Injection,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum Injection {
    #[default]
    Waiting,
    Fired,
    Withdrawn,
}

impl Native {
    pub fn new(
        system: System,
        candidate: Pinned,
        second: Option<Pinned>,
        hc: Pinned,
        surface: Surface,
    ) -> Self {
        Self {
            system,
            candidate,
            second,
            builds: Vec::new(),
            documents: Vec::new(),
            seeded_documents: BTreeMap::new(),
            quit_folder: None,
            seeded_at: None,
            hc,
            probe_frames: false,
            trace_tools: false,
            audio_requested: false,
            video: false,
            recorder: None,
            audio: None,
            voice_engine: None,
            codex: false,
            codex_model: None,
            claude: false,
            claude_version: None,
            claude_default_mode: false,
            claude_model: None,
            talk_over: None,
            installs: None,
            install: None,
            install_path: None,
            surface,
            display: None,
            x11: None,
            clipboard: None,
            compositor: None,
            requests: None,
            requests_ledgered: 0,
            ledgered: 0,
            viewer: None,
            core: None,
            core_id: Value::Null,
            stopped: Vec::new(),
            first: None,
            adopted: Vec::new(),
            window: 0,
            launches: 0,
            aim: Arc::default(),
        }
    }

    pub fn prepare(&mut self) -> Result<()> {
        if self.audio_requested {
            let stack = Stack::start(&self.system)?;
            stack.canary(&self.system)?;
            self.audio = Some(stack);
        }
        self.system
            .env
            .insert("DISPLAY".into(), sandbox::DISPLAY.into());
        self.display = Some(self.system.spawn(
            Path::new("Xvfb"),
            &[
                sandbox::DISPLAY,
                "-screen",
                "0",
                "3000x2000x24",
                "-dpi",
                "192",
                "-nolisten",
                "tcp",
                "-noreset",
            ],
            &[],
            "display.log",
        )?);
        self.x11 = Some(until("owned Xvfb", || {
            self.display
                .as_ref()
                .context("Missing display")?
                .identity
                .verify()?;
            Ok(Display::connect(sandbox::DISPLAY).ok())
        })?);
        self.system
            .execute("xrdb", &["-merge"], Some("Xft.dpi: 192\n"))?;
        if self.video {
            self.record_video()?;
        }
        self.decorate()?;
        self.arrived()?;
        self.seed_core()?;
        if let Some(layout) = self.installs {
            return self.lay_out_install(layout);
        }
        self.start()?;
        self.bind_core()?;
        self.present()
    }

    fn record_video(&mut self) -> Result<()> {
        let file = self.system.evidence.join(RECORDING);
        let file = file.to_str().context("Invalid recording path")?.to_owned();
        let recorder = self.system.spawn(
            Path::new("ffmpeg"),
            &[
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "x11grab",
                "-framerate",
                "10",
                "-video_size",
                "3000x2000",
                "-i",
                sandbox::DISPLAY,
                "-vf",
                "scale=1500:-2",
                "-c:v",
                "libvpx-vp9",
                "-deadline",
                "realtime",
                "-cpu-used",
                "8",
                "-b:v",
                "1M",
                file.as_str(),
            ],
            &[],
            "recording.log",
        )?;
        self.system
            .record(json!({"event":"recording","display":sandbox::DISPLAY,"file":file,"note":"recording, not evidence"}))?;
        self.recorder = Some(recorder);
        Ok(())
    }

    pub fn seed_documents(&mut self, documents: Vec<(String, Value)>) {
        self.documents = documents;
    }

    fn arrived(&self) -> Result<()> {
        let seeded = profile::load(&self.system.evidence)?;
        if seeded.is_empty() {
            return Ok(());
        }
        let changed = profile::differing(&self.profile(), &seeded)?;
        ensure!(
            changed.is_empty(),
            "The seeded profile files {changed:?} differ before the app starts; the fixture did not arrive"
        );
        Ok(())
    }

    fn seed_core(&mut self) -> Result<()> {
        if self.documents.is_empty() {
            return Ok(());
        }
        ensure!(
            self.launches == 0 && self.viewer.is_none(),
            "The Core document must be seeded before the app launches"
        );
        self.system
            .execute(sandbox::CORE, &["server", "start"], None)?;
        self.bind_core()?;
        for (name, value) in std::mem::take(&mut self.documents) {
            self.system
                .rpc("doc.set", json!({"name":name,"value":value,"version":0}))?;
            let kept = self.core_document(&name)?;
            let kept = kept
                .filter(|(_, found)| *found == value)
                .with_context(|| format!("Core did not keep the seeded document {name}"))?;
            self.seeded_documents.insert(name, (kept.0, value));
        }
        let at = stamp();
        self.seeded_at = Some(at);
        self.system
            .record(json!({"event":"core-seed","at":at,"documents":self.seeded_documents.keys().collect::<Vec<_>>()}))?;
        Ok(())
    }

    pub fn seeded_document(&self, name: &str) -> Result<&(u64, Value)> {
        self.seeded_documents.get(name).with_context(|| {
            format!("The run seeded no Core document {name}; give --core-document {name}=FILE")
        })
    }

    pub fn core_document(&self, name: &str) -> Result<Option<(u64, Value)>> {
        let reply = self.system.rpc("doc.get", json!({"name":name}))?;
        if reply["value"].is_null() {
            return Ok(None);
        }
        let version = reply["version"]
            .as_u64()
            .with_context(|| format!("The Core document {name} has no version"))?;
        Ok(Some((version, reply["value"].clone())))
    }

    pub fn profile_holds(&self, relative: &str, bytes: &[u8]) -> bool {
        fs::read(self.profile_path(relative)).is_ok_and(|found| found == bytes)
    }

    pub fn seeded_intact(&self, relative: &str) -> Result<bool> {
        let seeded = profile::load(&self.system.evidence)?;
        let hash = seeded.get(relative).with_context(|| {
            format!(
                "The profile fixture seeded no {relative}; give the run --profile-fixture with one"
            )
        })?;
        Ok(digest(&self.profile_path(relative)).ok().as_ref() == Some(hash))
    }

    fn bind_core(&mut self) -> Result<()> {
        until("dedicated Core socket", || {
            Ok(self.system.socket().exists().then_some(()))
        })?;
        let core = self.system.rpc("server.status", json!({}))?;
        self.core = Some(Identity::read(pid(&core)?)?);
        self.core_id = core["core"]["id"].clone();
        ensure!(!self.core_id.is_null(), "Missing Core identity");
        self.system.vet_core_delay()?;
        self.identify()
    }

    fn identify(&self) -> Result<()> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Identities<'a> {
            core: &'a Option<Identity>,
            core_id: &'a Value,
            builds: &'a [Pinned],
            stopped_cores: &'a [Identity],
            #[serde(flatten)]
            first: &'a Option<Value>,
        }
        save(
            self.system.evidence.join("identity.json"),
            &Identities {
                core: &self.core,
                core_id: &self.core_id,
                builds: &self.builds,
                stopped_cores: &self.stopped,
                first: &self.first,
            },
        )
    }

    fn identify_first(&mut self, first: &Terminal) -> Result<()> {
        self.first = Some(serde_json::to_value(first)?);
        self.identify()
    }

    pub fn launch(&mut self) -> Result<()> {
        self.start()?;
        if self.core.is_none() {
            self.bind_core()?;
        }
        self.present()
    }

    pub fn launch_unprepared(&mut self) -> Result<()> {
        self.start()?;
        if self.core.is_none() {
            self.bind_core()?;
        }
        Ok(())
    }

    pub fn set_runtime_folder_writable(&self, writable: bool) -> Result<()> {
        let mode = if writable { 0o700 } else { 0o500 };
        self.system.act(
            json!({"input":"runtime-folder-mode","path":sandbox::RUNTIME,"mode":format!("{mode:o}")}),
            || {
                fs::set_permissions(sandbox::RUNTIME, fs::Permissions::from_mode(mode))
                    .context("Changing the mode of the app's runtime folder")
            },
        )
    }

    pub fn window_look(&self) -> Result<Pixels> {
        let x11 = self.x11()?;
        let window = x11.geometry(self.window)?;
        x11.capture(
            self.window,
            Geometry {
                x: 0,
                y: 0,
                ..window
            },
        )
    }

    pub fn look_at(&self, region: Geometry) -> Result<Pixels> {
        self.x11()?.capture(self.window, region)
    }

    pub fn watch<T>(&self, read: impl FnMut(&Self) -> Result<Option<T>>) -> Result<Option<T>> {
        self.watch_within(PATIENCE, read)
    }

    pub fn watch_owed<T>(
        &self,
        owed: Owed,
        read: impl FnMut(&Self) -> Result<Option<T>>,
    ) -> Result<Option<T>> {
        self.watch_within(owed.within(), read)
    }

    fn watch_within<T>(
        &self,
        within: Duration,
        mut read: impl FnMut(&Self) -> Result<Option<T>>,
    ) -> Result<Option<T>> {
        poll(within, GLANCE, true, || read(self))
    }

    pub fn profile_path(&self, relative: &str) -> PathBuf {
        self.profile().join(relative)
    }

    pub fn builds(&self) -> &[Pinned] {
        &self.builds
    }

    pub fn edit_profile_file(&self, relative: &str, bytes: &[u8]) -> Result<()> {
        let target = profile::edit(&self.profile(), relative, bytes)?;
        self.system
            .record(json!({"event":"profile-edit","path":target,"sha256":digest(&target)?}))
    }

    pub fn relaunch_with_second(&mut self) -> Result<()> {
        ensure!(
            self.viewer.is_none(),
            "The first build must quit before the second launches"
        );
        let second = self
            .second
            .take()
            .context("The run was given no --second-binary")?;
        let core = self
            .core
            .clone()
            .context("The relaunch needs the run's Core, which is not running")?;
        core.verify()?;
        let core_id = self.core_id.clone();
        let expected = second.path.clone();
        self.candidate = second;
        self.launch()?;
        ensure!(
            self.candidate.path == expected
                && self.builds.len() >= 2
                && self.builds.last().is_some_and(|last| last.path == expected),
            "The relaunch did not switch to the second build"
        );
        ensure!(
            self.core.as_ref() == Some(&core) && self.core_id == core_id,
            "The relaunch did not reuse the run's Core"
        );
        Ok(())
    }

    fn profile(&self) -> PathBuf {
        self.system.evidence.join("profile")
    }

    pub fn candidate(&self) -> Result<&Identity> {
        self.viewer
            .as_ref()
            .map(|viewer| &viewer.identity)
            .context("Missing viewer")
    }

    pub fn core(&self) -> Result<&Identity> {
        self.core.as_ref().context("Missing Core identity")
    }

    pub fn stop_core(&mut self) -> Result<Identity> {
        ensure!(
            self.viewer.is_none(),
            "Core is stopped only while no viewer runs"
        );
        self.core()?.verify()?;
        self.system.rpc("server.stop", json!({}))?;
        self.core_ended()
    }

    pub fn core_ended(&mut self) -> Result<Identity> {
        let core = self.core.clone().context("Missing Core identity")?;
        until("dedicated Core socket removal", || {
            Ok((!self.system.socket().exists()).then_some(()))
        })?;
        until("stopped Core exit", || {
            Ok(core.verify().is_err().then_some(()))
        })?;
        self.core = None;
        self.core_id = Value::Null;
        self.stopped.push(core.clone());
        self.identify()?;
        Ok(core)
    }

    pub fn live_terminals(&self) -> Result<Vec<String>> {
        let listed = self.system.rpc("terminal.list", json!({"all":true}))?;
        let mut live = listed["terminals"]
            .as_array()
            .context("Core listed no terminals")?
            .iter()
            .filter(|terminal| terminal["state"] == "live")
            .map(|terminal| {
                terminal["address"]
                    .as_str()
                    .map(str::to_owned)
                    .context("A listed terminal has no address")
            })
            .collect::<Result<Vec<_>>>()?;
        live.sort();
        Ok(live)
    }

    fn ready_to_launch(&mut self) -> Result<()> {
        ensure!(
            self.viewer.is_none(),
            "Existing viewer must close before reattachment"
        );
        self.hc.verify()?;
        self.launches += 1;
        let profile = self.profile();
        if let Some(left) = self.quit_folder.take() {
            ensure!(
                Folder::of(&profile) == left,
                "The profile folder changed after the first build exited, while only the verifier acted"
            );
        }
        fs::create_dir_all(&profile)?;
        Ok(())
    }

    fn record_build(&mut self) -> Result<()> {
        self.candidate.verify()?;
        if self
            .builds
            .last()
            .is_none_or(|last| last.path != self.candidate.path)
        {
            self.builds.push(self.candidate.clone());
            self.identify()?;
        }
        Ok(())
    }

    fn launch_env(&self) -> Result<Vec<(String, String)>> {
        let mut env = vec![
            ("RUST_LOG".to_owned(), "debug".to_owned()),
            ("RUST_BACKTRACE".to_owned(), "full".to_owned()),
        ];
        if self.trace_tools {
            env.push(("VOYAGER_TRACE_TOOLS".into(), "1".into()));
        }
        if self.probe_frames {
            let stop = self.system.evidence.join(frames::STOP);
            env.push(("VOYAGER_FRAME_PROFILE".into(), "1".into()));
            env.push((
                "VOYAGER_WORKSPACE_SESSION".into(),
                self.system.session.clone(),
            ));
            env.push((
                "VOYAGER_FRAME_PROFILE_STOP".into(),
                stop.to_str().context("Invalid frame stop path")?.into(),
            ));
        }
        if let Some(folder) = &self.voice_engine {
            env.push((
                "VOYAGER_OMNI_DIR".into(),
                folder.to_string_lossy().into_owned(),
            ));
            env.push((
                "VOYAGER_VOICE_TRACE".into(),
                self.voice_trace().to_string_lossy().into_owned(),
            ));
        }
        if self.codex {
            env.push((
                "PATH".into(),
                format!("{}/bin:/voyager/bin:/usr/bin", crate::codex::PACKAGE),
            ));
        }
        if let Some(talk_over) = self.talk_over {
            env.push((TalkOver::VARIABLE.into(), talk_over.value().into()));
        }
        if let Some(releases) = self.install.as_ref().and_then(install::Install::releases) {
            env.push(("VOYAGER_RELEASES_URL".into(), releases));
        }
        Ok(env)
    }

    fn start(&mut self) -> Result<()> {
        ensure!(
            self.install.is_none(),
            "This run starts the app through its install, with voyager start"
        );
        let program = self.candidate.path.clone();
        self.start_from(&program)
    }

    fn start_from(&mut self, program: &Path) -> Result<()> {
        self.ready_to_launch()?;
        self.record_build()?;
        if self.codex && self.codex_model.is_none() {
            self.codex_model = Some(crate::codex::voyager::Model::begin(
                &self.system.evidence,
                &self.profile(),
            )?);
        }
        if self.claude && self.claude_model.is_none() {
            self.claude_model = Some(crate::claude::voyager::Model::begin(
                &self.system.evidence,
                self.claude_default_mode,
            )?);
        }
        if let (Some(folder), 1) = (&self.voice_engine, self.launches) {
            crate::audio::voice::plant_run_on_clip(&self.system.evidence.join("home"), folder)?;
        }
        let profile = self.profile();
        let inspection = self.inspection();
        let env = self.launch_env()?;
        let pairs: Vec<(&str, &str)> = env
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        let viewer = self.system.spawn(
            program,
            &[
                "--profile",
                profile.to_str().context("Invalid profile path")?,
                "--session",
                &self.system.session,
                "--inspect",
                inspection.to_str().context("Invalid inspection path")?,
            ],
            &pairs,
            "native.log",
        )?;
        self.attach(viewer);
        self.show(Some(inspection), Value::Null)
    }

    fn show(&mut self, inspection: Option<PathBuf>, installed: Value) -> Result<()> {
        let title = self.title();
        self.window = until("unique candidate window", || {
            let viewer = self.viewer.as_ref().context("Missing viewer")?;
            viewer.identity.verify()?;
            let mut windows = self.x11()?.windows(viewer.identity.pid, &title)?;
            ensure!(windows.len() <= 1, "Ambiguous candidate windows");
            Ok(windows.pop())
        })?;
        self.verify()?;
        let mut launch = json!({"viewer":self.viewer.as_ref().map(|v| &v.identity),"window":self.window,"session":self.system.session,"binary":self.candidate.path,"sha256":self.candidate.sha256,"hcSha256":self.hc.sha256,"coreSeededAt":self.seeded_at,"talkOver":self.talk_over,"startedAt":stamp(),"display":self.system.env["DISPLAY"],"geometry":self.x11()?.geometry(self.window)?,"inspection":inspection,"layout":self.surface});
        if !installed.is_null() {
            launch["installed"] = installed;
        }
        save(self.system.evidence.join("launch.json"), &launch)
    }

    fn attach(&mut self, viewer: Owned) {
        self.aim
            .lock()
            .expect("the fault's aim is never held across a panic")
            .candidate = Some(viewer.identity.clone());
        self.viewer = Some(viewer);
    }

    pub fn present(&self) -> Result<()> {
        self.arrange()?;
        let x11 = self.x11()?;
        if self.surface.decorations == Decorations::Client {
            let hints = x11.motif_hints(self.window)?;
            self.system.record(json!({"event":"decorations","window":self.window,"motifHints":hints,"frameExtents":x11.frame_extents(self.window)?}))?;
            ensure_client_hints(hints.as_deref())?;
        }
        self.system
            .act(json!({"input":"focus","window":self.window}), || {
                x11.focus(self.window)
            })
    }

    pub fn voice_trace(&self) -> PathBuf {
        self.system.evidence.join("voice-trace.jsonl")
    }

    pub fn inspection(&self) -> PathBuf {
        self.system
            .evidence
            .join(format!("inspection-{}.json", self.launches))
    }

    fn title(&self) -> String {
        format!("Voyager — {}", self.system.session)
    }

    fn decorate(&mut self) -> Result<()> {
        if self.surface.decorations != Decorations::Client {
            return Ok(());
        }
        let display = self.display_name()?;
        let compositor = &mut self.compositor;
        self.system
            .act(json!({"display":"client-decorations"}), || {
                *compositor = Some(Compositor::start(&display)?);
                Ok(())
            })?;
        self.watch_requests()
    }

    fn display_name(&self) -> Result<String> {
        Ok(self
            .system
            .env
            .get("DISPLAY")
            .context("Missing owned display")?
            .clone())
    }

    fn watch_requests(&mut self) -> Result<()> {
        let requests = Requests::connect(&self.display_name()?)?;
        let confirmed = requests.confirm();
        self.requests = Some(requests);
        confirmed?;
        self.window_requests().map(drop)
    }

    pub fn decorations(&self) -> Decorations {
        self.surface.decorations
    }

    pub fn running(&self) -> bool {
        self.viewer.is_some()
    }

    pub fn window_motif_hints(&self) -> Result<Option<Vec<u32>>> {
        self.x11()?.motif_hints(self.window)
    }

    pub fn decorate_as(&mut self, decorations: Decorations) -> Result<()> {
        ensure!(
            self.viewer.is_none(),
            "The decorations change only while the candidate is closed"
        );
        if self.surface.decorations == decorations {
            return Ok(());
        }
        self.release_requests()?;
        self.surface.decorations = decorations;
        self.decorate()
    }

    pub fn launch_as(&mut self, decorations: Decorations) -> Result<()> {
        if self.running() && self.surface.decorations == decorations {
            return Ok(());
        }
        if self.running() {
            self.close()?;
        }
        self.decorate_as(decorations)?;
        self.launch()
    }

    fn requests_for_window(&mut self) -> Result<Vec<Observed>> {
        let Some(requests) = &self.requests else {
            return Ok(Vec::new());
        };
        let seen = requests.seen();
        for request in seen.iter().skip(self.requests_ledgered) {
            self.system
                .record(json!({"event":"window-request","seen":request}))?;
            self.requests_ledgered += 1;
        }
        Ok(seen
            .into_iter()
            .filter(|seen| seen.request.window() == self.window)
            .collect())
    }

    pub fn window_requests(&mut self) -> Result<Vec<Observed>> {
        Ok(self
            .requests_for_window()?
            .into_iter()
            .filter(|seen| !matches!(seen.request, Request::Activate { .. }))
            .collect())
    }

    pub fn activations(&mut self) -> Result<Vec<Observed>> {
        Ok(self
            .requests_for_window()?
            .into_iter()
            .filter(|seen| matches!(seen.request, Request::Activate { .. }))
            .collect())
    }

    pub fn requests_after(&mut self, seen: usize, count: usize) -> Result<Vec<Observed>> {
        let deadline = Instant::now() + REQUEST_PATIENCE;
        loop {
            let all = self.window_requests()?;
            if all.len() >= seen + count || Instant::now() >= deadline {
                return Ok(all.into_iter().skip(seen).take(count).collect());
            }
            sleep(Duration::from_millis(50));
        }
    }

    pub fn requests_through_quiet(&mut self, seen: usize) -> Result<Vec<Observed>> {
        sleep(REQUEST_QUIET);
        Ok(self.window_requests()?.into_iter().skip(seen).collect())
    }

    fn release_requests(&mut self) -> Result<()> {
        let ledgered = self.window_requests().map(drop);
        let stopped = self.requests.take().map_or(Ok(()), Requests::stop);
        self.compositor = None;
        ledgered.and(stopped)
    }

    fn x11(&self) -> Result<&Display> {
        self.x11.as_ref().context("Missing display connection")
    }

    pub fn verify(&self) -> Result<()> {
        ensure!(!interrupted(), "Verification cancelled");
        self.display
            .as_ref()
            .context("Missing display")?
            .identity
            .verify()?;
        let identity = &self.viewer.as_ref().context("Missing viewer")?.identity;
        identity.verify()?;
        let (owner, title) = self.x11()?.owner(self.window)?;
        ensure!(owner == identity.pid, "Window has a different owner");
        ensure!(title == self.title(), "Window has a different session");
        Ok(())
    }

    fn wait_for<T>(
        &self,
        expected: &str,
        within: Duration,
        mut observe: impl FnMut(&Frame) -> Option<T>,
    ) -> Result<T> {
        let x11 = self.x11()?;
        let path = self.inspection();
        poll(within, Duration::from_millis(10), true, || {
            let window = x11.geometry(self.window)?;
            Ok(inspection::read(&path)?
                .filter(|frame| drawn_for(frame, window))
                .and_then(|frame| observe(&frame)))
        })?
        .ok_or_else(|| Unseen(expected.into()).into())
    }

    pub fn screen_status(&self, expected: &str, wanted: impl Fn(&str) -> bool) -> Result<String> {
        self.drawn_label(&Target::STATUS, expected, wanted)
    }

    pub fn drawn_label(
        &self,
        target: &Target,
        expected: &str,
        wanted: impl Fn(&str) -> bool,
    ) -> Result<String> {
        self.drawn_label_within(target, PATIENCE, expected, wanted)
    }

    pub fn drawn_label_past(
        &self,
        target: &Target,
        owed: Owed,
        expected: &str,
        wanted: impl Fn(&str) -> bool,
    ) -> Result<String> {
        self.drawn_label_within(target, owed.within() + PATIENCE, expected, wanted)
    }

    fn drawn_label_within(
        &self,
        target: &Target,
        within: Duration,
        expected: &str,
        wanted: impl Fn(&str) -> bool,
    ) -> Result<String> {
        self.wait_for(expected, within, |frame| {
            target
                .find(frame)
                .and_then(|element| element.label.as_deref())
                .filter(|label| wanted(label))
                .map(str::to_owned)
        })
    }

    pub fn probe_at_frame(
        &self,
        within: Owed,
        mut check: impl FnMut(&Frame) -> bool,
        after: Owed,
        probe: &str,
    ) -> Result<Option<Duration>> {
        let x11 = self.x11()?;
        let path = self.inspection();
        let found = poll(within.within(), FRAME_POLL, true, || {
            let window = x11.geometry(self.window)?;
            Ok(inspection::read(&path)?
                .filter(|frame| drawn_for(frame, window))
                .filter(|frame| check(frame))
                .map(|_| Instant::now()))
        })?;
        let Some(seen) = found else {
            return Ok(None);
        };
        let sent = self.type_by(probe, seen + after.within())?;
        Ok(Some(sent.duration_since(seen)))
    }

    pub fn drawn_labels(&self, target: &Target, during: Owed) -> Result<Vec<String>> {
        let mut seen: Vec<String> = Vec::new();
        for (_, label) in self.drawn_trace(Stopwatch::start(), during, |frame| {
            target.find(frame).and_then(|element| element.label.clone())
        })? {
            if let Some(label) = label
                && seen.last() != Some(&label)
            {
                seen.push(label);
            }
        }
        Ok(seen)
    }

    pub fn drawn_trace<T: PartialEq>(
        &self,
        since: Stopwatch,
        during: Owed,
        mut read: impl FnMut(&Frame) -> T,
    ) -> Result<Vec<(Elapsed, T)>> {
        let x11 = self.x11()?;
        let path = self.inspection();
        let mut seen: Vec<(Elapsed, T)> = Vec::new();
        poll(during.within(), Duration::from_millis(10), true, || {
            let window = x11.geometry(self.window)?;
            if let Some(value) = inspection::read(&path)?
                .filter(|frame| drawn_for(frame, window))
                .map(|frame| read(&frame))
                && seen.last().is_none_or(|(_, last)| *last != value)
            {
                seen.push((since.lap(), value));
            }
            Ok(None::<()>)
        })?;
        Ok(seen)
    }

    pub fn with_core_paused<T>(&self, during: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        let core = self.core()?;
        core.verify()?;
        let pid = rustix::process::Pid::from_raw(core.pid as i32).context("Core has no pid")?;
        rustix::process::kill_process(pid, rustix::process::Signal::STOP)?;
        let done = self
            .system
            .record(json!({"event":"Core-paused","pid":core.pid}))
            .and_then(|()| during(self));
        rustix::process::kill_process(pid, rustix::process::Signal::CONT)?;
        self.system
            .record(json!({"event":"Core-resumed","pid":core.pid}))?;
        done
    }

    fn arrange(&self) -> Result<()> {
        let x11 = self.x11()?;
        let current = x11.geometry(self.window)?;
        if (current.x, current.y) != (0, 0) {
            self.system.act(
                json!({"input":"place","window":self.window,"at":[0,0]}),
                || x11.place(self.window, 0, 0),
            )?;
        }
        if let Some((width, height)) = self.surface.window
            && (current.width, current.height) != (width, height)
        {
            self.system.act(
                json!({"input":"resize","window":self.window,"size":[width,height]}),
                || x11.resize(self.window, width, height),
            )?;
        }
        let unreadable = self
            .seeded_documents
            .get(DOCUMENT)
            .is_some_and(|(_, value)| !matches!(read(value.clone()), Reading::Open { .. }));
        if unreadable || self.install.is_some() {
            return Ok(());
        }
        let open = |frame: &Frame| {
            frame
                .elements
                .iter()
                .any(|element| element.role == Role::VoyageName)
        };
        let toggle = Target::SIDEBAR_TOGGLE;
        let drawn = self.observe("the prepared workspace", |seen| {
            seen.shows(&toggle).then(|| open(seen.frame))
        })?;
        if let Some(sidebar) = self.surface.sidebar
            && drawn != (sidebar == Sidebar::Open)
        {
            self.click(&toggle)?;
            self.observe(&format!("the sidebar {sidebar}"), |seen| {
                (open(seen.frame) == (sidebar == Sidebar::Open)).then_some(())
            })?;
        }
        Ok(())
    }

    pub fn observe<T: PartialEq>(
        &self,
        expected: &str,
        check: impl FnMut(&Seen) -> Option<T>,
    ) -> Result<T> {
        self.settle(expected, check, |_| true)
    }

    pub fn observe_unprepared<T: PartialEq>(
        &self,
        expected: &str,
        mut read: impl FnMut(&Seen) -> Option<T>,
    ) -> Result<T> {
        let held = settle(
            PATIENCE,
            GLANCE,
            || {
                let window = self.x11()?.geometry(self.window)?;
                let frame =
                    inspection::read(&self.inspection())?.filter(|frame| drawn_for(frame, window));
                let saved = self.document()?;
                Ok(match (frame.as_ref(), saved.as_ref()) {
                    (Some(frame), Some((version, document))) => read(&Seen {
                        document,
                        version: *version,
                        frame,
                    }),
                    _ => None,
                })
            },
            |_| true,
        )?;
        held.ok_or_else(|| Unseen(expected.to_owned()).into())
    }

    pub fn settle<T: PartialEq>(
        &self,
        expected: &str,
        mut read: impl FnMut(&Seen) -> Option<T>,
        wanted: impl Fn(&T) -> bool,
    ) -> Result<T> {
        let mut preparing = false;
        let held = settle(
            PATIENCE,
            GLANCE,
            || {
                let seen = self.look(&mut read)?;
                preparing = matches!(seen, Glance::Preparing);
                Ok(seen.ready())
            },
            wanted,
        )?;
        held.ok_or_else(|| {
            let prepared = if preparing {
                " with the workspace prepared"
            } else {
                ""
            };
            Unseen(format!("{expected}{prepared}")).into()
        })
    }

    fn look<T>(&self, read: impl FnOnce(&Seen) -> Option<T>) -> Result<Glance<T>> {
        let window = self.x11()?.geometry(self.window)?;
        let frame = inspection::read(&self.inspection())?.filter(|frame| drawn_for(frame, window));
        let saved = self.document()?;
        Ok(glance(frame.as_ref(), saved.as_ref(), read))
    }

    pub fn picture(&self) -> Result<u64> {
        inspection::read(&self.inspection())?
            .map(|frame| frame.sequence)
            .context("The app has drawn no picture")
    }

    pub fn document(&self) -> Result<Option<(u64, Layout)>> {
        let reply = self.system.watch("doc.get", json!({"name":DOCUMENT}))?;
        if reply["value"].is_null() {
            return Ok(None);
        }
        let layout = match read(reply["value"].clone()) {
            Reading::Open { layout, .. } => *layout,
            Reading::Newer { .. } => return Ok(None),
            Reading::Unreadable { .. }
                if self
                    .seeded_documents
                    .get(DOCUMENT)
                    .is_some_and(|(_, seeded)| *seeded == reply["value"]) =>
            {
                return Ok(None);
            }
            Reading::Unreadable { message } => {
                bail!(
                    "The layout document is not the contract Layout this verifier was built with: {message}"
                )
            }
        };
        let version = reply["version"]
            .as_u64()
            .context("The layout document has no version")?;
        Ok(Some((version, layout)))
    }

    pub fn keep(&self, name: &str, look: &Pixels) -> Result<()> {
        let path = self.system.evidence.join(format!("{name}-{}.png", stamp()));
        look.image()?.save(&path)?;
        self.system.record(
            json!({"event":"capture","path":path,"sha256":digest(&path)?,"region":look.region}),
        )
    }

    pub fn keep_window(&self, name: &str) -> Result<()> {
        if self.viewer.is_none() && self.display.is_some() {
            return self
                .system
                .record(json!({"event":"unkept","capture":name,"reason":"no candidate window"}));
        }
        let x11 = self.x11()?;
        let window = x11.geometry(self.window)?;
        let whole = Geometry {
            x: 0,
            y: 0,
            ..window
        };
        self.keep(name, &x11.capture(self.window, whole)?)
    }

    pub fn adopt(&mut self, name: String, identity: Identity) {
        self.adopted.push((name, identity));
    }

    pub fn close(&mut self) -> Result<()> {
        self.press(Key::Char('q').ctrl())?;
        self.await_exit()
    }

    pub fn close_window(&mut self) -> Result<()> {
        let x11 = self.x11()?;
        let window = self.window;
        self.system
            .act(json!({"input":"close-window","window":window}), || {
                x11.request_close(window)
            })?;
        self.await_exit()
    }

    pub fn await_exit(&mut self) -> Result<()> {
        let viewer = self.viewer.as_mut().context("Missing viewer")?;
        let status = until("owned viewer exit", || Ok(viewer.child.try_wait()?))?;
        self.viewer = None;
        self.quit_folder = Some(Folder::of(&self.profile()));
        if !status.success() {
            return Err(Defect(format!(
                "the candidate did not quit cleanly: {}",
                describe(status)
            ))
            .into());
        }
        Ok(())
    }

    pub fn halted(&self) -> bool {
        self.viewer.as_ref().is_some_and(|viewer| {
            matches!(process_state(viewer.identity.pid), None | Some('T' | 'Z'))
        })
    }

    pub fn diagnose(&mut self, error: &anyhow::Error) -> Cause {
        let unseen = error.downcast_ref::<Unseen>().is_some();
        let timed_out = unseen || error.downcast_ref::<TimedOut>().is_some();
        let defect = error.downcast_ref::<Defect>();
        let attempts = if timed_out || defect.is_some() {
            1
        } else {
            EXIT_GRACE_POLLS
        };
        for attempt in 0..attempts {
            if let Some(viewer) = self.viewer.as_mut()
                && let Some(status) = exited(viewer)
            {
                return Cause::Down(format!("candidate exited unexpectedly: {status}"));
            }
            if attempt + 1 < attempts {
                sleep(Duration::from_millis(100));
            }
        }
        if let Some(display) = self.display.as_mut()
            && let Some(status) = exited(display)
        {
            return Cause::Fixture(format!("owned display exited: {status}"));
        }
        if let Some(stack) = self.audio.as_mut()
            && let Err(error) = stack.alive()
        {
            return Cause::Fixture(format!("{error:#}"));
        }
        if let Some(Defect(detail)) = defect {
            return Cause::Product(detail.clone());
        }
        if let Some(viewer) = &self.viewer
            && process_state(viewer.identity.pid) == Some('T')
        {
            return Cause::Down("candidate is stopped and cannot respond".into());
        }
        if let Some(core) = &self.core
            && core.verify().is_err()
        {
            return Cause::Down("Core exited while the candidate was running".into());
        }
        if timed_out {
            let answers = self
                .system
                .env
                .get("DISPLAY")
                .is_some_and(|display| Display::answers(display));
            return match (answers, unseen) {
                (true, true) => Cause::Product(format!("{error:#}")),
                (true, false) => Cause::Down(format!("candidate stopped responding: {error:#}")),
                (false, _) => Cause::Fixture(format!("owned display is unresponsive: {error:#}")),
            };
        }
        Cause::Fixture(format!("{error:#}"))
    }

    pub fn processes(&mut self) -> Value {
        let mut report = serde_json::Map::new();
        let mut owned = |name: &str, process: Option<&mut Owned>| {
            if let Some(process) = process {
                let state = match exited(process) {
                    Some(status) => json!({"exited":status}),
                    None => {
                        json!({"running":process_state(process.identity.pid).map(String::from)})
                    }
                };
                report.insert(
                    name.into(),
                    json!({"identity":process.identity,"state":state}),
                );
            }
        };
        owned("candidate", self.viewer.as_mut());
        owned("display", self.display.as_mut());
        let core = self.core.iter().map(|identity| ("core", identity));
        let adopted = self
            .adopted
            .iter()
            .map(|(name, identity)| (name.as_str(), identity));
        for (name, identity) in core.chain(adopted) {
            report.insert(
                name.into(),
                json!({"identity":identity,"alive":identity.verify().is_ok(),"state":process_state(identity.pid).map(String::from)}),
            );
        }
        Value::Object(report)
    }

    pub fn inject(&self, fault: &Fault) {
        let (delay, signal) = (fault.after, fault.signal());
        let aim = self.aim.clone();
        std::thread::spawn(move || {
            sleep(Duration::from_secs(delay));
            loop {
                {
                    let mut aim = aim
                        .lock()
                        .expect("the fault's aim is never held across a panic");
                    if aim.injection == Injection::Withdrawn {
                        return;
                    }
                    if let Some(identity) = &aim.candidate
                        && identity.verify().is_ok()
                        && let Some(pid) = rustix::process::Pid::from_raw(identity.pid as i32)
                        && rustix::process::kill_process(pid, signal).is_ok()
                    {
                        aim.injection = Injection::Fired;
                        return;
                    }
                }
                sleep(FAULT_RETRY);
            }
        });
    }

    pub fn withdraw_fault(&self) -> bool {
        let mut aim = self
            .aim
            .lock()
            .expect("the fault's aim is never held across a panic");
        if aim.injection == Injection::Waiting {
            aim.injection = Injection::Withdrawn;
        }
        aim.injection == Injection::Fired
    }

    pub fn frame_summary(&self) -> Result<Value> {
        let evidence = &self.system.evidence;
        fs::write(evidence.join(frames::STOP), b"")?;
        let record = evidence.join(frames::RECORD);
        let mut text = String::new();
        for _ in 0..25 {
            text = fs::read_to_string(&record).unwrap_or_default();
            if frames::ended(&text) {
                break;
            }
            sleep(Duration::from_millis(80));
        }
        frames::summarize(&text)
    }

    pub fn cleanup(&mut self, candidate_faulted: bool) -> Vec<String> {
        let mut errors = Vec::new();
        if let Err(error) = self.release_clipboard() {
            errors.push(format!("clipboard: {error:#}"));
        }
        if let Some(mut viewer) = self.viewer.take() {
            let stopped = if candidate_faulted {
                viewer.abandon().map(|()| Stopped::Exited { signals: 0 })
            } else {
                viewer.stop()
            };
            errors.extend(self.retired("viewer", stopped));
        }
        if let Err(error) = self.release_requests() {
            errors.push(format!("window requests: {error:#}"));
        }
        if let Some(mut stack) = self.audio.take() {
            errors.extend(stack.stop());
        }
        if self.system.socket().exists() {
            let stopped = (|| -> Result<()> {
                if self.core.is_none() {
                    self.core = Some(Identity::read(pid(&self
                        .system
                        .rpc("server.status", json!({}))?)?)?);
                }
                self.core
                    .as_ref()
                    .context("Missing Core identity")?
                    .verify()?;
                self.system.rpc("server.stop", json!({}))?;
                until_cleanup("dedicated Core exit", || {
                    Ok((!self.system.socket().exists()).then_some(()))
                })?;
                Ok(())
            })();
            if let Err(error) = stopped {
                errors.push(format!("Core: {error:#}"));
            }
        }
        let adopted = self.adopted.iter().map(|(_, identity)| identity);
        for identity in self.core.iter().chain(adopted) {
            if let Err(error) = until_cleanup("owned program exit", || {
                Ok((!Path::new(&format!("/proc/{}", identity.pid)).exists()).then_some(()))
            }) {
                errors.push(format!("process {}: {error:#}", identity.pid));
            }
        }
        if let Some(mut recorder) = self.recorder.take() {
            let stopped = recorder.stop();
            errors.extend(self.retired("recorder", stopped));
        }
        if let Some(mut display) = self.display.take() {
            let stopped = display.stop();
            errors.extend(self.retired("display", stopped));
        }
        self.x11 = None;
        if let Some(number) = self
            .system
            .env
            .get("DISPLAY")
            .and_then(|display| display.strip_prefix(':'))
        {
            for path in [
                format!("/tmp/.X{number}-lock"),
                format!("/tmp/.X11-unix/X{number}"),
            ] {
                if Path::new(&path).exists() {
                    errors.push(format!("Display residue remains: {path}"));
                }
            }
        }
        errors
    }
}

impl Native {
    fn retired(&self, process: &str, stopped: Result<Stopped>) -> Option<String> {
        let (event, error) = match stopped {
            Err(error) => return Some(format!("{process}: {error:#}")),
            Ok(Stopped::Exited { signals: 0 | 1 }) => return None,
            Ok(Stopped::Exited { signals }) => (
                json!({"event":"repeated-stop","process":process,"signals":signals}),
                None,
            ),
            Ok(Stopped::Killed { signals, stuck }) => (
                json!({"event":"forced-stop","process":process,"signals":signals,"stuck":stuck}),
                Some(format!(
                    "{process}: Owned child required forced termination after {signals} SIGTERM signals ({stuck})"
                )),
            ),
        };
        let recorded = self.system.record(event);
        error.or(recorded.err().map(|error| format!("{process}: {error:#}")))
    }
}

const CLIENT_HINTS: [u32; 5] = [2, 0, 0, 0, 0];

fn ensure_client_hints(hints: Option<&[u32]>) -> Result<()> {
    ensure!(
        hints == Some(&CLIENT_HINTS),
        "The app asks for client decorations, but under the verifier's compositor its window carries the hints {hints:?} and not {CLIENT_HINTS:?}; the verifier's compositor did not take effect"
    );
    Ok(())
}

pub enum Cause {
    Product(String),
    Down(String),
    Fixture(String),
}

#[derive(Debug)]
pub struct Defect(pub String);

impl fmt::Display for Defect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Defect {}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub enum Action {
    Kill,
    Stop,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct Fault {
    pub action: Action,
    pub after: u64,
}

impl Fault {
    pub fn parse(text: &str) -> Result<Self> {
        let (action, seconds) = text.split_once(':').context("Fault is ACTION:SECONDS")?;
        Ok(Self {
            action: match action {
                "kill" => Action::Kill,
                "stop" => Action::Stop,
                _ => anyhow::bail!("Fault action is kill or stop"),
            },
            after: seconds.parse().context("Fault seconds")?,
        })
    }

    fn signal(&self) -> rustix::process::Signal {
        match self.action {
            Action::Kill => rustix::process::Signal::KILL,
            Action::Stop => rustix::process::Signal::STOP,
        }
    }
}

const EXIT_GRACE_POLLS: usize = 10;
const FAULT_RETRY: Duration = Duration::from_millis(10);

fn exited(process: &mut Owned) -> Option<String> {
    if let Ok(Some(status)) = process.child.try_wait() {
        return Some(describe(status));
    }
    match process_state(process.identity.pid) {
        Some('Z') | None => process.child.wait().ok().map(describe),
        _ => None,
    }
}

fn describe(status: std::process::ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("exit code {code}"),
        (None, Some(signal)) => format!("signal {signal}"),
        _ => status.to_string(),
    }
}

fn process_state(pid: u32) -> Option<char> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit_once(')')?.1.trim().chars().next()
}

pub fn pid(value: &Value) -> Result<u32> {
    u32::try_from(value["pid"].as_u64().context("Missing process PID")?).context("Invalid PID")
}

pub fn state(path: &Path) -> Result<Value> {
    serde_json::from_slice(&fs::read(path)?).context("Invalid probe state")
}

pub fn quote(value: &Path) -> Result<String> {
    Ok(format!(
        "'{}'",
        value
            .to_str()
            .context("Non-UTF8 shell path")?
            .replace('\'', "'\\''")
    ))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::scratch::Scratch;
    use std::collections::BTreeMap;
    use std::ops::{Deref, DerefMut};

    pub(crate) struct TestNative {
        native: Native,
        _scratch: Scratch,
    }

    impl Deref for TestNative {
        type Target = Native;

        fn deref(&self) -> &Native {
            &self.native
        }
    }

    impl DerefMut for TestNative {
        fn deref_mut(&mut self) -> &mut Native {
            &mut self.native
        }
    }

    pub(crate) fn native() -> Result<TestNative> {
        let scratch = Scratch::new("diagnose")?;
        let system = System::with_env(
            scratch.path().to_owned(),
            "voyager-verify-test".into(),
            BTreeMap::new(),
        );
        let sleep = fs::canonicalize("/bin/sleep")?;
        let pinned = Pinned::check(&sleep, &digest(&sleep)?)?;
        Ok(TestNative {
            native: Native::new(system, pinned.clone(), None, pinned, Surface::default()),
            _scratch: scratch,
        })
    }

    pub(crate) fn stopped() -> Result<TestNative> {
        let mut native = native()?;
        let viewer = native.system.spawn(
            Path::new("/usr/bin/tail"),
            &["-f", "/dev/null"],
            &[],
            "viewer.log",
        )?;
        let pid = rustix::process::Pid::from_raw(i32::try_from(viewer.identity.pid)?)
            .context("Invalid viewer PID")?;
        native.viewer = Some(viewer);
        ensure!(!native.halted(), "A running candidate counts as halted");
        rustix::process::kill_process(pid, rustix::process::Signal::STOP)?;
        until("a stopped candidate", || Ok(native.halted().then_some(())))?;
        Ok(native)
    }

    fn with_core() -> Result<(TestNative, Owned)> {
        let mut native = native()?;
        let core = native.system.spawn(
            Path::new("/usr/bin/tail"),
            &["-f", "/dev/null"],
            &[],
            "core.log",
        )?;
        native.core = Some(core.identity.clone());
        Ok((native, core))
    }

    fn runs(pid: u32) -> Result<()> {
        until("a running Core", || {
            Ok(matches!(process_state(pid), Some(state) if state != 'T').then_some(()))
        })
    }

    #[test]
    fn core_is_stopped_inside_a_pause_and_runs_again_after_it() -> Result<()> {
        let (native, core) = with_core()?;
        let pid = core.identity.pid;
        native.with_core_paused(|_| {
            until("a stopped Core", || {
                Ok((process_state(pid) == Some('T')).then_some(()))
            })
        })?;
        runs(pid)?;
        let actions = fs::read_to_string(native.system.evidence.join("actions.jsonl"))?;
        ensure!(
            actions.contains("Core-paused") && actions.contains("Core-resumed"),
            "The pause was not recorded: {actions}"
        );
        Ok(())
    }

    #[test]
    fn core_runs_again_when_the_paused_step_fails() -> Result<()> {
        let (native, core) = with_core()?;
        let failed: Result<()> = native.with_core_paused(|_| anyhow::bail!("the step failed"));
        ensure!(
            failed.is_err_and(|error| error.to_string() == "the step failed"),
            "The step's own error was not returned"
        );
        runs(core.identity.pid)
    }

    #[test]
    fn a_window_is_not_kept_while_no_candidate_runs() -> Result<()> {
        let mut native = native()?;
        native.display = Some(native.system.spawn(
            Path::new("/usr/bin/tail"),
            &["-f", "/dev/null"],
            &[],
            "display.log",
        )?);
        native.keep_window("case-closed")?;
        let actions = fs::read_to_string(native.system.evidence.join("actions.jsonl"))?;
        ensure!(
            actions.contains(r#""capture":"case-closed""#)
                && actions.contains("no candidate window"),
            "A closed candidate's capture was not recorded as unkept: {actions}"
        );
        Ok(())
    }

    #[test]
    fn a_killed_candidate_is_a_product_failure() -> Result<()> {
        let mut native = native()?;
        let mut viewer = native.system.spawn(
            Path::new("/usr/bin/tail"),
            &["-f", "/dev/null"],
            &[],
            "viewer.log",
        )?;
        viewer.child.kill()?;
        viewer.child.wait()?;
        native.viewer = Some(viewer);
        let cause = native.diagnose(&anyhow::anyhow!("window vanished"));
        ensure!(
            matches!(&cause, Cause::Down(detail) if detail.contains("signal 9")),
            "A killed candidate was not blamed on the product"
        );
        Ok(())
    }

    #[test]
    fn a_fault_goes_to_the_candidate_that_runs_when_it_fires() -> Result<()> {
        let mut native = native()?;
        let idle = |native: &Native| {
            native.system.spawn(
                Path::new("/usr/bin/tail"),
                &["-f", "/dev/null"],
                &[],
                "viewer.log",
            )
        };
        let first = idle(&native)?;
        native.attach(first);
        native
            .viewer
            .take()
            .context("the first candidate")?
            .abandon()?;
        native.inject(&Fault {
            action: Action::Kill,
            after: 0,
        });
        let relaunched = idle(&native)?;
        native.attach(relaunched);
        let relaunched = native.viewer.as_mut().context("the relaunched candidate")?;
        let ended = until("the relaunched candidate's end", || Ok(exited(relaunched)))?;
        ensure!(
            ended == "signal 9",
            "The fault did not kill the candidate that was running: {ended}"
        );
        ensure!(
            native.withdraw_fault(),
            "A fault that killed the candidate does not count as fired"
        );
        Ok(())
    }

    #[test]
    fn a_withdrawn_fault_never_fires() -> Result<()> {
        let mut native = native()?;
        native.inject(&Fault {
            action: Action::Kill,
            after: 0,
        });
        ensure!(
            !native.withdraw_fault(),
            "A fault fired although no candidate was running"
        );
        let later = native.system.spawn(
            Path::new("/usr/bin/tail"),
            &["-f", "/dev/null"],
            &[],
            "viewer.log",
        )?;
        native.attach(later);
        let later = native.viewer.as_mut().context("the later candidate")?;
        let ended = poll(crate::system::QUIET * 2, FAULT_RETRY, false, || {
            Ok(exited(later))
        })?;
        ensure!(
            ended.is_none(),
            "A withdrawn fault reached a later candidate: {ended:?}"
        );
        ensure!(
            !native.withdraw_fault(),
            "A withdrawn fault counts as fired"
        );
        Ok(())
    }

    fn ledger(native: &Native) -> Result<Vec<Value>> {
        let text = fs::read_to_string(native.system.evidence.join("actions.jsonl"))?;
        Ok(text
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<_, _>>()?)
    }

    #[test]
    fn a_stop_that_needed_more_than_one_signal_is_recorded() -> Result<()> {
        let native = native()?;
        ensure!(
            native
                .retired("display", Ok(Stopped::Exited { signals: 1 }))
                .is_none()
                && !native.system.evidence.join("actions.jsonl").exists(),
            "A stop on the first signal was recorded or failed the cleanup"
        );
        ensure!(
            native
                .retired("display", Ok(Stopped::Exited { signals: 2 }))
                .is_none(),
            "A stop on the second signal failed the cleanup"
        );
        let stuck = "state S, waiting in ep_poll, system call 232";
        let killed = Stopped::Killed {
            signals: 12,
            stuck: stuck.into(),
        };
        let forced = native
            .retired("display", Ok(killed))
            .context("A forced stop left the cleanup clean")?;
        ensure!(
            forced
                == format!(
                    "display: Owned child required forced termination after 12 SIGTERM signals ({stuck})"
                ),
            "A forced stop is reported as: {forced}"
        );
        assert_eq!(
            ledger(&native)?,
            [
                json!({"event":"repeated-stop","process":"display","signals":2}),
                json!({"event":"forced-stop","process":"display","signals":12,"stuck":stuck}),
            ]
        );
        Ok(())
    }

    #[test]
    fn cleanup_stops_a_display_that_lost_its_first_signal() -> Result<()> {
        let display = Scratch::new("display")?;
        let mut native = native()?;
        native.display = Some(crate::system::tests::deaf(&display, "trap - TERM")?);
        let errors = native.cleanup(false);
        ensure!(errors.is_empty(), "The cleanup failed: {errors:?}");
        assert_eq!(
            ledger(&native)?,
            [json!({"event":"repeated-stop","process":"display","signals":2})]
        );
        Ok(())
    }

    #[test]
    fn a_missing_host_tool_is_a_fixture_fault() -> Result<()> {
        let mut native = native()?;
        let error = native
            .system
            .execute("voyager-missing-tool", &[], None)
            .expect_err("A missing tool ran");
        ensure!(
            matches!(native.diagnose(&error), Cause::Fixture(_)),
            "A missing tool was blamed on the product"
        );
        Ok(())
    }

    fn frame(prepared: bool) -> Result<Frame> {
        Ok(serde_json::from_value(json!({
            "sequence": 1,
            "window": {"width": 725.0, "height": 470.0, "scale": 2.0},
            "dock": {"kind": "workspace"},
            "prepared": prepared,
            "elements": [],
            "ambiguous": []
        }))?)
    }

    #[test]
    fn a_control_drawn_twice_is_a_product_failure() -> Result<()> {
        let mut native = native()?;
        let mut twice = frame(true)?;
        let toggle: voyager_contract::inspection::Element = serde_json::from_value(json!({
            "role": "sidebar-toggle",
            "key": "",
            "bounds": {"x": 1.0, "y": 1.0, "width": 10.0, "height": 10.0}
        }))?;
        twice.ambiguous = vec![toggle.clone(), toggle];
        let error = input::single(&Target::SIDEBAR_TOGGLE, &twice)
            .expect_err("A control drawn twice had a single place to aim at");
        ensure!(
            matches!(native.diagnose(&error), Cause::Product(detail) if detail.contains("more than once")),
            "A control drawn twice was blamed on the fixture"
        );
        ensure!(
            input::single(&Target::SIDEBAR_TOGGLE, &frame(true)?).is_ok(),
            "A frame without the control counted as drawing it twice"
        );
        Ok(())
    }

    #[test]
    fn an_outcome_seen_while_the_workspace_prepares_does_not_count() -> Result<()> {
        let (preparing, prepared) = (frame(false)?, frame(true)?);
        let layout: Layout = serde_json::from_value(json!({
            "voyages": [],
            "vessels": [],
            "selectedVoyage": null,
            "selectedFleet": null,
            "context": {"kind": "workspace"},
            "nextId": "1"
        }))?;
        let document = (3, layout);
        let seen = |frame: Option<&Frame>, saved: Option<&(u64, Layout)>, outcome: Option<u8>| {
            glance(frame, saved, |seen| outcome.filter(|_| seen.version == 3))
        };
        ensure!(
            matches!(
                seen(Some(&preparing), Some(&document), Some(7)),
                Glance::Preparing
            ),
            "An outcome counted while the canvas reported a pending workspace request"
        );
        ensure!(
            matches!(
                seen(Some(&prepared), Some(&document), Some(7)),
                Glance::Ready(7)
            ),
            "An outcome in a prepared workspace did not count"
        );
        ensure!(
            matches!(seen(Some(&prepared), Some(&document), None), Glance::Absent),
            "A missing outcome counted"
        );
        ensure!(
            matches!(seen(None, Some(&document), Some(7)), Glance::Absent)
                && matches!(seen(Some(&prepared), None, Some(7)), Glance::Absent),
            "An outcome counted without a frame or without a document"
        );
        ensure!(
            seen(Some(&prepared), Some(&document), Some(7)).ready() == Some(7)
                && seen(Some(&preparing), Some(&document), Some(7))
                    .ready()
                    .is_none()
                && seen(Some(&prepared), Some(&document), None)
                    .ready()
                    .is_none(),
            "Only an outcome in a prepared workspace is a value that can hold"
        );
        Ok(())
    }

    #[test]
    fn a_defect_the_driver_saw_is_a_product_failure() -> Result<()> {
        let mut native = native()?;
        let error = anyhow::Error::from(Defect("the candidate did not quit cleanly".into()));
        ensure!(
            matches!(native.diagnose(&error), Cause::Product(detail) if detail.contains("quit cleanly")),
            "A defect that the driver observed was blamed on the fixture"
        );
        Ok(())
    }

    #[test]
    fn a_host_tool_that_hangs_is_a_fixture_fault() -> Result<()> {
        let mut native = native()?;
        let error = native
            .system
            .execute("timeout", &["0.1s", "sleep", "5"], None)
            .expect_err("A tool that ran out of time succeeded");
        ensure!(
            error.downcast_ref::<TimedOut>().is_none(),
            "A hung host tool reads as a candidate that stopped responding"
        );
        ensure!(
            matches!(native.diagnose(&error), Cause::Fixture(detail) if detail.contains("timeout")),
            "A hung host tool was blamed on the product"
        );
        Ok(())
    }

    #[test]
    fn a_journey_fixes_its_sidebar_and_refuses_the_other_one() -> Result<()> {
        let unset = Surface::parse(None, None, None)?;
        ensure!(
            unset.fitting(None, None)?.sidebar.is_none(),
            "A sidebar was chosen without a requirement"
        );
        ensure!(
            unset.fitting(Some(Sidebar::Open), None)?.sidebar == Some(Sidebar::Open),
            "The required sidebar was not applied"
        );
        let collapsed = Surface::parse(Some("1180x820"), Some("collapsed"), None)?;
        ensure!(
            collapsed.fitting(Some(Sidebar::Collapsed), None).is_ok(),
            "A matching sidebar was refused"
        );
        let refusal = collapsed
            .fitting(Some(Sidebar::Open), None)
            .expect_err("A contradicting sidebar was accepted");
        ensure!(
            refusal.to_string() == "The journey needs the sidebar open",
            "The refusal does not name the required sidebar: {refusal}"
        );
        Ok(())
    }

    #[test]
    fn a_journey_refuses_a_window_smaller_than_it_needs() -> Result<()> {
        let least = Some((1180, 1000));
        let short = Surface::parse(Some("1180x820"), None, None)?;
        let refusal = short
            .fitting(None, least)
            .expect_err("A window that is too short was accepted");
        ensure!(
            refusal.to_string() == "The journey needs a window of at least 1180x1000",
            "The refusal does not name the smallest window: {refusal}"
        );
        ensure!(
            Surface::parse(Some("1000x1200"), None, None)?
                .fitting(None, least)
                .is_err(),
            "A window that is too narrow was accepted"
        );
        for fits in [None, Some("1180x1000"), Some("2000x1300")] {
            ensure!(
                Surface::parse(fits, None, None)?
                    .fitting(None, least)
                    .is_ok(),
                "A window that fits was refused: {fits:?}"
            );
        }
        ensure!(
            short.fitting(None, None).is_ok(),
            "A journey without a smallest window refused one"
        );
        Ok(())
    }

    #[test]
    fn an_element_that_never_appears_on_a_dead_display_is_a_fixture_fault() -> Result<()> {
        let mut native = native()?;
        let error = anyhow::Error::from(Unseen("\"avatar\" \"\"".into()));
        ensure!(
            matches!(native.diagnose(&error), Cause::Fixture(_)),
            "A dead display was blamed on the product"
        );
        Ok(())
    }

    #[test]
    fn a_timeout_on_an_unresponsive_display_is_a_fixture_fault() -> Result<()> {
        let mut native = native()?;
        let error = anyhow::Error::from(TimedOut("anything".into()));
        ensure!(
            matches!(native.diagnose(&error), Cause::Fixture(_)),
            "A dead display was blamed on the product"
        );
        Ok(())
    }

    #[test]
    fn client_hints_pass_only_for_the_client_decorated_record() {
        assert!(ensure_client_hints(Some(&[2, 0, 0, 0, 0])).is_ok());
        for refused in [
            Some(&[2, 0, 1, 0, 0][..]),
            Some(&[2, 0, 0, 0][..]),
            Some(&[][..]),
            None,
        ] {
            let error = ensure_client_hints(refused).unwrap_err().to_string();
            assert!(error.contains("compositor did not take effect"), "{error}");
        }
    }

    #[test]
    fn a_run_whose_compositor_did_not_take_effect_is_blamed_on_the_fixture() {
        let mut native = native().unwrap();
        let error = ensure_client_hints(Some(&[2, 0, 1, 0, 0])).unwrap_err();
        assert!(matches!(native.diagnose(&error), Cause::Fixture(_)));
    }
}

use crate::prompts::{self, Loaded, VOICE, VOYAGER};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read as _},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};
use voyager_contract::settings::{
    BROKEN, CHANGED, Choice, Restart, RunningOn, Settings, View,
};

mod choices;
mod live;
mod splice;
pub use choices::{Choices, Overrides};
pub use live::LiveTalkOver;

pub const FILE: &str = "settings.json";
pub const SCHEMA_FILE: &str = "settings.schema.json";
pub const LAST_GOOD_FILE: &str = "settings.last-good.json";
pub const AGENT_KEY: &str = "voyager.agent";

const LIMIT: u64 = 8192;
const ABSENT: &str = "absent";

fn write_schema(profile: &Path) -> io::Result<()> {
    let path = profile.join(SCHEMA_FILE);
    let schema = serde_json::to_vec_pretty(&voyager_contract::settings::schema())?;
    if fs::read(&path).is_ok_and(|current| current == schema) {
        return Ok(());
    }
    let staged = path.with_extension("json.tmp");
    fs::write(&staged, schema)?;
    fs::rename(&staged, path)
}

struct Read {
    revision: String,
    parsed: Result<Settings, String>,
    bytes: Option<Vec<u8>>,
}

#[derive(Debug)]
struct State {
    revision: String,
    good: Settings,
    error: Option<String>,
    voyager: Loaded,
    voice: Loaded,
    moved: bool,
}

impl State {
    fn read_prompts(&mut self, profile: &Path) {
        let settings = &self.good.voyager;
        let voyager = prompts::load(profile, VOYAGER, settings.prompt.as_deref());
        let voice = prompts::load(profile, VOICE, settings.voice_prompt.as_deref());
        self.moved |= voyager.error != self.voyager.error || voice.error != self.voice.error;
        self.voyager = voyager;
        self.voice = voice;
    }

    fn errors(&self) -> Option<String> {
        let errors: Vec<&str> = [&self.error, &self.voyager.error, &self.voice.error]
            .into_iter()
            .filter_map(Option::as_deref)
            .collect();
        (!errors.is_empty()).then(|| errors.join("\n"))
    }
}

#[derive(Clone, Debug)]
pub struct Store {
    path: Option<PathBuf>,
    state: Arc<Mutex<State>>,
    overrides: Overrides,
    talk_over: LiveTalkOver,
}

impl Default for Store {
    fn default() -> Self {
        Self::unbound()
    }
}

fn revision_of(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let mut source = Vec::new();
    match fs::File::open(path).and_then(|file| file.take(LIMIT + 1).read_to_end(&mut source)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
        Ok(_) => {}
    }
    if source.len() as u64 > LIMIT {
        return Err(format!("larger than {LIMIT} bytes"));
    }
    Ok(Some(source))
}

fn parse(bytes: &[u8]) -> Result<Settings, String> {
    let settings: Settings = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    if let Some(id) = settings
        .voyager
        .agent
        .as_deref()
        .filter(|id| !agent_known(id))
    {
        return Err(unknown_agent(id));
    }
    Ok(settings)
}

fn agent_known(id: &str) -> bool {
    crate::voyager_agent::knows(id)
}

fn unknown_agent(id: &str) -> String {
    let ids: Vec<_> = crate::voyager_agent::choices()
        .into_iter()
        .map(|choice| choice.id)
        .collect();
    format!("{id} is not an agent: choose {}", ids.join(" or "))
}

fn load_file(path: &Path) -> Read {
    match read(path) {
        Ok(None) => Read {
            revision: ABSENT.into(),
            parsed: Ok(Settings::default()),
            bytes: None,
        },
        Ok(Some(bytes)) => Read {
            revision: revision_of(&bytes),
            parsed: parse(&bytes),
            bytes: Some(bytes),
        },
        Err(error) => Read {
            revision: format!("unreadable-{}", revision_of(error.as_bytes())),
            parsed: Err(error),
            bytes: None,
        },
    }
}

fn keep(path: &Path, bytes: Option<&[u8]>) {
    let copy = path.with_file_name(LAST_GOOD_FILE);
    let kept = match bytes {
        None => match fs::remove_file(&copy) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            removed => removed,
        },
        Some(bytes) if fs::read(&copy).is_ok_and(|current| current == bytes) => Ok(()),
        Some(bytes) => {
            let staged = copy.with_extension("json.tmp");
            fs::write(&staged, bytes).and_then(|()| fs::rename(&staged, &copy))
        }
    };
    if let Err(error) = kept {
        eprintln!("{LAST_GOOD_FILE} was not written: {error}");
    }
}

fn last_good(path: &Path) -> Settings {
    read(&path.with_file_name(LAST_GOOD_FILE))
        .ok()
        .flatten()
        .and_then(|bytes| parse(&bytes).ok())
        .unwrap_or_default()
}

impl Store {
    pub fn unbound() -> Self {
        Self {
            path: None,
            overrides: Overrides::default(),
            talk_over: LiveTalkOver::default(),
            state: Arc::new(Mutex::new(State {
                revision: ABSENT.into(),
                good: Settings::default(),
                error: None,
                voyager: Loaded::shipped(VOYAGER),
                voice: Loaded::shipped(VOICE),
                moved: false,
            })),
        }
    }

    pub fn load(profile: &Path) -> Self {
        let path = profile.join(FILE);
        let read = load_file(&path);
        let (good, error) = match read.parsed {
            Ok(settings) => {
                keep(&path, read.bytes.as_deref());
                (settings, None)
            }
            Err(error) => (last_good(&path), Some(error)),
        };
        let mut state = State {
            revision: read.revision,
            good,
            error,
            voyager: Loaded::shipped(VOYAGER),
            voice: Loaded::shipped(VOICE),
            moved: false,
        };
        state.read_prompts(profile);
        state.moved = false;
        let store = Self {
            path: Some(path),
            state: Arc::new(Mutex::new(state)),
            overrides: Overrides::default(),
            talk_over: LiveTalkOver::default(),
        };
        store.publish(&store.state().good);
        store
    }

    pub fn overridden_by(self, overrides: Overrides) -> Self {
        let store = Self { overrides, ..self };
        store.publish(&store.state().good);
        store
    }

    pub fn live_talk_over(&self) -> LiveTalkOver {
        self.talk_over.clone()
    }

    fn publish(&self, good: &Settings) {
        self.talk_over.publish(self.overrides.talk_over(good));
    }

    pub fn choices(&self) -> Choices {
        let folder = self.path().and_then(Path::parent);
        self.overrides
            .resolve(&self.state().good, folder.unwrap_or(Path::new("")))
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn write_profile_files(&self) -> io::Result<()> {
        match self.path.as_deref().and_then(Path::parent) {
            Some(profile) => write_schema(profile).and_then(|()| prompts::seed(profile)),
            None => Ok(()),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn agent(&self) -> Option<String> {
        self.state().good.voyager.agent.clone()
    }

    pub fn revision(&self) -> String {
        self.state().revision.clone()
    }

    pub fn reload(&self) -> bool {
        self.refresh();
        std::mem::take(&mut self.state().moved)
    }

    fn refresh(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let read = load_file(path);
        let mut state = self.state();
        if state.revision != read.revision {
            state.revision = read.revision;
            state.moved = true;
            match read.parsed {
                Ok(settings) => {
                    keep(path, read.bytes.as_deref());
                    self.publish(&settings);
                    state.good = settings;
                    state.error = None;
                }
                Err(error) => state.error = Some(error),
            }
        }
        if let Some(profile) = path.parent() {
            state.read_prompts(profile);
        }
    }

    pub(crate) fn instructions(&self, by_voice: bool) -> String {
        self.refresh();
        let state = self.state();
        prompts::compose(
            &state.voyager.text,
            by_voice.then_some(state.voice.text.as_str()),
        )
    }

    pub fn view(
        &self,
        choices: Vec<Choice>,
        resolve: impl FnOnce(Option<&str>) -> Choice,
        running_on: RunningOn,
        restart: Restart,
    ) -> View {
        let state = self.state();
        let chosen = resolve(state.good.voyager.agent.as_deref());
        View {
            revision: state.revision.clone(),
            settings: state.good.clone(),
            status: running_on.line(&chosen),
            agent: chosen.id,
            choices,
            error: state.errors(),
            path: self
                .path
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            running_on,
            restart,
        }
    }

    pub fn change(&self, revision: &str, key: &str, value: &str) -> Result<(), String> {
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| "Settings have no profile to write to".to_owned())?;
        self.refresh();
        if self.revision() != revision {
            return Err(CHANGED.into());
        }
        if self.state().error.is_some() {
            return Err(BROKEN.into());
        }
        let source = match read(path) {
            Ok(bytes) => bytes.map(String::from_utf8),
            Err(_) => return Err(BROKEN.into()),
        };
        let source = source.transpose().map_err(|_| BROKEN.to_owned())?;
        let written = edited(source.as_deref(), key, value)?.into_bytes();
        parse(&written).map_err(|error| format!("{key} was not written: {error}"))?;
        let staged = path.with_extension("json.tmp");
        fs::write(&staged, &written)
            .and_then(|()| fs::rename(&staged, path))
            .map_err(|error| format!("settings.json was not written: {error}"))?;
        self.refresh();
        Ok(())
    }
}

fn edited(source: Option<&str>, key: &str, value: &str) -> Result<String, String> {
    if key != AGENT_KEY {
        return Err(format!("{key} is not a setting"));
    }
    if !agent_known(value) {
        return Err(unknown_agent(value));
    }
    match source {
        Some(source) => splice::set(source, &["voyager", "agent"], &Value::from(value)),
        None => serde_json::to_string_pretty(&serde_json::json!({"voyager": {"agent": value}})),
    }
    .map_err(|_| BROKEN.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voyager_agent::choices;
    use voyager_contract::settings::{SpokenVoice, TalkOver};

    fn profile(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "voyager-settings-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn idle() -> RunningOn {
        RunningOn {
            agent: None,
            running: false,
        }
    }

    fn pair() -> (Choice, Choice) {
        let mut all = choices().into_iter();
        (all.next().unwrap(), all.next().unwrap())
    }

    fn chose(choice: Choice) -> impl FnOnce(Option<&str>) -> Choice {
        move |setting| {
            choices()
                .into_iter()
                .find(|candidate| Some(candidate.id.as_str()) == setting)
                .unwrap_or(choice)
        }
    }

    fn file(agent: &str) -> String {
        format!(r#"{{"voyager":{{"agent":"{agent}"}}}}"#)
    }

    fn view(store: &Store, running_on: RunningOn) -> View {
        store.view(choices(), chose(pair().0), running_on, Restart::default())
    }

    #[test]
    fn the_schema_lands_beside_the_file() {
        let profile = profile("schema");
        write_schema(&profile).unwrap();
        write_schema(&profile).unwrap();
        assert!(profile.join(SCHEMA_FILE).exists());
        assert!(!profile.join("settings.schema.json.tmp").exists());
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_missing_file_means_the_defaults_and_is_never_written_by_loading() {
        let profile = profile("missing");
        let store = Store::load(&profile);
        let view = view(&store, idle());
        assert_eq!(store.agent(), None);
        assert_eq!(view.error, None);
        assert_eq!(view.agent, pair().0.id);
        assert_eq!(view.choices, choices());
        assert!(!profile.join(FILE).exists());
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn the_file_chooses_the_agent_and_an_unknown_key_or_agent_is_an_error() {
        let (first, second) = pair();
        let profile = profile("parse");
        fs::write(profile.join(FILE), file(&second.id)).unwrap();
        assert_eq!(Store::load(&profile).agent(), Some(second.id.clone()));
        fs::write(profile.join(FILE), r#"{"voyager":{"agnet":"x"}}"#).unwrap();
        let store = Store::load(&profile);
        assert_eq!(store.agent(), Some(second.id.clone()));
        assert!(view(&store, idle()).error.is_some());
        fs::write(profile.join(FILE), file("no-such-agent")).unwrap();
        let store = Store::load(&profile);
        assert_eq!(store.agent(), Some(second.id.clone()));
        let error = view(&store, idle()).error.unwrap();
        assert!(error.contains("no-such-agent") && error.contains(&first.id));
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_change_writes_the_one_key_and_keeps_the_others() {
        let (first, second) = pair();
        let profile = profile("change");
        fs::write(
            profile.join(FILE),
            format!(
                r#"{{"$schema":"settings.schema.json","voyager":{{"agent":"{}"}}}}"#,
                first.id
            ),
        )
        .unwrap();
        let store = Store::load(&profile);
        let revision = store.revision();
        store.change(&revision, AGENT_KEY, &second.id).unwrap();
        assert_eq!(store.agent(), Some(second.id.clone()));
        assert_ne!(store.revision(), revision);
        let written: Value =
            serde_json::from_slice(&fs::read(profile.join(FILE)).unwrap()).unwrap();
        assert_eq!(written["$schema"], "settings.schema.json");
        assert_eq!(written["voyager"]["agent"], second.id.as_str());
        assert!(!profile.join("settings.json.tmp").exists());
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_change_to_a_missing_file_creates_it_with_only_the_chosen_key() {
        let (_, second) = pair();
        let profile = profile("create");
        let store = Store::load(&profile);
        store
            .change(&store.revision(), AGENT_KEY, &second.id)
            .unwrap();
        let written: Value =
            serde_json::from_slice(&fs::read(profile.join(FILE)).unwrap()).unwrap();
        assert_eq!(written, serde_json::json!({"voyager":{"agent":second.id}}));
        assert!(
            store
                .change(&store.revision(), AGENT_KEY, "no-such-agent")
                .is_err()
        );
        assert!(
            store
                .change(&store.revision(), "voyager.model", "x")
                .is_err()
        );
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_stale_revision_is_refused_and_shows_the_new_version() {
        let (first, second) = pair();
        let profile = profile("stale");
        let store = Store::load(&profile);
        let opened = store.revision();
        fs::write(profile.join(FILE), file(&second.id)).unwrap();
        let before = fs::read(profile.join(FILE)).unwrap();
        assert_eq!(
            store.change(&opened, AGENT_KEY, &first.id),
            Err(CHANGED.into())
        );
        assert_eq!(fs::read(profile.join(FILE)).unwrap(), before);
        assert_eq!(store.agent(), Some(second.id));
        assert_ne!(store.revision(), opened);
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_broken_file_keeps_the_last_good_refuses_writes_and_recovers_on_a_fix() {
        let (first, second) = pair();
        let profile = profile("broken");
        fs::write(profile.join(FILE), file(&second.id)).unwrap();
        let store = Store::load(&profile);
        fs::write(profile.join(FILE), "{ not json").unwrap();
        assert!(store.reload());
        let shown = view(&store, idle());
        assert_eq!(shown.settings.voyager.agent, Some(second.id.clone()));
        assert_eq!(shown.agent, second.id);
        assert!(shown.error.is_some());
        let broken = fs::read(profile.join(FILE)).unwrap();
        assert_eq!(
            store.change(&store.revision(), AGENT_KEY, &first.id),
            Err(BROKEN.into())
        );
        assert_eq!(fs::read(profile.join(FILE)).unwrap(), broken);
        fs::write(profile.join(FILE), file("no-such-agent")).unwrap();
        assert!(store.reload());
        assert_eq!(store.agent(), Some(second.id.clone()));
        assert!(view(&store, idle()).error.is_some());
        fs::write(profile.join(FILE), file(&first.id)).unwrap();
        assert!(store.reload());
        assert_eq!(store.agent(), Some(first.id));
        assert_eq!(view(&store, idle()).error, None);
        assert!(!store.reload());
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_file_broken_before_the_next_start_still_starts_the_last_good_agent() {
        let (first, second) = pair();
        let profile = profile("broken-at-start");
        fs::write(profile.join(FILE), file(&second.id)).unwrap();
        assert_eq!(Store::load(&profile).agent(), Some(second.id.clone()));
        fs::write(profile.join(FILE), "{\"voyager\": {\"agent\": ").unwrap();
        let next = Store::load(&profile);
        assert_eq!(next.agent(), Some(second.id.clone()));
        assert!(view(&next, idle()).error.is_some());
        assert_eq!(
            crate::voyager_start::chosen(None, next.agent().as_deref())
                .map(|(agent, _)| agent.name()),
            Ok(second.id.as_str())
        );
        fs::write(profile.join(FILE), file(&first.id)).unwrap();
        assert!(next.reload());
        fs::write(profile.join(FILE), "{ not json").unwrap();
        assert_eq!(Store::load(&profile).agent(), Some(first.id.clone()));
        fs::remove_file(profile.join(FILE)).unwrap();
        assert_eq!(Store::load(&profile).agent(), None);
        fs::write(profile.join(FILE), "{ not json").unwrap();
        assert_eq!(Store::load(&profile).agent(), None);
        fs::remove_dir_all(profile).unwrap();
    }

    fn everything() -> &'static str {
        r#"{"reducedMotion":true,"voice":{"talkOver":"off","speaker":"male","gpuLayers":7,"server":"engine/llama-server","engineFolder":"/opt/engine"}}"#
    }

    fn variables(name: &str) -> Option<std::ffi::OsString> {
        Some(
            match name {
                "VOYAGER_VOICE_TALK_OVER" => "ON",
                "VOYAGER_OMNI_GPU_LAYERS" => "999",
                "VOYAGER_OMNI_SERVER" => "/run/llama-server",
                "VOYAGER_OMNI_DIR" => "/run/engine",
                _ => return None,
            }
            .into(),
        )
    }

    #[test]
    fn the_files_voice_and_motion_choices_apply_and_an_edit_applies_while_running() {
        let profile = profile("choices");
        assert_eq!(Store::load(&profile).choices(), Choices::default());
        fs::write(profile.join(FILE), everything()).unwrap();
        let store = Store::load(&profile);
        let live = store.live_talk_over();
        assert_eq!(live.now(), TalkOver::Off);
        assert_eq!(
            store.choices(),
            Choices {
                talk_over: TalkOver::Off,
                speaker: SpokenVoice::Male,
                gpu_layers: 7,
                server: Some((
                    profile.join("engine/llama-server"),
                    "voice.server in settings.json"
                )),
                engine_folder: Some(("/opt/engine".into(), "voice.engineFolder in settings.json")),
                reduced_motion: true,
            }
        );
        fs::write(profile.join(FILE), r#"{"voice":{"talkOver":"on"}}"#).unwrap();
        assert!(store.reload());
        assert_eq!(live.now(), TalkOver::On);
        fs::write(profile.join(FILE), r#"{"voice":{"talkOver":"yes"}}"#).unwrap();
        assert!(store.reload());
        assert_eq!(live.now(), TalkOver::On);
        assert!(view(&store, idle()).error.is_some());
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_set_variable_wins_for_the_run_and_the_file_keeps_every_byte() {
        let profile = profile("variables");
        fs::write(profile.join(FILE), everything()).unwrap();
        let store = Store::load(&profile).overridden_by(Overrides::read(variables));
        store.write_profile_files().unwrap();
        let choices = store.choices();
        assert_eq!(choices.talk_over, TalkOver::On);
        assert_eq!(choices.gpu_layers, 999);
        assert_eq!(
            choices.server,
            Some(("/run/llama-server".into(), "VOYAGER_OMNI_SERVER"))
        );
        assert_eq!(
            choices.engine_folder,
            Some(("/run/engine".into(), "VOYAGER_OMNI_DIR"))
        );
        assert_eq!(choices.speaker, SpokenVoice::Male);
        assert_eq!(
            fs::read_to_string(profile.join(FILE)).unwrap(),
            everything()
        );
        assert_eq!(store.live_talk_over().now(), TalkOver::On);
        let (_, second) = pair();
        store
            .change(&store.revision(), AGENT_KEY, &second.id)
            .unwrap();
        let written: Value =
            serde_json::from_slice(&fs::read(profile.join(FILE)).unwrap()).unwrap();
        let mut expected: Value = serde_json::from_str(everything()).unwrap();
        expected["voyager"]["agent"] = second.id.as_str().into();
        assert_eq!(written, expected);
        assert_eq!(store.live_talk_over().now(), TalkOver::On);
        let unknown =
            Overrides::read(|name| (name != "VOYAGER_REDUCED_MOTION").then(|| "seven".into()));
        let choices = Store::load(&profile).overridden_by(unknown).choices();
        assert_eq!(choices.talk_over, TalkOver::Auto);
        assert_eq!(choices.gpu_layers, 0);
        assert!(choices.reduced_motion);
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_leading_tilde_in_the_file_is_the_home_folder() {
        let profile = profile("home");
        fs::write(
            profile.join(FILE),
            r#"{"voice":{"server":"~/bin/llama-server","engineFolder":"a/~/b"}}"#,
        )
        .unwrap();
        let choices = Store::load(&profile).choices();
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        assert_eq!(
            choices.server.unwrap().0,
            home.join("bin/llama-server")
        );
        assert_eq!(choices.engine_folder.unwrap().0, profile.join("a/~/b"));
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_change_from_settings_keeps_the_persons_layout_and_other_choices() {
        let (first, second) = pair();
        let profile = profile("layout");
        let written = format!(
            "{{\n\t\"voice\": {{ \"talkOver\": \"off\" }},\n\t\"voyager\": {{ \"agent\": \"{}\" }}\n}}\n",
            first.id
        );
        fs::write(profile.join(FILE), &written).unwrap();
        let store = Store::load(&profile);
        store
            .change(&store.revision(), AGENT_KEY, &second.id)
            .unwrap();
        assert_eq!(
            fs::read_to_string(profile.join(FILE)).unwrap(),
            written.replace(&first.id, &second.id)
        );
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn the_view_status_follows_the_chosen_agent() {
        let (first, second) = pair();
        let profile = profile("status");
        fs::write(profile.join(FILE), file(&second.id)).unwrap();
        let store = Store::load(&profile);
        let running = RunningOn {
            agent: Some(first.clone()),
            running: true,
        };
        assert_eq!(
            view(&store, running).status,
            format!(
                "Voyager is still running on {}. Restart Voyager to switch to {}, and {} picks up from this conversation.",
                first.name, second.name, second.name
            )
        );
        fs::remove_dir_all(profile).unwrap();
    }
}

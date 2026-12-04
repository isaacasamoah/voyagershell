use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read as _},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};
use voyager_contract::settings::{BROKEN, CHANGED, RunningOn, Settings, View, VoyagerAgent};

pub const FILE: &str = "settings.json";
pub const SCHEMA_FILE: &str = "settings.schema.json";
pub const AGENT_KEY: &str = "voyager.agent";

const LIMIT: u64 = 8192;
const ABSENT: &str = "absent";

pub fn precedence(setting: Option<VoyagerAgent>, entry: Option<VoyagerAgent>) -> VoyagerAgent {
    setting.or(entry).unwrap_or(VoyagerAgent::Claude)
}

pub fn write_schema(profile: &Path) -> io::Result<()> {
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
}

#[derive(Debug)]
struct State {
    revision: String,
    good: Settings,
    error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Store {
    path: Option<PathBuf>,
    state: Arc<Mutex<State>>,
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
    serde_json::from_slice(bytes).map_err(|error| error.to_string())
}

fn load_file(path: &Path) -> Read {
    match read(path) {
        Ok(None) => Read {
            revision: ABSENT.into(),
            parsed: Ok(Settings::default()),
        },
        Ok(Some(bytes)) => Read {
            revision: revision_of(&bytes),
            parsed: parse(&bytes),
        },
        Err(error) => Read {
            revision: format!("unreadable-{}", revision_of(error.as_bytes())),
            parsed: Err(error),
        },
    }
}

impl Store {
    pub fn unbound() -> Self {
        Self {
            path: None,
            state: Arc::new(Mutex::new(State {
                revision: ABSENT.into(),
                good: Settings::default(),
                error: None,
            })),
        }
    }

    pub fn load(profile: &Path) -> Self {
        let path = profile.join(FILE);
        let read = load_file(&path);
        let (good, error) = match read.parsed {
            Ok(settings) => (settings, None),
            Err(error) => (Settings::default(), Some(error)),
        };
        Self {
            path: Some(path),
            state: Arc::new(Mutex::new(State {
                revision: read.revision,
                good,
                error,
            })),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn agent(&self) -> Option<VoyagerAgent> {
        self.state().good.voyager.agent
    }

    pub fn revision(&self) -> String {
        self.state().revision.clone()
    }

    pub fn reload(&self) -> bool {
        let Some(path) = &self.path else {
            return false;
        };
        let read = load_file(path);
        let mut state = self.state();
        if state.revision == read.revision {
            return false;
        }
        state.revision = read.revision;
        match read.parsed {
            Ok(settings) => {
                state.good = settings;
                state.error = None;
            }
            Err(error) => state.error = Some(error),
        }
        true
    }

    pub fn view(&self, entry: Option<VoyagerAgent>, running_on: RunningOn) -> View {
        let state = self.state();
        let agent = precedence(state.good.voyager.agent, entry);
        View {
            revision: state.revision.clone(),
            settings: state.good.clone(),
            agent,
            error: state.error.clone(),
            path: self
                .path
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            running_on,
            status: running_on.line(agent),
        }
    }

    pub fn change(&self, revision: &str, key: &str, value: &str) -> Result<(), String> {
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| "Settings have no profile to write to".to_owned())?;
        self.reload();
        if self.revision() != revision {
            return Err(CHANGED.into());
        }
        if self.state().error.is_some() {
            return Err(BROKEN.into());
        }
        let mut document = match read(path) {
            Ok(None) => Map::new(),
            Ok(Some(bytes)) => match serde_json::from_slice::<Value>(&bytes) {
                Ok(Value::Object(map)) => map,
                _ => return Err(BROKEN.into()),
            },
            Err(_) => return Err(BROKEN.into()),
        };
        set(&mut document, key, value)?;
        let written = serde_json::to_vec_pretty(&Value::Object(document))
            .map_err(|error| error.to_string())?;
        parse(&written).map_err(|error| format!("{key} was not written: {error}"))?;
        let staged = path.with_extension("json.tmp");
        fs::write(&staged, &written)
            .and_then(|()| fs::rename(&staged, path))
            .map_err(|error| format!("settings.json was not written: {error}"))?;
        self.reload();
        Ok(())
    }
}

fn set(document: &mut Map<String, Value>, key: &str, value: &str) -> Result<(), String> {
    match key {
        AGENT_KEY => {
            let agent = match value {
                "claude" | "codex" => value,
                other => return Err(format!("{other} is not an agent: choose claude or codex")),
            };
            let voyager = document
                .entry("voyager")
                .or_insert_with(|| Value::Object(Map::new()));
            let Value::Object(voyager) = voyager else {
                return Err(BROKEN.into());
            };
            voyager.insert("agent".into(), Value::String(agent.into()));
            Ok(())
        }
        other => Err(format!("{other} is not a setting")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use VoyagerAgent::{Claude, Codex};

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

    #[test]
    fn the_schema_lands_beside_the_file_and_names_the_agent_choices() {
        let profile = profile("schema");
        write_schema(&profile).unwrap();
        write_schema(&profile).unwrap();
        let schema = fs::read_to_string(profile.join(SCHEMA_FILE)).unwrap();
        assert!(schema.contains("codex") && schema.contains("claude"));
        assert!(!profile.join("settings.schema.json.tmp").exists());
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_missing_file_means_the_defaults_and_is_never_written_by_loading() {
        let profile = profile("missing");
        let store = Store::load(&profile);
        assert_eq!(store.agent(), None);
        assert_eq!(store.view(None, idle()).error, None);
        assert_eq!(store.view(None, idle()).agent, Claude);
        assert!(!profile.join(FILE).exists());
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn the_file_chooses_the_agent_and_an_unknown_key_is_an_error() {
        let profile = profile("parse");
        fs::write(
            profile.join(FILE),
            r#"{"$schema":"settings.schema.json","voyager":{"agent":"codex"}}"#,
        )
        .unwrap();
        assert_eq!(Store::load(&profile).agent(), Some(Codex));
        fs::write(profile.join(FILE), r#"{"voyager":{"agnet":"codex"}}"#).unwrap();
        let store = Store::load(&profile);
        assert_eq!(store.agent(), None);
        assert!(store.view(None, idle()).error.is_some());
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn the_setting_beats_the_launches_entry_which_beats_claude() {
        assert_eq!(precedence(Some(Claude), Some(Codex)), Claude);
        assert_eq!(precedence(Some(Codex), None), Codex);
        assert_eq!(precedence(None, Some(Codex)), Codex);
        assert_eq!(precedence(None, None), Claude);
    }

    #[test]
    fn a_change_writes_the_one_key_and_keeps_the_others() {
        let profile = profile("change");
        fs::write(
            profile.join(FILE),
            r#"{"$schema":"settings.schema.json","voyager":{"agent":"claude"}}"#,
        )
        .unwrap();
        let store = Store::load(&profile);
        let revision = store.revision();
        store.change(&revision, AGENT_KEY, "codex").unwrap();
        assert_eq!(store.agent(), Some(Codex));
        assert_ne!(store.revision(), revision);
        let written: Value =
            serde_json::from_slice(&fs::read(profile.join(FILE)).unwrap()).unwrap();
        assert_eq!(written["$schema"], "settings.schema.json");
        assert_eq!(written["voyager"]["agent"], "codex");
        assert!(!profile.join("settings.json.tmp").exists());
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_change_to_a_missing_file_creates_it_with_only_the_chosen_key() {
        let profile = profile("create");
        let store = Store::load(&profile);
        store.change(&store.revision(), AGENT_KEY, "codex").unwrap();
        let written: Value =
            serde_json::from_slice(&fs::read(profile.join(FILE)).unwrap()).unwrap();
        assert_eq!(written, serde_json::json!({"voyager":{"agent":"codex"}}));
        assert!(
            store
                .change(&store.revision(), AGENT_KEY, "gemini")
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
        let profile = profile("stale");
        let store = Store::load(&profile);
        let opened = store.revision();
        fs::write(profile.join(FILE), r#"{"voyager":{"agent":"codex"}}"#).unwrap();
        let before = fs::read(profile.join(FILE)).unwrap();
        assert_eq!(
            store.change(&opened, AGENT_KEY, "claude"),
            Err(CHANGED.into())
        );
        assert_eq!(fs::read(profile.join(FILE)).unwrap(), before);
        assert_eq!(store.agent(), Some(Codex));
        assert_ne!(store.revision(), opened);
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_broken_file_keeps_the_last_good_refuses_writes_and_recovers_on_a_fix() {
        let profile = profile("broken");
        fs::write(profile.join(FILE), r#"{"voyager":{"agent":"codex"}}"#).unwrap();
        let store = Store::load(&profile);
        fs::write(profile.join(FILE), "{ not json").unwrap();
        assert!(store.reload());
        let view = store.view(None, idle());
        assert_eq!(view.settings.voyager.agent, Some(Codex));
        assert_eq!(view.agent, Codex);
        assert!(view.error.is_some());
        let broken = fs::read(profile.join(FILE)).unwrap();
        assert_eq!(
            store.change(&store.revision(), AGENT_KEY, "claude"),
            Err(BROKEN.into())
        );
        assert_eq!(fs::read(profile.join(FILE)).unwrap(), broken);
        fs::write(profile.join(FILE), r#"{"voyager":{"agent":"claude"}}"#).unwrap();
        assert!(store.reload());
        assert_eq!(store.agent(), Some(Claude));
        assert_eq!(store.view(None, idle()).error, None);
        assert!(!store.reload());
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn the_view_status_follows_the_chosen_agent() {
        let profile = profile("status");
        fs::write(profile.join(FILE), r#"{"voyager":{"agent":"codex"}}"#).unwrap();
        let store = Store::load(&profile);
        let running = RunningOn {
            agent: Some(Claude),
            running: true,
        };
        assert_eq!(
            store.view(None, running).status,
            "Voyager is still running on Claude. Restart Voyager to switch to Codex, and Codex picks up from this conversation."
        );
        fs::remove_dir_all(profile).unwrap();
    }
}

use super::contract::{Agent, Ask, BACKGROUND, Hook, Hooked, Read, Server};
use super::transcript::{self, Lookup};
use crate::core_shapes::Terminal;
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};
use voyager_contract::{
    Vessel,
    launch::{Effort, Launch, LaunchSpec, Permissions},
};

const PROGRAM: &str = "codex";
const RESUME: &str = "resume";
const REMOTE: &str = "--remote";
const SCHEME: &str = "unix://";
pub(crate) const SERVER_LABEL: &str = "voyager-codex-server";
const CONFIG: &str = "CODEX_HOME";
const SESSIONS: &str = "sessions";
const API_KEYS: [&str; 2] = ["OPENAI_API_KEY", "CODEX_API_KEY"];
pub(crate) const SANDBOX_REFUSED: &str = "Voyager can't run on Codex in read-only or workspace-write mode without network access, because Codex would then block Voyager's own commands. Change Voyager's permissions in launches.json to workspace-write with network on, or yolo.";

pub(crate) struct CodexCli;

fn codex_dotenv(codex_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    match codex_home.filter(|value| !value.is_empty()) {
        Some(directory) => Some(PathBuf::from(directory).join(".env")),
        None => home.map(|home| PathBuf::from(home).join(".codex/.env")),
    }
}

fn api_key_name(line: &str) -> Option<&'static str> {
    let line = line.trim_start();
    let line = line
        .strip_prefix("export")
        .filter(|rest| rest.starts_with(char::is_whitespace))
        .map_or(line, str::trim_start);
    let (name, _) = line.split_once('=')?;
    let name = name.trim_end();
    API_KEYS
        .into_iter()
        .find(|variable| name.eq_ignore_ascii_case(variable))
}

fn refuse_codex_dotenv() -> Result<(), String> {
    match codex_dotenv(std::env::var_os("CODEX_HOME"), std::env::var_os("HOME")) {
        Some(dotenv) => refuse_dotenv_api_key(&dotenv),
        None => Ok(()),
    }
}

fn refuse_dotenv_api_key(dotenv: &Path) -> Result<(), String> {
    let Ok(bytes) = fs::read(dotenv) else {
        return Ok(());
    };
    match String::from_utf8_lossy(&bytes)
        .lines()
        .find_map(api_key_name)
    {
        Some(name) => Err(format!(
            "{} sets {name}. Codex reads that file itself and would bill per use, so Voyager did not start on Codex. Remove the line to use it.",
            dotenv.display()
        )),
        None => Ok(()),
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Settings {
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<Effort>,
    pub(crate) permissions: Option<Permissions>,
    pub(crate) network: bool,
}

impl Settings {
    pub(crate) fn of(spec: &LaunchSpec) -> Option<Self> {
        match spec {
            LaunchSpec::Agent {
                kind,
                model,
                effort,
                permissions,
                network,
            } if kind == PROGRAM => Some(Self {
                model: model.clone(),
                effort: *effort,
                permissions: *permissions,
                network: *network,
            }),
            _ => None,
        }
    }

    pub(crate) fn refusal(&self) -> Option<&'static str> {
        match (self.permissions, self.network) {
            (Some(Permissions::ReadOnly), _) | (Some(Permissions::WorkspaceWrite), false) => {
                Some(SANDBOX_REFUSED)
            }
            _ => None,
        }
    }

    pub(crate) fn thread(&self, cwd: &str, instructions: &str) -> Value {
        let (approval, sandbox) = match self.permissions {
            Some(Permissions::WorkspaceWrite) => ("on-request", "workspace-write"),
            Some(Permissions::ReadOnly) => ("on-request", "read-only"),
            Some(Permissions::Yolo) | None => ("never", "danger-full-access"),
        };
        let mut params = json!({
            "cwd": cwd,
            "approvalPolicy": approval,
            "sandbox": sandbox,
            "developerInstructions": instructions,
        });
        if let Some(model) = &self.model {
            params["model"] = json!(model);
        }
        if let Some(effort) = self.effort {
            params["config"]["model_reasoning_effort"] = json!(effort);
        }
        if self.network && self.permissions == Some(Permissions::WorkspaceWrite) {
            params["config"]["sandbox_workspace_write"] = json!({"network_access": true});
        }
        params
    }
}

pub(crate) fn socket_for(vessel: &str) -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("voyager-codex-{vessel}.sock"))
}

fn value<'a>(argv: &'a [String], flag: &str) -> Option<&'a str> {
    argv.windows(2)
        .find(|pair| pair[0] == flag)
        .map(|pair| pair[1].as_str())
}

pub(crate) fn socket_of(launch: &Launch) -> Option<PathBuf> {
    match launch {
        Launch::Program { argv } => value(argv, REMOTE)?.strip_prefix(SCHEME).map(PathBuf::from),
        _ => None,
    }
}

pub(crate) fn with_thread(launch: &Launch, thread: &str) -> Option<Launch> {
    let socket = socket_of(launch)?;
    Some(Launch::Program {
        argv: vec![
            PROGRAM.into(),
            RESUME.into(),
            thread.into(),
            REMOTE.into(),
            format!("{SCHEME}{}", socket.display()),
        ],
    })
}

fn is_codex(program: &str) -> bool {
    Path::new(program)
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == PROGRAM)
}

pub(super) fn config_in(set: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    set.filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|home| PathBuf::from(home).join(".codex")))
}

fn rollouts(day: &Path, ending: &str) -> Vec<PathBuf> {
    transcript::files(day)
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("rollout-") && name.ends_with(ending))
        })
        .collect()
}

impl Agent for CodexCli {
    fn name(&self) -> &'static str {
        PROGRAM
    }

    fn title(&self) -> &'static str {
        "Codex"
    }

    fn served(&self) -> bool {
        true
    }

    fn hook(&self, _: Hook, _: Read, _: Ask) -> Option<Hooked> {
        None
    }

    fn default_entry(&self) -> Vec<String> {
        vec![PROGRAM.into()]
    }

    fn owns(&self, launch: &Launch) -> bool {
        matches!(launch, Launch::Program { argv } if argv.first().is_some_and(|program| is_codex(program)))
    }

    fn fresh(&self, _: &str) -> Launch {
        Launch::Program {
            argv: vec![
                PROGRAM.into(),
                REMOTE.into(),
                format!(
                    "{SCHEME}{}",
                    socket_for(crate::workspace::VOYAGER_VESSEL).display()
                ),
            ],
        }
    }

    fn session<'vessel>(&self, vessel: &'vessel Vessel) -> Option<&'vessel str> {
        match vessel.launch.as_ref()? {
            Launch::Program { argv } => value(argv, RESUME),
            _ => None,
        }
    }

    fn command(
        &self,
        entry: Vec<String>,
        session: &str,
        _: bool,
        _: Option<&Path>,
        _: Option<&super::contract::Opening>,
        _: &str,
    ) -> Vec<String> {
        vec![
            entry.into_iter().next().unwrap_or_else(|| PROGRAM.into()),
            RESUME.into(),
            session.into(),
            REMOTE.into(),
            format!(
                "{SCHEME}{}",
                socket_for(crate::workspace::VOYAGER_VESSEL).display()
            ),
        ]
    }

    fn runs(&self, terminal: &Terminal, session: &str) -> bool {
        terminal.is_live()
            && terminal.argv.iter().any(|word| is_codex(word))
            && value(&terminal.argv, RESUME) == Some(session)
            && value(&terminal.argv, REMOTE).is_some()
    }

    fn ready_to_serve(&self) -> Result<(), String> {
        refuse_codex_dotenv()
    }

    fn server(&self, vessel: &Vessel) -> Option<Server> {
        let socket = vessel.launch.as_ref().and_then(socket_of)?;
        let mut argv: Vec<String> = vec!["env".into()];
        for key in API_KEYS {
            argv.extend(["-u".into(), key.into()]);
        }
        argv.extend([
            format!("{BACKGROUND}=1"),
            Self::program(),
            "app-server".into(),
            "--listen".into(),
            format!("{SCHEME}{}", socket.display()),
        ]);
        Some(Server {
            argv,
            label: (SERVER_LABEL.into(), vessel.id.0.clone()),
            socket,
        })
    }

    fn config_folder(&self) -> Option<PathBuf> {
        config_in(std::env::var_os(CONFIG), std::env::var_os("HOME"))
    }

    fn transcript(&self, config: &Path, id: &str) -> Lookup {
        let sessions = config.join(SESSIONS);
        if !transcript::plain(id) {
            return Lookup::NotFound {
                looked_in: sessions,
            };
        }
        let ending = format!("-{id}.jsonl");
        let candidates = transcript::subfolders(&sessions)
            .into_iter()
            .flat_map(|year| transcript::subfolders(&year))
            .flat_map(|month| transcript::subfolders(&month))
            .flat_map(|day| rollouts(&day, &ending));
        transcript::found(candidates, sessions.clone())
    }
}

impl CodexCli {
    fn program() -> String {
        which::which(PROGRAM)
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|_| PROGRAM.into())
    }
}

pub(crate) fn serves(terminal: &Terminal, server: &Server) -> bool {
    terminal.is_live()
        && terminal.labels.get(&server.label.0) == Some(&server.label.1)
        && terminal.argv.iter().any(|word| word == "app-server")
        && terminal
            .argv
            .iter()
            .any(|word| word == &format!("{SCHEME}{}", server.socket.display()))
}

#[cfg(test)]
#[path = "codex_tests.rs"]
mod tests;

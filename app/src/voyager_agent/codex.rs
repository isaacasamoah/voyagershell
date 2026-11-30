use super::contract::{Agent, Ask, Hook, Hooked, Read, Server};
use crate::core_shapes::Terminal;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use voyager_contract::{
    Vessel,
    launch::{Effort, Launch, LaunchSpec, Permissions},
};

const PROGRAM: &str = "codex";
const RESUME: &str = "resume";
const REMOTE: &str = "--remote";
const SCHEME: &str = "unix://";
pub(crate) const SERVER_LABEL: &str = "voyager-codex-server";
const API_KEYS: [&str; 2] = ["OPENAI_API_KEY", "CODEX_API_KEY"];

pub(crate) struct CodexCli;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Settings {
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<Effort>,
    pub(crate) permissions: Option<Permissions>,
}

impl Settings {
    pub(crate) fn of(spec: &LaunchSpec) -> Option<Self> {
        match spec {
            LaunchSpec::Agent {
                kind,
                model,
                effort,
                permissions,
            } if kind == PROGRAM => Some(Self {
                model: model.clone(),
                effort: *effort,
                permissions: *permissions,
            }),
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
            params["config"] = json!({"model_reasoning_effort": effort});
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

impl Agent for CodexCli {
    fn name(&self) -> &'static str {
        PROGRAM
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

    fn command(&self, entry: Vec<String>, session: &str, _: bool, _: Option<&Path>) -> Vec<String> {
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
        crate::provider_settings::codex::refuse_codex_dotenv()
    }

    fn server(&self, vessel: &Vessel) -> Option<Server> {
        let socket = vessel.launch.as_ref().and_then(socket_of)?;
        let mut argv: Vec<String> = vec!["env".into()];
        for key in API_KEYS {
            argv.extend(["-u".into(), key.into()]);
        }
        argv.extend([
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

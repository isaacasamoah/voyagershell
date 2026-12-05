use super::contract::{Agent, Ask, Hook, Hooked, Read, Server};
use super::transcript::{self, Lookup};
use super::{claude_focus, claude_reply};
use serde_json::json;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use voyager_contract::{Handoff, Transcript, Vessel, launch::Launch};

const PROGRAM: &str = "claude";
const FRESH: &str = "--session-id";
const RESUME: &str = "--resume";
const NAME: &str = "voyager";
const DEFAULT_ARGV: [&str; 5] = [PROGRAM, "--model", "claude-sonnet-5-5", "--effort", "low"];
const TASK_TOOLS: &str = "TaskCreate,TaskUpdate,TaskList,TaskGet,TodoWrite";
const BACKGROUND: &str = "VOYAGER_BACKGROUND";
const CONFIG: &str = "CLAUDE_CONFIG_DIR";
const PROJECTS: &str = "projects";

pub(crate) struct ClaudeCode;

fn value<'a>(argv: &'a [String], flags: &[&str]) -> Option<&'a str> {
    argv.windows(2)
        .find(|pair| flags.contains(&pair[0].as_str()))
        .map(|pair| pair[1].as_str())
}

fn quoted(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

fn hooks(command: &Path) -> serde_json::Value {
    let command = quoted(command);
    let focus = json!([{"hooks":[{"type":"command","command":format!("{command} focus --hook {PROGRAM}")}]}]);
    let reply = json!([{"hooks":[{"type":"command","async":true,"command":format!("{command} reply --hook {PROGRAM}")}]}]);
    let skills = json!([{"hooks":[{"type":"command","command":format!("{command} skills --hook {PROGRAM}")}]}]);
    json!({
        "SessionStart":skills,
        "UserPromptSubmit":focus,
        "MessageDisplay":reply,
        "Stop":reply,
        "StopFailure":reply})
}

fn settings(command: Option<&Path>) -> serde_json::Value {
    let mut settings = json!({"env":{BACKGROUND:"1"}});
    if let Some(command) = command {
        settings["hooks"] = hooks(command);
    }
    settings
}

fn readable_folder(handoff: &Handoff) -> Option<String> {
    match &handoff.transcript {
        Transcript::Found { path } => Path::new(path)
            .parent()
            .map(|folder| folder.to_string_lossy().into_owned()),
        Transcript::NotFound { .. } => None,
    }
}

pub(super) fn config_in(set: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    set.filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|home| PathBuf::from(home).join(".claude")))
}

impl Agent for ClaudeCode {
    fn name(&self) -> &'static str {
        PROGRAM
    }

    fn title(&self) -> &'static str {
        "Claude"
    }

    fn hook(&self, hook: Hook, read: Read, ask: Ask) -> Option<Hooked> {
        Some(match hook {
            Hook::Focus => Hooked::Printed(claude_focus::claude_hook(read, ask)),
            Hook::Skills => Hooked::Printed(claude_focus::skills_hook()),
            Hook::Reply => {
                claude_reply::claude_hook(read, ask);
                Hooked::Silent
            }
        })
    }

    fn default_entry(&self) -> Vec<String> {
        DEFAULT_ARGV.iter().map(|word| (*word).to_owned()).collect()
    }

    fn fresh(&self, session: &str) -> Launch {
        Launch::Program {
            argv: vec![PROGRAM.into(), FRESH.into(), session.into()],
        }
    }

    fn session<'vessel>(&self, vessel: &'vessel Vessel) -> Option<&'vessel str> {
        match vessel.launch.as_ref()? {
            Launch::Program { argv } => value(argv, &[FRESH]),
            _ => None,
        }
    }

    fn owns(&self, launch: &Launch) -> bool {
        matches!(launch, Launch::Program { argv } if argv.first().is_some_and(|program| program.to_ascii_lowercase().contains(PROGRAM)))
    }

    fn command(
        &self,
        mut entry: Vec<String>,
        session: &str,
        resume: bool,
        command: Option<&Path>,
        handoff: Option<&Handoff>,
    ) -> Vec<String> {
        let handed = handoff.filter(|_| !resume);
        entry.extend([
            if resume { RESUME } else { FRESH }.to_owned(),
            session.to_owned(),
            "-n".into(),
            NAME.into(),
            "--append-system-prompt".into(),
            claude_focus::rules(),
        ]);
        if let Some(folder) = handed.and_then(readable_folder) {
            entry.push(format!("--add-dir={folder}"));
        }
        entry.extend([
            "--settings".into(),
            settings(command).to_string(),
            "--disallowedTools".into(),
            TASK_TOOLS.into(),
        ]);
        if let Some(handoff) = handed {
            entry.extend([
                "--".into(),
                crate::spoken::app_prompt(&crate::voyager_handoff::words(handoff)),
            ]);
        }
        entry
    }

    fn runs(&self, terminal: &crate::core_shapes::Terminal, session: &str) -> bool {
        terminal.is_live()
            && terminal
                .argv
                .first()
                .is_some_and(|program| program.to_ascii_lowercase().contains(PROGRAM))
            && value(&terminal.argv, &[FRESH, RESUME]) == Some(session)
            && value(&terminal.argv, &["-n"]) == Some(NAME)
    }

    fn server(&self, _: &Vessel) -> Option<Server> {
        None
    }

    fn config_folder(&self) -> Option<PathBuf> {
        config_in(std::env::var_os(CONFIG), std::env::var_os("HOME"))
    }

    fn transcript(&self, config: &Path, id: &str) -> Lookup {
        let projects = config.join(PROJECTS);
        if !transcript::plain(id) {
            return Lookup::NotFound {
                looked_in: projects,
            };
        }
        let wanted = format!("{id}.jsonl");
        let candidates = transcript::subfolders(&projects)
            .into_iter()
            .map(|project| project.join(&wanted))
            .filter(|path| path.is_file());
        transcript::found(candidates, projects.clone())
    }
}

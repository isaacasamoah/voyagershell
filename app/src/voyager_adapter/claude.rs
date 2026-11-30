use super::contract::{
    Agent, Ask, Blocked, FirstPart, Hook, Hooked, Prepared, Read, Terminal, Voyager,
};
use super::{claude_focus, claude_reply};
use crate::speech::Standing;
use crate::voice_parts::SendFailure;
use serde_json::json;
use std::path::Path;
use voyager_contract::{Vessel, launch::Launch};

pub(crate) struct Claude<T>(pub(crate) T);

impl<T: Terminal> Voyager for Claude<T> {
    fn standing(&self) -> Standing {
        self.0.standing()
    }

    fn say(&self, prompt: &str) -> Result<(), SendFailure> {
        self.0.say(prompt)
    }

    fn prepare_rest(&self, first: FirstPart) -> Result<Prepared, Blocked> {
        if first == FirstPart::Ended {
            return Ok(Prepared::Whole);
        }
        let standing = match self.0.standing() {
            Standing::Unknown => self.0.standing(),
            standing => standing,
        };
        if standing == Standing::Blocked {
            return Err(Blocked);
        }
        Ok(Prepared::Interrupted(
            self.0.interrupt().unwrap_or_default(),
        ))
    }
}

const PROGRAM: &str = "claude";
const FRESH: &str = "--session-id";
const RESUME: &str = "--resume";
const NAME: &str = "voyager";
const DEFAULT_ARGV: [&str; 5] = [PROGRAM, "--model", "claude-sonnet-5-5", "--effort", "low"];
const TASK_TOOLS: &str = "TaskCreate,TaskUpdate,TaskList,TaskGet,TodoWrite";
const BACKGROUND: &str = "VOYAGER_BACKGROUND";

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

impl Agent for ClaudeCode {
    fn name(&self) -> &'static str {
        PROGRAM
    }

    fn hook(&self, hook: Hook, read: Read, ask: Ask) -> Hooked {
        match hook {
            Hook::Focus => Hooked::Printed(claude_focus::claude_hook(read, ask)),
            Hook::Skills => Hooked::Printed(claude_focus::skills_hook()),
            Hook::Reply => {
                claude_reply::claude_hook(read, ask);
                Hooked::Silent
            }
        }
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

    fn arguments(&self, session: &str, resume: bool, command: Option<&Path>) -> Vec<String> {
        vec![
            if resume { RESUME } else { FRESH }.to_owned(),
            session.to_owned(),
            "-n".into(),
            NAME.into(),
            "--append-system-prompt".into(),
            super::rules(),
            "--settings".into(),
            settings(command).to_string(),
            "--disallowedTools".into(),
            TASK_TOOLS.into(),
        ]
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
}

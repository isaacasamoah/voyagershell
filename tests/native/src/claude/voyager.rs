use crate::model::Request;
use anyhow::Result;
use serde::Serialize;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

pub const REPLY: &str = "[vy] Stand-in reply.";
pub const RENAMED: &str = "[vy] Renamed.";
pub const SIDE_REPLY: &str = "[vy] Stand-in side reply.";
pub const RENAME_ASK: &str = "case rename";
pub const NAME_ASK: &str = "case name";
const NAMED: &str = "## Who you are\nYou are ";
pub const COMPOUND_ASK: &str = "case compound";
pub const COMPOUND_FILE: &str = "/voyager/home/project/compound-ran";
pub const SUBSTITUTION_ASK: &str = "case substitution";
pub const SUBSTITUTION_FILE: &str = "/voyager/home/project/subst-ran";
const MAIN_TOOL: &str = "Bash";

#[derive(Clone, Debug, Serialize)]
pub struct Seen {
    pub number: usize,
    pub main: bool,
    pub prompt: String,
    pub results: Vec<String>,
    pub called: Option<String>,
}

pub struct Model {
    seen: Arc<Mutex<Vec<Seen>>>,
}

fn field<'a>(prompt: &'a str, name: &str) -> Option<&'a str> {
    prompt
        .split_whitespace()
        .find_map(|word| word.strip_prefix(name)?.strip_prefix('='))
}

fn version(status: &str) -> Value {
    serde_json::from_str::<Value>(status)
        .ok()
        .and_then(|reply| reply.pointer("/status/version").cloned())
        .unwrap_or(Value::Null)
}

pub fn rename_command(program: &str, fleet: &str, name: &str, version: &Value) -> String {
    let request = json!({
        "requestId": format!("claude-rename-{name}"),
        "expectedVersion": version,
        "action": {"operation":"rename","target":{"kind":"fleet","id":fleet},"name":name}
    });
    format!("{program} do workspace '{request}'")
}

pub fn compound_command(program: &str) -> String {
    format!("{program} status && touch {COMPOUND_FILE}")
}

pub fn substitution_command(program: &str) -> String {
    format!("{program} status $(touch {SUBSTITUTION_FILE})")
}

fn script(prompt: &str, results: &[String]) -> Option<String> {
    let program = field(prompt, "command").unwrap_or("voyager");
    if prompt.contains(COMPOUND_ASK) {
        return results.is_empty().then(|| compound_command(program));
    }
    if prompt.contains(SUBSTITUTION_ASK) {
        return results.is_empty().then(|| substitution_command(program));
    }
    if !prompt.contains(RENAME_ASK) {
        return None;
    }
    match results {
        [] => Some(format!("{program} status")),
        [status] => Some(rename_command(
            program,
            field(prompt, "fleet")?,
            field(prompt, "name")?,
            &version(status),
        )),
        _ => None,
    }
}

fn named(history: &str) -> String {
    let name = history
        .rsplit_once(NAMED)
        .and_then(|(_, after)| after.split_once('.'))
        .map_or("nobody", |(name, _)| name);
    format!("[vy] I am {name}.")
}

fn answer(request: Request) -> (Seen, Result<()>) {
    let main = request.tool_names().iter().any(|name| name == MAIN_TOOL);
    let prompt = request.turn_prompt().unwrap_or_default();
    let results = request.results_since_prompt();
    let name = named(&request.history());
    let called = main.then(|| script(&prompt, &results)).flatten();
    let seen = Seen {
        number: request.number,
        main,
        prompt: prompt.clone(),
        results,
        called: called.clone(),
    };
    let answered = match (main, called) {
        (false, _) => request.answer(SIDE_REPLY),
        (true, Some(command)) => request.tool_use(
            MAIN_TOOL,
            &json!({"command":command,"description":"Run the voyager command"}),
        ),
        (true, None) if prompt.contains(RENAME_ASK) => request.answer(RENAMED),
        (true, None) if prompt.contains(NAME_ASK) => request.answer(&name),
        (true, None) => request.answer(REPLY),
    };
    (seen, answered)
}

impl Model {
    pub fn begin(evidence: &Path, default_mode: bool) -> Result<Self> {
        let model = crate::model::Model::listen(&evidence.join("claude-model.jsonl"))?;
        super::write_home(&evidence.join("home"), &model.origin())?;
        if default_mode {
            super::pin_default_mode(&evidence.join("home"))?;
        }
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let kept = seen.clone();
        std::thread::spawn(move || {
            while let Ok(request) = model.next(Duration::from_secs(3600)) {
                let (entry, _) = answer(request);
                kept.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(entry);
            }
        });
        Ok(Self { seen })
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rename_runs_status_then_the_rename_with_its_version_then_stops() {
        let prompt = "[chat] case rename fleet=fleet-2 name=Harbor command=/opt/v/voyager";
        assert_eq!(
            script(prompt, &[]).as_deref(),
            Some("/opt/v/voyager status")
        );
        let renamed = script(prompt, &[r#"{"kind":"status","picture":[],"status":{"vessel":"voyager","terminal":"t1","version":"7","placements":[]}}"#.into()]).unwrap();
        assert!(renamed.starts_with("/opt/v/voyager do workspace '"));
        assert!(renamed.contains(r#""expectedVersion":"7""#));
        assert!(renamed.contains(r#""id":"fleet-2""#) && renamed.contains(r#""name":"Harbor""#));
        assert_eq!(script(prompt, &["a".into(), "b".into()]), None);
    }

    #[test]
    fn the_name_is_the_one_in_the_newest_copy_of_the_prompt() {
        let history = format!("{NAMED}Voyager. More.\n{NAMED}Ada. More.");
        assert_eq!(named(&history), "[vy] I am Ada.");
        assert_eq!(named("hello"), "[vy] I am nobody.");
    }

    #[test]
    fn the_bare_name_is_used_unless_the_prompt_names_a_command() {
        assert_eq!(
            script("case rename fleet=f name=n", &[]).as_deref(),
            Some("voyager status")
        );
        assert_eq!(
            script("case compound", &[]).as_deref(),
            Some("voyager status && touch /voyager/home/project/compound-ran")
        );
        assert_eq!(script("case compound", &["x".into()]), None);
        assert_eq!(
            script("case substitution", &[]).as_deref(),
            Some("voyager status $(touch /voyager/home/project/subst-ran)")
        );
        assert_eq!(script("hello", &[]), None);
    }
}

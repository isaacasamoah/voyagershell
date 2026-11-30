use anyhow::{Context, Result};
use serde_json::json;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

pub const FIRST_REPLY: &str = "[vy] ready";
pub const REPLY: &str = "[vy] Stand-in reply.";
pub const STATUS_ASK: &str = "case voyager status";
const TITLE_ASK: &str = "Generate a concise";

#[derive(Clone, Debug)]
pub struct Seen {
    pub users: Vec<String>,
    pub developers: Vec<String>,
    pub outputs: Vec<String>,
}

pub struct Model {
    seen: Arc<Mutex<Vec<Seen>>>,
    command: Arc<Mutex<Option<String>>>,
}

fn launches(profile: &Path) -> Result<()> {
    fs::create_dir_all(profile)?;
    let entries = json!({
        "default": "terminal",
        "entries": [
            {"id": "terminal", "name": "Terminal", "launch": {"kind": "terminal"}},
            {"id": "voyager", "name": "Voyager", "launch": {"kind": "codex", "permissions": "read-only"}}
        ]
    });
    fs::write(
        profile.join("launches.json"),
        serde_json::to_vec_pretty(&entries)?,
    )
    .context("The Codex Voyager entry was not written")
}

impl Model {
    pub fn begin(evidence: &Path, profile: &Path) -> Result<Self> {
        let model = crate::model::Model::listen(&evidence.join("codex-model.jsonl"))?;
        super::write_home(&evidence.join("home"), &model.base_url())?;
        launches(profile)?;
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let kept = seen.clone();
        let command: Arc<Mutex<Option<String>>> = Arc::default();
        let queued = command.clone();
        std::thread::spawn(move || {
            while let Ok(request) = model.next(Duration::from_secs(3600)) {
                let users = request.user_texts();
                let entry = Seen {
                    users: users.clone(),
                    developers: request.developer_texts(),
                    outputs: request.outputs(),
                };
                let last = users.last().cloned().unwrap_or_default();
                let fresh = entry.outputs.is_empty();
                kept.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(entry);
                let answered = if users.iter().any(|text| text.contains(TITLE_ASK)) {
                    request.reply("Stand-in title")
                } else if last.contains(STATUS_ASK) && fresh {
                    let next = queued
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .take()
                        .unwrap_or_else(|| "voyager status".into());
                    request.command(&next, false)
                } else if last.contains("Reply with only [vy] ready") {
                    request.reply(FIRST_REPLY)
                } else {
                    request.reply(REPLY)
                };
                if answered.is_err() {
                    continue;
                }
            }
        });
        Ok(Self { seen, command })
    }

    pub fn run_next(&self, command: String) {
        *self.command.lock().unwrap_or_else(PoisonError::into_inner) = Some(command);
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

use anyhow::{Context, Result};
use serde_json::json;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

pub const FIRST_REPLY: &str = "[vy] ready";
pub const REPLY: &str = "[vy] Stand-in reply.";
pub const STATUS_ASK: &str = "case voyager status";
pub const SPOKEN_REPLY: &str = "[vy] The stand-in heard you.";
pub const WHOLE_REPLY: &str = "[vy] The stand-in heard the whole request.";
pub const FIRST_PART_REPLY: &str = "[vy] The stand-in answered only the first part.";
pub const CHAT_HOLD: &str = "case chat hold";
pub const CHAT_STEER: &str = "case chat steer";
pub const CHAT_BOTH_REPLY: &str = "[vy] The stand-in read both chat messages.";
pub const CHAT_FIRST_REPLY: &str = "[vy] The stand-in answered only the first chat message.";
pub const CHAT_DONE: &str = "chat-hold-slept";
const CHAT_COMMAND: &str = "sleep 8; echo chat-hold-slept";
const SLOW_WORD: &str = "roadmap";
const SLOW_COMMAND: &str = "sleep 8; echo first-part-slept";
const SLOW_DONE: &str = "first-part-slept";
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
    first_parts: Arc<Mutex<u32>>,
}

fn launches(profile: &Path) -> Result<()> {
    fs::create_dir_all(profile)?;
    let entries = json!({
        "default": "terminal",
        "entries": [
            {"id": "terminal", "name": "Terminal", "launch": {"kind": "terminal"}},
            {"id": "voyager", "name": "Voyager", "launch": {"kind": "codex"}}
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
        let first_parts: Arc<Mutex<u32>> = Arc::default();
        let answered_first = first_parts.clone();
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
                let slept = entry
                    .outputs
                    .iter()
                    .any(|output| output.contains(SLOW_DONE));
                let chat_slept = entry
                    .outputs
                    .iter()
                    .any(|output| output.contains(CHAT_DONE));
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
                } else if last.contains(CHAT_STEER) {
                    request.reply(CHAT_BOTH_REPLY)
                } else if last.contains(CHAT_HOLD) && !chat_slept {
                    request.command(CHAT_COMMAND, false)
                } else if last.contains(CHAT_HOLD) {
                    request.reply(CHAT_FIRST_REPLY)
                } else if last.contains("[spoken] [whole]") {
                    request.reply(WHOLE_REPLY)
                } else if last.starts_with("[spoken]") && last.to_lowercase().contains(SLOW_WORD) {
                    if !slept {
                        request.command(SLOW_COMMAND, false)
                    } else {
                        let replied = request.reply(FIRST_PART_REPLY);
                        *answered_first
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner) += 1;
                        replied
                    }
                } else if last.starts_with("[spoken]") {
                    request.reply(SPOKEN_REPLY)
                } else {
                    request.reply(REPLY)
                };
                if answered.is_err() {
                    continue;
                }
            }
        });
        Ok(Self {
            seen,
            command,
            first_parts,
        })
    }

    pub fn run_next(&self, command: String) {
        *self.command.lock().unwrap_or_else(PoisonError::into_inner) = Some(command);
    }

    pub fn first_parts_answered(&self) -> u32 {
        *self
            .first_parts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

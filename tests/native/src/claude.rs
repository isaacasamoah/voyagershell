use crate::model::{FAKE_KEY, Request, Wire, answer_json, record};
use crate::sandbox;
use crate::system::Pinned;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::net::TcpStream;
use std::path::{Path, PathBuf};

pub mod selftest;
pub mod voyager;

pub const PACKAGE: &str = "/voyager/claude";
pub const ENTRYPOINT: &str = "bin/claude.exe";
const NAME: &str = "@anthropic-ai/claude-code";
const MODEL: &str = "stand-in-model";

#[derive(Deserialize)]
struct Manifest {
    name: String,
    version: String,
    bin: BTreeMap<String, String>,
}

pub struct Package {
    pub folder: PathBuf,
    pub version: String,
    pub entry: Pinned,
}

impl Package {
    pub fn open(folder: &Path, sha256: &str) -> Result<Self> {
        let folder = fs::canonicalize(folder)
            .with_context(|| format!("Claude package {} is not readable", folder.display()))?;
        let manifest: Manifest = serde_json::from_slice(
            &fs::read(folder.join("package.json"))
                .context("The Claude package has no package.json")?,
        )
        .context("package.json is not an npm package manifest")?;
        ensure!(
            manifest.name == NAME
                && manifest.bin.get("claude").map(String::as_str) == Some(ENTRYPOINT),
            "The package {} with entrypoint {:?} is not the Claude Code package the sandbox binds",
            manifest.name,
            manifest.bin.get("claude")
        );
        let entry = Pinned::check(&folder.join(ENTRYPOINT), sha256).context("Claude")?;
        ensure!(
            entry.path.starts_with(&folder),
            "The Claude entrypoint leaves its package"
        );
        Ok(Self {
            folder,
            version: manifest.version,
            entry,
        })
    }

    pub fn evidence(&self) -> Value {
        json!({"folder":self.folder,"version":self.version,"sha256":self.entry.sha256})
    }
}

pub fn entry_in(folder: &Path, sha256: &str) -> Pinned {
    Pinned {
        path: folder.join(ENTRYPOINT),
        sha256: sha256.to_ascii_lowercase(),
    }
}

pub fn bound_entry(sha256: &str) -> Pinned {
    entry_in(Path::new(PACKAGE), sha256)
}

pub fn write_home(home: &Path, origin: &str) -> Result<PathBuf> {
    let config = home.join(".claude");
    fs::create_dir_all(&config)?;
    let state = json!({
        "hasCompletedOnboarding": true,
        "theme": "dark",
        "autoUpdates": false,
        "customApiKeyResponses": {"approved": [&FAKE_KEY[FAKE_KEY.len() - 20..]], "rejected": []},
        "projects": {sandbox::PROJECT: {"hasTrustDialogAccepted": true, "hasCompletedProjectOnboarding": true}}
    });
    fs::write(
        home.join(".claude.json"),
        serde_json::to_vec_pretty(&state)?,
    )?;
    let settings = json!({"env": {
        "ANTHROPIC_BASE_URL": origin,
        "ANTHROPIC_API_KEY": FAKE_KEY,
        "DISABLE_AUTOUPDATER": "1",
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1"
    }});
    let path = config.join("settings.json");
    fs::write(&path, serde_json::to_vec_pretty(&settings)?)?;
    Ok(path)
}

pub fn pin_default_mode(home: &Path) -> Result<()> {
    let config = home.join(".claude");
    let path = config.join("settings.json");
    let mut settings: Value = serde_json::from_slice(&fs::read(&path)?)?;
    settings["permissions"] = json!({"defaultMode": "default"});
    fs::write(&path, serde_json::to_vec_pretty(&settings)?)?;
    let path = home.join(".claude.json");
    let mut state: Value = serde_json::from_slice(&fs::read(&path)?)?;
    state["hasSeenAutoDefaultNudge"] = json!(true);
    fs::write(&path, serde_json::to_vec_pretty(&state)?)?;
    Ok(())
}

fn event(stream: &mut TcpStream, kind: &str, mut data: Value) -> Result<()> {
    data["type"] = json!(kind);
    write!(stream, "event: {kind}\ndata: {data}\n\n")?;
    Ok(stream.flush()?)
}

fn content(message: &Value) -> Vec<Value> {
    match message.get("content") {
        Some(Value::String(text)) => vec![json!({"type":"text","text":text})],
        Some(Value::Array(parts)) => parts.clone(),
        _ => Vec::new(),
    }
}

fn results<'a>(messages: impl Iterator<Item = &'a Value>) -> Vec<(String, String)> {
    messages
        .flat_map(content)
        .filter(|part| part.get("type").and_then(Value::as_str) == Some("tool_result"))
        .map(|part| {
            let id = part
                .get("tool_use_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let text = match part.get("content") {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Array(pieces)) => pieces
                    .iter()
                    .filter_map(|piece| piece.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => String::new(),
            };
            (id, text)
        })
        .collect()
}

#[derive(Clone, Copy)]
enum Block<'a> {
    Text(&'a str),
    Tool { name: &'a str, input: &'a Value },
}

impl Request {
    fn messages(&self) -> impl Iterator<Item = &Value> {
        self.body
            .get("messages")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    }

    pub fn streams(&self) -> bool {
        self.body.get("stream").and_then(Value::as_bool) == Some(true)
    }

    pub fn tool_names(&self) -> Vec<String> {
        self.body
            .get("tools")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|tool| tool.get("name").and_then(Value::as_str))
            .map(str::to_owned)
            .collect()
    }

    pub fn system_text(&self) -> String {
        match self.body.get("system") {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Array(parts)) => parts
                .iter()
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        }
    }

    pub fn history(&self) -> String {
        self.messages()
            .filter_map(|message| message.get("content"))
            .flat_map(|content| match content {
                Value::String(text) => vec![text.as_str()],
                other => other
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .collect(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn last_user_text(&self) -> Option<String> {
        let last = self
            .messages()
            .filter(|message| message.get("role").and_then(Value::as_str) == Some("user"))
            .last()?;
        let texts: Vec<String> = content(last)
            .iter()
            .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .map(str::to_owned)
            .collect();
        Some(texts.join("\n"))
    }

    fn prompt_at(&self) -> Option<usize> {
        let messages: Vec<&Value> = self.messages().collect();
        messages.iter().rposition(|message| {
            let parts = content(message);
            message.get("role").and_then(Value::as_str) == Some("user")
                && !parts.is_empty()
                && parts
                    .iter()
                    .all(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                && !parts.iter().all(|part| {
                    part.get("text")
                        .and_then(Value::as_str)
                        .is_some_and(|text| text.trim_end().ends_with("</system-reminder>"))
                })
        })
    }

    pub fn turn_prompt(&self) -> Option<String> {
        let at = self.prompt_at()?;
        let message = self.messages().nth(at)?;
        Some(
            content(message)
                .iter()
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }

    pub fn results_since_prompt(&self) -> Vec<String> {
        let skip = self.prompt_at().map_or(0, |at| at + 1);
        results(self.messages().skip(skip))
            .into_iter()
            .map(|(_, text)| text)
            .collect()
    }

    pub fn tool_results(&self) -> Vec<(String, String)> {
        results(self.messages())
    }

    pub fn answer(self, text: &str) -> Result<()> {
        self.message(Block::Text(text))
    }

    pub fn tool_use(self, name: &str, input: &Value) -> Result<()> {
        self.message(Block::Tool { name, input })
    }

    fn message(self, block: Block<'_>) -> Result<()> {
        ensure!(
            self.wire == Wire::Messages,
            "A Messages reply was asked of a Responses request"
        );
        let number = self.number;
        let id = format!("msg_{number}");
        let model = self
            .body
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or(MODEL)
            .to_owned();
        let (whole, stop, logged) = match block {
            Block::Text(text) => (
                json!({"type":"text","text":text}),
                "end_turn",
                json!({"number":number,"replied":text}),
            ),
            Block::Tool { name, input } => (
                json!({"type":"tool_use","id":format!("toolu_{number}"),"name":name,"input":input}),
                "tool_use",
                json!({"number":number,"toolUse":{"id":format!("toolu_{number}"),"name":name,"input":input}}),
            ),
        };
        let usage = json!({"input_tokens":10,"output_tokens":5,"cache_creation_input_tokens":0,"cache_read_input_tokens":0});
        if !self.streams() {
            let reply = json!({"id":id,"type":"message","role":"assistant","model":model,"content":[whole],"stop_reason":stop,"stop_sequence":null,"usage":usage});
            answer_json(self.stream, &reply)?;
            record(&self.log, logged);
            return Ok(());
        }
        let mut stream = self.stream;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\nconnection: close\r\n\r\n"
        )?;
        event(
            &mut stream,
            "message_start",
            json!({"message":{"id":id,"type":"message","role":"assistant","model":model,"content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":10,"output_tokens":1,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}),
        )?;
        match block {
            Block::Text(text) => {
                event(
                    &mut stream,
                    "content_block_start",
                    json!({"index":0,"content_block":{"type":"text","text":""}}),
                )?;
                for (index, word) in text.split(' ').enumerate() {
                    let piece = if index == 0 {
                        word.to_owned()
                    } else {
                        format!(" {word}")
                    };
                    event(
                        &mut stream,
                        "content_block_delta",
                        json!({"index":0,"delta":{"type":"text_delta","text":piece}}),
                    )?;
                }
            }
            Block::Tool { name, input } => {
                event(
                    &mut stream,
                    "content_block_start",
                    json!({"index":0,"content_block":{"type":"tool_use","id":format!("toolu_{number}"),"name":name,"input":{}}}),
                )?;
                event(
                    &mut stream,
                    "content_block_delta",
                    json!({"index":0,"delta":{"type":"input_json_delta","partial_json":input.to_string()}}),
                )?;
            }
        }
        event(&mut stream, "content_block_stop", json!({"index":0}))?;
        event(
            &mut stream,
            "message_delta",
            json!({"delta":{"stop_reason":stop,"stop_sequence":null},"usage":{"output_tokens":5}}),
        )?;
        event(&mut stream, "message_stop", json!({}))?;
        record(&self.log, logged);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_entrypoint_changed_during_the_run_fails_its_after_check() {
        let folder =
            std::env::temp_dir().join(format!("voyager-claude-entry-{}", std::process::id()));
        fs::create_dir_all(folder.join("bin")).unwrap();
        fs::write(folder.join(ENTRYPOINT), "the pinned build").unwrap();
        let sha256 = crate::system::digest(&folder.join(ENTRYPOINT)).unwrap();
        let entry = entry_in(&folder, &sha256);
        assert!(entry.verify().is_ok());
        fs::write(folder.join(ENTRYPOINT), "another build").unwrap();
        assert!(entry.verify().is_err());
        fs::remove_dir_all(folder).unwrap();
    }
}

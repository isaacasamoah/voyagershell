use crate::sandbox;
use crate::system::Pinned;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread::sleep;
use std::time::{Duration, Instant};

pub mod selftest;
pub mod voyager;

pub const PACKAGE: &str = "/voyager/codex";
pub const ENTRYPOINT: &str = "/voyager/codex/bin/codex";
pub const SERVER_SOCKET: &str = "/voyager/runtime/codex.sock";
const WAIT: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
struct Manifest {
    #[serde(rename = "layoutVersion")]
    layout: u32,
    version: String,
    entrypoint: String,
}

pub struct Package {
    pub folder: PathBuf,
    pub version: String,
    pub entry: Pinned,
}

impl Package {
    pub fn open(folder: &Path, sha256: &str) -> Result<Self> {
        let folder = fs::canonicalize(folder)
            .with_context(|| format!("Codex package {} is not readable", folder.display()))?;
        let manifest: Manifest = serde_json::from_slice(
            &fs::read(folder.join("codex-package.json"))
                .context("The Codex package has no codex-package.json")?,
        )
        .context("codex-package.json is not the package layout")?;
        ensure!(
            manifest.layout == 1 && manifest.entrypoint == "bin/codex",
            "The Codex package layout {} with entrypoint {} is not the one the sandbox binds",
            manifest.layout,
            manifest.entrypoint
        );
        let entry = Pinned::check(&folder.join("bin/codex"), sha256).context("Codex")?;
        ensure!(
            entry.path.starts_with(&folder),
            "The Codex entrypoint leaves its package"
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

pub fn write_home(home: &Path, model: &str) -> Result<PathBuf> {
    let codex = home.join(".codex");
    fs::create_dir_all(&codex)?;
    let config = format!(
        r#"model = "stand-in-model"
model_provider = "stand-in"
check_for_update_on_startup = false

[model_providers.stand-in]
name = "stand-in"
base_url = "{model}"
wire_api = "responses"

[projects."{project}"]
trust_level = "trusted"

[tui]
screen_reader_detection_done = true
"#,
        project = sandbox::PROJECT
    );
    let path = codex.join("config.toml");
    fs::write(&path, config)?;
    Ok(path)
}

pub struct Server {
    child: Child,
}

impl Server {
    pub fn start(log: &Path) -> Result<Self> {
        let child = Command::new(ENTRYPOINT)
            .args(["app-server", "--listen", &format!("unix://{SERVER_SOCKET}")])
            .current_dir(sandbox::PROJECT)
            .stdin(Stdio::null())
            .stdout(fs::File::create(log.with_extension("out"))?)
            .stderr(fs::File::create(log)?)
            .spawn()
            .context("The Codex server did not start")?;
        let mut server = Self { child };
        let started = Instant::now();
        while !Path::new(SERVER_SOCKET).exists() {
            if let Some(status) = server.child.try_wait()? {
                bail!("The Codex server ended before it listened: {status}");
            }
            if started.elapsed() > WAIT {
                server.stop();
                bail!("The Codex server did not listen within {WAIT:?}");
            }
            sleep(Duration::from_millis(20));
        }
        Ok(server)
    }

    pub fn stop(&mut self) -> Option<String> {
        let _ = self.child.kill();
        let ended = self.child.wait().err().map(|error| error.to_string());
        let _ = fs::remove_file(SERVER_SOCKET);
        ended
    }
}

pub struct Client {
    stream: UnixStream,
    messages: Receiver<Value>,
    next: u64,
    seed: u64,
    notes: Vec<Value>,
    turns: Turns,
    record: fs::File,
}

#[derive(Debug, Default)]
pub struct Turns {
    started: BTreeSet<String>,
    completed: BTreeSet<String>,
}

impl Turns {
    pub fn is_open(&self, turn: &str) -> bool {
        self.started.contains(turn) && !self.completed.contains(turn)
    }
}

pub fn turn_of(message: &Value) -> Option<&str> {
    message
        .pointer("/params/turnId")
        .or_else(|| message.pointer("/params/turn/id"))
        .and_then(Value::as_str)
}

fn exact(stream: &mut impl Read, size: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn frames(mut stream: UnixStream, sender: mpsc::Sender<Value>) -> Result<()> {
    let mut message = Vec::new();
    loop {
        let head = exact(&mut stream, 2)?;
        let size = match head[1] & 0x7f {
            126 => u16::from_be_bytes(exact(&mut stream, 2)?.try_into().unwrap_or_default()).into(),
            127 => u64::from_be_bytes(exact(&mut stream, 8)?.try_into().unwrap_or_default()),
            size => u64::from(size),
        };
        ensure!(head[1] & 0x80 == 0, "The Codex server masked a frame");
        let data = exact(&mut stream, usize::try_from(size)?)?;
        match head[0] & 0x0f {
            0x8 => return Ok(()),
            0x9 | 0xa => continue,
            _ => message.extend(data),
        }
        if head[0] & 0x80 != 0 {
            let value = serde_json::from_slice(&message).unwrap_or(Value::Null);
            message.clear();
            if sender.send(value).is_err() {
                return Ok(());
            }
        }
    }
}

impl Client {
    pub fn connect(path: &str, record: &Path) -> Result<Self> {
        let mut stream = UnixStream::connect(path)?;
        write!(
            stream,
            "GET / HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dm95YWdlci1zdGFuZC1pbg==\r\nSec-WebSocket-Version: 13\r\n\r\n"
        )?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut status = String::new();
        reader.read_line(&mut status)?;
        ensure!(
            status.starts_with("HTTP/1.1 101"),
            "The Codex server refused the socket upgrade: {}",
            status.trim()
        );
        loop {
            let mut line = String::new();
            reader.read_line(&mut line)?;
            if line.trim().is_empty() {
                break;
            }
        }
        ensure!(
            reader.buffer().is_empty(),
            "The Codex server sent a frame before the upgrade ended"
        );
        let (sender, messages) = mpsc::channel();
        let read = stream.try_clone()?;
        std::thread::spawn(move || frames(read, sender));
        Ok(Self {
            stream,
            messages,
            next: 1,
            seed: u64::from(std::process::id()) | 1,
            notes: Vec::new(),
            turns: Turns::default(),
            record: fs::File::create(record)?,
        })
    }

    fn mask(&mut self) -> [u8; 4] {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed.to_be_bytes()[..4].try_into().unwrap_or_default()
    }

    fn send(&mut self, value: &Value) -> Result<()> {
        let _ = writeln!(self.record, "{}", json!({ "sent": value }));
        let data = value.to_string().into_bytes();
        let mut frame = vec![0x81];
        match data.len() {
            size @ 0..126 => frame.push(0x80 | u8::try_from(size)?),
            size @ 126..65536 => {
                frame.push(0x80 | 126);
                frame.extend(u16::try_from(size)?.to_be_bytes());
            }
            size => {
                frame.push(0x80 | 127);
                frame.extend(u64::try_from(size)?.to_be_bytes());
            }
        }
        let mask = self.mask();
        frame.extend(mask);
        frame.extend(
            data.iter()
                .zip(mask.iter().cycle())
                .map(|(byte, key)| byte ^ key),
        );
        Ok(self.stream.write_all(&frame)?)
    }

    pub fn notify(&mut self, method: &str) -> Result<()> {
        self.send(&json!({ "method": method }))
    }

    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.next;
        self.next += 1;
        self.send(&json!({"id":id,"method":method,"params":params}))?;
        loop {
            let message = self.receive()?;
            if message.get("id").and_then(Value::as_u64) == Some(id)
                && message.get("method").is_none()
            {
                if let Some(error) = message.get("error") {
                    bail!("The Codex server refused {method}: {error}");
                }
                return message
                    .get("result")
                    .cloned()
                    .with_context(|| format!("The Codex server answered {method} with no result"));
            }
            self.notes.push(message);
        }
    }

    fn receive(&mut self) -> Result<Value> {
        let message = self
            .messages
            .recv_timeout(WAIT)
            .context("The Codex server sent nothing in time")?;
        self.observe(&message);
        Ok(message)
    }

    fn observe(&mut self, message: &Value) {
        let _ = writeln!(self.record, "{}", json!({ "received": message }));
        match message.get("method").and_then(Value::as_str) {
            Some("turn/started") => {
                if let Some(turn) = turn_of(message) {
                    self.turns.started.insert(turn.to_owned());
                }
            }
            Some("turn/completed") => {
                if let Some(turn) = turn_of(message) {
                    self.turns.completed.insert(turn.to_owned());
                }
            }
            _ => {}
        }
    }

    fn noted(&mut self, method: &str) -> Option<Value> {
        let index = self
            .notes
            .iter()
            .position(|note| note.get("method").and_then(Value::as_str) == Some(method))?;
        Some(self.notes.remove(index))
    }

    pub fn until(&mut self, method: &str) -> Result<Value> {
        if let Some(message) = self.noted(method) {
            return Ok(message);
        }
        loop {
            let message = self.receive()?;
            if message.get("method").and_then(Value::as_str) == Some(method) {
                return Ok(message);
            }
            self.notes.push(message);
        }
    }

    pub fn poll(&mut self, method: &str, wait: Duration) -> Result<Option<Value>> {
        if let Some(message) = self.noted(method) {
            return Ok(Some(message));
        }
        let message = match self.messages.recv_timeout(wait) {
            Ok(message) => message,
            Err(mpsc::RecvTimeoutError::Timeout) => return Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                bail!("The Codex server closed the socket")
            }
        };
        self.observe(&message);
        if message.get("method").and_then(Value::as_str) == Some(method) {
            return Ok(Some(message));
        }
        self.notes.push(message);
        Ok(None)
    }

    pub fn respond(&mut self, request: &Value, result: Value) -> Result<()> {
        let id = request
            .get("id")
            .cloned()
            .context("The Codex server's request has no id")?;
        self.send(&json!({"id":id,"result":result}))
    }

    pub fn turns(&self) -> &Turns {
        &self.turns
    }

    pub fn until_turn(&mut self, method: &str, turn: &str) -> Result<Value> {
        loop {
            let message = self.until(method)?;
            if turn_of(&message) == Some(turn) {
                return Ok(message);
            }
        }
    }
}

pub fn reply_of(completed: &Value) -> Option<String> {
    completed
        .pointer("/params/turn/items")?
        .as_array()?
        .iter()
        .rev()
        .find(|item| item.get("type").and_then(Value::as_str) == Some("agentMessage"))?
        .get("text")?
        .as_str()
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alone::{alone, executable};
    use crate::system;

    fn package(manifest: &str) -> Result<PathBuf> {
        let folder = std::env::temp_dir().join(format!(
            "codex-package-{}-{}",
            std::process::id(),
            system::stamp()
        ));
        fs::create_dir_all(folder.join("bin"))?;
        fs::write(folder.join("codex-package.json"), manifest)?;
        let entry = folder.join("bin/codex");
        executable(&entry, "#!/bin/sh\n")?;
        Ok(folder)
    }

    const LAYOUT: &str = r#"{"layoutVersion":1,"version":"0.167.0","entrypoint":"bin/codex"}"#;

    #[test]
    fn a_package_opens_only_with_its_layout_and_the_pinned_entrypoint() -> Result<()> {
        alone(|| {
            let folder = package(LAYOUT)?;
            let sha = system::digest(&folder.join("bin/codex"))?;
            assert_eq!(Package::open(&folder, &sha)?.version, "0.167.0");
            let wrong = "0".repeat(64);
            assert!(
                format!(
                    "{:#}",
                    Package::open(&folder, &wrong).err().context("opened")?
                )
                .contains("SHA256 disagrees")
            );
            fs::write(
                folder.join("codex-package.json"),
                r#"{"layoutVersion":1,"version":"0.167.0","entrypoint":"codex"}"#,
            )?;
            assert!(Package::open(&folder, &sha).is_err());
            fs::remove_dir_all(folder)?;
            Ok(())
        })
    }

    #[test]
    fn the_home_points_codex_at_the_stand_in_and_trusts_only_the_project() -> Result<()> {
        alone(|| {
            let home = package(LAYOUT)?;
            let config = fs::read_to_string(write_home(&home, "http://127.0.0.1:4242/v1")?)?;
            let parsed: toml::Table = toml::from_str(&config)?;
            assert_eq!(parsed["model_provider"].as_str(), Some("stand-in"));
            assert_eq!(
                parsed["model_providers"]["stand-in"]["base_url"].as_str(),
                Some("http://127.0.0.1:4242/v1")
            );
            let projects = parsed["projects"].as_table().context("projects")?;
            assert_eq!(projects.keys().collect::<Vec<_>>(), [sandbox::PROJECT]);
            assert!(!config.contains("hooks"));
            assert!(!config.to_ascii_lowercase().contains("key"));
            fs::remove_dir_all(home)?;
            Ok(())
        })
    }

    #[test]
    fn a_turn_is_open_only_after_its_own_start_and_before_its_own_completion() {
        let mut turns = Turns::default();
        assert!(!turns.is_open("held"), "the turn has not started");
        turns.started.insert("first".into());
        turns.completed.insert("first".into());
        turns.started.insert("held".into());
        assert!(
            turns.is_open("held"),
            "another turn's completion is not this one's"
        );
        turns.completed.insert("held".into());
        assert!(!turns.is_open("held"), "the turn has completed");
        assert_eq!(turn_of(&json!({"params":{"turnId":"a"}})), Some("a"));
        assert_eq!(turn_of(&json!({"params":{"turn":{"id":"b"}}})), Some("b"));
    }

    #[test]
    fn the_reply_is_the_last_agent_message_of_the_completed_turn() {
        let completed = json!({"method":"turn/completed","params":{"turn":{"items":[
            {"type":"userMessage","text":"hi"},
            {"type":"agentMessage","text":"first"},
            {"type":"agentMessage","text":"last"}
        ]}}});
        assert_eq!(reply_of(&completed).as_deref(), Some("last"));
        assert_eq!(reply_of(&json!({"params":{"turn":{"items":[]}}})), None);
    }
}

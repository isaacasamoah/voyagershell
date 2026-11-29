use crate::model::Model;
use crate::sandbox::{self, Resource, Sandbox};
use crate::system::{self, Pinned};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread::sleep;
use std::time::{Duration, Instant};

pub const PACKAGE: &str = "/voyager/codex";
pub const ENTRYPOINT: &str = "/voyager/codex/bin/codex";
pub const SERVER_SOCKET: &str = "/voyager/runtime/codex.sock";
const CODEX_HOME: &str = "/voyager/home/.codex";
const RULES: &str = "STAND-IN RULES: start every reply with [vy].";
const REPLY: &str = "[vy] Stand-in reply.";
const RAN: &str = "ran";
const WAIT: Duration = Duration::from_secs(30);
const LIMITS: &str = "The model is a loopback stand-in that speaks the Responses streaming wire. It fakes the words, the timing and the tool calls, and cannot show how a real model behaves, real latency or a sign-in. Linux only.";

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
    pub fn connect(path: &str) -> Result<Self> {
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
        })
    }

    fn mask(&mut self) -> [u8; 4] {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed.to_be_bytes()[..4].try_into().unwrap_or_default()
    }

    fn send(&mut self, value: &Value) -> Result<()> {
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

    fn receive(&self) -> Result<Value> {
        self.messages
            .recv_timeout(WAIT)
            .context("The Codex server sent nothing in time")
    }

    pub fn until(&mut self, method: &str) -> Result<Value> {
        if let Some(index) = self
            .notes
            .iter()
            .position(|note| note.get("method").and_then(Value::as_str) == Some(method))
        {
            return Ok(self.notes.remove(index));
        }
        loop {
            let message = self.receive()?;
            if message.get("method").and_then(Value::as_str) == Some(method) {
                return Ok(message);
            }
            self.notes.push(message);
        }
    }
}

fn credential_request(model: &str) -> Result<()> {
    let address = model
        .strip_prefix("http://")
        .and_then(|rest| rest.strip_suffix("/v1"))
        .context("The stand-in model's address is not a plain loopback URL")?;
    let mut stream = std::net::TcpStream::connect(address)?;
    write!(
        stream,
        "GET /v1/models HTTP/1.1\r\nhost: stand-in\r\nauthorization: Bearer stand-in-control\r\nconnection: close\r\n\r\n"
    )?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer)?;
    ensure!(
        answer.starts_with("HTTP/1.1 200"),
        "The stand-in model did not answer the control's request"
    );
    Ok(())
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

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    OtherReply,
    NoCommand,
    LateCredential,
}

#[derive(Clone, Copy)]
struct Exchange {
    name: &'static str,
    fault: Fault,
    expected_unmet: Option<&'static str>,
}

const EXCHANGES: [Exchange; 4] = [
    Exchange {
        name: "turn",
        fault: Fault::None,
        expected_unmet: None,
    },
    Exchange {
        name: "other-reply",
        fault: Fault::OtherReply,
        expected_unmet: Some("reply-reached-the-client"),
    },
    Exchange {
        name: "no-command",
        fault: Fault::NoCommand,
        expected_unmet: Some("command-ran-in-the-sandbox"),
    },
    Exchange {
        name: "late-credential",
        fault: Fault::LateCredential,
        expected_unmet: Some("no-credential-was-sent"),
    },
];

#[derive(Serialize)]
struct Check {
    name: &'static str,
    met: bool,
    detail: Value,
}

#[derive(Serialize)]
struct Stage {
    stage: &'static str,
    control: bool,
    passed: bool,
    checks: Vec<Check>,
}

fn check(checks: &mut Vec<Check>, name: &'static str, met: bool, detail: Value) {
    checks.push(Check { name, met, detail });
}

fn exchange(model: &Model, exchange: Exchange, evidence: &Path) -> Result<Vec<Check>> {
    let mut checks = Vec::new();
    let marker = Path::new(sandbox::PROJECT).join(format!("{}-ran.txt", exchange.name));
    let credentials = model.credentials();
    let mut server = Server::start(&evidence.join(format!("codex-server-{}.log", exchange.name)))?;
    let outcome = (|| -> Result<()> {
        let mut client = Client::connect(SERVER_SOCKET)?;
        let hello = client.call(
            "initialize",
            json!({"clientInfo":{"name":"voyager_verification","version":"0"},"capabilities":{"experimentalApi":true}}),
        )?;
        check(
            &mut checks,
            "codex-home-is-the-sandbox-home",
            hello.get("codexHome").and_then(Value::as_str) == Some(CODEX_HOME),
            hello.get("codexHome").cloned().unwrap_or(Value::Null),
        );
        client.notify("initialized")?;
        let thread = client.call(
            "thread/start",
            json!({"cwd":sandbox::PROJECT,"approvalPolicy":"never","sandbox":"danger-full-access","developerInstructions":RULES}),
        )?;
        let thread = thread
            .pointer("/thread/id")
            .and_then(Value::as_str)
            .context("thread/start gave no thread id")?
            .to_owned();
        client.call(
            "turn/start",
            json!({"threadId":thread,"input":[{"type":"text","text":"hello"}]}),
        )?;
        let request = model.next(WAIT)?;
        check(
            &mut checks,
            "rules-reached-the-model",
            request
                .developer_texts()
                .iter()
                .any(|text| text.contains(RULES)),
            json!(request.number),
        );
        check(
            &mut checks,
            "prompt-reached-the-model",
            request.user_texts().iter().any(|text| text == "hello"),
            json!(request.user_texts().last()),
        );
        request.reply(if exchange.fault == Fault::OtherReply {
            "[vy] Other words."
        } else {
            REPLY
        })?;
        let reply = reply_of(&client.until("turn/completed")?);
        if exchange.fault == Fault::LateCredential {
            credential_request(&model.base_url())?;
        }
        check(
            &mut checks,
            "reply-reached-the-client",
            reply.as_deref() == Some(REPLY),
            json!(reply),
        );
        let command = format!("printf {RAN} > {}", marker.display());
        client.call(
            "turn/start",
            json!({"threadId":thread,"input":[{"type":"text","text":"run the command"}]}),
        )?;
        let request = model.next(WAIT)?;
        if exchange.fault == Fault::NoCommand {
            request.reply("[vy] Nothing ran.")?;
        } else {
            request.command(&command, false)?;
            let after = model.next(WAIT)?;
            check(
                &mut checks,
                "command-output-reached-the-model",
                !after.outputs().is_empty(),
                json!(after.outputs()),
            );
            after.reply("[vy] Done.")?;
        }
        client.until("turn/completed")?;
        let ran = fs::read_to_string(&marker).unwrap_or_default();
        check(
            &mut checks,
            "command-ran-in-the-sandbox",
            ran == RAN,
            json!(ran),
        );
        let sent = model.credentials() - credentials;
        check(
            &mut checks,
            "no-credential-was-sent",
            sent == 0,
            json!({ "requestsWithAuthorization": sent }),
        );
        Ok(())
    })();
    if let Some(error) = server.stop() {
        bail!("The Codex server did not end: {error}");
    }
    outcome?;
    Ok(checks)
}

fn judged(exchange: Exchange, checks: Vec<Check>) -> Stage {
    let first_unmet = checks
        .iter()
        .find(|check| !check.met)
        .map(|check| check.name);
    Stage {
        stage: exchange.name,
        control: exchange.expected_unmet.is_some(),
        passed: first_unmet == exchange.expected_unmet,
        checks,
    }
}

#[derive(Deserialize)]
pub struct Plan {
    evidence: PathBuf,
    package: Value,
    host: Vec<Resource>,
}

pub fn internal(plan: Plan) -> Result<i32> {
    system::listen_for_cancel()?;
    let containment = sandbox::observe(plan.host)?;
    system::save(plan.evidence.join("containment.json"), &containment)?;
    sandbox::sealed(&containment)?;
    let model = Model::listen(&plan.evidence.join("model.jsonl"))?;
    write_home(Path::new(sandbox::HOME), &model.base_url())?;
    let mut done = Vec::new();
    let mut error = None;
    for exchange_plan in EXCHANGES {
        match exchange(&model, exchange_plan, &plan.evidence) {
            Ok(checks) => done.push(judged(exchange_plan, checks)),
            Err(failure) => {
                error = Some(format!("{}: {failure:#}", exchange_plan.name));
                break;
            }
        }
    }
    let result = if error.is_some() {
        "inconclusive"
    } else if done.iter().all(|stage| stage.passed) {
        "passed"
    } else {
        "failed"
    };
    let report = json!({
        "schema": 1,
        "selftest": "codex",
        "result": result,
        "package": plan.package,
        "stages": done,
        "error": error,
        "limits": LIMITS,
    });
    system::save(plan.evidence.join("selftest.json"), &report)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(match result {
        "passed" => 0,
        "failed" => 1,
        _ => 2,
    })
}

pub fn run(args: &[String]) -> Result<i32> {
    let value = |flag: &str| {
        args.iter()
            .position(|arg| arg == flag)
            .and_then(|index| args.get(index + 1))
            .with_context(|| format!("codex-selftest needs {flag}"))
    };
    ensure!(
        args.len() == 6,
        "codex-selftest takes --codex PACKAGE_FOLDER --codex-sha256 HASH --evidence NEW_ABSOLUTE_PATH"
    );
    let package = Package::open(Path::new(value("--codex")?), value("--codex-sha256")?)?;
    let verifier = std::env::current_exe()?;
    let evidence = PathBuf::from(value("--evidence")?);
    sandbox::prepare(&evidence)?;
    let plan = json!({
        "evidence": evidence,
        "package": package.evidence(),
        "host": sandbox::host_resources()?,
    });
    let command = Sandbox {
        verifier: &verifier,
        candidate: None,
        core: None,
        second: None,
        assets: None,
        second_assets: None,
        voice: None,
        codex: Some(&package.folder),
        evidence: Some(&evidence),
        command: false,
    }
    .command(&[
        &sandbox::text(&verifier)?,
        "internal-codex",
        &plan.to_string(),
    ])?;
    system::save(evidence.join("sandbox.json"), &json!({"command":command}))?;
    system::listen_for_cancel()?;
    let mut child = sandbox::process(&command).spawn()?;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if system::interrupted() {
            sandbox::end(&mut child)?;
            bail!("Verification cancelled; the sandbox and every process in it ended");
        }
        sleep(Duration::from_millis(50));
    };
    package.entry.verify()?;
    evidence
        .join("selftest.json")
        .is_file()
        .then_some(())
        .with_context(|| format!("The sandbox ended without a result: {status}"))?;
    Ok(status.code().unwrap_or(2))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(manifest: &str) -> Result<PathBuf> {
        let folder = std::env::temp_dir().join(format!(
            "codex-package-{}-{}",
            std::process::id(),
            system::stamp()
        ));
        fs::create_dir_all(folder.join("bin"))?;
        fs::write(folder.join("codex-package.json"), manifest)?;
        let entry = folder.join("bin/codex");
        fs::write(&entry, "#!/bin/sh\n")?;
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&entry, fs::Permissions::from_mode(0o755))?;
        Ok(folder)
    }

    const LAYOUT: &str = r#"{"layoutVersion":1,"version":"0.167.0","entrypoint":"bin/codex"}"#;

    #[test]
    fn a_package_opens_only_with_its_layout_and_the_pinned_entrypoint() -> Result<()> {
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
    }

    #[test]
    fn the_home_points_codex_at_the_stand_in_and_trusts_only_the_project() -> Result<()> {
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
    }

    #[test]
    fn a_control_passes_only_when_its_own_check_is_the_first_unmet() {
        let checks = |unmet: &'static str| {
            [
                "rules-reached-the-model",
                "reply-reached-the-client",
                "command-ran-in-the-sandbox",
                "no-credential-was-sent",
            ]
            .map(|name| Check {
                name,
                met: name != unmet,
                detail: Value::Null,
            })
            .into()
        };
        assert!(judged(EXCHANGES[1], checks("reply-reached-the-client")).passed);
        assert!(!judged(EXCHANGES[1], checks("rules-reached-the-model")).passed);
        assert!(!judged(EXCHANGES[2], checks("reply-reached-the-client")).passed);
        assert!(judged(EXCHANGES[2], checks("command-ran-in-the-sandbox")).passed);
        assert!(judged(EXCHANGES[3], checks("no-credential-was-sent")).passed);
        assert!(!judged(EXCHANGES[3], checks("reply-reached-the-client")).passed);
        let all = ["rules-reached-the-model"].map(|name| Check {
            name,
            met: true,
            detail: Value::Null,
        });
        assert!(judged(EXCHANGES[0], all.into()).passed);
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

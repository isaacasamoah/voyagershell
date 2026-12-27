use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(crate) const ANSWER_WAIT: Duration = Duration::from_secs(10);
const FRAME_LIMIT: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Event {
    Compacted,
    TurnStarted {
        turn: String,
    },
    UserMessage {
        turn: String,
        client: Option<String>,
        text: String,
    },
    AgentDelta {
        turn: String,
        item: String,
        text: String,
    },
    AgentMessage {
        turn: String,
        item: String,
        text: String,
    },
    TurnCompleted {
        turn: String,
        failure: Option<String>,
    },
    ApprovalAsked {
        request: String,
    },
    ApprovalSettled {
        request: String,
    },
    Closed,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Answer {
    Result(Value),
    Refused(String),
    Unanswered(String),
}

struct Shared {
    writer: Mutex<UnixStream>,
    waiting: Mutex<HashMap<u64, Sender<Value>>>,
    pending: Mutex<HashSet<String>>,
    running: Mutex<Option<String>>,
    next: Mutex<u64>,
    closed: Mutex<bool>,
    listeners: Mutex<Vec<Sender<Event>>>,
    era: AtomicU64,
}

#[derive(Clone)]
pub(crate) struct Link(Arc<Shared>);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn text_of(id: &Value) -> String {
    match id {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn string(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(str::to_owned)
}

pub(crate) fn event_of(message: &Value) -> Option<Event> {
    let method = message.get("method")?.as_str()?;
    let params = message.get("params").unwrap_or(&Value::Null);
    if let Some(id) = message.get("id")
        && method.ends_with("requestApproval")
    {
        return Some(Event::ApprovalAsked {
            request: text_of(id),
        });
    }
    let turn = || {
        string(params, "turnId").or_else(|| params.pointer("/turn/id")?.as_str().map(str::to_owned))
    };
    match method {
        "turn/started" => Some(Event::TurnStarted { turn: turn()? }),
        "turn/completed" => Some(Event::TurnCompleted {
            turn: turn()?,
            failure: match params.pointer("/turn/status").and_then(Value::as_str) {
                Some("failed") => Some(
                    params
                        .pointer("/turn/error/message")
                        .and_then(Value::as_str)
                        .unwrap_or("The Codex turn failed")
                        .to_owned(),
                ),
                _ => None,
            },
        }),
        "item/agentMessage/delta" => Some(Event::AgentDelta {
            turn: turn()?,
            item: string(params, "itemId")?,
            text: string(params, "delta")?,
        }),
        "item/completed" => {
            let item = params.get("item")?;
            match item.get("type")?.as_str()? {
                "contextCompaction" => Some(Event::Compacted),
                "userMessage" => Some(Event::UserMessage {
                    turn: turn()?,
                    client: string(item, "clientId"),
                    text: item
                        .get("content")?
                        .as_array()?
                        .iter()
                        .filter_map(|part| part.get("text")?.as_str())
                        .collect::<Vec<_>>()
                        .join("\n"),
                }),
                "agentMessage" => Some(Event::AgentMessage {
                    turn: turn()?,
                    item: string(item, "id")?,
                    text: string(item, "text")?,
                }),
                _ => None,
            }
        }
        "serverRequest/resolved" => Some(Event::ApprovalSettled {
            request: text_of(params.get("requestId")?),
        }),
        _ => None,
    }
}

fn frame(payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut out = vec![0x81];
    match payload.len() {
        size if size < 126 => out.push(0x80 | size as u8),
        size if size < 65536 => {
            out.push(0x80 | 126);
            out.extend_from_slice(&(size as u16).to_be_bytes());
        }
        size => {
            out.push(0x80 | 127);
            out.extend_from_slice(&(size as u64).to_be_bytes());
        }
    }
    out.extend_from_slice(&mask);
    out.extend(
        payload
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ mask[index % 4]),
    );
    out
}

fn exact(stream: &mut impl Read, size: usize) -> std::io::Result<Vec<u8>> {
    let mut buffer = vec![0; size];
    stream.read_exact(&mut buffer)?;
    Ok(buffer)
}

fn next_message(stream: &mut impl Read) -> std::io::Result<Option<Vec<u8>>> {
    let mut message = Vec::new();
    loop {
        let head = exact(stream, 2)?;
        let size = match head[1] & 0x7f {
            126 => u16::from_be_bytes(exact(stream, 2)?.try_into().unwrap_or_default()) as usize,
            127 => u64::from_be_bytes(exact(stream, 8)?.try_into().unwrap_or_default()) as usize,
            size => size as usize,
        };
        if size > FRAME_LIMIT || message.len() + size > FRAME_LIMIT {
            return Err(std::io::Error::other("Codex server frame over the limit"));
        }
        let payload = exact(stream, size)?;
        match head[0] & 0x0f {
            0x8 => return Ok(None),
            0x9 | 0xa => continue,
            _ => message.extend(payload),
        }
        if head[0] & 0x80 != 0 {
            return Ok(Some(message));
        }
    }
}

impl Link {
    pub(crate) fn connect(socket: &Path) -> Result<Self, String> {
        let mut stream = UnixStream::connect(socket)
            .map_err(|error| format!("The Codex server socket did not answer: {error}"))?;
        stream
            .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dm95YWdlci1zZXJ2ZXI=\r\nSec-WebSocket-Version: 13\r\n\r\n")
            .map_err(|error| error.to_string())?;
        let mut reader = BufReader::new(stream.try_clone().map_err(|error| error.to_string())?);
        let mut status = String::new();
        reader
            .read_line(&mut status)
            .map_err(|error| error.to_string())?;
        if !status.starts_with("HTTP/1.1 101") {
            return Err(format!(
                "The Codex server refused the connection: {}",
                status.trim()
            ));
        }
        loop {
            let mut line = String::new();
            reader
                .read_line(&mut line)
                .map_err(|error| error.to_string())?;
            if line.trim().is_empty() {
                break;
            }
        }
        let link = Self(Arc::new(Shared {
            writer: Mutex::new(stream),
            waiting: Mutex::default(),
            pending: Mutex::default(),
            running: Mutex::default(),
            next: Mutex::new(1),
            closed: Mutex::new(false),
            listeners: Mutex::default(),
            era: AtomicU64::new(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |elapsed| elapsed.as_secs()),
            ),
        }));
        let reading = link.clone();
        std::thread::spawn(move || reading.read(reader));
        match link.call(
            "initialize",
            json!({"clientInfo":{"name":"voyager_shell","version":"0.1.0"},"capabilities":{"experimentalApi":true}}),
        ) {
            Answer::Result(_) => {}
            Answer::Refused(error) | Answer::Unanswered(error) => return Err(error),
        }
        link.write(&json!({"method":"initialized"}))?;
        Ok(link)
    }

    pub(crate) fn era(&self) -> u64 {
        self.0.era.load(Ordering::Relaxed)
    }

    pub(crate) fn subscribe(&self) -> Receiver<Event> {
        let (sender, receiver) = mpsc::channel();
        if self.closed() {
            let _ = sender.send(Event::Closed);
        } else {
            lock(&self.0.listeners).push(sender);
        }
        receiver
    }

    fn tell(&self, event: &Event) {
        lock(&self.0.listeners).retain(|listener| listener.send(event.clone()).is_ok());
    }

    fn read(&self, mut reader: BufReader<UnixStream>) {
        while let Ok(Some(bytes)) = next_message(&mut reader) {
            let Ok(message) = serde_json::from_slice::<Value>(&bytes) else {
                continue;
            };
            if message.get("method").is_none()
                && let Some(id) = message.get("id").and_then(Value::as_u64)
            {
                if let Some(waiter) = lock(&self.0.waiting).remove(&id) {
                    let _ = waiter.send(message);
                }
                continue;
            }
            if let Some(event) = event_of(&message) {
                match &event {
                    Event::Compacted => {
                        self.0.era.fetch_add(1, Ordering::Relaxed);
                    }
                    Event::ApprovalAsked { request } => {
                        lock(&self.0.pending).insert(request.clone());
                    }
                    Event::ApprovalSettled { request } => {
                        lock(&self.0.pending).remove(request);
                    }
                    Event::TurnStarted { turn } => *lock(&self.0.running) = Some(turn.clone()),
                    Event::TurnCompleted { turn, .. } => {
                        lock(&self.0.pending).clear();
                        let mut running = lock(&self.0.running);
                        if running.as_ref() == Some(turn) {
                            *running = None;
                        }
                    }
                    _ => {}
                }
                self.tell(&event);
            }
        }
        *lock(&self.0.closed) = true;
        lock(&self.0.waiting).clear();
        lock(&self.0.pending).clear();
        *lock(&self.0.running) = None;
        self.tell(&Event::Closed);
    }

    fn write(&self, message: &Value) -> Result<(), String> {
        let bytes = serde_json::to_vec(message).map_err(|error| error.to_string())?;
        let seed = *lock(&self.0.next) as u32;
        let mask = seed.wrapping_mul(0x9e37_79b9).to_be_bytes();
        lock(&self.0.writer)
            .write_all(&frame(&bytes, mask))
            .map_err(|error| format!("The Codex server connection is closed: {error}"))
    }

    pub(crate) fn closed(&self) -> bool {
        *lock(&self.0.closed)
    }

    pub(crate) fn approval_pending(&self) -> bool {
        !lock(&self.0.pending).is_empty()
    }

    pub(crate) fn running(&self) -> Option<String> {
        lock(&self.0.running).clone()
    }

    pub(crate) fn call(&self, method: &str, params: Value) -> Answer {
        self.call_within(method, params, ANSWER_WAIT)
    }

    pub(crate) fn call_within(&self, method: &str, params: Value, wait: Duration) -> Answer {
        if self.closed() {
            return Answer::Refused("The Codex server connection is closed".into());
        }
        let id = {
            let mut next = lock(&self.0.next);
            *next += 1;
            *next
        };
        let (sender, receiver): (Sender<Value>, Receiver<Value>) = mpsc::channel();
        lock(&self.0.waiting).insert(id, sender);
        if let Err(error) = self.write(&json!({"id":id,"method":method,"params":params})) {
            lock(&self.0.waiting).remove(&id);
            return Answer::Refused(error);
        }
        match receiver.recv_timeout(wait) {
            Ok(message) => match (message.get("result"), message.pointer("/error/message")) {
                (Some(result), _) => Answer::Result(result.clone()),
                (None, Some(error)) => Answer::Refused(error.as_str().unwrap_or_default().into()),
                (None, None) => Answer::Unanswered("The Codex server sent no result".into()),
            },
            Err(_) => {
                lock(&self.0.waiting).remove(&id);
                Answer::Unanswered(format!("The Codex server did not answer {method}"))
            }
        }
    }
}

#[cfg(test)]
#[path = "codex_link_tests.rs"]
mod tests;

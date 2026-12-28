use super::codex_run::CodexVoyager;
use super::contract::Instructions;
use serde_json::{Map, Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(crate) fn read_frame(stream: &mut UnixStream) -> Option<Value> {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).ok()?;
    let size = match head[1] & 0x7f {
        126 => {
            let mut size = [0u8; 2];
            stream.read_exact(&mut size).ok()?;
            usize::from(u16::from_be_bytes(size))
        }
        127 => {
            let mut size = [0u8; 8];
            stream.read_exact(&mut size).ok()?;
            usize::try_from(u64::from_be_bytes(size)).ok()?
        }
        size => usize::from(size),
    };
    let mut mask = [0u8; 4];
    stream.read_exact(&mut mask).ok()?;
    let mut payload = vec![0u8; size];
    stream.read_exact(&mut payload).ok()?;
    for (index, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask[index % 4];
    }
    serde_json::from_slice(&payload).ok()
}

pub(crate) fn write_frame(stream: &mut UnixStream, message: &Value) {
    let bytes = serde_json::to_vec(message).unwrap();
    let mut out = vec![0x81, 126];
    out.extend(u16::try_from(bytes.len()).unwrap().to_be_bytes());
    out.extend(bytes);
    let _ = stream.write_all(&out);
}

pub(crate) fn accept(listener: &UnixListener) -> UnixStream {
    let (mut stream, _) = listener.accept().unwrap();
    let mut request = BufReader::new(stream.try_clone().unwrap());
    loop {
        let mut line = String::new();
        if request.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
    }
    stream
        .write_all(b"HTTP/1.1 101 Switching Protocols\r\n\r\n")
        .unwrap();
    stream
}

enum Input {
    Client(Value),
    Gone,
    Complete,
    Approval,
    Swallow,
    Forget,
    CompactNext,
    Close,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Call {
    pub(crate) method: String,
    pub(crate) params: Value,
}

impl Call {
    pub(crate) fn text(&self) -> &str {
        self.params
            .pointer("/input/0/text")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
}

pub(crate) struct Turns {
    input: Sender<Input>,
    calls: Receiver<Call>,
    seen: Vec<Call>,
    read: Arc<Mutex<Vec<String>>>,
    folder: PathBuf,
}

struct Server {
    stream: UnixStream,
    running: Option<String>,
    turns: u32,
    swallow: bool,
    held: Map<String, Value>,
    compact_next: bool,
    read: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn notify(&mut self, method: &str, params: Value) {
        write_frame(&mut self.stream, &json!({"method":method,"params":params}));
    }

    fn record(&mut self, params: &Value) {
        let entries = params["additionalContext"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        let new: Vec<String> = entries
            .iter()
            .filter(|(key, entry)| self.held.get(*key) != Some(*entry))
            .filter_map(|(_, entry)| entry["value"].as_str().map(str::to_owned))
            .collect();
        self.held = entries;
        let mut read = self.read.lock().unwrap();
        if std::mem::take(&mut self.compact_next) {
            read.clear();
        }
        read.extend(new);
    }

    fn echo(&mut self, turn: &str, params: &Value) {
        self.record(params);
        if self.swallow {
            self.swallow = false;
            return;
        }
        let item = json!({"type":"userMessage","clientId":params["clientUserMessageId"],"content":params["input"]});
        self.notify("item/completed", json!({"turnId":turn,"item":item}));
    }

    fn answer(&mut self, id: Value, result: Value) {
        write_frame(&mut self.stream, &json!({"id":id,"result":result}));
    }

    fn complete(&mut self, status: &str) {
        let Some(turn) = self.running.take() else {
            return;
        };
        if status == "completed" {
            let item = json!({"type":"agentMessage","id":format!("m-{turn}"),"text":format!("[vy] reply to {turn}")});
            self.notify("item/completed", json!({"turnId":turn,"item":item}));
        }
        self.notify(
            "turn/completed",
            json!({"turn":{"id":turn,"status":status}}),
        );
    }

    fn call(&mut self, message: &Value) {
        let (Some(id), Some(method)) = (message.get("id").cloned(), message["method"].as_str())
        else {
            return;
        };
        let params = message["params"].clone();
        match method {
            "turn/start" => {
                let (turn, fresh) = match self.running.clone() {
                    Some(turn) => (turn, false),
                    None => {
                        self.turns += 1;
                        let turn = format!("t{}", self.turns);
                        self.running = Some(turn.clone());
                        (turn, true)
                    }
                };
                self.answer(id, json!({"turn":{"id":turn,"status":"inProgress"}}));
                if fresh {
                    self.notify("turn/started", json!({"turn":{"id":turn}}));
                }
                self.echo(&turn, &params);
            }
            "turn/steer" => match self.running.clone() {
                Some(turn) if params["expectedTurnId"].as_str() == Some(turn.as_str()) => {
                    self.answer(id, json!({"turnId":turn}));
                    self.echo(&turn, &params);
                }
                _ => write_frame(
                    &mut self.stream,
                    &json!({"id":id,"error":{"code":-32600,"message":"no active turn to steer"}}),
                ),
            },
            "turn/interrupt" => {
                if self.running.as_deref() == params["turnId"].as_str() {
                    self.answer(id, json!({}));
                    self.complete("interrupted");
                }
            }
            _ => self.answer(id, json!({})),
        }
    }

    fn serve(mut self, inputs: &Receiver<Input>, calls: &Sender<Call>) {
        for input in inputs {
            match input {
                Input::Client(message) => {
                    if let Some(method) = message["method"].as_str() {
                        let _ = calls.send(Call {
                            method: method.to_owned(),
                            params: message["params"].clone(),
                        });
                    }
                    self.call(&message);
                }
                Input::Complete => self.complete("completed"),
                Input::Approval => write_frame(
                    &mut self.stream,
                    &json!({"id":"a1","method":"item/commandExecution/requestApproval","params":{}}),
                ),
                Input::Swallow => self.swallow = true,
                Input::Forget => self.running = None,
                Input::CompactNext => self.compact_next = true,
                Input::Close | Input::Gone => {
                    let _ = self.stream.shutdown(std::net::Shutdown::Both);
                    return;
                }
            }
        }
    }
}

impl Turns {
    pub(crate) fn begin(name: &str) -> (Self, CodexVoyager) {
        Self::begin_with(name, std::sync::Arc::new(String::new))
    }

    pub(crate) fn begin_with(name: &str, instructions: Instructions) -> (Self, CodexVoyager) {
        let folder =
            std::env::temp_dir().join(format!("codex-turns-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let socket = folder.join("server.sock");
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        let (input, inputs) = mpsc::channel();
        let (call, calls) = mpsc::channel();
        let reading = input.clone();
        let read = Arc::new(Mutex::new(Vec::new()));
        let written = Arc::clone(&read);
        std::thread::spawn(move || {
            let stream = accept(&listener);
            let mut reader = stream.try_clone().unwrap();
            std::thread::spawn(move || {
                while let Some(message) = read_frame(&mut reader) {
                    if reading.send(Input::Client(message)).is_err() {
                        return;
                    }
                }
                let _ = reading.send(Input::Gone);
            });
            Server {
                stream,
                running: None,
                turns: 0,
                swallow: false,
                held: Map::new(),
                compact_next: false,
                read: written,
            }
            .serve(&inputs, &call);
        });
        let voyager = CodexVoyager::resume(&socket, "th", instructions).unwrap();
        (
            Self {
                input,
                calls,
                seen: Vec::new(),
                read,
                folder,
            },
            voyager,
        )
    }

    pub(crate) fn complete(&self) {
        let _ = self.input.send(Input::Complete);
    }

    pub(crate) fn complete_after(&self, wait: Duration) {
        let input = self.input.clone();
        std::thread::spawn(move || {
            std::thread::sleep(wait);
            let _ = input.send(Input::Complete);
        });
    }

    pub(crate) fn approval(&self) {
        let _ = self.input.send(Input::Approval);
    }

    pub(crate) fn swallow(&self) {
        let _ = self.input.send(Input::Swallow);
    }

    pub(crate) fn compact_next(&self) {
        let _ = self.input.send(Input::CompactNext);
    }

    pub(crate) fn model_reads(&self) -> String {
        self.read.lock().unwrap().concat()
    }

    pub(crate) fn forget(&self) {
        let _ = self.input.send(Input::Forget);
    }

    pub(crate) fn close(&self) {
        let _ = self.input.send(Input::Close);
    }

    pub(crate) fn calls(&mut self) -> Vec<Call> {
        self.seen.extend(self.calls.try_iter());
        self.seen.clone()
    }

    pub(crate) fn sent(&mut self, method: &str) -> Vec<Call> {
        self.calls()
            .into_iter()
            .filter(|call| call.method == method)
            .collect()
    }

    pub(crate) fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done(self) {
            assert!(Instant::now() < deadline, "{what} never happened");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Drop for Turns {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

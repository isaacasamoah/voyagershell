use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const TITLE: &str = "Stand-in title";
pub const FAKE_KEY: &str = "sk-ant-stand-in-not-a-key";
const HEADER_LIMIT: usize = 64 * 1024;
const BODY_LIMIT: usize = 16 * 1024 * 1024;

pub(crate) type Log = Arc<Mutex<File>>;

pub(crate) fn record(log: &Log, entry: Value) {
    let mut file = log.lock().unwrap_or_else(PoisonError::into_inner);
    let _ = writeln!(file, "{entry}");
}

pub struct Model {
    port: u16,
    requests: Receiver<Request>,
    counts: Arc<Counts>,
}

#[derive(Default)]
struct Counts {
    numbers: AtomicUsize,
    credentials: AtomicUsize,
    foreign_keys: AtomicUsize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    Responses,
    Messages,
}

pub struct Request {
    pub number: usize,
    pub wire: Wire,
    pub body: Value,
    pub(crate) stream: TcpStream,
    pub(crate) log: Log,
}

pub struct Reply {
    number: usize,
    stream: TcpStream,
    log: Log,
    text: String,
}

struct Head {
    method: String,
    path: String,
    length: usize,
    authorized: bool,
    key: Key,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
enum Key {
    None,
    Fake,
    Other,
}

impl Model {
    pub fn listen(log: &Path) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let log: Log = Arc::new(Mutex::new(
            OpenOptions::new().create_new(true).append(true).open(log)?,
        ));
        let (sender, requests) = mpsc::channel();
        let counts = Arc::new(Counts::default());
        let shared = counts.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (sender, log, counts) = (sender.clone(), log.clone(), shared.clone());
                std::thread::spawn(move || serve(stream, &counts, &sender, &log));
            }
        });
        Ok(Self {
            port,
            requests,
            counts,
        })
    }

    pub fn base_url(&self) -> String {
        format!("{}/v1", self.origin())
    }

    pub fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn credentials(&self) -> usize {
        self.counts.credentials.load(Ordering::SeqCst)
    }

    pub fn foreign_keys(&self) -> usize {
        self.counts.foreign_keys.load(Ordering::SeqCst)
    }

    pub fn next(&self, wait: Duration) -> Result<Request> {
        self.requests
            .recv_timeout(wait)
            .context("The stand-in model received no request in time")
    }
}

fn serve(stream: TcpStream, counts: &Counts, sender: &Sender<Request>, log: &Log) {
    let mut reader = match stream.try_clone() {
        Ok(clone) => BufReader::new(clone),
        Err(_) => return,
    };
    loop {
        let number = counts.numbers.fetch_add(1, Ordering::Relaxed) + 1;
        let head = match read_head(&mut reader, counts) {
            Ok(Some(head)) => head,
            Ok(None) => return,
            Err(error) => {
                record(log, json!({"number":number,"error":format!("{error:#}")}));
                return;
            }
        };
        let mut raw = vec![0; head.length];
        if reader.read_exact(&mut raw).is_err() {
            return;
        }
        let Ok(writer) = stream.try_clone() else {
            return;
        };
        match (head.method.as_str(), head.path.as_str()) {
            ("GET", path) => {
                record(
                    log,
                    json!({"number":number,"method":"GET","path":path,"authorized":head.authorized}),
                );
                if answer_json(writer, &json!({"object":"list","data":[],"models":[]})).is_err() {
                    return;
                }
            }
            ("POST", path) if path.split('?').next() == Some("/v1/messages/count_tokens") => {
                record(
                    log,
                    json!({"number":number,"method":"POST","path":path,"authorized":head.authorized,"key":head.key}),
                );
                if answer_json(writer, &json!({"input_tokens":1})).is_err() {
                    return;
                }
            }
            ("POST", path) if wire(path).is_some() => {
                let body: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
                record(
                    log,
                    json!({"number":number,"method":"POST","path":path,"authorized":head.authorized,"key":head.key,"body":body}),
                );
                let request = Request {
                    number,
                    wire: wire(path).unwrap_or(Wire::Responses),
                    body,
                    stream: writer,
                    log: log.clone(),
                };
                if request.wants_title() {
                    let _ = request.reply(&json!({ "title": TITLE }).to_string());
                } else {
                    let _ = sender.send(request);
                }
                return;
            }
            (method, path) => {
                record(
                    log,
                    json!({"number":number,"method":method,"path":path,"refused":true}),
                );
                return;
            }
        }
    }
}

fn wire(path: &str) -> Option<Wire> {
    match path.split('?').next()? {
        "/v1/responses" => Some(Wire::Responses),
        "/v1/messages" => Some(Wire::Messages),
        _ => None,
    }
}

fn read_head(reader: &mut impl BufRead, counts: &Counts) -> Result<Option<Head>> {
    let mut lines = Vec::new();
    let mut size = 0;
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line)?;
        if read == 0 {
            ensure!(
                lines.is_empty(),
                "The connection closed inside a request head"
            );
            return Ok(None);
        }
        size += read;
        ensure!(size <= HEADER_LIMIT, "The request head is too long");
        let line = line.trim_end().to_owned();
        if line.is_empty() {
            break;
        }
        lines.push(line);
    }
    let authorized = lines.iter().skip(1).any(|line| {
        line.split_once(':').is_some_and(|(name, value)| {
            name.trim().eq_ignore_ascii_case("authorization") && !value.trim().is_empty()
        })
    });
    if authorized {
        counts.credentials.fetch_add(1, Ordering::SeqCst);
    }
    let key = lines
        .iter()
        .skip(1)
        .find_map(|line| {
            line.split_once(':')
                .filter(|(name, _)| name.trim().eq_ignore_ascii_case("x-api-key"))
                .map(|(_, value)| match value.trim() {
                    FAKE_KEY => Key::Fake,
                    _ => Key::Other,
                })
        })
        .unwrap_or(Key::None);
    if key == Key::Other {
        counts.foreign_keys.fetch_add(1, Ordering::SeqCst);
    }
    let mut first = lines.first().context("Empty request")?.split(' ');
    let method = first.next().context("No method")?.to_owned();
    let path = first.next().context("No path")?.to_owned();
    let mut length = 0;
    for line in &lines[1..] {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse()?,
            "transfer-encoding" | "content-encoding" => {
                bail!("The stand-in model reads only a plain body with a length")
            }
            _ => {}
        }
    }
    ensure!(length <= BODY_LIMIT, "The request body is too long");
    Ok(Some(Head {
        method,
        path,
        length,
        authorized,
        key,
    }))
}

pub(crate) fn answer_json(mut stream: TcpStream, body: &Value) -> Result<()> {
    let body = body.to_string();
    write!(
        stream,
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    )?;
    Ok(stream.flush()?)
}

fn texts(body: &Value, role: &str) -> Vec<String> {
    body.get("input")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|item| item.get("role").and_then(Value::as_str) == Some(role))
        .map(|item| {
            item.get("content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect()
}

fn event(stream: &mut TcpStream, kind: &str, mut data: Value) -> Result<()> {
    data["type"] = json!(kind);
    write!(stream, "event: {kind}\ndata: {data}\n\n")?;
    Ok(stream.flush()?)
}

fn usage(output: usize) -> Value {
    json!({"input_tokens":10,"input_tokens_details":{"cached_tokens":0},"output_tokens":output,"output_tokens_details":{"reasoning_tokens":0},"total_tokens":10 + output})
}

impl Request {
    pub fn user_texts(&self) -> Vec<String> {
        texts(&self.body, "user")
    }

    pub fn developer_texts(&self) -> Vec<String> {
        texts(&self.body, "developer")
    }

    pub fn outputs(&self) -> Vec<String> {
        self.body
            .get("input")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|item| item.get("type").and_then(Value::as_str) == Some("function_call_output"))
            .map(|item| match item.get("output") {
                Some(Value::String(text)) => text.clone(),
                Some(other) => other.to_string(),
                None => String::new(),
            })
            .collect()
    }

    fn wants_title(&self) -> bool {
        self.wire == Wire::Responses
            && self
                .body
                .pointer("/text/format/name")
                .and_then(Value::as_str)
                == Some("codex_output_schema")
            && self
                .user_texts()
                .last()
                .is_some_and(|text| text.starts_with("Generate a concise, single-line task title"))
    }

    fn open(mut self) -> Result<TcpStream> {
        write!(
            self.stream,
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\nconnection: close\r\n\r\n"
        )?;
        let id = format!("resp_{}", self.number);
        event(
            &mut self.stream,
            "response.created",
            json!({"response":{"id":id,"object":"response","status":"in_progress","output":[]}}),
        )?;
        Ok(self.stream)
    }

    pub fn stream(self) -> Result<Reply> {
        let (number, log) = (self.number, self.log.clone());
        let mut stream = self.open()?;
        let item = format!("msg_{number}");
        event(
            &mut stream,
            "response.output_item.added",
            json!({"output_index":0,"item":{"id":item,"type":"message","role":"assistant","status":"in_progress","content":[]}}),
        )?;
        event(
            &mut stream,
            "response.content_part.added",
            json!({"item_id":item,"output_index":0,"content_index":0,"part":{"type":"output_text","text":"","annotations":[]}}),
        )?;
        Ok(Reply {
            number,
            stream,
            log,
            text: String::new(),
        })
    }

    pub fn reply(self, text: &str) -> Result<()> {
        let mut reply = self.stream()?;
        for (index, word) in text.split(' ').enumerate() {
            reply.delta(&if index == 0 {
                word.to_owned()
            } else {
                format!(" {word}")
            })?;
        }
        reply.finish()
    }

    pub fn command(self, command: &str, escalated: bool) -> Result<()> {
        let (number, log) = (self.number, self.log.clone());
        let mut arguments = json!({ "cmd": command });
        if escalated {
            arguments["sandbox_permissions"] = json!("require_escalated");
            arguments["justification"] = json!("The stand-in model asks for approval");
        }
        let call = json!({"id":format!("fc_{number}"),"type":"function_call","status":"completed","call_id":format!("call_{number}"),"name":"exec_command","arguments":arguments.to_string()});
        let mut stream = self.open()?;
        event(
            &mut stream,
            "response.output_item.added",
            json!({"output_index":0,"item":call}),
        )?;
        event(
            &mut stream,
            "response.output_item.done",
            json!({"output_index":0,"item":call}),
        )?;
        event(
            &mut stream,
            "response.completed",
            json!({"response":{"id":format!("resp_{number}"),"object":"response","status":"completed","output":[call],"usage":usage(1)}}),
        )?;
        record(
            &log,
            json!({"number":number,"command":command,"escalated":escalated}),
        );
        Ok(())
    }
}

impl Reply {
    pub fn delta(&mut self, piece: &str) -> Result<()> {
        self.text.push_str(piece);
        event(
            &mut self.stream,
            "response.output_text.delta",
            json!({"item_id":format!("msg_{}", self.number),"output_index":0,"content_index":0,"delta":piece}),
        )
        .inspect_err(|_| {
            record(
                &self.log,
                json!({"number":self.number,"closedByClient":true,"sent":self.text}),
            );
        })
    }

    pub fn finish(mut self) -> Result<()> {
        let item = format!("msg_{}", self.number);
        let message = json!({"id":item,"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":self.text,"annotations":[]}]});
        event(
            &mut self.stream,
            "response.output_text.done",
            json!({"item_id":item,"output_index":0,"content_index":0,"text":self.text}),
        )?;
        event(
            &mut self.stream,
            "response.output_item.done",
            json!({"output_index":0,"item":message}),
        )?;
        let words = self.text.split_whitespace().count();
        event(
            &mut self.stream,
            "response.completed",
            json!({"response":{"id":format!("resp_{}", self.number),"object":"response","status":"completed","output":[message],"usage":usage(words)}}),
        )?;
        record(&self.log, json!({"number":self.number,"replied":self.text}));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(url: &str, body: &Value) -> Result<String> {
        let address = url.replace("http://", "").replace("/v1", "");
        let mut stream = TcpStream::connect(address)?;
        let body = body.to_string();
        write!(
            stream,
            "POST /v1/responses HTTP/1.1\r\nhost: x\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        )?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        Ok(answer)
    }

    fn turn(text: &str) -> Value {
        json!({"input":[
            {"type":"message","role":"developer","content":[{"type":"input_text","text":"rules"}]},
            {"type":"message","role":"user","content":[{"type":"input_text","text":text}]},
        ]})
    }

    #[test]
    fn a_turn_reaches_the_journey_and_its_reply_streams_back_word_by_word() -> Result<()> {
        let folder = std::env::temp_dir().join(format!("model-{}-reply", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let model = Model::listen(&folder.join("model.jsonl"))?;
        let url = model.base_url();
        let client = std::thread::scope(|scope| -> Result<String> {
            let sent = scope.spawn(|| post(&url, &turn("hello")));
            let request = model.next(Duration::from_secs(5))?;
            assert_eq!(request.user_texts(), ["hello"]);
            assert_eq!(request.developer_texts(), ["rules"]);
            assert_eq!(model.credentials(), 0);
            request.reply("Stand-in reply.")?;
            sent.join()
                .map_err(|_| anyhow::anyhow!("client panicked"))?
        })?;
        assert!(client.contains("\"delta\":\"Stand-in\""));
        assert!(client.contains("\"delta\":\" reply.\""));
        assert!(client.contains("response.completed"));
        let log = std::fs::read_to_string(folder.join("model.jsonl"))?;
        assert!(log.contains("\"replied\":\"Stand-in reply.\""));
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }

    fn get(address: &str, headers: &str) -> Result<()> {
        let mut stream = TcpStream::connect(address)?;
        write!(
            stream,
            "GET /v1/models HTTP/1.1\r\nhost: x\r\n{headers}\r\n"
        )?;
        stream.shutdown(std::net::Shutdown::Write)?;
        stream.read_to_string(&mut String::new())?;
        Ok(())
    }

    #[test]
    fn a_credential_on_any_request_is_counted_whatever_its_method() -> Result<()> {
        let folder = std::env::temp_dir().join(format!("model-{}-credential", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let model = Model::listen(&folder.join("model.jsonl"))?;
        let address = model.base_url().replace("http://", "").replace("/v1", "");
        get(&address, "")?;
        assert_eq!(model.credentials(), 0);
        get(&address, "Authorization: Bearer x\r\n")?;
        assert_eq!(model.credentials(), 1);
        get(
            &address,
            "transfer-encoding: chunked\r\nauthorization: Bearer x\r\n",
        )?;
        assert_eq!(model.credentials(), 2);
        let log = std::fs::read_to_string(folder.join("model.jsonl"))?;
        assert!(!log.contains("Bearer"));
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }

    #[test]
    fn a_token_count_line_records_whether_it_carried_a_credential_and_never_its_value() -> Result<()>
    {
        let folder = std::env::temp_dir().join(format!("model-{}-count", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let model = Model::listen(&folder.join("model.jsonl"))?;
        let address = model.base_url().replace("http://", "").replace("/v1", "");
        for header in ["", "authorization: Bearer x\r\n"] {
            let mut stream = TcpStream::connect(&address)?;
            write!(
                stream,
                "POST /v1/messages/count_tokens?beta=true HTTP/1.1\r\nhost: x\r\n{header}content-length: 2\r\n\r\n{{}}"
            )?;
            stream.shutdown(std::net::Shutdown::Write)?;
            let mut answer = String::new();
            stream.read_to_string(&mut answer)?;
            assert!(answer.contains("\"input_tokens\":1"), "{answer}");
        }
        let log = std::fs::read_to_string(folder.join("model.jsonl"))?;
        let lines: Vec<Value> = log
            .lines()
            .map(serde_json::from_str)
            .collect::<std::result::Result<_, _>>()?;
        let authorized: Vec<&Value> = lines.iter().map(|line| &line["authorized"]).collect();
        assert_eq!(authorized, [&json!(false), &json!(true)]);
        assert!(!log.contains("Bearer"));
        assert!(model.next(Duration::from_millis(200)).is_err());
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }

    #[test]
    fn a_title_request_is_answered_by_the_stand_in_and_never_reaches_the_journey() -> Result<()> {
        let folder = std::env::temp_dir().join(format!("model-{}-title", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let model = Model::listen(&folder.join("model.jsonl"))?;
        let url = model.base_url();
        let mut body = turn("Generate a concise, single-line task title of at most 36 characters");
        body["text"] = json!({"format":{"type":"json_schema","name":"codex_output_schema"}});
        let answer = post(&url, &body)?;
        assert!(
            answer.contains(r#"{\"title\":\"Stand-in title\"}"#),
            "{answer}"
        );
        assert!(model.next(Duration::from_millis(200)).is_err());
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }

    #[test]
    fn a_command_is_one_function_call_and_its_output_is_read_back() -> Result<()> {
        let folder = std::env::temp_dir().join(format!("model-{}-command", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let model = Model::listen(&folder.join("model.jsonl"))?;
        let url = model.base_url();
        let answer = std::thread::scope(|scope| -> Result<String> {
            let sent = scope.spawn(|| post(&url, &turn("run it")));
            model
                .next(Duration::from_secs(5))?
                .command("printf ran", true)?;
            sent.join()
                .map_err(|_| anyhow::anyhow!("client panicked"))?
        })?;
        assert!(answer.contains("exec_command"));
        assert!(answer.contains("require_escalated"));
        let mut body = turn("run it");
        body["input"]
            .as_array_mut()
            .context("input")?
            .push(json!({"type":"function_call_output","call_id":"call_1","output":"ran"}));
        std::thread::scope(|scope| -> Result<()> {
            let sent = scope.spawn(|| post(&url, &body));
            let request = model.next(Duration::from_secs(5))?;
            assert_eq!(request.outputs(), ["ran"]);
            request.reply("done")?;
            sent.join()
                .map_err(|_| anyhow::anyhow!("client panicked"))??;
            Ok(())
        })?;
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }
}

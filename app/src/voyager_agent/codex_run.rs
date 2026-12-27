use super::codex::Settings;
use super::codex_link::{ANSWER_WAIT, Answer, Event, Link};
use super::contract::Instructions;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use voyager_contract::reply::ReplyEvent;

pub(crate) const SOCKET_WAIT: Duration = Duration::from_secs(20);
const FIRST_TURN_WAIT: Duration = Duration::from_secs(120);
const INTERRUPT_WAIT: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Sent {
    Delivered { turn: String },
    Refused(String),
    Dropped,
    NeedsYou,
    Uncertain(String),
}

#[derive(Default)]
pub(crate) struct Replies {
    chunks: HashMap<String, u32>,
    last: HashMap<String, String>,
}

impl Replies {
    pub(crate) fn of(&mut self, event: &Event) -> Vec<ReplyEvent> {
        match event {
            Event::AgentDelta { turn, item, text } => {
                let index = self.chunks.entry(item.clone()).or_default();
                let chunk = ReplyEvent::Text {
                    turn: turn.clone(),
                    message: item.clone(),
                    index: *index,
                    last: false,
                    text: text.clone(),
                };
                *index += 1;
                vec![chunk]
            }
            Event::AgentMessage { turn, item, text } => {
                let index = self.chunks.remove(item).unwrap_or_default();
                self.last.insert(turn.clone(), text.clone());
                vec![ReplyEvent::Text {
                    turn: turn.clone(),
                    message: item.clone(),
                    index,
                    last: true,
                    text: match index {
                        0 => text.clone(),
                        _ => String::new(),
                    },
                }]
            }
            Event::TurnCompleted { turn, failure } => {
                let text = self.last.remove(turn).unwrap_or_default();
                vec![match failure {
                    Some(error) => ReplyEvent::TurnFailed {
                        turn: Some(turn.clone()),
                        error: error.clone(),
                    },
                    None => ReplyEvent::TurnEnd {
                        turn: turn.clone(),
                        text,
                    },
                }]
            }
            _ => Vec::new(),
        }
    }
}

pub(crate) fn wait_for_socket(socket: &Path, wait: Duration) -> Result<(), String> {
    let started = Instant::now();
    while !socket.exists() {
        if started.elapsed() > wait {
            return Err(format!(
                "The Codex server did not open {} within {wait:?}",
                socket.display()
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

fn dock_item(note: &str) -> Value {
    json!({"type":"message","role":"developer","content":[{"type":"input_text","text":note}]})
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Docked {
    Added,
    Refused(String),
    Uncertain(String),
}

#[derive(Default)]
struct Dock {
    wanted: Option<String>,
    sending: bool,
    settled: Option<(String, Docked)>,
}

impl Dock {
    fn settles(&self, note: &str) -> bool {
        matches!(&self.settled, Some((settled, _)) if settled == note)
    }
}

fn locked(dock: &Mutex<Dock>) -> MutexGuard<'_, Dock> {
    dock.lock().unwrap_or_else(PoisonError::into_inner)
}

fn docking(link: &Link, thread: &str, dock: &Mutex<Dock>, wait: Duration) {
    loop {
        let note = {
            let mut state = locked(dock);
            match state.wanted.clone() {
                Some(note) if !state.settles(&note) => note,
                _ => {
                    state.sending = false;
                    return;
                }
            }
        };
        let docked = match link.call_within(
            "thread/inject_items",
            json!({"threadId":thread,"items":[dock_item(&note)]}),
            wait,
        ) {
            Answer::Result(_) => Docked::Added,
            Answer::Refused(error) => Docked::Refused(error),
            Answer::Unanswered(error) => Docked::Uncertain(error),
        };
        match &docked {
            Docked::Added => {}
            Docked::Refused(error) => eprintln!("Voyager's dock note was refused: {error}"),
            Docked::Uncertain(error) => {
                eprintln!("Voyager's dock note is uncertain and is not sent again: {error}")
            }
        }
        locked(dock).settled = Some((note, docked));
    }
}

#[derive(Clone)]
pub(crate) struct CodexVoyager {
    link: Link,
    thread: String,
    sends: Arc<AtomicU64>,
    dock: Arc<Mutex<Dock>>,
    dock_wait: Duration,
    instructions: Instructions,
}

impl CodexVoyager {
    pub(crate) fn link(&self) -> &Link {
        &self.link
    }

    pub(crate) fn thread(&self) -> &str {
        &self.thread
    }

    fn over(link: Link, thread: String, instructions: Instructions) -> Self {
        Self {
            link,
            thread,
            sends: Arc::default(),
            dock: Arc::default(),
            dock_wait: ANSWER_WAIT,
            instructions,
        }
    }

    pub(crate) fn resume(
        socket: &Path,
        thread: &str,
        prompts: Instructions,
    ) -> Result<Self, String> {
        let link = Link::connect(socket)?;
        match link.call("thread/resume", json!({"threadId":thread})) {
            Answer::Result(_) => Ok(Self::over(link, thread.into(), prompts)),
            Answer::Refused(error) | Answer::Unanswered(error) => Err(format!(
                "Voyager's Codex conversation {thread} did not resume: {error}"
            )),
        }
    }

    pub(crate) fn start(
        socket: &Path,
        settings: &Settings,
        cwd: &str,
        instructions: &str,
        prompts: Instructions,
        first: &str,
    ) -> Result<Self, String> {
        let link = Link::connect(socket)?;
        let thread = match link.call("thread/start", settings.thread(cwd, instructions)) {
            Answer::Result(result) => result
                .pointer("/thread/id")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or("The Codex server started a conversation with no id")?,
            Answer::Refused(error) | Answer::Unanswered(error) => {
                return Err(format!(
                    "Voyager's Codex conversation did not start: {error}"
                ));
            }
        };
        let voyager = Self::over(link, thread, prompts);
        match voyager.send(first, FIRST_TURN_WAIT, true) {
            Sent::Delivered { .. } => Ok(voyager),
            Sent::Refused(error) | Sent::Uncertain(error) => Err(format!(
                "Voyager's first Codex message did not land: {error}"
            )),
            Sent::Dropped => {
                Err("Voyager's first Codex message ended without reaching Codex".into())
            }
            Sent::NeedsYou => Err("Voyager's first Codex message met an approval".into()),
        }
    }

    pub(crate) fn send(&self, text: &str, wait: Duration, to_the_end: bool) -> Sent {
        self.request("turn/start", json!({}), text, wait, to_the_end)
    }

    fn request(
        &self,
        method: &str,
        params: Value,
        text: &str,
        wait: Duration,
        to_the_end: bool,
    ) -> Sent {
        match self.ask(method, params, text) {
            Ok(Asked {
                client,
                turn,
                events,
            }) => settle(&events, &client, &turn, wait, to_the_end),
            Err(sent) => sent,
        }
    }

    fn ask(&self, method: &str, mut params: Value, text: &str) -> Result<Asked, Sent> {
        if self.link.closed() {
            return Err(Sent::Refused("The Codex server is not running".into()));
        }
        if self.link.approval_pending() {
            return Err(Sent::NeedsYou);
        }
        let client = format!(
            "voyager-app-{}-{}",
            std::process::id(),
            self.sends.fetch_add(1, Ordering::Relaxed) + 1
        );
        params["threadId"] = json!(self.thread);
        params["clientUserMessageId"] = json!(client);
        params["input"] = json!([{"type":"text","text":text}]);
        if let Some(context) = context(&(self.instructions)(), self.link.era()) {
            params["additionalContext"] = context;
        }
        let events = self.link.subscribe();
        let turn = match self.link.call(method, params) {
            Answer::Result(result) => result
                .pointer("/turn/id")
                .or_else(|| result.get("turnId"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            Answer::Refused(error) => return Err(Sent::Refused(error)),
            Answer::Unanswered(error) => return Err(Sent::Uncertain(error)),
        };
        Ok(Asked {
            client,
            turn,
            events,
        })
    }

    pub(crate) fn say(&self, text: &str) -> Sent {
        let Some(turn) = self.link.running() else {
            return self.send(text, ANSWER_WAIT, false);
        };
        let steered = match self.ask("turn/steer", json!({"expectedTurnId":turn}), text) {
            Ok(Asked { turn, .. }) => Sent::Delivered { turn },
            Err(sent) => sent,
        };
        match steered {
            Sent::Refused(_) if !self.link.closed() && !self.link.approval_pending() => {
                self.send(text, ANSWER_WAIT, false)
            }
            sent => sent,
        }
    }

    pub(crate) fn interrupt(&self) -> Option<String> {
        let turn = self.link.running()?;
        let events = self.link.subscribe();
        match self.link.call(
            "turn/interrupt",
            json!({"threadId":self.thread,"turnId":turn}),
        ) {
            Answer::Result(_) => {}
            Answer::Refused(_) | Answer::Unanswered(_) => return None,
        }
        let started = Instant::now();
        while let Some(left) = INTERRUPT_WAIT.checked_sub(started.elapsed()) {
            match events.recv_timeout(left) {
                Ok(Event::TurnCompleted { turn: ended, .. }) if ended == turn => {
                    return Some("interrupted".into());
                }
                Ok(Event::Closed) | Err(_) => break,
                Ok(_) => {}
            }
        }
        Some("unconfirmed".into())
    }

    pub(crate) fn dock(&self, note: &str) {
        let mut state = locked(&self.dock);
        state.wanted = Some(note.into());
        if state.sending || state.settles(note) {
            return;
        }
        state.sending = true;
        drop(state);
        let (link, thread, dock, wait) = (
            self.link.clone(),
            self.thread.clone(),
            Arc::clone(&self.dock),
            self.dock_wait,
        );
        std::thread::spawn(move || docking(&link, &thread, &dock, wait));
    }
}

const CONTEXT_VALUE_LIMIT: usize = 4000;

fn pieces(mut text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    while !text.is_empty() {
        let at = text.floor_char_boundary(CONTEXT_VALUE_LIMIT);
        let (piece, rest) = text.split_at(at);
        pieces.push(piece);
        text = rest;
    }
    pieces
}

fn context(text: &str, era: u64) -> Option<Value> {
    if text.is_empty() {
        return None;
    }
    let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
    let entries = pieces(text).into_iter().enumerate().map(|(at, piece)| {
        (
            format!("voyager-{era}-{}-{}", &digest[..8], at + 1),
            json!({"kind":"application","value":piece}),
        )
    });
    Some(Value::Object(entries.collect()))
}

struct Asked {
    client: String,
    turn: String,
    events: Receiver<Event>,
}

pub(crate) fn settle(
    events: &Receiver<Event>,
    client: &str,
    turn: &str,
    wait: Duration,
    to_the_end: bool,
) -> Sent {
    let started = Instant::now();
    let mut echoed = false;
    while let Some(left) = wait.checked_sub(started.elapsed()) {
        match events.recv_timeout(left) {
            Ok(Event::UserMessage {
                client: Some(seen), ..
            }) if seen == client => {
                echoed = true;
                if !to_the_end {
                    return Sent::Delivered { turn: turn.into() };
                }
            }
            Ok(Event::TurnCompleted { turn: ended, .. }) if ended == turn => {
                return match echoed {
                    true => Sent::Delivered { turn: turn.into() },
                    false => Sent::Dropped,
                };
            }
            Ok(Event::Closed) => {
                return Sent::Uncertain("The Codex server closed before it answered".into());
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    Sent::Uncertain("The Codex server did not confirm the request in time".into())
}

#[cfg(test)]
#[path = "codex_run_tests.rs"]
mod tests;

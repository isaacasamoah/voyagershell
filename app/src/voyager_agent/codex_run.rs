use super::codex::Settings;
use super::codex_link::{ANSWER_WAIT, Answer, Event, Link};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use voyager_contract::reply::ReplyEvent;

pub(crate) const SOCKET_WAIT: Duration = Duration::from_secs(20);
const FIRST_TURN_WAIT: Duration = Duration::from_secs(120);

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Sent {
    Delivered { turn: String },
    Refused(String),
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
                    text: String::new(),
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

pub(crate) struct CodexVoyager {
    link: Link,
    thread: String,
    sends: u64,
    dock: Arc<Mutex<Dock>>,
    dock_wait: Duration,
}

impl CodexVoyager {
    pub(crate) fn link(&self) -> &Link {
        &self.link
    }

    pub(crate) fn thread(&self) -> &str {
        &self.thread
    }

    pub(crate) fn resume(socket: &Path, thread: &str) -> Result<Self, String> {
        let link = Link::connect(socket)?;
        match link.call("thread/resume", json!({"threadId":thread})) {
            Answer::Result(_) => Ok(Self {
                link,
                thread: thread.into(),
                sends: 0,
                dock: Arc::default(),
                dock_wait: ANSWER_WAIT,
            }),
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
        let mut voyager = Self {
            link,
            thread,
            sends: 0,
            dock: Arc::default(),
            dock_wait: ANSWER_WAIT,
        };
        match voyager.send(first, FIRST_TURN_WAIT, true) {
            Sent::Delivered { .. } => Ok(voyager),
            Sent::Refused(error) | Sent::Uncertain(error) => Err(format!(
                "Voyager's first Codex message did not land: {error}"
            )),
            Sent::NeedsYou => Err("Voyager's first Codex message met an approval".into()),
        }
    }

    pub(crate) fn send(&mut self, text: &str, wait: Duration, to_the_end: bool) -> Sent {
        if self.link.closed() {
            return Sent::Refused("The Codex server is not running".into());
        }
        if self.link.approval_pending() {
            return Sent::NeedsYou;
        }
        self.sends += 1;
        let client = format!("voyager-app-{}-{}", std::process::id(), self.sends);
        let events = self.link.subscribe();
        let turn = match self.link.call(
            "turn/start",
            json!({"threadId":self.thread,"clientUserMessageId":client,"input":[{"type":"text","text":text}]}),
        ) {
            Answer::Result(result) => result
                .pointer("/turn/id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            Answer::Refused(error) => return Sent::Refused(error),
            Answer::Unanswered(error) => return Sent::Uncertain(error),
        };
        settle(&events, &client, &turn, wait, to_the_end)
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
                    false => Sent::Refused("The request ended without reaching Codex".into()),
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

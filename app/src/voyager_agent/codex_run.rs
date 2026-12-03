use super::codex::Settings;
use super::codex_link::{ANSWER_WAIT, Answer, Event, Link};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use voyager_contract::reply::ReplyEvent;

pub(crate) const SOCKET_WAIT: Duration = Duration::from_secs(20);
const FIRST_TURN_WAIT: Duration = Duration::from_secs(120);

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

pub(crate) type Settled = Box<dyn FnOnce(Sent) + Send>;

struct Held {
    text: String,
    settled: Settled,
}

struct Asked {
    client: String,
    turn: String,
    events: Receiver<Event>,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Said {
    Now(Sent),
    Held,
}

#[derive(Clone)]
pub(crate) struct CodexVoyager {
    link: Link,
    thread: String,
    sends: Arc<AtomicU64>,
    held: Arc<Mutex<VecDeque<Held>>>,
    dock: Arc<Mutex<Dock>>,
    dock_wait: Duration,
}

fn dispatch(voyager: &CodexVoyager, events: &Receiver<Event>) {
    for event in events {
        let dropped = match event {
            Event::Closed => Sent::Refused("The Codex server connection closed".into()),
            Event::ApprovalAsked { .. } => Sent::NeedsYou,
            Event::TurnCompleted { .. } => {
                let mut held = voyager.queue();
                if voyager.link.running().is_some() {
                    continue;
                }
                let Some(next) = held.pop_front() else {
                    continue;
                };
                let sent = voyager.send(&next.text, ANSWER_WAIT, false);
                drop(held);
                (next.settled)(sent);
                continue;
            }
            _ => continue,
        };
        let held: Vec<Held> = voyager.queue().drain(..).collect();
        for request in held {
            (request.settled)(dropped.clone());
        }
        if voyager.link.closed() {
            return;
        }
    }
}

impl CodexVoyager {
    pub(crate) fn link(&self) -> &Link {
        &self.link
    }

    pub(crate) fn thread(&self) -> &str {
        &self.thread
    }

    fn over(link: Link, thread: String) -> Self {
        let voyager = Self {
            link,
            thread,
            sends: Arc::default(),
            held: Arc::default(),
            dock: Arc::default(),
            dock_wait: ANSWER_WAIT,
        };
        let events = voyager.link.subscribe();
        let dispatching = voyager.clone();
        std::thread::spawn(move || dispatch(&dispatching, &events));
        voyager
    }

    fn queue(&self) -> MutexGuard<'_, VecDeque<Held>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn resume(socket: &Path, thread: &str) -> Result<Self, String> {
        let link = Link::connect(socket)?;
        match link.call("thread/resume", json!({"threadId":thread})) {
            Answer::Result(_) => Ok(Self::over(link, thread.into())),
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
        let voyager = Self::over(link, thread);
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

    fn accepted(&self, method: &str, params: Value, text: &str) -> Sent {
        match self.ask(method, params, text) {
            Ok(Asked { turn, .. }) => Sent::Delivered { turn },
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

    pub(crate) fn say_now(&self, text: &str) -> Sent {
        if let Some(turn) = self.link.running() {
            match self.accepted("turn/steer", json!({"expectedTurnId":turn}), text) {
                Sent::Refused(_) if !self.link.closed() && !self.link.approval_pending() => {}
                sent => return sent,
            }
        }
        self.accepted("turn/start", json!({}), text)
    }

    fn send_or_hold(&self, held: &mut VecDeque<Held>, text: &str, settled: Settled) -> Said {
        if self.link.closed() || self.link.approval_pending() {
            return Said::Now(self.send(text, ANSWER_WAIT, false));
        }
        if self.link.running().is_some() || !held.is_empty() {
            held.push_back(Held {
                text: text.into(),
                settled,
            });
            return Said::Held;
        }
        Said::Now(self.send(text, ANSWER_WAIT, false))
    }

    pub(crate) fn say(&self, text: &str, settled: Settled) -> Said {
        let mut held = self.queue();
        self.send_or_hold(&mut held, text, settled)
    }

    pub(crate) fn holds(&self) -> bool {
        !self.queue().is_empty()
    }

    pub(crate) fn say_rest(&self, text: &str, turn: Option<&str>, settled: Settled) -> Said {
        let mut held = self.queue();
        if let Some(last) = held.back_mut() {
            last.text = text.into();
            return Said::Held;
        }
        let Some(turn) = turn else {
            return self.send_or_hold(&mut held, text, settled);
        };
        match self.request(
            "turn/steer",
            json!({"expectedTurnId":turn}),
            text,
            ANSWER_WAIT,
            false,
        ) {
            Sent::Refused(_) if !self.link.closed() && !self.link.approval_pending() => {
                self.send_or_hold(&mut held, text, settled)
            }
            sent => Said::Now(sent),
        }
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

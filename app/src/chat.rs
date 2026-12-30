use crate::{
    replies::{self, Ending, Replies, Turn},
    spoken,
    voice::parts::SendFailure,
    voyager_adapter::Voyager,
};
use std::{
    collections::HashSet,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};
use voyager_contract::conversation::{
    Action, Delivery, Message, Phase, Reply, Request, Role, Snapshot,
};

const LOOK: Duration = Duration::from_millis(100);
const SNAPSHOT_WAIT: Duration = Duration::from_secs(20);
const MESSAGES_KEPT: usize = 64;
const BYTES_KEPT: usize = 192 * 1024;
const FAILED: &str = "That didn't work.";
const EMPTY: &str = "Type a message first.";

fn message_key(turn: &Turn, message: &replies::Message) -> (String, String) {
    (turn.id.clone(), message.id.clone())
}

#[derive(Default)]
struct Record {
    snapshot: Snapshot,
    sent: bool,
    seen: HashSet<String>,
    read_aloud: HashSet<(String, String)>,
}

impl Record {
    fn push(&mut self, id: String, role: Role, text: &str) {
        while self.snapshot.messages.len() >= MESSAGES_KEPT
            || self
                .snapshot
                .messages
                .iter()
                .map(|message| message.text.len())
                .sum::<usize>()
                + text.len()
                > BYTES_KEPT
        {
            if self.snapshot.messages.is_empty() {
                break;
            }
            self.snapshot.messages.remove(0);
            self.snapshot.omitted = self.snapshot.omitted.saturating_add(1);
        }
        self.snapshot.messages.push(Message {
            id,
            role,
            text: text.to_owned(),
        });
    }

    fn follow(&mut self, turns: &[Turn], next: impl Fn() -> String) -> bool {
        let mut drawn = false;
        let mut ended = false;
        for turn in turns {
            let last_words = match &turn.ending {
                Some(Ending::Stopped { text, .. }) => Some(text),
                _ => None,
            };
            for (message, aloud) in turn.marked() {
                if turn.in_chat && turn.ending.is_none() {
                    continue;
                }
                let drawn_at_the_end = turn.in_chat && last_words == Some(&message.text);
                if self.read_aloud.insert(message_key(turn, message)) && !drawn_at_the_end {
                    self.push(next(), Role::Assistant, aloud.trim_end());
                    drawn = true;
                }
            }
            let Some(ending) = &turn.ending else {
                continue;
            };
            if !self.seen.insert(turn.id.clone()) {
                continue;
            }
            ended = true;
            if !turn.in_chat {
                continue;
            }
            match ending {
                Ending::Stopped { text, .. } => self.push(next(), Role::Assistant, text),
                Ending::Failed { error } => {
                    self.push(next(), Role::Assistant, &format!("{FAILED} {error}"));
                }
                Ending::Lost => {}
            }
            drawn = true;
        }
        self.seen
            .retain(|seen| turns.iter().any(|turn| &turn.id == seen));
        self.read_aloud
            .retain(|(seen, _)| turns.iter().any(|turn| &turn.id == seen));
        let running = turns
            .iter()
            .any(|turn| turn.in_chat && turn.ending.is_none());
        if ended && !running {
            self.sent = false;
        }
        let phase = if self.sent || running {
            Phase::Working
        } else {
            Phase::Idle
        };
        let moved = phase != self.snapshot.phase;
        self.snapshot.phase = phase;
        drawn || moved
    }
}

#[derive(Default)]
struct Shared {
    record: Mutex<Record>,
    changed: Condvar,
    sequence: AtomicU64,
}

#[derive(Clone, Default)]
pub struct Lines(Arc<Shared>);

impl Lines {
    fn locked(&self) -> MutexGuard<'_, Record> {
        self.0.record.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn edit(&self, edit: impl FnOnce(&mut Record) -> bool) {
        let mut record = self.locked();
        if edit(&mut record) {
            record.snapshot.version = record.snapshot.version.saturating_add(1);
            self.0.changed.notify_all();
        }
    }

    fn next_id(&self, prefix: &str) -> String {
        format!(
            "{prefix}-{}",
            self.0.sequence.fetch_add(1, Ordering::Relaxed)
        )
    }

    pub fn note(&self, text: &str) {
        let id = self.next_id("note");
        self.edit(|record| {
            record.push(id, Role::Assistant, text);
            true
        });
    }

    fn follow(&self, turns: &[Turn]) {
        self.edit(|record| record.follow(turns, || self.next_id("voyager")));
    }

    pub fn snapshot(&self, after: Option<u64>) -> Option<Snapshot> {
        let record = self.locked();
        let record = if after == Some(record.snapshot.version) {
            self.0
                .changed
                .wait_timeout_while(record, SNAPSHOT_WAIT, |record| {
                    after == Some(record.snapshot.version)
                })
                .unwrap_or_else(PoisonError::into_inner)
                .0
        } else {
            record
        };
        (after != Some(record.snapshot.version)).then(|| record.snapshot.clone())
    }
}

#[derive(Clone)]
pub struct Chat {
    lines: Lines,
    voyager: Arc<dyn Voyager>,
    replies: Replies,
}

impl Chat {
    pub fn start(lines: Lines, voyager: Arc<dyn Voyager>, replies: Replies) -> Self {
        lines.edit(|record| {
            let turns = replies.snapshot().turns;
            record.read_aloud = turns
                .iter()
                .flat_map(|turn| turn.finished().map(|message| message_key(turn, message)))
                .collect();
            record.seen = turns.into_iter().map(|turn| turn.id).collect();
            false
        });
        let shared = Arc::downgrade(&lines.0);
        let watched = replies.clone();
        thread::spawn(move || follow(&shared, &watched));
        Self {
            lines,
            voyager,
            replies,
        }
    }

    pub fn request_id(&self) -> String {
        self.lines.next_id("chat")
    }

    pub fn snapshot(&self, after: Option<u64>) -> Option<Snapshot> {
        self.lines.snapshot(after)
    }

    pub fn call(&self, request: Request) -> Reply {
        let Action::Send { text } = request.action;
        let (delivery, error) = self.send(&request.request_id, &text);
        Reply {
            request_id: request.request_id,
            delivery,
            error,
        }
    }

    fn send(&self, id: &str, text: &str) -> (Delivery, Option<String>) {
        if text.trim().is_empty() {
            return (Delivery::Rejected, Some(EMPTY.into()));
        }
        if let Some(line) = self.replies.unbound() {
            return (Delivery::Rejected, Some(line.into()));
        }
        let sent = self.voyager.say(&spoken::chat_prompt(text));
        let (delivery, error) = match sent {
            Ok(()) => (Delivery::Accepted, None),
            Err(failure @ SendFailure::Refused(_)) => {
                return (Delivery::Rejected, Some(failure.reason()));
            }
            Err(failure @ SendFailure::Uncertain) => {
                (Delivery::Unconfirmed, Some(failure.reason()))
            }
        };
        self.lines.edit(|record| {
            record.push(id.to_owned(), Role::User, text);
            if delivery == Delivery::Accepted {
                record.sent = true;
                record.snapshot.phase = Phase::Working;
            }
            record.snapshot.error = None;
            true
        });
        (delivery, error)
    }
}

fn follow(shared: &Weak<Shared>, replies: &Replies) {
    loop {
        thread::sleep(LOOK);
        let Some(shared) = shared.upgrade() else {
            return;
        };
        Lines(shared).follow(&replies.snapshot().turns);
    }
}

#[cfg(test)]
mod tests;

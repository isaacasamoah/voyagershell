use crate::{
    replies::{Ending, Replies, Turn},
    spoken::{self, Kind},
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
const NOTHING_STOPPED: &str = "Nothing was stopped. Voyager had no answer running.";
const STILL_WORKING: &str =
    "Voyager is still working. Interrupt reached it, but its answer did not stop.";
const STILL_WORKING_OUTCOME: &str = "still_working";
const EMPTY: &str = "Type a message first.";
const VOICE_ELSEWHERE: &str = "Voice starts from the avatar.";

#[derive(Default)]
struct Record {
    snapshot: Snapshot,
    waiting: usize,
    seen: HashSet<String>,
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
            request_id: id.clone(),
            id,
            role,
            text: text.to_owned(),
            context: None,
            tool: None,
        });
    }

    fn settle_phase(&mut self) {
        self.snapshot.phase = if self.waiting == 0 {
            Phase::Idle
        } else {
            Phase::Working
        };
    }

    fn follow(&mut self, turns: &[Turn], next: impl Fn() -> String) -> bool {
        let mut drawn = false;
        for turn in turns {
            let Some(ending) = &turn.ending else {
                continue;
            };
            if !self.seen.insert(turn.id.clone()) || turn.kind != Kind::Chat {
                continue;
            }
            self.waiting = self.waiting.saturating_sub(1);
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
        if drawn {
            self.settle_phase();
        }
        drawn
    }

    fn stop_waiting(&mut self, turns: &[Turn]) {
        for turn in turns.iter().filter(|turn| turn.ending.is_none()) {
            self.seen.insert(turn.id.clone());
        }
        self.waiting = 0;
        self.settle_phase();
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
            record.seen = replies
                .snapshot()
                .turns
                .into_iter()
                .map(|turn| turn.id)
                .collect();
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
        let (delivery, error) = match request.action {
            Action::Send { text } => self.send(&request.request_id, &text),
            Action::Interrupt => self.interrupt(),
            Action::StartVoice => (Delivery::Rejected, Some(VOICE_ELSEWHERE.into())),
        };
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
            Err(failure) if failure.refused => return (Delivery::Rejected, Some(failure.reason)),
            Err(failure) => (Delivery::Unconfirmed, Some(failure.reason)),
        };
        self.lines.edit(|record| {
            record.push(id.to_owned(), Role::User, text);
            if delivery == Delivery::Accepted {
                record.waiting += 1;
            }
            record.snapshot.error = None;
            record.settle_phase();
            true
        });
        (delivery, error)
    }

    fn interrupt(&self) -> (Delivery, Option<String>) {
        match self.voyager.interrupt().as_deref() {
            Some(STILL_WORKING_OUTCOME) => (Delivery::Rejected, Some(STILL_WORKING.into())),
            Some(_) => {
                let turns = self.replies.snapshot().turns;
                self.lines.edit(|record| {
                    record.stop_waiting(&turns);
                    true
                });
                (Delivery::Accepted, None)
            }
            None => (Delivery::Rejected, Some(NOTHING_STOPPED.into())),
        }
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
#[path = "chat_tests.rs"]
mod tests;

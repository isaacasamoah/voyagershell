use crate::spoken::{Aloud, Kind, TurnLedger, has_reply_marker, read_aloud, strip_reply_marker};
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    io::Write,
    sync::{Arc, Mutex, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};
use voyager_contract::reply::ReplyEvent;

pub const TURN_BYTES: usize = 256 * 1024;
const TURNS_KEPT: usize = 8;
const STARTED_KEPT: usize = 8;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Ending {
    Stopped { text: String },
    Failed { error: String },
    Lost,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Message {
    pub id: String,
    pub text: String,
    pub complete: bool,
    pub aloud: Option<Aloud>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Turn {
    pub id: String,
    pub messages: Vec<Message>,
    pub ending: Option<Ending>,
    pub truncated: bool,
    pub kind: Kind,
    pub in_chat: bool,
}

impl Turn {
    pub fn finished(&self) -> impl Iterator<Item = &Message> {
        let whole = matches!(self.ending, Some(Ending::Stopped { .. }));
        self.messages
            .iter()
            .filter(move |message| message.complete || whole)
    }

    pub fn marked(&self) -> impl Iterator<Item = (&Message, &str)> {
        self.finished()
            .filter(|_| self.kind != Kind::Spoken)
            .filter_map(|message| Some((message, message.aloud.as_ref()?.words.as_str())))
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Unreadable {
    pub event: String,
    pub error: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Snapshot {
    pub turns: Vec<Turn>,
    pub unreadable: Option<Unreadable>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Step {
    Streaming,
    Started(String),
    Ended,
    Silent,
}

#[derive(Default)]
struct Pending {
    next: u32,
    held: BTreeMap<u32, (String, bool)>,
}

enum Stopping {
    Text(String),
    Failed(String),
}

enum Course {
    Open,
    Lost,
    Stopped(Stopping),
    StoppedAfterLost(Stopping),
}

impl Course {
    fn stopping(&self) -> Option<&Stopping> {
        match self {
            Self::Stopped(stopping) | Self::StoppedAfterLost(stopping) => Some(stopping),
            Self::Open | Self::Lost => None,
        }
    }

    fn stop(&mut self, stopping: Stopping) {
        *self = match self {
            Self::Open | Self::Stopped(_) => Self::Stopped(stopping),
            Self::Lost | Self::StoppedAfterLost(_) => Self::StoppedAfterLost(stopping),
        };
    }

    fn reopen(&mut self) {
        *self = match self {
            Self::Open | Self::Stopped(_) => Self::Open,
            Self::Lost | Self::StoppedAfterLost(_) => Self::Lost,
        };
    }
}

struct Slot {
    id: String,
    messages: Vec<Message>,
    pending: Vec<Pending>,
    bytes: usize,
    truncated: bool,
    course: Course,
    kind: Kind,
    chat_joined: bool,
    miss_noted: bool,
}

#[derive(Default)]
struct State {
    turns: VecDeque<Slot>,
    chat_joined: VecDeque<String>,
    started: VecDeque<String>,
    unreadable: Option<Unreadable>,
    arrivals: u64,
    latest: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unbound {
    CommandMissing,
}

impl Unbound {
    fn line(self) -> &'static str {
        match self {
            Self::CommandMissing => "Voyager can't reply: the voyager command is missing.",
        }
    }
}

#[derive(Clone, Default)]
pub struct Replies {
    state: Arc<Mutex<State>>,
    unbound: Arc<Mutex<Option<Unbound>>>,
    turns: Arc<Mutex<TurnLedger>>,
}

impl Replies {
    pub fn turns(&self) -> Arc<Mutex<TurnLedger>> {
        self.turns.clone()
    }

    pub fn spoken_arrived(&self, prompt: &str) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let known = state.turns.iter().any(|slot| slot.id == prompt)
            || state.started.iter().any(|id| id == prompt);
        if known {
            return;
        }
        state.started.push_back(prompt.into());
        while state.started.len() > STARTED_KEPT {
            state.started.pop_front();
        }
    }

    pub fn spoken_turn_running(&self) -> bool {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.silent().is_some()
            || state.turns.back().is_some_and(|slot| {
                slot.kind == Kind::Spoken && matches!(slot.course, Course::Open)
            })
    }

    pub fn turns_so_far(&self) -> HashSet<String> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let begun = state.turns.iter().map(|slot| &slot.id);
        begun.chain(&state.started).cloned().collect()
    }

    pub fn set_unbound(&self, reason: Option<Unbound>) {
        *self.unbound.lock().unwrap_or_else(PoisonError::into_inner) = reason;
    }

    pub fn unbound(&self) -> Option<&'static str> {
        let reason = *self.unbound.lock().unwrap_or_else(PoisonError::into_inner);
        reason.map(Unbound::line)
    }

    pub fn snapshot(&self) -> Snapshot {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let written = state.turns.iter().map(Slot::view);
        let silent = state.silent().map(|id| Turn {
            id: id.clone(),
            kind: Kind::Spoken,
            ..Turn::default()
        });
        Snapshot {
            turns: written.chain(silent).collect(),
            unreadable: state.unreadable.clone(),
        }
    }

    pub fn chat_joined(&self, turn: &str) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(slot) = state.turns.iter_mut().find(|slot| slot.id == turn) {
            slot.chat_joined = true;
        } else if !state.chat_joined.iter().any(|joined| joined == turn) {
            state.chat_joined.push_back(turn.into());
            while state.chat_joined.len() > TURNS_KEPT {
                state.chat_joined.pop_front();
            }
        }
    }

    pub fn prompt_arrived(&self, turn: &str) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.arrivals += 1;
        state.latest = Some(turn.to_owned());
    }

    pub fn arrivals(&self) -> u64 {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .arrivals
    }

    pub fn latest(&self) -> Option<String> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .latest
            .clone()
    }

    pub fn latest_ended(&self) -> bool {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.latest.as_ref().is_none_or(|turn| {
            state
                .turns
                .iter()
                .any(|slot| &slot.id == turn && !matches!(slot.course, Course::Open))
        })
    }

    pub fn accept(&self, event: ReplyEvent) -> Step {
        self.accept_with(event, |_| Kind::Typed)
    }

    pub fn accept_with(&self, event: ReplyEvent, observe: impl FnOnce(&str) -> Kind) -> Step {
        let (step, missed) = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.accept(event, observe)
        };
        if missed {
            note_miss(&mut std::io::stderr(), SystemTime::now());
        }
        step
    }
}

fn note_miss(out: &mut impl Write, now: SystemTime) {
    let seconds = now
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let _ = writeln!(
        out,
        "Voyager's reply came without the reply marker at unix time {seconds}"
    );
}

impl State {
    fn silent(&self) -> Option<&String> {
        let newest = self.started.back();
        newest.filter(|id| self.latest.as_ref() == Some(id))
    }

    fn accept(&mut self, event: ReplyEvent, observe: impl FnOnce(&str) -> Kind) -> (Step, bool) {
        match event {
            ReplyEvent::Unreadable { event, error } => {
                self.unreadable = Some(Unreadable { event, error });
                (Step::Streaming, false)
            }
            ReplyEvent::Text {
                turn,
                message,
                index,
                last,
                text,
            } => {
                let (slot, started) = self.slot(&turn);
                slot.take(&message, index, last, text);
                if started {
                    slot.kind = observe(&turn);
                    (Step::Started(turn), false)
                } else {
                    (Step::Streaming, false)
                }
            }
            ReplyEvent::TurnEnd { turn, text } => {
                self.stop(Some(turn), Stopping::Text(text), observe)
            }
            ReplyEvent::TurnFailed { turn, error } => {
                self.stop(turn, Stopping::Failed(error), observe)
            }
        }
    }

    fn slot(&mut self, turn: &str) -> (&mut Slot, bool) {
        let found = self.turns.iter().position(|slot| slot.id == turn);
        let started = found.is_none();
        if started {
            match self.started.iter().position(|id| id == turn) {
                Some(at) => drop(self.started.drain(..=at)),
                None => self.started.clear(),
            }
            if let Some(previous) = self.turns.back_mut()
                && matches!(previous.course, Course::Open)
            {
                previous.course = Course::Lost;
            }
            let mut slot = Slot::new(turn);
            if let Some(at) = self.chat_joined.iter().position(|joined| joined == turn) {
                self.chat_joined.remove(at);
                slot.chat_joined = true;
            }
            self.turns.push_back(slot);
            while self.turns.len() > TURNS_KEPT {
                self.turns.pop_front();
            }
        }
        let index = found.unwrap_or(self.turns.len() - 1);
        (&mut self.turns[index], started)
    }

    fn stop(
        &mut self,
        turn: Option<String>,
        stopping: Stopping,
        observe: impl FnOnce(&str) -> Kind,
    ) -> (Step, bool) {
        let known = match &turn {
            Some(turn) => self.turns.iter().any(|slot| &slot.id == turn),
            None => !self.turns.is_empty(),
        };
        let id = turn.unwrap_or_else(|| {
            self.turns
                .back()
                .map(|slot| slot.id.clone())
                .unwrap_or_default()
        });
        let (slot, _) = self.slot(&id);
        slot.course.stop(stopping);
        if !known {
            slot.kind = observe(&id);
        }
        let step = if known { Step::Ended } else { Step::Silent };
        (step, slot.marker_missed())
    }
}

impl Slot {
    fn new(id: &str) -> Self {
        Self {
            id: id.into(),
            messages: Vec::new(),
            pending: Vec::new(),
            bytes: 0,
            truncated: false,
            course: Course::Open,
            kind: Kind::Typed,
            chat_joined: false,
            miss_noted: false,
        }
    }

    fn take(&mut self, message: &str, index: u32, last: bool, text: String) {
        let slot = match self.messages.iter().position(|seen| seen.id == message) {
            Some(slot) => slot,
            None => {
                if self.carries_on_with(&text) {
                    self.course.reopen();
                }
                self.messages.push(Message {
                    id: message.into(),
                    ..Message::default()
                });
                self.pending.push(Pending::default());
                self.messages.len() - 1
            }
        };
        let pending = &mut self.pending[slot];
        if index < pending.next || pending.held.contains_key(&index) {
            return;
        }
        if self.bytes + text.len() > TURN_BYTES {
            self.truncated = true;
            return;
        }
        self.bytes += text.len();
        pending.held.insert(index, (text, last));
        let message = &mut self.messages[slot];
        while let Some((text, last)) = pending.held.remove(&pending.next) {
            message.text.push_str(&text);
            message.complete |= last;
            pending.next += 1;
        }
    }

    fn still_arriving(&self) -> Option<&str> {
        let Some(Stopping::Text(whole)) = self.course.stopping() else {
            return None;
        };
        let arrived = self
            .messages
            .iter()
            .any(|message| message.text.trim_end() == whole.trim_end());
        (!arrived).then_some(whole)
    }

    fn carries_on_with(&self, words: &str) -> bool {
        match self.course.stopping() {
            Some(Stopping::Failed(_)) => false,
            _ => self
                .still_arriving()
                .is_none_or(|whole| !whole.contains(words)),
        }
    }

    fn marker_missed(&mut self) -> bool {
        let Some(Stopping::Text(text)) = self.course.stopping() else {
            return false;
        };
        let missed = !self.miss_noted
            && !text.trim().is_empty()
            && !has_reply_marker(text)
            && !self
                .messages
                .iter()
                .any(|message| has_reply_marker(&message.text));
        self.miss_noted |= missed;
        missed
    }

    fn view(&self) -> Turn {
        let said_at_the_stop = self
            .messages
            .last()
            .zip(self.still_arriving())
            .filter(|(message, whole)| !message.complete && whole.starts_with(&message.text));
        let messages: Vec<Message> = self
            .messages
            .iter()
            .map(|message| {
                let text = match said_at_the_stop {
                    Some((last, whole)) if last.id == message.id => whole,
                    _ => &message.text,
                };
                Message {
                    text: strip_reply_marker(text).into_owned(),
                    aloud: read_aloud(text),
                    ..message.clone()
                }
            })
            .collect();
        let ending = match &self.course {
            Course::Stopped(Stopping::Text(text))
            | Course::StoppedAfterLost(Stopping::Text(text)) => Some(Ending::Stopped {
                text: strip_reply_marker(text).into_owned(),
            }),
            Course::Stopped(Stopping::Failed(error))
            | Course::StoppedAfterLost(Stopping::Failed(error)) => Some(Ending::Failed {
                error: error.clone(),
            }),
            Course::Lost => Some(Ending::Lost),
            Course::Open => None,
        };
        Turn {
            id: self.id.clone(),
            messages,
            ending,
            truncated: self.truncated,
            kind: self.kind,
            in_chat: self.kind == Kind::Chat || self.chat_joined,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use voyager_principles::serves;

    fn chunk(turn: &str, message: &str, index: u32, last: bool, text: &str) -> ReplyEvent {
        ReplyEvent::Text {
            turn: turn.into(),
            message: message.into(),
            index,
            last,
            text: text.into(),
        }
    }

    fn end(turn: &str, text: &str) -> ReplyEvent {
        ReplyEvent::TurnEnd {
            turn: turn.into(),
            text: text.into(),
        }
    }

    fn only(replies: &Replies) -> Turn {
        let mut turns = replies.snapshot().turns;
        assert_eq!(turns.len(), 1);
        turns.remove(0)
    }

    fn stopped(text: &str) -> Option<Ending> {
        Some(Ending::Stopped { text: text.into() })
    }

    #[test]
    fn chunks_arriving_out_of_order_and_twice_read_in_order() {
        let replies = Replies::default();
        for (index, last, text) in [
            (2, true, "three"),
            (0, false, "one "),
            (0, false, "one "),
            (1, false, "two "),
            (2, true, "three"),
        ] {
            replies.accept(chunk("t1", "m1", index, last, text));
        }
        let turn = only(&replies);
        assert_eq!(turn.messages[0].text, "one two three");
        assert!(turn.messages[0].complete);
    }

    #[test]
    fn a_chunk_after_a_gap_waits_for_the_missing_one() {
        let replies = Replies::default();
        replies.accept(chunk("t1", "m1", 0, false, "a"));
        replies.accept(chunk("t1", "m1", 2, true, "c"));
        let turn = only(&replies);
        assert_eq!(turn.messages[0].text, "a");
        assert!(!turn.messages[0].complete);
        replies.accept(chunk("t1", "m1", 1, false, "b"));
        let turn = only(&replies);
        assert_eq!(turn.messages[0].text, "abc");
        assert!(turn.messages[0].complete);
    }

    #[test]
    fn the_turn_end_is_seen_and_matches_the_streamed_final_message() {
        let replies = Replies::default();
        assert_eq!(
            replies.accept(chunk("t1", "m1", 0, false, "Done.\n")),
            Step::Started("t1".into())
        );
        assert_eq!(
            replies.accept(chunk("t1", "m1", 1, true, "")),
            Step::Streaming
        );
        assert_eq!(replies.accept(end("t1", "Done.")), Step::Ended);
        assert_eq!(only(&replies).ending, stopped("Done."));
    }

    #[test]
    fn the_reply_marker_is_gone_from_the_streamed_message_and_the_stop_text() {
        let replies = Replies::default();
        replies.accept(chunk("t1", "m1", 0, false, "[v"));
        assert_eq!(only(&replies).messages[0].text, "[v");
        replies.accept(chunk("t1", "m1", 1, false, "y] Done.\n"));
        replies.accept(chunk("t1", "m1", 2, true, "More."));
        replies.accept(end("t1", "[vy] Done.\nMore."));
        let turn = only(&replies);
        assert_eq!(turn.messages[0].text, "Done.\nMore.");
        assert_eq!(turn.ending, stopped("Done.\nMore."));
    }

    fn missed(state: &mut State, event: ReplyEvent) -> bool {
        state.accept(event, |_| Kind::Typed).1
    }

    #[test]
    fn a_stop_without_the_marker_is_a_miss_once_per_turn() {
        let mut state = State::default();
        assert!(!missed(&mut state, chunk("t1", "m1", 0, true, "Done.")));
        assert!(missed(&mut state, end("t1", "Done.")));
        assert!(!missed(&mut state, end("t1", "Done.")));
        assert!(missed(&mut state, end("t2", "Again.")));
    }

    #[test]
    fn a_marked_reply_an_empty_stop_and_a_failure_are_no_miss() {
        let mut state = State::default();
        assert!(!missed(&mut state, end("t1", "[vy] Done.")));
        assert!(!missed(&mut state, end("t2", "  ")));
        let failed = ReplyEvent::TurnFailed {
            turn: Some("t3".into()),
            error: "rate_limit".into(),
        };
        assert!(!missed(&mut state, failed));
        assert!(!missed(
            &mut state,
            chunk("t4", "m1", 0, true, "[vy] First.")
        ));
        assert!(!missed(&mut state, end("t4", "Second message.")));
    }

    #[test]
    fn the_miss_line_gives_the_time_and_no_reply_text() {
        let mut out = Vec::new();
        note_miss(&mut out, UNIX_EPOCH + Duration::from_secs(1_700_000_000));
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "Voyager's reply came without the reply marker at unix time 1700000000\n"
        );
    }

    #[test]
    fn a_reply_without_the_marker_reads_unchanged() {
        let replies = Replies::default();
        replies.accept(chunk("t1", "m1", 0, true, "Done."));
        replies.accept(end("t1", "Done."));
        let turn = only(&replies);
        assert_eq!(turn.messages[0].text, "Done.");
        assert_eq!(turn.ending, stopped("Done."));
    }

    #[test]
    fn a_lost_chunk_leaves_the_turn_taking_the_stop_text() {
        let replies = Replies::default();
        replies.accept(chunk("t1", "m1", 0, false, "a\n"));
        replies.accept(chunk("t1", "m1", 2, true, "c"));
        replies.accept(end("t1", "a\nb\nc"));
        assert_eq!(only(&replies).ending, stopped("a\nb\nc"));
    }

    #[test]
    fn the_final_chunk_arriving_just_after_the_stop_completes_the_message() {
        let replies = Replies::default();
        replies.accept(chunk("t1", "m1", 0, false, "a"));
        replies.accept(end("t1", "ab"));
        assert_eq!(only(&replies).ending, stopped("ab"));
        assert_eq!(
            replies.accept(chunk("t1", "m1", 1, true, "b")),
            Step::Streaming
        );
        let turn = only(&replies);
        assert_eq!(turn.messages[0].text, "ab");
        assert_eq!(turn.ending, stopped("ab"));
    }

    #[test]
    fn a_stop_hook_that_continues_a_turn_reopens_it_and_the_second_stop_settles_it() {
        let replies = Replies::default();
        replies.accept(chunk("t1", "m1", 0, true, "first"));
        replies.accept(end("t1", "first"));
        assert_eq!(only(&replies).ending, stopped("first"));
        assert_eq!(
            replies.accept(chunk("t1", "m2", 0, true, "second")),
            Step::Streaming
        );
        assert_eq!(only(&replies).ending, None);
        assert_eq!(replies.accept(end("t1", "second")), Step::Ended);
        let turn = only(&replies);
        assert_eq!(turn.messages.len(), 2);
        assert_eq!(turn.ending, stopped("second"));
    }

    #[test]
    fn a_turn_whose_last_message_arrives_after_its_end_stays_ended() {
        let replies = Replies::default();
        replies.spoken_arrived("t1");
        replies.accept_with(end("t1", "Docked it. Then renamed it."), |_| Kind::Spoken);
        for (index, last, words) in [(1, true, "Then renamed it."), (0, false, "Docked it. ")] {
            replies.accept(chunk("t1", "m1", index, last, words));
            let turn = only(&replies);
            assert_eq!(turn.ending, stopped("Docked it. Then renamed it."));
            assert_eq!(turn.messages[0].text, "Docked it. Then renamed it.");
            assert!(!replies.spoken_turn_running());
        }
    }

    #[test]
    fn a_turn_that_carries_on_with_the_words_it_ended_with_is_open_again() {
        for opening in ["[vy] Done.\n\n", "[vy]\n", ""] {
            let replies = Replies::default();
            let first = "[vy] Done.\n\nThe build passed.";
            replies.accept(chunk("t1", "m1", 0, true, first));
            replies.accept(end("t1", first));
            replies.accept(chunk("t1", "m2", 0, false, opening));
            replies.accept(chunk("t1", "m2", 1, true, "The logs are clean."));
            let turn = only(&replies);
            assert_eq!(turn.ending, None, "{opening:?}");
            assert!(turn.messages[1].text.ends_with("The logs are clean."));
            assert!(!turn.messages[1].text.contains("The build passed."));
        }
    }

    #[test]
    fn a_message_that_arrives_after_its_turn_failed_leaves_it_failed() {
        let replies = Replies::default();
        replies.accept(ReplyEvent::TurnFailed {
            turn: Some("t1".into()),
            error: "rate_limit".into(),
        });
        replies.accept(chunk("t1", "m1", 0, true, "[vy] Reading it."));
        let failed = Ending::Failed {
            error: "rate_limit".into(),
        };
        assert_eq!(only(&replies).ending, Some(failed));
    }

    #[test]
    fn a_message_cut_short_keeps_its_own_words_when_its_turn_ends_with_an_earlier_one() {
        for earlier in ["Let me check.", "Two things are done."] {
            for ending in [earlier, ""] {
                let replies = Replies::default();
                replies.accept(chunk("t1", "m1", 0, true, earlier));
                replies.accept(chunk("t1", "m2", 0, false, "Two things are"));
                replies.accept(end("t1", ending));
                assert_eq!(only(&replies).messages[1].text, "Two things are");
            }
        }
    }

    #[test]
    fn a_failed_turn_closes_with_its_error() {
        let replies = Replies::default();
        replies.accept(chunk("t1", "m1", 0, false, "a"));
        assert_eq!(
            replies.accept(ReplyEvent::TurnFailed {
                turn: Some("t1".into()),
                error: "rate_limit".into()
            }),
            Step::Ended
        );
        assert_eq!(
            only(&replies).ending,
            Some(Ending::Failed {
                error: "rate_limit".into()
            })
        );
    }

    #[test]
    fn a_failure_with_no_turn_closes_the_latest_turn() {
        let replies = Replies::default();
        replies.accept(chunk("t1", "m1", 0, false, "a"));
        replies.accept(ReplyEvent::TurnFailed {
            turn: None,
            error: "server_error".into(),
        });
        assert_eq!(
            only(&replies).ending,
            Some(Ending::Failed {
                error: "server_error".into()
            })
        );
    }

    #[test]
    fn a_turn_that_ends_with_no_streamed_text_is_silent_and_still_recorded() {
        let replies = Replies::default();
        assert_eq!(
            replies.accept(end("t1", "Only the stop text")),
            Step::Silent
        );
        let turn = only(&replies);
        assert_eq!(turn.id, "t1");
        assert_eq!(turn.ending, stopped("Only the stop text"));
    }

    #[test]
    fn each_stop_settles_its_own_turn_whatever_order_the_hooks_arrive_in() {
        let replies = Replies::default();
        replies.accept(chunk("t1", "m1", 0, true, "a"));
        replies.accept(chunk("t2", "m2", 0, true, "b"));
        replies.accept(end("t1", "a"));
        replies.accept(end("t2", "b"));
        let turns = replies.snapshot().turns;
        assert_eq!(turns[0].ending, stopped("a"));
        assert_eq!(turns[1].ending, stopped("b"));
    }

    #[test]
    fn a_new_turn_marks_a_turn_whose_stop_has_not_come_as_lost_until_it_does() {
        let replies = Replies::default();
        replies.accept(chunk("t1", "m1", 0, true, "a"));
        assert_eq!(
            replies.accept(chunk("t2", "m2", 0, true, "b")),
            Step::Started("t2".into())
        );
        let turns = replies.snapshot().turns;
        assert_eq!(turns[0].ending, Some(Ending::Lost));
        assert_eq!(turns[1].ending, None);
        replies.accept(end("t1", "a"));
        assert_eq!(replies.snapshot().turns[0].ending, stopped("a"));
    }

    #[test]
    fn a_turn_that_was_lost_before_its_stop_reads_lost_again_when_it_continues() {
        let replies = Replies::default();
        replies.accept(chunk("t1", "m1", 0, true, "a"));
        replies.accept(chunk("t2", "m2", 0, true, "b"));
        replies.accept(end("t1", "a"));
        replies.accept(chunk("t1", "m3", 0, true, "c"));
        assert_eq!(replies.snapshot().turns[0].ending, Some(Ending::Lost));
    }

    #[test]
    fn a_turn_is_capped_and_then_marked_truncated() {
        let replies = Replies::default();
        let big = "x".repeat(TURN_BYTES);
        replies.accept(chunk("t1", "m1", 0, false, &big));
        replies.accept(chunk("t1", "m1", 1, true, "y"));
        let turn = only(&replies);
        assert!(turn.truncated);
        assert_eq!(turn.messages[0].text.len(), TURN_BYTES);
        replies.accept(end("t1", &format!("{big}y")));
        assert_eq!(only(&replies).ending, stopped(&format!("{big}y")));
    }

    #[test]
    fn only_the_latest_turns_are_kept() {
        let replies = Replies::default();
        for number in 0..TURNS_KEPT + 3 {
            replies.accept(chunk(&format!("t{number}"), "m", 0, true, "x"));
        }
        let turns = replies.snapshot().turns;
        assert_eq!(turns.len(), TURNS_KEPT);
        assert_eq!(turns[0].id, "t3");
    }

    #[test]
    fn an_unreadable_event_is_kept_for_the_chat_to_show() {
        let replies = Replies::default();
        replies.accept(ReplyEvent::Unreadable {
            event: "Stop".into(),
            error: "missing field".into(),
        });
        assert_eq!(
            replies.snapshot().unreadable,
            Some(Unreadable {
                event: "Stop".into(),
                error: "missing field".into()
            })
        );
    }

    #[test]
    fn a_spoken_prompt_is_a_running_spoken_turn_from_its_arrival_until_its_stop() {
        let replies = Replies::default();
        assert!(!replies.spoken_turn_running());
        replies.prompt_arrived("p1");
        replies.spoken_arrived("p1");
        assert!(replies.spoken_turn_running());
        replies.accept_with(chunk("p1", "m1", 0, false, "Working."), |_| Kind::Spoken);
        assert!(replies.spoken_turn_running());
        replies.accept_with(end("p1", "Done."), |_| Kind::Spoken);
        assert!(!replies.spoken_turn_running());
    }

    #[test]
    fn a_spoken_prompt_that_reaches_another_turn_does_not_make_it_the_persons_turn() {
        let replies = Replies::default();
        replies.accept(chunk("a1", "m1", 0, false, "Relaying."));
        replies.spoken_arrived("a1");
        assert!(!replies.spoken_turn_running());
    }

    #[test]
    fn a_spoken_prompt_that_wrote_nothing_stops_running_when_another_prompt_arrives() {
        let replies = Replies::default();
        replies.prompt_arrived("p1");
        replies.spoken_arrived("p1");
        replies.prompt_arrived("t2");
        assert!(!replies.spoken_turn_running());
    }

    #[test]
    fn a_later_turn_clears_a_spoken_prompt_that_never_produced_a_turn() {
        let replies = Replies::default();
        replies.spoken_arrived("p1");
        replies.accept(chunk("a1", "m1", 0, false, "Relaying."));
        assert!(!replies.spoken_turn_running());
    }

    serves!(
        Principle::VoiceIsThePersons,
        a_later_turn_clears_a_spoken_prompt_that_never_produced_a_turn,
        a_spoken_prompt_is_a_running_spoken_turn_from_its_arrival_until_its_stop,
        a_spoken_prompt_that_reaches_another_turn_does_not_make_it_the_persons_turn
    );
}

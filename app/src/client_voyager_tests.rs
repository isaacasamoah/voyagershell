use super::*;
use crate::speech::Standing;
use crate::spoken::{app_prompt, is_app, is_spoken, prompt};
use crate::voice_reply::{Line, Watcher};
use crate::voyager_agent::ServedEvent;
use crate::voyager_handoff;

fn voyager() -> VesselId {
    VesselId("voyager".into())
}

fn said(turn: &str, text: &str) -> ServedEvent {
    ServedEvent::UserMessage {
        turn: turn.into(),
        client: None,
        text: text.into(),
    }
}

fn follow(events: &[ServedEvent]) -> Vec<crate::replies::Turn> {
    let turns = Mutex::new(TurnLedger::default());
    let replies = Replies::default();
    let mut mapped = ServedReplies::default();
    let vessel = VesselId(crate::workspace::VOYAGER_VESSEL.into());
    for event in events {
        served_event(event, &mut mapped, &replies, &turns, &vessel);
    }
    replies.snapshot().turns
}

#[test]
fn a_chat_message_steered_into_a_spoken_codex_turn_draws_that_turn_in_the_chat() {
    let turns = follow(&[
        said("t1", "[spoken] tidy the fleet"),
        ServedEvent::AgentDelta {
            turn: "t1".into(),
            item: "m1".into(),
            text: "[vy] Tidying".into(),
        },
        said("t1", "[chat] and rename it Docs"),
        ServedEvent::AgentMessage {
            turn: "t1".into(),
            item: "m1".into(),
            text: "[vy] Tidied and renamed.".into(),
        },
        ServedEvent::TurnCompleted {
            turn: "t1".into(),
            failure: None,
        },
    ]);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].kind, Kind::Spoken);
    assert!(turns[0].in_chat);
    assert!(turns[0].ending.is_some());
}

#[test]
fn a_spoken_codex_turn_no_chat_message_joined_stays_out_of_the_chat() {
    let turns = follow(&[
        said("t1", "[spoken] tidy the fleet"),
        ServedEvent::TurnCompleted {
            turn: "t1".into(),
            failure: None,
        },
    ]);
    assert_eq!(turns[0].kind, Kind::Spoken);
    assert!(!turns[0].in_chat);
}

fn answered(turn: &str, words: &str) -> Vec<ServedEvent> {
    vec![
        ServedEvent::AgentDelta {
            turn: turn.into(),
            item: "i1".into(),
            text: words.into(),
        },
        ServedEvent::AgentMessage {
            turn: turn.into(),
            item: "i1".into(),
            text: words.into(),
        },
        ServedEvent::TurnCompleted {
            turn: turn.into(),
            failure: None,
        },
    ]
}

struct Rig {
    turns: Mutex<TurnLedger>,
    replies: Replies,
    mapped: ServedReplies,
}

impl Rig {
    fn new() -> Self {
        Self {
            turns: Mutex::new(TurnLedger::default()),
            replies: Replies::default(),
            mapped: ServedReplies::default(),
        }
    }

    fn feed(&mut self, events: &[ServedEvent]) {
        for event in events {
            served_event(
                event,
                &mut self.mapped,
                &self.replies,
                &self.turns,
                &voyager(),
            );
        }
    }

    fn heard(&self) -> Vec<String> {
        let mut watcher = Watcher::default();
        watcher
            .lines(&self.replies.snapshot().turns, || Some(Standing::Idle))
            .into_iter()
            .map(|line| match line {
                Line::Reply { text, .. } => text.as_str().to_owned(),
                other => format!("{other:?}"),
            })
            .collect()
    }
}

#[test]
fn the_first_message_is_an_app_message_with_its_words_after_the_marker() {
    let message = voyager_handoff::first_message(None);
    assert!(is_app(&message));
    assert!(!is_spoken(&message));
    assert_eq!(
        message,
        "[app] Voyager's rules and skills are in your developer instructions. Reply with only [vy] ready."
    );
}

#[test]
fn an_app_message_is_neither_spoken_nor_the_persons_typed_message() {
    let mut rig = Rig::new();
    rig.feed(&[said("t1", &voyager_handoff::first_message(None))]);
    assert_eq!(
        rig.turns.lock().unwrap().observe(&voyager(), "t1"),
        Kind::App
    );
}

#[test]
fn the_ready_reply_to_an_app_message_is_never_spoken_or_noted_in_the_chat() {
    let mut rig = Rig::new();
    rig.feed(&[said("t1", &voyager_handoff::first_message(None))]);
    rig.feed(&answered("t1", "[vy] ready"));
    let turns = rig.replies.snapshot().turns;
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].kind, Kind::App);
    assert!(!turns[0].in_chat);
    assert!(rig.heard().is_empty());
}

#[test]
fn the_same_reply_to_a_spoken_message_is_heard_so_the_check_can_fail() {
    let mut rig = Rig::new();
    rig.feed(&[said("t1", &prompt("hello"))]);
    rig.feed(&answered("t1", "[vy] ready"));
    assert_eq!(rig.heard(), vec!["ready."]);
}

#[test]
fn an_app_message_does_not_clear_the_spoken_requests_that_are_queued() {
    let mut rig = Rig::new();
    rig.feed(&[said("t1", &prompt("one"))]);
    rig.feed(&[said("t1", &prompt("one"))]);
    rig.feed(&[said("t2", &app_prompt("note"))]);
    assert_eq!(
        rig.turns.lock().unwrap().observe(&voyager(), "t3"),
        Kind::Spoken
    );
    assert_eq!(
        rig.turns.lock().unwrap().observe(&voyager(), "t2"),
        Kind::App
    );
}

#[test]
fn a_typed_message_after_an_app_message_is_still_typed() {
    let mut rig = Rig::new();
    rig.feed(&[said("t1", &voyager_handoff::first_message(None))]);
    rig.feed(&[said("t2", "rename the tab")]);
    assert_eq!(
        rig.turns.lock().unwrap().observe(&voyager(), "t2"),
        Kind::Typed
    );
}

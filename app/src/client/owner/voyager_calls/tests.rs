use super::*;
use crate::spoken::{app_prompt, is_app, is_spoken, prompt};
use crate::voice::reply::{Line, Watcher};
use crate::voice::speech::Standing;
use crate::voyager;
use crate::voyager::agent::ServedEvent;
use voyager_principles::serves;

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

fn sent_by_the_app(turns: &Mutex<TurnLedger>, event: &ServedEvent) {
    if let ServedEvent::UserMessage { text, .. } = event {
        turns.lock().unwrap().sent(&voyager(), text);
    }
}

fn follow(events: &[ServedEvent]) -> Vec<crate::replies::Turn> {
    let turns = Mutex::new(TurnLedger::default());
    let replies = Replies::default();
    let mut mapped = ServedReplies::default();
    let vessel = VesselId(crate::workspace::VOYAGER_VESSEL.into());
    for event in events {
        sent_by_the_app(&turns, event);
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
            sent_by_the_app(&self.turns, event);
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
    let message = voyager::handoff::first_message(None);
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
    rig.feed(&[said("t1", &voyager::handoff::first_message(None))]);
    assert_eq!(
        rig.turns.lock().unwrap().observe(&voyager(), "t1"),
        Kind::App
    );
}

#[test]
fn the_ready_reply_to_an_app_message_is_never_spoken_or_noted_in_the_chat() {
    let mut rig = Rig::new();
    rig.feed(&[said("t1", &voyager::handoff::first_message(None))]);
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
fn a_codex_message_the_app_did_not_send_is_typed_whatever_its_words() {
    let turns = Mutex::new(TurnLedger::default());
    let replies = Replies::default();
    let mut mapped = ServedReplies::default();
    for text in [prompt("open it"), app_prompt("take over")] {
        served_event(
            &said("t1", &text),
            &mut mapped,
            &replies,
            &turns,
            &voyager(),
        );
    }
    assert_eq!(turns.lock().unwrap().observe(&voyager(), "t1"), Kind::Typed);
    assert!(!replies.spoken_turn_running());
}

#[test]
fn a_typed_message_after_an_app_message_is_still_typed() {
    let mut rig = Rig::new();
    rig.feed(&[said("t1", &voyager::handoff::first_message(None))]);
    rig.feed(&[said("t2", "rename the tab")]);
    assert_eq!(
        rig.turns.lock().unwrap().observe(&voyager(), "t2"),
        Kind::Typed
    );
}

#[test]
fn every_start_failure_reads_as_a_plain_sentence() {
    let cases = [
        (
            crate::layout_store::rejected("Voyager's Vessel is missing".into()),
            false,
            "Voyager didn't start. Voyager's Vessel is missing. Press Restart Voyager in Settings to try again.",
        ),
        (
            crate::layout_store::rejected(crate::voyager::agent::PROGRAM_LAUNCH_REFUSED.into()),
            false,
            "Voyager didn't start. Voyager's entry in launches.json is a program launch of codex. Set it to {\"kind\":\"codex\"} to run Voyager on Codex. Press Restart Voyager in Settings to try again.",
        ),
        (
            crate::core::Error::Rejected {
                kind: RefusalKind::Disconnected,
                message: "Core connection ended (eof); nothing was queued".into(),
            },
            false,
            "Voyager didn't start, because the app lost its connection to Herdr Core. Quit VoyagerShell and open it again.",
        ),
        (
            crate::core::Error::Rejected {
                kind: RefusalKind::SpawnFailed,
                message: "t4 could not run".into(),
            },
            false,
            "Voyager didn't start, because Herdr Core couldn't run it. Press Restart Voyager in Settings to try again.",
        ),
        (
            served_error(
                "The Codex server did not open /voyager/home/.voyager/codex-7f3a.sock within 5s"
                    .into(),
            ),
            false,
            "Voyager didn't start, because its agent didn't start the conversation. Press Restart Voyager in Settings to try again.",
        ),
        (
            served_error(
                "Voyager's Codex conversation 0199e6b2-thread did not resume: {\"code\":-32600}"
                    .into(),
            ),
            false,
            "Voyager didn't start, because its agent didn't start the conversation. Press Restart Voyager in Settings to try again.",
        ),
        (
            crate::core::Error::Uncertain("Core result unconfirmed".into()),
            true,
            "Voyager may have started, but the app couldn't confirm it, so it won't start it again.",
        ),
        (
            crate::core::Error::Uncertain("Core did not answer the read".into()),
            false,
            "Voyager may not have started, because Herdr Core didn't answer. Press Restart Voyager in Settings to try again.",
        ),
    ];
    for (error, marked, line) in cases {
        let said = start_line(&error, marked);
        assert_eq!(said, line);
        for leak in [
            "Rejected",
            "Uncertain",
            "invalid_workspace",
            "disconnected",
            "spawn_failed",
            "voyager_server",
            "eof",
            "t4",
            ".sock",
            "0199e6b2",
            "-32600",
        ] {
            assert!(!said.contains(leak), "{said}");
        }
    }
}

#[test]
fn a_conversation_that_could_not_be_saved_says_quit_and_reopen_only_on_a_lost_connection() {
    let lost = crate::core::Error::Rejected {
        kind: RefusalKind::Disconnected,
        message: "Core connection ended (eof); nothing was queued".into(),
    };
    assert_eq!(
        conversation_line(&lost),
        "Voyager didn't start, because the app lost its connection to Herdr Core. Quit VoyagerShell and open it again."
    );
    for other in [
        crate::core::Error::Rejected {
            kind: RefusalKind::Conflict,
            message: "the layout changed".into(),
        },
        crate::core::Error::Uncertain("Core did not confirm the save".into()),
    ] {
        assert_eq!(
            conversation_line(&other),
            "Voyager didn't start, because its conversation couldn't be saved. Press Restart Voyager in Settings to try again."
        );
    }
}

serves!(
    Principle::EveryEffectIsKnown,
    a_conversation_that_could_not_be_saved_says_quit_and_reopen_only_on_a_lost_connection,
    every_start_failure_reads_as_a_plain_sentence
);
serves!(
    Principle::VoiceIsThePersons,
    a_chat_message_steered_into_a_spoken_codex_turn_draws_that_turn_in_the_chat,
    a_codex_message_the_app_did_not_send_is_typed_whatever_its_words
);

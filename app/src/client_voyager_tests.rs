use super::*;

fn message(turn: &str, text: &str) -> ServedEvent {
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
        message("t1", "[spoken] tidy the fleet"),
        ServedEvent::AgentDelta {
            turn: "t1".into(),
            item: "m1".into(),
            text: "[vy] Tidying".into(),
        },
        message("t1", "[chat] and rename it Docs"),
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
        message("t1", "[spoken] tidy the fleet"),
        ServedEvent::TurnCompleted {
            turn: "t1".into(),
            failure: None,
        },
    ]);
    assert_eq!(turns[0].kind, Kind::Spoken);
    assert!(!turns[0].in_chat);
}

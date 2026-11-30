use super::*;

fn delta(turn: &str, item: &str, text: &str) -> Event {
    Event::AgentDelta {
        turn: turn.into(),
        item: item.into(),
        text: text.into(),
    }
}

#[test]
fn deltas_become_numbered_chunks_and_the_turn_end_carries_the_last_message() {
    let mut replies = Replies::default();
    let mut out = Vec::new();
    for event in [
        delta("t", "m", "[vy] Do"),
        delta("t", "m", "ne."),
        Event::AgentMessage {
            turn: "t".into(),
            item: "m".into(),
            text: "[vy] Done.".into(),
        },
        Event::TurnCompleted {
            turn: "t".into(),
            failure: None,
        },
    ] {
        out.extend(replies.of(&event));
    }
    assert_eq!(
        out,
        vec![
            ReplyEvent::Text {
                turn: "t".into(),
                message: "m".into(),
                index: 0,
                last: false,
                text: "[vy] Do".into()
            },
            ReplyEvent::Text {
                turn: "t".into(),
                message: "m".into(),
                index: 1,
                last: false,
                text: "ne.".into()
            },
            ReplyEvent::Text {
                turn: "t".into(),
                message: "m".into(),
                index: 2,
                last: true,
                text: String::new()
            },
            ReplyEvent::TurnEnd {
                turn: "t".into(),
                text: "[vy] Done.".into()
            },
        ]
    );
}

#[test]
fn a_failed_turn_closes_with_its_error() {
    let mut replies = Replies::default();
    assert_eq!(
        replies.of(&Event::TurnCompleted {
            turn: "t".into(),
            failure: Some("quota".into())
        }),
        vec![ReplyEvent::TurnFailed {
            turn: Some("t".into()),
            error: "quota".into()
        }]
    );
}

fn feed(events: Vec<Event>) -> Receiver<Event> {
    let (sender, receiver) = std::sync::mpsc::channel();
    for event in events {
        sender.send(event).unwrap();
    }
    receiver
}

fn user(turn: &str, client: Option<&str>) -> Event {
    Event::UserMessage {
        turn: turn.into(),
        client: client.map(str::to_owned),
        text: "words".into(),
    }
}

fn ended(turn: &str) -> Event {
    Event::TurnCompleted {
        turn: turn.into(),
        failure: None,
    }
}

#[test]
fn a_send_counts_as_delivered_only_when_its_own_client_id_comes_back() {
    let wait = Duration::from_millis(200);
    let echoed = feed(vec![user("t", Some("other")), user("t", Some("mine"))]);
    assert_eq!(
        settle(&echoed, "mine", "t", wait, false),
        Sent::Delivered { turn: "t".into() }
    );
    let dropped = feed(vec![user("t", Some("other")), ended("t")]);
    assert_eq!(
        settle(&dropped, "mine", "t", wait, false),
        Sent::Refused("The request ended without reaching Codex".into())
    );
    let gone = feed(vec![Event::Closed]);
    assert!(matches!(
        settle(&gone, "mine", "t", wait, false),
        Sent::Uncertain(_)
    ));
    let silent = feed(Vec::new());
    assert!(matches!(
        settle(&silent, "mine", "t", wait, false),
        Sent::Uncertain(_)
    ));
}

#[test]
fn a_first_turn_waits_for_its_end_after_the_echo() {
    let wait = Duration::from_millis(200);
    let whole = feed(vec![user("t", Some("mine")), ended("t")]);
    assert_eq!(
        settle(&whole, "mine", "t", wait, true),
        Sent::Delivered { turn: "t".into() }
    );
    let unfinished = feed(vec![user("t", Some("mine"))]);
    assert!(matches!(
        settle(&unfinished, "mine", "t", wait, true),
        Sent::Uncertain(_)
    ));
}

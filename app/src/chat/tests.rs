use super::*;
use crate::{
    spoken::Kind,
    voice::parts::SendFailure,
    voice::speech::{Phrase, Refusal, Standing},
};
use voyager_contract::reply::ReplyEvent;
use voyager_principles::serves;

#[derive(Default)]
struct StandIn {
    said: Mutex<Vec<String>>,
    failure: Option<SendFailure>,
}

impl Voyager for StandIn {
    fn standing(&self) -> Standing {
        Standing::Idle
    }

    fn say(&self, prompt: &str) -> Result<(), SendFailure> {
        self.said.lock().unwrap().push(prompt.into());
        match self.failure {
            None => Ok(()),
            Some(failure) => Err(failure),
        }
    }

    fn interrupt(&self) -> Option<String> {
        None
    }
}

fn chat(voyager: StandIn) -> (Chat, Arc<StandIn>, Replies) {
    let voyager = Arc::new(voyager);
    let replies = Replies::default();
    let chat = Chat::start(Lines::default(), voyager.clone(), replies.clone());
    (chat, voyager, replies)
}

fn send(chat: &Chat, text: &str) -> Reply {
    chat.call(Request {
        request_id: chat.request_id(),
        action: Action::Send { text: text.into() },
    })
}

fn chunk(turn: &str, text: &str) -> ReplyEvent {
    ReplyEvent::Text {
        turn: turn.into(),
        message: format!("{turn}-m"),
        index: 0,
        last: false,
        text: text.into(),
    }
}

fn end(turn: &str, text: &str) -> ReplyEvent {
    ReplyEvent::TurnEnd {
        turn: turn.into(),
        text: text.into(),
    }
}

fn answers(chat: &Chat) -> Vec<String> {
    chat.lines.follow(&chat.replies.snapshot().turns);
    chat.snapshot(None)
        .unwrap()
        .messages
        .into_iter()
        .filter(|message| message.role == Role::Assistant)
        .map(|message| message.text)
        .collect()
}

#[test]
fn a_typed_message_goes_to_voyager_once_marked_as_chat_and_is_drawn() {
    let (chat, voyager, _) = chat(StandIn::default());
    let reply = send(&chat, "rename the build tab");
    assert_eq!(reply.delivery, Delivery::Accepted);
    assert_eq!(
        *voyager.said.lock().unwrap(),
        vec![spoken::chat_prompt("rename the build tab")]
    );
    let shown = chat.snapshot(None).unwrap();
    assert_eq!(shown.messages.len(), 1);
    assert_eq!(shown.messages[0].role, Role::User);
    assert_eq!(shown.messages[0].text, "rename the build tab");
    assert_eq!(shown.phase, Phase::Working);
}

#[test]
fn a_chat_answer_is_drawn_whole_at_its_turn_end_and_only_once() {
    let (chat, _, replies) = chat(StandIn::default());
    send(&chat, "how is the build");
    replies.accept_with(chunk("p1", "The build "), |_| Kind::Chat);
    replies.accept_with(chunk("p1", "passed."), |_| Kind::Chat);
    assert!(answers(&chat).is_empty());
    assert_eq!(chat.snapshot(None).unwrap().phase, Phase::Working);
    replies.accept_with(end("p1", "The build passed."), |_| Kind::Chat);
    assert_eq!(answers(&chat), vec!["The build passed."]);
    assert_eq!(answers(&chat), vec!["The build passed."]);
    assert_eq!(chat.snapshot(None).unwrap().phase, Phase::Idle);
}

#[test]
fn spoken_and_typed_turns_are_never_drawn_in_the_chat() {
    let (chat, _, replies) = chat(StandIn::default());
    replies.accept_with(end("p1", "Spoken answer."), |_| Kind::Spoken);
    replies.accept_with(end("p2", "Typed in the terminal."), |_| Kind::Typed);
    let marked = "[vy] [aloud] Spoken answer.";
    replies.accept_with(part("p3", 0, true, marked), |_| Kind::Spoken);
    replies.accept_with(end("p3", marked), |_| Kind::Spoken);
    assert!(answers(&chat).is_empty());
}

#[test]
fn a_message_marked_to_be_read_aloud_is_drawn_once_without_its_mark() {
    let (chat, _, replies) = chat(StandIn::default());
    let result = |turn: &str, text: &str| ReplyEvent::Text {
        turn: turn.into(),
        message: "m1".into(),
        index: 0,
        last: true,
        text: text.into(),
    };
    const MIXED: &str = "[vy] [aloud] The build passed.\n\n[vy] An agent tidied up.";
    replies.accept_with(result("p1", MIXED), |_| Kind::Typed);
    assert_eq!(answers(&chat), vec!["The build passed."]);
    replies.accept_with(end("p1", MIXED), |_| Kind::Typed);
    assert_eq!(answers(&chat), vec!["The build passed."]);
    replies.accept_with(result("p2", "[vy] [aloud] The logs are clean."), |_| {
        Kind::Chat
    });
    replies.accept_with(end("p2", "[vy] [aloud] The logs are clean."), |_| {
        Kind::Chat
    });
    replies.accept_with(result("p3", "[vy] [aloud] The tests passed."), |_| {
        Kind::Chat
    });
    replies.accept_with(end("p3", "[vy] Here is the loop."), |_| Kind::Chat);
    assert_eq!(
        answers(&chat),
        vec![
            "The build passed.",
            "The logs are clean.",
            "The tests passed.",
            "Here is the loop."
        ]
    );
}

fn part(turn: &str, index: u32, last: bool, text: &str) -> ReplyEvent {
    ReplyEvent::Text {
        turn: turn.into(),
        message: "m1".into(),
        index,
        last,
        text: text.into(),
    }
}

#[test]
fn a_marked_message_whose_last_words_come_after_its_turn_ended_is_drawn_whole_and_once() {
    const WHOLE: &str = "[vy] [aloud] The tests finished. One failed.";
    for kind in [Kind::Typed, Kind::Chat] {
        let (chat, _, replies) = chat(StandIn::default());
        let accept = |event| {
            replies.accept_with(event, |_| kind);
            answers(&chat)
        };
        accept(part("p1", 0, false, "[vy] [aloud] The tests finished. "));
        let drawn = vec!["The tests finished. One failed."];
        assert_eq!(accept(end("p1", WHOLE)), drawn, "{kind:?}");
        assert_eq!(
            accept(part("p1", 1, true, "One failed.")),
            drawn,
            "{kind:?}"
        );

        accept(end("p2", "[vy] [aloud] The logs are clean."));
        let late = part("p2", 0, true, "[vy] [aloud] The logs are clean.");
        assert_eq!(accept(late).len(), 2, "{kind:?}");
    }
}

#[test]
fn a_chat_answer_whose_only_words_come_after_its_turn_ended_is_drawn_once_and_the_chat_rests() {
    for looks_between in [true, false] {
        let (chat, _, replies) = chat(StandIn::default());
        send(&chat, "how is the build");
        replies.accept_with(end("p1", "[vy] It passed."), |_| Kind::Chat);
        if looks_between {
            answers(&chat);
        }
        replies.accept(part("p1", 0, true, "[vy] It passed."));
        assert_eq!(answers(&chat), vec!["It passed."], "{looks_between}");
        assert_eq!(chat.snapshot(None).unwrap().phase, Phase::Idle);
    }
}

#[test]
fn a_marked_chat_answer_is_drawn_once_when_its_turn_carries_on() {
    let (chat, _, replies) = chat(StandIn::default());
    let docked = "[vy] [aloud] Docked it.";
    let times_drawn = || {
        let drawn = answers(&chat);
        drawn.iter().filter(|text| *text == "Docked it.").count()
    };
    replies.accept_with(part("p1", 0, true, docked), |_| Kind::Chat);
    assert_eq!(times_drawn(), 0);
    replies.accept(end("p1", docked));
    assert_eq!(times_drawn(), 1);
    let checked = "[vy] I checked it too.";
    replies.accept(ReplyEvent::Text {
        turn: "p1".into(),
        message: "p1-second".into(),
        index: 0,
        last: true,
        text: checked.into(),
    });
    assert_eq!(times_drawn(), 1);
    replies.accept(end("p1", checked));
    assert_eq!(times_drawn(), 1);
}

#[test]
fn a_marked_message_from_before_the_chat_started_is_never_drawn() {
    let replies = Replies::default();
    replies.accept_with(part("p1", 0, true, "[vy] [aloud] An old result."), |_| {
        Kind::Typed
    });
    let voyager = Arc::new(StandIn::default());
    let chat = Chat::start(Lines::default(), voyager, replies.clone());
    replies.accept(end("p1", "[vy] [aloud] An old result."));
    assert!(answers(&chat).is_empty());
}

#[test]
fn a_spoken_turn_that_a_chat_message_joined_is_drawn_in_the_chat_and_ends_thinking() {
    let (chat, _, replies) = chat(StandIn::default());
    replies.accept_with(chunk("p1", "Tidying the fleet."), |_| Kind::Spoken);
    send(&chat, "and rename it Docs");
    replies.chat_joined("p1");
    assert_eq!(chat.snapshot(None).unwrap().phase, Phase::Working);
    replies.accept_with(end("p1", "Tidied it and renamed it Docs."), |_| {
        Kind::Spoken
    });
    assert_eq!(answers(&chat), vec!["Tidied it and renamed it Docs."]);
    assert_eq!(chat.snapshot(None).unwrap().phase, Phase::Idle);
}

#[test]
fn a_chat_message_that_joined_a_turn_before_its_first_words_is_drawn_when_it_ends() {
    let (chat, _, replies) = chat(StandIn::default());
    send(&chat, "and check the logs");
    replies.chat_joined("p1");
    replies.accept_with(chunk("p1", "Ran the build. "), |_| Kind::Spoken);
    replies.accept_with(end("p1", "Ran the build. The logs are clean."), |_| {
        Kind::Spoken
    });
    assert_eq!(answers(&chat), vec!["Ran the build. The logs are clean."]);
}

#[test]
fn a_failed_chat_turn_is_drawn_with_its_error() {
    let (chat, _, replies) = chat(StandIn::default());
    send(&chat, "do it");
    replies.accept_with(
        ReplyEvent::TurnFailed {
            turn: Some("p1".into()),
            error: "rate limited".into(),
        },
        |_| Kind::Chat,
    );
    assert_eq!(answers(&chat), vec!["That didn't work. rate limited"]);
}

#[test]
fn a_refused_send_draws_nothing_and_says_why() {
    let (chat, _, _) = chat(StandIn {
        failure: Some(SendFailure::Refused(Refusal::Gone)),
        ..StandIn::default()
    });
    let reply = send(&chat, "hello");
    assert_eq!(reply.delivery, Delivery::Rejected);
    assert_eq!(
        reply.error.as_deref(),
        Some("Not sent. Voyager isn't running.")
    );
    let shown = chat.snapshot(None).unwrap();
    assert!(shown.messages.is_empty());
    assert_eq!(shown.phase, Phase::Idle);
}

#[test]
fn an_unconfirmed_send_keeps_the_line_says_so_and_is_not_waited_on() {
    let (chat, voyager, _) = chat(StandIn {
        failure: Some(SendFailure::Uncertain),
        ..StandIn::default()
    });
    let reply = send(&chat, "hello");
    assert_eq!(reply.delivery, Delivery::Unconfirmed);
    assert_eq!(reply.error.as_deref(), Some(Phrase::Unconfirmed.words()));
    let shown = chat.snapshot(None).unwrap();
    assert_eq!(shown.messages.len(), 1);
    assert_eq!(shown.phase, Phase::Idle);
    assert_eq!(voyager.said.lock().unwrap().len(), 1);
}

#[test]
fn a_missing_voyager_command_refuses_the_send_and_sends_nothing() {
    let (chat, voyager, replies) = chat(StandIn::default());
    replies.set_unbound(Some(crate::replies::Unbound::CommandMissing));
    let reply = send(&chat, "hello");
    assert_eq!(reply.delivery, Delivery::Rejected);
    assert_eq!(reply.error.as_deref(), replies.unbound());
    assert!(voyager.said.lock().unwrap().is_empty());
}

#[test]
fn the_chat_keeps_its_newest_sixty_four_lines_and_counts_the_rest() {
    let (chat, _, _) = chat(StandIn::default());
    for line in 0..70 {
        chat.lines.note(&format!("line {line}"));
    }
    let shown = chat.snapshot(None).unwrap();
    assert_eq!(shown.messages.len(), MESSAGES_KEPT);
    assert_eq!(shown.omitted, 6);
    assert_eq!(shown.messages[0].text, "line 6");
}

#[test]
fn a_snapshot_after_the_current_version_waits_for_the_next_change() {
    let (chat, _, _) = chat(StandIn::default());
    let version = chat.snapshot(None).unwrap().version;
    let lines = chat.lines.clone();
    let waiter = thread::spawn(move || lines.snapshot(Some(version)));
    thread::sleep(Duration::from_millis(50));
    chat.lines.note("hello");
    let next = waiter.join().unwrap().unwrap();
    assert_eq!(next.version, version + 1);
}

#[test]
fn two_chat_messages_answered_in_one_turn_clear_thinking() {
    let (chat, _, replies) = chat(StandIn::default());
    send(&chat, "check the build");
    send(&chat, "and the tests");
    assert_eq!(chat.snapshot(None).unwrap().phase, Phase::Working);
    replies.accept_with(end("p1", "The build and the tests passed."), |_| Kind::Chat);
    assert_eq!(answers(&chat), vec!["The build and the tests passed."]);
    assert_eq!(chat.snapshot(None).unwrap().phase, Phase::Idle);
}

#[test]
fn a_chat_message_queued_behind_another_turn_is_drawn_when_its_own_turn_ends() {
    let (chat, _, replies) = chat(StandIn::default());
    replies.accept_with(chunk("p1", "Working on the spoken request"), |_| {
        Kind::Spoken
    });
    send(&chat, "and the tests");
    replies.accept_with(end("p1", "Spoken answer."), |_| Kind::Spoken);
    assert!(answers(&chat).is_empty());
    replies.accept_with(chunk("q1", "The tests "), |_| Kind::Chat);
    assert!(answers(&chat).is_empty());
    assert_eq!(chat.snapshot(None).unwrap().phase, Phase::Working);
    replies.accept_with(end("q1", "The tests passed."), |_| Kind::Chat);
    assert_eq!(answers(&chat), vec!["The tests passed."]);
    assert_eq!(chat.snapshot(None).unwrap().phase, Phase::Idle);
}

serves!(
    Principle::EveryEffectIsKnown,
    a_refused_send_draws_nothing_and_says_why
);
serves!(
    Principle::VoiceIsThePersons,
    a_chat_message_that_joined_a_turn_before_its_first_words_is_drawn_when_it_ends,
    a_spoken_turn_that_a_chat_message_joined_is_drawn_in_the_chat_and_ends_thinking,
    a_typed_message_goes_to_voyager_once_marked_as_chat_and_is_drawn
);

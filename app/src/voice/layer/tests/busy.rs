use super::*;
use crate::client::{Restart, Turn, TurnRead};
use voyager_principles::serves;

fn running(rig: &Rig, turn: &str, spoken: bool) {
    rig.replies.accept_with(
        voyager_contract::reply::ReplyEvent::Text {
            turn: turn.into(),
            message: "m1".into(),
            index: 0,
            last: false,
            text: "[vy] Working on it.".into(),
        },
        |_| match spoken {
            true => crate::spoken::Kind::Spoken,
            false => crate::spoken::Kind::Typed,
        },
    );
}

fn writes(rig: &Rig) -> Vec<String> {
    rig.voyager.0.writes.lock().unwrap().clone()
}

#[test]
fn speaking_while_voyager_works_on_a_spoken_turn_stops_it_then_sends_the_words_as_a_new_turn() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Working, false);
    running(&rig, "p0", true);
    rig.serve("rename the fleet");
    assert_eq!(
        writes(&rig),
        vec![
            talk_over::ESCAPE.to_owned(),
            spoken::added_prompt("rename the fleet")
        ]
    );
}

fn answer_waiting_as_the_person_speaks(line: Line, failure: Option<SendFailure>) -> Rig {
    let mut steps = frames(quiet, 20);
    steps.extend(spoken(20));
    steps.push(Step::Reply(Reply {
        line,
        ..waiting_reply()
    }));
    steps.extend(frames(quiet, TURN_END));
    steps.push(Step::QuietUntil(Phase::Listening, 300));
    steps.extend(frames(quiet, 60));
    let rig = Rig::failing(vec![Mic::Opens(steps)], Standing::Idle, failure);
    running(&rig, "p1", true);
    rig.serve("and what is a tide");
    rig
}

#[test]
fn words_added_while_an_answer_waits_join_its_request_and_the_answer_is_held() {
    let rig = answer_waiting_as_the_person_speaks(answer("Done."), None);
    assert_eq!(
        writes(&rig),
        vec![spoken::added_prompt("and what is a tide")]
    );
    assert_eq!(rig.played(), vec![mark(Phrase::Sent)]);
    assert_eq!(rig.waiting.all().len(), 1);
}

#[test]
fn an_answer_is_still_heard_when_the_added_words_were_not_sent() {
    let refused = SendFailure::Refused(Refusal::NeedsYou);
    let rig = answer_waiting_as_the_person_speaks(answer("Done."), Some(refused));
    assert_eq!(rig.played(), vec![mark(Phrase::NeedsYou), WAITING_CLIP]);
}

#[test]
fn words_that_were_not_sent_leave_an_earlier_addition_holding_its_answer() {
    let refused = Some(SendFailure::Refused(Refusal::NeedsYou));
    let rig = Rig::failing(vec![Mic::Opens(sentence())], Standing::Working, refused);
    rig.waiting.hold(["p0".to_owned()].into());
    running(&rig, "p1", true);
    rig.serve("rename the fleet");
    rig.waiting.push(Reply {
        line: Line::Reply {
            turn: "p0".into(),
            text: SpokenText::from_reply("Done.").unwrap(),
            chat: "Done.".into(),
            joined: false,
        },
        ..waiting_reply()
    });
    assert!(!rig.waiting.any());
    rig.waiting.push(waiting_reply());
    assert!(rig.waiting.any());
}

#[test]
fn an_answer_is_held_when_the_added_words_may_have_been_sent() {
    let unsure = Some(SendFailure::Uncertain);
    let rig = answer_waiting_as_the_person_speaks(answer("Done."), unsure);
    assert_eq!(rig.played(), vec![mark(Phrase::Unconfirmed)]);
    assert_eq!(rig.waiting.all().len(), 1);
}

#[test]
fn words_said_while_a_later_result_waits_are_a_request_of_their_own() {
    let result = Line::ReadAloud {
        text: SpokenText::from_reply("Done.").unwrap(),
        joined: false,
    };
    let rig = answer_waiting_as_the_person_speaks(result, None);
    assert_eq!(writes(&rig), vec!["[spoken] and what is a tide"]);
    assert_eq!(rig.played(), vec![mark(Phrase::Sent), WAITING_CLIP]);
}

#[test]
fn speaking_while_voyager_works_on_an_agents_message_sends_the_words_without_stopping_it() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Working, false);
    running(&rig, "a1", false);
    rig.serve("rename the fleet");
    assert_eq!(writes(&rig), vec!["[spoken] rename the fleet"]);
}

#[test]
fn speaking_to_a_voyager_waiting_for_a_permission_stops_nothing_and_sends_nothing() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Blocked, false);
    running(&rig, "p0", true);
    rig.serve("rename the fleet");
    assert!(writes(&rig).is_empty());
    assert_eq!(rig.played(), vec![mark(Phrase::NeedsYou)]);
}

#[test]
fn speech_after_a_send_is_a_new_turn_and_each_part_is_sent_once_in_order() {
    let rig = Rig::new(vec![Mic::Opens(sentences(2))], Standing::Idle, false);
    let hearing = Arc::new(talk_over::Hears::new(
        &["open the roadmap", "in the build fleet"],
        Duration::ZERO,
    ));
    rig.serve_with(&hearing);
    assert_eq!(
        writes(&rig),
        vec!["[spoken] open the roadmap", "[spoken] in the build fleet"]
    );
}

struct Announces<'a>(&'a Rig);

impl Voyager for Announces<'_> {
    fn standing(&self) -> Standing {
        self.0.voyager.standing()
    }
    fn say(&self, prompt: &str) -> Result<(), SendFailure> {
        assert!(self.0.waiting.holding(), "held before the words go");
        self.0.replies.spoken_arrived("p1");
        self.0.voyager.say(prompt)
    }
    fn interrupt(&self) -> Option<String> {
        self.0.voyager.interrupt()
    }
}

#[test]
fn a_turn_announced_while_its_added_words_are_sent_is_not_held() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Working, false);
    running(&rig, "p0", true);
    rig.serve_through(&Announces(&rig), &Arc::new(Heard("rename the fleet")));
    assert!(rig.waiting.holding());
    rig.waiting.push(waiting_reply());
    assert!(rig.waiting.any());
}

struct Stopped<'a> {
    voyager: &'a dyn Voyager,
    restart: Option<Restart>,
}

impl Voyager for Stopped<'_> {
    fn standing(&self) -> Standing {
        self.voyager.standing()
    }
    fn say(&self, prompt: &str) -> Result<(), SendFailure> {
        self.voyager.say(prompt)
    }
    fn interrupt(&self) -> Option<String> {
        if let Some(restart) = &self.restart {
            let wait = restart.press().unwrap();
            let over: TurnRead = Arc::new(|| Turn::Over);
            assert!(restart.wait(wait, &over, Duration::ZERO));
        }
        self.voyager.interrupt()
    }
}

fn talked_over_through(restart: &Restart, stops: bool) -> Rig {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Working, false);
    running(&rig, "p0", true);
    {
        let stopped = Stopped {
            voyager: &rig.voyager,
            restart: stops.then(|| restart.clone()),
        };
        let gated = crate::voyager_adapter::restarting(stopped, restart.clone());
        rig.serve_through(&gated, &Arc::new(Heard("rename the fleet")));
    }
    rig
}

#[test]
fn a_rest_sent_as_a_new_turn_while_a_restart_stops_voyager_is_refused() {
    let restart = Restart::default();
    let rig = talked_over_through(&restart, true);
    assert_eq!(writes(&rig), vec![talk_over::ESCAPE]);
    assert_eq!(rig.notes(), vec!["Not sent. Voyager isn't running."]);
}

#[test]
fn an_accepted_rest_sent_as_a_new_turn_is_a_prompt_the_restart_waits_to_arrive() {
    let replies = Replies::default();
    let restart = Restart::new(replies.clone());
    let rig = talked_over_through(&restart, false);
    assert_eq!(
        writes(&rig),
        vec![
            talk_over::ESCAPE.to_owned(),
            spoken::added_prompt("rename the fleet")
        ]
    );
    assert!(!restart.prompts_settled());
    replies.prompt_arrived("p1");
    replies.accept(voyager_contract::reply::ReplyEvent::TurnEnd {
        turn: "p1".into(),
        text: "[vy] Renamed.".into(),
    });
    assert!(restart.prompts_settled());
}

serves!(
    Principle::EveryEffectIsKnown,
    speaking_to_a_voyager_waiting_for_a_permission_stops_nothing_and_sends_nothing
);
serves!(
    Principle::VoiceIsThePersons,
    speaking_to_a_voyager_waiting_for_a_permission_stops_nothing_and_sends_nothing,
    speaking_while_voyager_works_on_a_spoken_turn_stops_it_then_sends_the_words_as_a_new_turn,
    speaking_while_voyager_works_on_an_agents_message_sends_the_words_without_stopping_it,
    words_added_while_an_answer_waits_join_its_request_and_the_answer_is_held,
    an_answer_is_still_heard_when_the_added_words_were_not_sent,
    words_said_while_a_later_result_waits_are_a_request_of_their_own,
    speech_after_a_send_is_a_new_turn_and_each_part_is_sent_once_in_order
);

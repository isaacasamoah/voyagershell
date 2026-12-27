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
        vec![talk_over::ESCAPE, "[spoken] rename the fleet"]
    );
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
fn a_click_off_while_voyager_works_on_a_spoken_turn_never_stops_that_turn() {
    let mut steps = frames(quiet, 40);
    steps.push(Step::Click);
    steps.extend(frames(quiet, 5));
    let rig = Rig::new(vec![Mic::Opens(steps)], Standing::Working, false);
    running(&rig, "p0", true);
    pieces::until_off(&rig, &Arc::new(Heard("anything")));
    assert!(writes(&rig).is_empty(), "{:?}", writes(&rig));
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
        vec![talk_over::ESCAPE, "[spoken] rename the fleet"]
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
    speech_after_a_send_is_a_new_turn_and_each_part_is_sent_once_in_order
);

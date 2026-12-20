use super::*;
use crate::client::{Restart, Turn, TurnRead};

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
        vec![talk_over::ESCAPE, "[spoken] [joins] rename the fleet"]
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
        vec![talk_over::ESCAPE, "[spoken] [joins] rename the fleet"]
    );
    assert!(!restart.prompts_settled());
    replies.prompt_arrived("p1");
    replies.accept(voyager_contract::reply::ReplyEvent::TurnEnd {
        turn: "p1".into(),
        text: "[vy] Renamed.".into(),
    });
    assert!(restart.prompts_settled());
}

struct Reads;

impl Speaking for Reads {
    fn render(&self, _: Phrase) -> Result<Clip, Fault> {
        Err(Fault::Unavailable("unused".into()))
    }

    fn speak(&self, piece: Piece<'_>) -> Result<Clip, Fault> {
        Ok(Clip {
            rate: 24_000,
            pcm: vec![0; piece.as_str().len()],
        })
    }
}

struct AnswersDuringTheSend<'a> {
    rig: &'a Rig,
}

const FIRST_ANSWER: &str = "The first answer.";
const JOINED_ANSWER: &str = "The joined answer, at last.";

fn answer(rig: &Rig, turn: &str, words: &str) {
    rig.replies.accept_with(
        voyager_contract::reply::ReplyEvent::Text {
            turn: turn.into(),
            message: format!("answer-{turn}"),
            index: 0,
            last: true,
            text: format!("[vy] {words}"),
        },
        |_| crate::spoken::Kind::Spoken,
    );
    rig.replies
        .accept(voyager_contract::reply::ReplyEvent::TurnEnd {
            turn: turn.into(),
            text: format!("[vy] {words}"),
        });
}

impl Voyager for AnswersDuringTheSend<'_> {
    fn standing(&self) -> Standing {
        self.rig.voyager.standing()
    }

    fn say(&self, prompt: &str) -> Result<(), SendFailure> {
        self.rig.voyager.say(prompt)?;
        if crate::spoken::is_spoken(prompt) {
            answer(self.rig, "p0", FIRST_ANSWER);
            answer(self.rig, "p1", JOINED_ANSWER);
            let until = Instant::now() + Duration::from_secs(3);
            while self.rig.waiting.queued() < 2 && Instant::now() < until {
                thread::sleep(Duration::from_millis(10));
            }
            thread::sleep(Duration::from_millis(300));
        }
        Ok(())
    }

    fn interrupt(&self) -> Option<String> {
        self.rig.voyager.interrupt()
    }
}

fn answers_queued_while_the_joined_words_are_sent(begin: fn(&Rig)) {
    let mut steps = sentence();
    steps.push(listening_again());
    steps.push(Step::QuietUntil(Phase::Speaking, PHASE_LOOKS));
    let rig = Rig::new(vec![Mic::Opens(steps)], Standing::Working, false);
    voice_speaker::spawn(voice_speaker::Parts {
        speaking: Arc::new(Reads),
        clips: rig.clips.clone(),
        voyager: Arc::new(Claude(Standin::new(Standing::Working, None))),
        replies: rig.replies.clone(),
        trace: Trace::off(),
        waiting: rig.waiting.clone(),
        seam: rig.seam.clone(),
    });
    thread::sleep(Duration::from_millis(250));
    begin(&rig);
    let voyager = AnswersDuringTheSend { rig: &rig };
    rig.serve_through(&voyager, &Arc::new(Heard("rename the fleet")));
    rig.shared
        .update(|state| state.snapshot.phase = Phase::Stopped);
    assert_eq!(
        writes(&rig),
        vec![talk_over::ESCAPE, "[spoken] [joins] rename the fleet"]
    );
    let notes = rig.notes();
    assert!(notes.iter().any(|note| note == FIRST_ANSWER), "{notes:?}");
    assert!(
        rig.played().contains(&JOINED_ANSWER.len()),
        "{:?}",
        rig.played()
    );
    assert!(!rig.played().contains(&FIRST_ANSWER.len()));
    assert!(!rig.played().contains(&"Working on it.".len()));
}

#[test]
fn a_running_spoken_turn_with_no_message_yet_closes_at_the_join_and_a_turn_begun_during_the_send_is_spoken()
 {
    answers_queued_while_the_joined_words_are_sent(|rig| rig.replies.spoken_arrived("p0"));
}

#[test]
fn a_running_spoken_turn_with_a_message_closes_at_the_join_and_a_turn_begun_during_the_send_is_spoken()
 {
    answers_queued_while_the_joined_words_are_sent(|rig| running(rig, "p0", true));
}

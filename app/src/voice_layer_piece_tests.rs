use super::*;
use voyager_principles::serves;

pub(super) fn clicked_off<H: Hearing + 'static>(steps: Vec<Step>, hearing: &Arc<H>) -> Rig {
    let rig = Rig::new(vec![Mic::Opens(steps)], Standing::Idle, false);
    until_off(&rig, hearing);
    rig
}

pub(super) fn until_off<H: Hearing + 'static>(rig: &Rig, hearing: &Arc<H>) {
    rig.shared.update(|state| state.snapshot.on = true);
    thread::scope(|scope| {
        scope.spawn(|| rig.serve_with(hearing));
        wait_until(|| {
            let snapshot = rig.snapshot();
            !snapshot.on && snapshot.phase == Phase::Ready
        });
        rig.shared.update(|state| state.shutdown = true);
    });
}

#[test]
fn a_click_mid_sentence_turns_voice_off_and_sends_what_was_said() {
    let mut steps = frames(quiet, 20);
    steps.extend(spoken(20));
    steps.push(Step::Click);
    steps.extend(frames(quiet, TURN_END));
    let rig = clicked_off(steps, &Arc::new(Heard("open the roadmap")));
    assert_eq!(rig.said(), vec!["[spoken] open the roadmap"]);
    assert!(rig.played().is_empty());
    assert!(!rig.snapshot().on);
    assert_eq!(rig.opened(), 1);
}

#[test]
fn a_click_before_any_speech_turns_voice_off_and_sends_nothing() {
    let mut steps = frames(quiet, 40);
    steps.push(Step::Click);
    steps.extend(frames(quiet, TURN_END));
    let hearing = Arc::new(Pieces::answering(vec![]));
    let rig = clicked_off(steps, &hearing);
    assert!(rig.said().is_empty());
    assert!(hearing.heard().is_empty());
    assert!(!rig.snapshot().on);
}

const PIECE_SPEECH: usize = 760;

fn a_long_request(then: Vec<Step>) -> Vec<Step> {
    let mut steps = frames(quiet, 20);
    steps.extend(spoken(PIECE_SPEECH));
    steps.extend(frames(quiet, 20));
    steps.extend(spoken(40));
    steps.extend(then);
    steps
}

fn down() -> Fault {
    Fault::Failed("The voice engine did not answer".into())
}

#[test]
fn a_request_past_fifteen_seconds_is_heard_in_pieces_and_reaches_voyager_once_in_order() {
    let rig = Rig::new(
        vec![Mic::Opens(a_long_request(frames(quiet, TURN_END)))],
        Standing::Idle,
        false,
    );
    let hearing = Arc::new(Pieces::answering(vec![
        Ok("open the roadmap"),
        Ok("in the build fleet"),
    ]));
    rig.serve_with(&hearing);
    assert_eq!(
        rig.said(),
        vec!["[spoken] open the roadmap in the build fleet"]
    );
    assert_eq!(
        hearing.heard(),
        vec![5 + PIECE_SPEECH + 15, 5 + 40 + PAUSE_FRAMES]
    );
    assert_eq!(rig.played(), vec![mark(Phrase::Sent)]);
}

#[test]
fn a_last_piece_that_holds_no_speech_is_never_heard() {
    let mut steps = frames(quiet, 20);
    steps.extend(spoken(PIECE_SPEECH));
    steps.extend(frames(quiet, TURN_END));
    let rig = Rig::new(vec![Mic::Opens(steps)], Standing::Idle, false);
    let hearing = Arc::new(Pieces::answering(vec![Ok("open the roadmap")]));
    rig.serve_with(&hearing);
    assert_eq!(hearing.heard().len(), 1);
    assert_eq!(rig.said(), vec!["[spoken] open the roadmap"]);
}

#[test]
fn a_piece_that_fails_twice_reaches_voyager_as_a_marker_and_nothing_says_it_was_missed() {
    let rig = Rig::new(
        vec![Mic::Opens(a_long_request(frames(quiet, TURN_END)))],
        Standing::Idle,
        false,
    );
    let hearing = Arc::new(Pieces::answering(vec![
        Err(down()),
        Err(down()),
        Ok("in the build fleet"),
    ]));
    rig.serve_with(&hearing);
    let marked = "[spoken] [not heard: about 16 s, part 1 of 2, between the start and \
                  \"in the build fleet…\"; ask the person for this part before you answer] \
                  in the build fleet";
    assert_eq!(rig.said(), vec![marked]);
    assert_eq!(hearing.heard().len(), 3);
    assert_eq!(rig.played(), vec![mark(Phrase::Sent)]);
}

#[test]
fn a_click_mid_piece_sends_the_earlier_pieces_and_the_current_one() {
    let mut then = vec![Step::Click];
    then.extend(frames(quiet, TURN_END));
    let hearing = Arc::new(Pieces::answering(vec![
        Ok("open the roadmap"),
        Ok("in the build fleet"),
    ]));
    let rig = clicked_off(a_long_request(then), &hearing);
    assert_eq!(
        rig.said(),
        vec!["[spoken] open the roadmap in the build fleet"]
    );
    assert_eq!(hearing.heard(), vec![5 + PIECE_SPEECH + 15, 5 + 40 + 1]);
    assert!(!rig.snapshot().on);
}

struct Hangs {
    words: Mutex<VecDeque<&'static str>>,
    heard: Mutex<Vec<usize>>,
    released: Mutex<bool>,
    freed: Condvar,
}

impl Hangs {
    fn after(words: &[&'static str]) -> Self {
        Self {
            words: Mutex::new(words.iter().copied().collect()),
            heard: Mutex::default(),
            released: Mutex::new(false),
            freed: Condvar::new(),
        }
    }

    fn heard(&self) -> Vec<usize> {
        self.heard.lock().unwrap().clone()
    }

    fn release(&self) {
        *self.released.lock().unwrap() = true;
        self.freed.notify_all();
    }
}

impl Hearing for Hangs {
    fn hear(&self, utterance: &Utterance, _: &[String]) -> Result<String, Fault> {
        self.heard
            .lock()
            .unwrap()
            .push(utterance.samples.len() / FRAME);
        let answer = self.words.lock().unwrap().pop_front();
        if let Some(words) = answer {
            return Ok(words.into());
        }
        let released = self.released.lock().unwrap();
        drop(
            self.freed
                .wait_while(released, |released| !*released)
                .unwrap(),
        );
        Err(down())
    }
}

const QUIT_MARGIN: Duration = Duration::from_secs(1);

fn quit_mid_piece() -> Vec<Step> {
    let mut then = vec![Step::Quit];
    then.extend(frames(quiet, TURN_END));
    a_long_request(then)
}

#[test]
fn a_quit_with_a_silent_engine_sends_the_words_so_far_and_a_marker_within_the_bound() {
    let rig = Rig::new(vec![Mic::Opens(quit_mid_piece())], Standing::Idle, false);
    let hearing = Arc::new(Hangs::after(&["open the roadmap"]));
    let began = Instant::now();
    rig.serve_with(&hearing);
    let took = began.elapsed();
    hearing.release();
    let marked = "[spoken] open the roadmap [not heard: about 1 s, part 2 of 2, \
                  between \"…open the roadmap\" and the end; \
                  ask the person for this part before you answer]";
    assert_eq!(rig.said(), vec![marked]);
    assert_eq!(hearing.heard(), vec![5 + PIECE_SPEECH + 15, 5 + 40 + 1]);
    assert!(
        took < PROMPT_QUIT_HEARING + QUIT_MARGIN,
        "quit took {took:?}"
    );
}

#[test]
fn a_quit_whose_only_piece_is_unheard_sends_voyager_the_marker_alone() {
    let mut steps = frames(quiet, 20);
    steps.extend(spoken(40));
    steps.push(Step::Quit);
    steps.extend(frames(quiet, TURN_END));
    let rig = Rig::new(vec![Mic::Opens(steps)], Standing::Idle, false);
    let hearing = Arc::new(Hangs::after(&[]));
    rig.serve_with(&hearing);
    hearing.release();
    let marked = "[spoken] [not heard: about 1 s, part 1 of 1, \
                  between the start and the end; \
                  ask the person for this part before you answer]";
    assert_eq!(rig.said(), vec![marked]);
    assert!(rig.played().is_empty());
}

#[test]
fn a_quit_mid_piece_with_a_working_engine_sends_every_word() {
    let rig = Rig::new(vec![Mic::Opens(quit_mid_piece())], Standing::Idle, false);
    let hearing = Arc::new(Pieces::answering(vec![
        Ok("open the roadmap"),
        Ok("in the build fleet"),
    ]));
    rig.serve_with(&hearing);
    assert_eq!(
        rig.said(),
        vec!["[spoken] open the roadmap in the build fleet"]
    );
    assert_eq!(hearing.heard(), vec![5 + PIECE_SPEECH + 15, 5 + 40 + 1]);
}

#[test]
fn a_quit_hears_the_current_piece_once_and_marks_it_when_that_fails() {
    let rig = Rig::new(vec![Mic::Opens(quit_mid_piece())], Standing::Idle, false);
    let hearing = Arc::new(Pieces::answering(vec![
        Ok("open the roadmap"),
        Err(down()),
        Ok("too late"),
    ]));
    rig.serve_with(&hearing);
    let marked = "[spoken] open the roadmap [not heard: about 1 s, part 2 of 2, \
                  between \"…open the roadmap\" and the end; \
                  ask the person for this part before you answer]";
    assert_eq!(rig.said(), vec![marked]);
    assert_eq!(hearing.heard().len(), 2);
}

#[test]
fn a_click_off_hears_the_current_piece_again_when_its_first_hearing_fails() {
    let mut then = vec![Step::Click];
    then.extend(frames(quiet, TURN_END));
    let hearing = Arc::new(Pieces::answering(vec![
        Ok("open the roadmap"),
        Err(down()),
        Ok("in the build fleet"),
    ]));
    let rig = clicked_off(a_long_request(then), &hearing);
    assert_eq!(
        rig.said(),
        vec!["[spoken] open the roadmap in the build fleet"]
    );
    assert_eq!(hearing.heard().len(), 3);
}

#[derive(Default)]
struct Meets {
    began: Mutex<bool>,
    released: Mutex<bool>,
    changed: Condvar,
}

impl Meets {
    fn set(&self, flag: &Mutex<bool>) {
        *flag.lock().unwrap() = true;
        self.changed.notify_all();
    }

    fn waits_for(&self, flag: &Mutex<bool>) -> bool {
        let held = flag.lock().unwrap();
        *self
            .changed
            .wait_timeout_while(held, Duration::from_secs(3), |set| !*set)
            .unwrap()
            .0
    }
}

impl Hearing for Meets {
    fn hear(&self, _: &Utterance, _: &[String]) -> Result<String, Fault> {
        if *self.began.lock().unwrap() {
            return Ok("in the build fleet".into());
        }
        self.set(&self.began);
        let met = self.waits_for(&self.released);
        Ok(if met { "open the roadmap" } else { "too late" }.into())
    }
}

#[test]
fn a_piece_is_heard_while_the_person_still_talks_and_the_microphone_never_waits_for_it() {
    let hearing = Arc::new(Meets::default());
    let began_mid_turn = Arc::new(Mutex::new(false));
    let (meets, seen) = (hearing.clone(), began_mid_turn.clone());
    let mut steps = frames(quiet, 20);
    steps.extend(spoken(PIECE_SPEECH));
    steps.extend(frames(quiet, 20));
    steps.extend(spoken(20));
    steps.push(Step::Act(Box::new(move || {
        *seen.lock().unwrap() = meets.waits_for(&meets.began);
        meets.set(&meets.released);
    })));
    steps.extend(spoken(20));
    steps.extend(frames(quiet, TURN_END));
    let rig = Rig::new(vec![Mic::Opens(steps)], Standing::Idle, false);
    rig.serve_with(&hearing);
    assert!(*began_mid_turn.lock().unwrap());
    assert_eq!(
        rig.said(),
        vec!["[spoken] open the roadmap in the build fleet"]
    );
}

serves!(
    Principle::VoiceIsThePersons,
    a_click_off_hears_the_current_piece_again_when_its_first_hearing_fails,
    a_piece_is_heard_while_the_person_still_talks_and_the_microphone_never_waits_for_it,
    a_quit_hears_the_current_piece_once_and_marks_it_when_that_fails,
    a_click_mid_piece_sends_the_earlier_pieces_and_the_current_one,
    a_last_piece_that_holds_no_speech_is_never_heard,
    a_piece_that_fails_twice_reaches_voyager_as_a_marker_and_nothing_says_it_was_missed,
    a_request_past_fifteen_seconds_is_heard_in_pieces_and_reaches_voyager_once_in_order
);

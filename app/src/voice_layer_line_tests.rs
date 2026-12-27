use super::*;
use voyager_contract::reply::ReplyEvent;
use voyager_principles::serves;

fn line_marks(left_out: Option<Phrase>) -> (usize, Vec<usize>) {
    let mut rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Idle, false);
    rig.clips = clips_without(left_out);
    let name = format!("voyager-line-{left_out:?}-{}.jsonl", std::process::id());
    let path = std::env::temp_dir().join(name);
    let trace = Trace::to_file(path.clone());
    rig.shared.update(|state| state.snapshot.on = true);
    let vocabulary: Vocabulary = Arc::new(Vec::new);
    Exchange {
        trace: &trace,
        ..rig.exchange(Arc::new(Heard("Open the roadmap.")), &vocabulary)
    }
    .serve(Duration::from_millis(5));
    let marks = std::fs::read_to_string(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    let started = r#""event":"acknowledgement-started""#;
    let lines = marks
        .lines()
        .filter(|line| line.contains(started) && line.contains(r#""words":"sent""#))
        .count();
    (lines, rig.played())
}

#[test]
fn a_click_while_the_turn_is_decided_plays_nothing_more_and_the_request_still_goes() {
    struct Clicking(Arc<Shared>);
    impl Hearing for Clicking {
        fn hear(&self, _: &Utterance, _: &[String]) -> Result<String, Fault> {
            click(&self.0);
            Ok("open the roadmap".into())
        }
    }
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Idle, false);
    rig.shared.update(|state| state.snapshot.on = true);
    thread::scope(|scope| {
        scope.spawn(|| rig.serve_with(&Arc::new(Clicking(rig.shared.clone()))));
        wait_until(|| {
            let snapshot = rig.snapshot();
            !snapshot.on && snapshot.phase == Phase::Ready
        });
        rig.shared.update(|state| state.shutdown = true);
    });
    assert_eq!(rig.said(), vec!["[spoken] open the roadmap"]);
    assert!(rig.played().is_empty());
    assert_eq!(rig.opened(), 1);
}

#[test]
fn every_turn_in_a_row_says_sent() {
    let rig = Rig::new(vec![Mic::Opens(sentences(3))], Standing::Idle, false);
    rig.serve("Ask the crew to run the tests.");
    assert_eq!(
        rig.played(),
        vec![mark(Phrase::Sent), mark(Phrase::Sent), mark(Phrase::Sent)]
    );
    assert_eq!(rig.said().len(), 3);
}

#[test]
fn a_sent_clip_that_is_not_kept_plays_nothing_and_marks_no_acknowledgement() {
    assert_eq!(line_marks(Some(Phrase::Sent)), (0, vec![]));
    assert_eq!(line_marks(None), (1, vec![mark(Phrase::Sent)]));
}

#[test]
fn a_click_while_the_acknowledgement_plays_lets_it_finish_and_the_request_still_goes() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Idle, false);
    *rig.audio.while_playing.lock().unwrap() = Some(click);
    rig.shared.update(|state| state.snapshot.on = true);
    thread::scope(|scope| {
        scope.spawn(|| rig.serve("open the roadmap"));
        wait_until(|| {
            let snapshot = rig.snapshot();
            !snapshot.on && snapshot.phase == Phase::Ready
        });
        rig.shared.update(|state| state.shutdown = true);
    });
    assert_eq!(rig.said(), vec!["[spoken] open the roadmap"]);
    assert_eq!(rig.played(), vec![mark(Phrase::Sent)]);
    assert_eq!(rig.audio.cut.lock().unwrap().clone(), vec![false]);
    assert_eq!(rig.opened(), 1);
}

#[test]
fn a_blocked_voyager_is_told_and_receives_nothing() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Blocked, false);
    rig.serve("open the roadmap");
    assert!(rig.said().is_empty());
    assert_eq!(rig.played(), vec![mark(Phrase::NeedsYou)]);
    assert!(rig.notes().is_empty());
    assert_eq!(rig.snapshot().notice, None);
}

#[test]
fn a_live_voyager_with_no_state_yet_receives_the_words() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Unknown, false);
    rig.serve("open the roadmap");
    assert_eq!(rig.said(), vec!["[spoken] open the roadmap"]);
    assert_eq!(rig.played(), vec![mark(Phrase::Sent)]);
}

#[test]
fn a_gone_or_ended_voyager_is_told_it_is_not_running_and_receives_nothing() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::NotRunning, false);
    rig.serve("open the roadmap");
    assert!(rig.said().is_empty());
    assert_eq!(rig.played(), vec![mark(Phrase::Gone)]);
    assert!(rig.notes().is_empty());
    assert_eq!(rig.snapshot().notice, None);
}

#[test]
fn a_busy_voyager_gets_the_words_and_says_sent() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Working, false);
    rig.serve("open the roadmap");
    assert_eq!(rig.said().len(), 1);
    assert_eq!(rig.played(), vec![mark(Phrase::Sent)]);
}

const UNCONFIRMED: &str = "I can't tell whether that reached Voyager, so I didn't send it again.";

#[test]
fn an_unconfirmed_send_is_spoken_and_shown_once_never_repeated_and_its_reply_still_plays() {
    let rig = Rig::failing(
        vec![Mic::Opens(sentence())],
        Standing::Idle,
        Some(SendFailure::Uncertain),
    );
    rig.serve("open the roadmap");
    assert_eq!(rig.snapshot().notice.unwrap(), UNCONFIRMED);
    assert_eq!(rig.notes(), vec![UNCONFIRMED]);
    assert_eq!(rig.played(), vec![mark(Phrase::Unconfirmed)]);
    assert!(rig.said().is_empty());
    assert_eq!(rig.attempts(), 1);
    assert!(!UNCONFIRMED.contains("Not sent"));
    rig.replies.accept_with(
        ReplyEvent::Text {
            turn: "p1".into(),
            message: "m1".into(),
            index: 0,
            last: true,
            text: "The roadmap is open.".into(),
        },
        |_| crate::spoken::Kind::Spoken,
    );
    let lines = crate::voice_reply::Watcher::default()
        .lines(&rig.replies.snapshot().turns, || Some(Standing::Idle));
    assert!(matches!(
        lines.as_slice(),
        [crate::voice_reply::Line::Reply { text, .. }] if text.as_str() == "The roadmap is open."
    ));
}

fn traced(heard: &'static str, left_out: Option<Phrase>) -> Vec<String> {
    let mut steps = sentence();
    steps.push(listening_again());
    steps.extend(frames(quiet, 10));
    let mut rig = Rig::new(vec![Mic::Opens(steps)], Standing::Idle, false);
    rig.clips = clips_without(left_out);
    let name = format!(
        "voyager-listening-{heard}-{left_out:?}-{}.jsonl",
        std::process::id()
    );
    let path = std::env::temp_dir().join(name);
    let trace = Trace::to_file(path.clone());
    rig.shared.update(|state| state.snapshot.on = true);
    let vocabulary: Vocabulary = Arc::new(Vec::new);
    Exchange {
        trace: &trace,
        ..rig.exchange(Arc::new(Heard(heard)), &vocabulary)
    }
    .serve(Duration::from_millis(5));
    let marks = std::fs::read_to_string(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    marks
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|mark| mark["event"].as_str().map(str::to_owned))
        .collect()
}

fn listening_after(events: &[String], turn: &str) -> bool {
    events
        .iter()
        .position(|event| event == turn)
        .is_some_and(|at| events[at..].iter().any(|event| event == "listening"))
        && events
            .iter()
            .filter(|event| *event == "capture-open")
            .count()
            == 1
}

#[test]
fn on_speakers_listening_is_marked_again_once_the_sent_clip_ends() {
    let events = traced("Open the roadmap.", None);
    assert!(
        listening_after(&events, "acknowledgement-started"),
        "{events:?}"
    );
}

#[test]
fn a_sent_turn_that_plays_no_clip_is_marked_listening_at_once() {
    let events = traced("Open the roadmap.", Some(Phrase::Sent));
    assert!(listening_after(&events, "sent"), "{events:?}");
}

#[test]
fn a_turn_heard_as_nothing_is_marked_listening_again() {
    let events = traced(" ... ", None);
    assert!(listening_after(&events, "dropped"), "{events:?}");
}

serves!(
    Principle::EveryEffectIsKnown,
    a_blocked_voyager_is_told_and_receives_nothing
);
serves!(Principle::VoiceIsThePersons, every_turn_in_a_row_says_sent);

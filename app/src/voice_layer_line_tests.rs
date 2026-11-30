use super::*;
use voyager_contract::reply::ReplyEvent;

fn line_marks(left_out: Option<Phrase>) -> (usize, Vec<usize>) {
    let mut rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Idle, false);
    rig.model = Model::Says(LOOK);
    rig.clips = clips_without(left_out);
    let name = format!("voyager-line-{left_out:?}-{}.jsonl", std::process::id());
    let path = std::env::temp_dir().join(name);
    let trace = Trace::to_file(path.clone());
    rig.shared.update(|state| state.snapshot.on = true);
    let vocabulary: Vocabulary = Arc::new(Vec::new);
    let hearing = Heard("Open the roadmap.");
    Exchange {
        trace: &trace,
        ..rig.exchange(&hearing, &vocabulary)
    }
    .serve(Duration::from_millis(5));
    let marks = std::fs::read_to_string(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    let started = r#""event":"acknowledgement-started""#;
    let lines = marks
        .lines()
        .filter(|line| line.contains(started) && line.contains(r#""words":"one-sec""#))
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
        scope.spawn(|| rig.serve_with(&Clicking(rig.shared.clone())));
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
fn turns_in_a_row_vary_the_chosen_line() {
    let mut rig = Rig::new(
        vec![
            Mic::Opens(sentence()),
            Mic::Opens(sentence()),
            Mic::Opens(sentence()),
        ],
        Standing::Idle,
        false,
    );
    rig.model = Model::Says(r#"{"kind": "work", "ack": "sure"}"#);
    rig.voyager.0.replies = Some(rig.replies.joins().clone());
    rig.serve("Ask the crew to run the tests.");
    assert_eq!(
        rig.played(),
        vec![mark(Phrase::Sure), mark(Phrase::Okay), mark(Phrase::GotIt)]
    );
    assert_eq!(rig.said().len(), 3);
}

#[test]
fn a_chosen_line_that_is_not_kept_plays_nothing_and_marks_no_acknowledgement() {
    assert_eq!(line_marks(Some(Phrase::OneSec)), (0, vec![]));
    assert_eq!(line_marks(None), (1, vec![mark(Phrase::OneSec)]));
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
    assert_eq!(rig.played(), vec![mark(Phrase::OneSec)]);
    assert_eq!(rig.audio.cut.lock().unwrap().clone(), vec![false]);
    assert_eq!(rig.opened(), 1);
}

#[test]
fn a_blocked_voyager_is_told_and_receives_nothing() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Blocked, false);
    rig.serve("open the roadmap");
    assert!(rig.said().is_empty());
    assert_eq!(rig.played(), vec![mark(Phrase::NeedsYou)]);
}

#[test]
fn a_live_voyager_with_no_state_yet_receives_the_words() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Unknown, false);
    rig.serve("open the roadmap");
    assert_eq!(rig.said(), vec!["[spoken] open the roadmap"]);
    assert_eq!(rig.played(), vec![mark(Phrase::OneSec)]);
}

#[test]
fn a_gone_or_ended_voyager_is_told_it_is_not_running_and_receives_nothing() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::NotRunning, false);
    rig.serve("open the roadmap");
    assert!(rig.said().is_empty());
    assert_eq!(rig.played(), vec![mark(Phrase::Gone)]);
}

#[test]
fn a_busy_voyager_gets_the_words_and_the_queued_phrase() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Working, false);
    rig.serve("open the roadmap");
    assert_eq!(rig.said().len(), 1);
    assert_eq!(rig.played(), vec![mark(Phrase::Queued)]);
}

const UNCONFIRMED: &str = "I can't tell whether that reached Voyager, so I didn't send it again.";

fn unconfirmed() -> SendFailure {
    SendFailure {
        reason: UNCONFIRMED.into(),
        refused: false,
        phrase: Phrase::Unconfirmed,
    }
}

#[test]
fn an_unconfirmed_send_is_spoken_and_shown_once_never_repeated_and_its_reply_still_plays() {
    let rig = Rig::failing(
        vec![Mic::Opens(sentence())],
        Standing::Idle,
        Some(unconfirmed()),
    );
    rig.serve("open the roadmap");
    assert_eq!(rig.snapshot().notice.unwrap(), UNCONFIRMED);
    assert_eq!(rig.notes(), vec![UNCONFIRMED]);
    assert_eq!(
        rig.played(),
        vec![mark(Phrase::OneSec), mark(Phrase::Unconfirmed)]
    );
    assert!(rig.said().is_empty());
    assert_eq!(rig.attempts(), 1);
    assert!(!UNCONFIRMED.contains("Not sent"));
    let joins = rig.replies.joins();
    joins.arrived("p1");
    rig.replies.accept_with(
        ReplyEvent::TurnEnd {
            turn: "p1".into(),
            text: "The roadmap is open.".into(),
        },
        |_| true,
    );
    let lines = crate::voice_reply::Watcher::default().lines(
        &rig.replies.snapshot().turns,
        joins,
        Instant::now(),
        |_| Some(Standing::Idle),
    );
    assert!(matches!(
        lines.as_slice(),
        [crate::voice_reply::Line::Reply { text, .. }] if text.as_str() == "The roadmap is open."
    ));
}

#[test]
fn an_unconfirmed_continuation_keeps_its_place_and_the_next_continuation_attaches_to_it() {
    let rig = Rig::failing(vec![], Standing::Idle, Some(unconfirmed()));
    let joins = rig.replies.joins();
    let first = joins.sending();
    let hearing = Heard("and the rest");
    let vocabulary: Vocabulary = Arc::new(Vec::new);
    let exchange = rig.exchange(&hearing, &vocabulary);
    *exchange.last.lock().unwrap() = Some(first);
    let opened = exchange.open_join().expect("a join open on the first send");
    assert_eq!(
        exchange.deliver("and the rest", Some(opened)),
        Err(unconfirmed())
    );
    assert_eq!(rig.attempts(), 1);
    let kept = exchange
        .last
        .lock()
        .unwrap()
        .expect("the unconfirmed send is kept");
    assert_ne!(kept, first);
    joins.arrived("p2");
    assert!(joins.window_of(first).is_empty());
    assert_eq!(joins.window_of(kept), vec!["p2"]);
    assert!(exchange.open_join().is_some());
}

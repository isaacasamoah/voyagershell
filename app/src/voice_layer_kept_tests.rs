use super::*;
use std::sync::atomic::AtomicBool;
use talk_over::{LAST, NEXT, REPLY, SHORT, clip_turn_with, piece, reaches, reply_from, reply_of};
use voyager_principles::serves;

fn resumed_then(last: Step) -> Vec<Step> {
    let mut steps = frames(quiet, 20);
    steps.extend(spoken(20));
    steps.extend(frames(quiet, PAUSE_FRAMES));
    steps.extend(spoken(20));
    steps.push(last);
    steps.extend(frames(quiet, TURN_END));
    steps
}

fn two_parts(takes: Duration) -> talk_over::Hears {
    talk_over::Hears::new(&["open the roadmap", "in the build fleet"], takes)
}

const BOTH_PARTS: [&str; 2] = ["[spoken] open the roadmap", "[spoken] in the build fleet"];

#[test]
fn a_click_off_while_a_turn_is_heard_still_sends_the_words_said_since() {
    let rig = pieces::clicked_off(resumed_then(Step::Click), &Arc::new(two_parts(SLOW)));
    assert_eq!(rig.said(), BOTH_PARTS);
}

#[test]
fn a_quit_while_a_turn_is_heard_still_sends_the_words_said_since() {
    let steps = resumed_then(Step::Quit);
    let rig = Rig::new(vec![Mic::Opens(steps)], Standing::Idle, false);
    rig.serve_with(&Arc::new(two_parts(SLOW)));
    assert_eq!(rig.said(), BOTH_PARTS);
}

struct SlowSend<'a> {
    voyager: &'a Claude<Standin>,
    sending: Arc<AtomicBool>,
}

impl Voyager for SlowSend<'_> {
    fn standing(&self) -> Standing {
        self.voyager.standing()
    }

    fn say(&self, prompt: &str) -> Result<(), SendFailure> {
        self.sending.store(true, Ordering::SeqCst);
        thread::sleep(SLOW);
        self.sending.store(false, Ordering::SeqCst);
        self.voyager.say(prompt)
    }

    fn interrupt(&self) -> Option<String> {
        self.voyager.interrupt()
    }
}

#[test]
fn speech_that_starts_while_the_turn_is_sent_is_the_next_turn() {
    let sending = Arc::new(AtomicBool::new(false));
    let during = Arc::new(AtomicBool::new(false));
    let (now, seen) = (sending.clone(), during.clone());
    let mut steps = frames(quiet, 20);
    steps.extend(spoken(20));
    steps.extend(frames(quiet, PAUSE_FRAMES));
    steps.push(Step::Act(Box::new(move || {
        seen.store(now.load(Ordering::SeqCst), Ordering::SeqCst);
    })));
    steps.extend(spoken(20));
    steps.extend(frames(quiet, TURN_END));
    let rig = Rig::new(vec![Mic::Opens(steps)], Standing::Idle, false);
    let voyager = SlowSend {
        voyager: &rig.voyager,
        sending,
    };
    rig.serve_through(&voyager, &Arc::new(two_parts(Duration::ZERO)));
    assert!(during.load(Ordering::SeqCst), "nothing read the microphone");
    assert_eq!(rig.said(), BOTH_PARTS);
}

#[test]
fn speech_kept_while_the_turn_is_heard_cuts_the_sent_clip() {
    let steps = talk_over::paused_then_resumed();
    let rig = clip_turn_with(two_parts(SLOW), steps, TalkOver::Off, false);
    assert_eq!(rig.said(), BOTH_PARTS);
    assert_eq!(rig.audio.cut.lock().unwrap().first(), Some(&true));
}

fn during_sent(words: Arc<AtomicBool>) -> Vec<Step> {
    let mut steps = frames(quiet, 20);
    steps.extend(spoken(20));
    steps.extend(frames(quiet, PAUSE_FRAMES));
    steps.push(Step::QuietUntil(Phase::Acknowledging, 400));
    steps.push(Step::Act(Box::new(move || {
        words.store(true, Ordering::SeqCst);
    })));
    steps.extend(spoken(20));
    steps.extend(frames(quiet, TURN_END));
    steps.push(listening_again());
    steps
}

#[test]
fn on_auto_words_over_the_sent_clip_are_kept_with_headphones_and_dropped_on_speakers() {
    let reached = Arc::new(AtomicBool::new(false));
    let speakers = clip_turn_with(
        two_parts(Duration::ZERO),
        during_sent(reached.clone()),
        TalkOver::Auto,
        false,
    );
    assert!(reached.load(Ordering::SeqCst));
    assert_eq!(speakers.said(), [BOTH_PARTS[0]]);
    assert_eq!(speakers.audio.cut.lock().unwrap().first(), Some(&false));
    let worn = clip_turn_with(
        two_parts(Duration::ZERO),
        talk_over::during_the_clip(Some(Duration::from_millis(20))),
        TalkOver::Auto,
        true,
    );
    assert_eq!(worn.said(), BOTH_PARTS);
    assert_eq!(worn.audio.cut.lock().unwrap().first(), Some(&true));
}

struct Worn(Mutex<VecDeque<bool>>);

impl Audio for Worn {
    fn microphone(&self) -> io::Result<Box<dyn Frames>> {
        Err(io::Error::other("unused"))
    }

    fn speaker(&self, _: u32) -> io::Result<Box<dyn Speaker>> {
        Err(io::Error::other("unused"))
    }

    fn detector(&self) -> Box<dyn SpeechDetector> {
        Box::new(crate::audio_io::Loudness)
    }

    fn headphones(&self) -> bool {
        self.0.lock().unwrap().pop_front().unwrap_or(false)
    }
}

#[test]
fn headphones_put_on_during_a_turn_keep_the_microphone_open_for_its_reply() {
    let worn = Arc::new(Worn(Mutex::new([false, true].into())));
    let headphones = Arc::new(Headphones::probe(worn.clone()));
    let (first, latest) = (worn.clone(), headphones.clone());
    let mut steps = vec![Step::Act(Box::new(move || {
        reaches(|| first.0.lock().unwrap().len() == 1);
    }))];
    steps.extend(sentence());
    steps.push(listening_again());
    steps.push(Step::Act(Box::new(move || {
        reaches(|| latest.latest());
    })));
    steps.push(Step::WaitingReply);
    steps.extend(frames(quiet, PAUSE_FRAMES + 20));
    let mut rig = Rig::new(vec![Mic::Opens(steps)], Standing::Idle, false);
    rig.talk_over = TalkOver::Auto;
    rig.shared.update(|state| state.snapshot.on = true);
    let vocabulary: Vocabulary = Arc::new(Vec::new);
    Exchange {
        headphones: &headphones,
        ..rig.exchange(Arc::new(Heard("open the roadmap")), &vocabulary)
    }
    .serve(Duration::from_millis(5));
    assert_eq!(rig.played(), vec![mark(Phrase::Sent), WAITING_CLIP]);
    assert_eq!(rig.opened(), 1);
}

#[test]
fn a_reply_still_waiting_at_a_click_off_goes_to_the_chat_and_is_not_played() {
    let mut steps = frames(quiet, 20);
    steps.extend(spoken(20));
    steps.push(Step::WaitingReply);
    steps.push(Step::Click);
    steps.extend(frames(quiet, 5));
    let rig = pieces::clicked_off(steps, &Arc::new(Heard("open the roadmap")));
    assert_eq!(rig.notes(), vec!["Done."]);
    assert!(rig.played().is_empty());
    assert_eq!(rig.said(), [BOTH_PARTS[0]]);
}

#[test]
fn with_the_microphone_paused_each_waiting_reply_plays_to_its_end_before_the_next_or_the_microphone()
 {
    let (reply, rendering) = reply_of(&[SHORT]);
    let (next, next_rendering) = reply_from(NEXT, &[SHORT + 1]);
    drop(next_rendering);
    let mut rig = Rig::new(vec![Mic::Opens(frames(quiet, 5))], Standing::Idle, false);
    rig.audio.live = true;
    rig.waiting.push(reply);
    rig.waiting.push(next);
    let mut held = None;
    thread::scope(|scope| {
        scope.spawn(|| rig.serve("anything"));
        reaches(|| !rig.played().is_empty());
        thread::sleep(Duration::from_millis(60));
        held = Some((rig.played(), rig.opened()));
        rendering.send(Ok((piece(LAST), String::new()))).unwrap();
        drop(rendering);
    });
    assert_eq!(held, Some((vec![SHORT], 0)));
    assert_eq!(rig.played(), vec![SHORT, LAST, SHORT + 1]);
    assert_eq!(rig.opened(), 1);
    assert_eq!(rig.notes(), vec![REPLY, NEXT]);
}

#[test]
fn a_later_piece_that_cannot_be_rendered_ends_the_reply_and_shows_why() {
    for talk_over in [TalkOver::On, TalkOver::Off] {
        let (reply, rendering) = reply_of(&[SHORT]);
        rendering.send(Err("The engine is gone".into())).unwrap();
        rendering.send(Ok((piece(LAST), String::new()))).unwrap();
        drop(rendering);
        let mut steps = frames(quiet, 20);
        steps.push(Step::Reply(reply));
        steps.extend(frames(quiet, 2));
        steps.push(Step::QuietUntil(Phase::Listening, 3000));
        let mut rig = Rig::new(vec![Mic::Opens(steps)], Standing::Idle, false);
        rig.audio.live = true;
        rig.talk_over = talk_over;
        rig.serve("anything");
        assert_eq!(rig.played(), vec![SHORT], "{talk_over:?}");
        assert_eq!(
            rig.snapshot().notice.as_deref(),
            Some("The engine is gone"),
            "{talk_over:?}"
        );
    }
}

#[test]
fn a_microphone_that_ends_while_a_reply_plays_lets_the_reply_finish() {
    let (reply, rendering) = reply_of(&[SHORT]);
    let mut steps = frames(quiet, 20);
    steps.push(Step::Reply(reply));
    steps.extend(frames(quiet, 2));
    steps.push(Step::Act(Box::new(move || {
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(60));
            let _ = rendering.send(Ok((piece(LAST), String::new())));
        });
    })));
    steps.push(Step::Fail);
    let rig = talk_over::talking_over(vec![Mic::Opens(steps)]);
    rig.serve("anything");
    assert_eq!(rig.played(), vec![SHORT, LAST, mark(Phrase::NoMicrophone)]);
    assert_eq!(rig.audio.cut.lock().unwrap().first(), Some(&false));
}

fn waits_in_noise(count: usize) -> Listened {
    let mut steps = frames(quiet, 20);
    steps.push(Step::WaitingReply);
    steps.extend((0..count).map(|at| {
        let frame = if at % 6 < 3 { loud() } else { quiet() };
        Step::Frame(frame)
    }));
    let rig = Rig::new(vec![Mic::Opens(steps)], Standing::Idle, false);
    rig.shared.update(|state| state.snapshot.on = true);
    let vocabulary: Vocabulary = Arc::new(Vec::new);
    rig.exchange(Arc::new(Heard("x")), &vocabulary).listen()
}

#[test]
fn in_a_room_that_is_never_quiet_a_reply_plays_after_three_seconds_and_not_before() {
    let (just_under, just_over) = (145, 155);
    assert!(matches!(waits_in_noise(just_under), Listened::Shutdown));
    assert!(matches!(waits_in_noise(just_over), Listened::StepAside));
}

#[test]
fn on_speakers_a_refusal_line_heard_by_the_microphone_is_not_a_turn() {
    let mut steps = sentence();
    steps.push(Step::QuietUntil(Phase::Acknowledging, PHASE_LOOKS));
    steps.extend(spoken(20));
    steps.push(listening_again());
    steps.extend(frames(quiet, TURN_END));
    let mut rig = Rig::new(vec![Mic::Opens(steps)], Standing::Blocked, false);
    rig.audio.clip_time = Duration::from_millis(300);
    let hearing = Arc::new(Pieces::answering(vec![Ok("open the roadmap")]));
    rig.serve_with(&hearing);
    assert_eq!(rig.played(), vec![mark(Phrase::NeedsYou)]);
    assert_eq!(hearing.heard().len(), 1);
}

#[derive(Default)]
struct Names(Mutex<Vec<Vec<String>>>);

impl Hearing for Names {
    fn hear(&self, _: &Utterance, names: &[String]) -> Result<String, Fault> {
        self.0.lock().unwrap().push(names.to_vec());
        Ok("open the roadmap".into())
    }
}

#[test]
fn each_hearing_gets_the_workspace_names_as_they_are_then() {
    let rig = Rig::new(vec![Mic::Opens(sentences(2))], Standing::Idle, false);
    rig.shared.update(|state| state.snapshot.on = true);
    let asked = AtomicUsize::new(0);
    let vocabulary: Vocabulary = Arc::new(move || {
        let at = asked.fetch_add(1, Ordering::SeqCst);
        vec![["Harbor", "Docs"][at.min(1)].into()]
    });
    let hearing = Arc::new(Names::default());
    rig.exchange(hearing.clone(), &vocabulary)
        .serve(Duration::from_millis(5));
    assert_eq!(*hearing.0.lock().unwrap(), [["Harbor"], ["Docs"]]);
}

serves!(
    Principle::VoiceIsThePersons,
    a_click_off_while_a_turn_is_heard_still_sends_the_words_said_since,
    a_later_piece_that_cannot_be_rendered_ends_the_reply_and_shows_why,
    a_microphone_that_ends_while_a_reply_plays_lets_the_reply_finish,
    a_quit_while_a_turn_is_heard_still_sends_the_words_said_since,
    a_reply_still_waiting_at_a_click_off_goes_to_the_chat_and_is_not_played,
    each_hearing_gets_the_workspace_names_as_they_are_then,
    headphones_put_on_during_a_turn_keep_the_microphone_open_for_its_reply,
    in_a_room_that_is_never_quiet_a_reply_plays_after_three_seconds_and_not_before,
    on_auto_words_over_the_sent_clip_are_kept_with_headphones_and_dropped_on_speakers,
    on_speakers_a_refusal_line_heard_by_the_microphone_is_not_a_turn,
    speech_kept_while_the_turn_is_heard_cuts_the_sent_clip,
    speech_that_starts_while_the_turn_is_sent_is_the_next_turn,
    with_the_microphone_paused_each_waiting_reply_plays_to_its_end_before_the_next_or_the_microphone
);

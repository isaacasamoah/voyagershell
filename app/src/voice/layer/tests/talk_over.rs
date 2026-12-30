use super::*;
use crate::voice::audio_io::{PIECE_MOST_FRAMES, plain_level};
use crate::voice::parts::Rendered;
use std::sync::mpsc::{self, Sender};
use voyager_principles::serves;

pub(super) struct Live {
    pub(super) played: Arc<Mutex<Vec<usize>>>,
    pub(super) cut: Arc<Mutex<Vec<bool>>>,
}

impl Speaker for Live {
    fn play(self: Box<Self>, clips: Clips) -> Finish {
        let played = self.played.clone();
        let drained = thread::spawn(move || {
            for clip in clips {
                played.lock().unwrap().push(clip.pcm.len());
            }
        });
        Box::new(move |cut| {
            let mut stopped = false;
            while !stopped && !drained.is_finished() {
                thread::sleep(Duration::from_millis(1));
                stopped = cut();
            }
            self.cut.lock().unwrap().push(stopped);
            drained.join().unwrap();
        })
    }
}

const SHORT: usize = 20;
const LONG: usize = 120_000;
const LAST: usize = 30;
const REPLY: &str = "One. Two. Three.";
const NEXT: &str = "Four. Five.";

fn piece(length: usize) -> Clip {
    Clip {
        rate: 1000,
        pcm: vec![0; length],
    }
}

fn reply_of(rendered: &[usize]) -> (Reply, Sender<Rendered>) {
    reply_from(REPLY, rendered)
}

fn reply_from(text: &str, rendered: &[usize]) -> (Reply, Sender<Rendered>) {
    let (rendering, rest) = mpsc::channel();
    for length in &rendered[1..] {
        rendering.send(Ok((piece(*length), String::new()))).unwrap();
    }
    let reply = Reply {
        text: SpokenText::from_reply(text),
        label: text.into(),
        first: (piece(rendered[0]), String::new()),
        rest,
    };
    (reply, rendering)
}

fn reaches(ready: impl Fn() -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs(3);
    while !ready() && Instant::now() < until {
        thread::sleep(Duration::from_millis(5));
    }
    ready()
}

fn spoken_over(replies: Vec<Reply>, seen: &Arc<Mutex<Vec<Phase>>>) -> Vec<Mic> {
    let mut steps = frames(quiet, 20);
    steps.extend(replies.into_iter().map(Step::Reply));
    steps.extend(frames(quiet, 2));
    steps.push(Step::See(seen.clone()));
    steps.push(Step::Wait(Duration::from_millis(40)));
    steps.extend(spoken(20));
    steps.push(Step::See(seen.clone()));
    steps.extend(frames(quiet, TURN_END));
    steps.extend(frames(quiet, 2));
    vec![Mic::Opens(steps)]
}

fn talking_over(mics: Vec<Mic>) -> Rig {
    let mut rig = Rig::new(mics, Standing::Idle, false);
    rig.audio.live = true;
    rig.talk_over = LiveTalkOver::fixed(TalkOver::On);
    rig
}

fn talked_over(heard: &'static str) -> (Rig, Vec<Phase>) {
    let (reply, _rendering) = reply_of(&[SHORT, LONG]);
    let seen = Arc::default();
    let rig = talking_over(spoken_over(vec![reply], &seen));
    rig.serve(heard);
    let seen = seen.lock().unwrap().clone();
    (rig, seen)
}

#[test]
fn speech_over_a_reply_stops_it_where_it_is_and_the_words_go_as_a_new_turn() {
    for heard in ["Yeah.", "Stop.", "Open the logs."] {
        let (rig, seen) = talked_over(heard);
        assert_eq!(
            rig.played(),
            vec![SHORT, LONG, mark(Phrase::Sent)],
            "{heard}"
        );
        assert_eq!(
            rig.audio.cut.lock().unwrap().first(),
            Some(&true),
            "{heard}"
        );
        assert_eq!(seen, vec![Phase::SpeakingOpen, Phase::Listening], "{heard}");
        assert_eq!(rig.said(), vec![format!("[spoken] {heard}")], "{heard}");
        assert_eq!(rig.notes(), vec![REPLY], "{heard}");
        assert_eq!(rig.opened(), 1, "{heard}");
    }
}

#[test]
fn a_cough_over_a_reply_leaves_it_stopped_and_sends_nothing() {
    let (rig, _) = talked_over(" ... ");
    assert_eq!(rig.played(), vec![SHORT, LONG]);
    assert_eq!(rig.audio.cut.lock().unwrap().clone(), vec![true]);
    assert!(rig.said().is_empty());
    assert_eq!(rig.notes(), vec![REPLY]);
}

#[test]
fn speech_over_a_reply_drops_the_replies_waiting_behind_it_and_keeps_them_in_the_chat() {
    let (reply, _rendering) = reply_of(&[SHORT, LONG]);
    let (next, _next_rendering) = reply_from(NEXT, &[SHORT, LAST]);
    let rig = talking_over(spoken_over(vec![reply, next], &Arc::default()));
    rig.serve("Open the logs.");
    assert_eq!(rig.played(), vec![SHORT, LONG, mark(Phrase::Sent)]);
    assert_eq!(rig.said(), vec!["[spoken] Open the logs."]);
    assert_eq!(rig.notes(), vec![REPLY, NEXT]);
}

#[test]
fn words_over_a_reply_and_words_after_it_are_two_new_turns_sent_in_order_once_each() {
    let (reply, _rendering) = reply_from(REPLY, &[SHORT, LONG]);
    let mut mics = spoken_over(vec![reply], &Arc::default());
    if let Some(Mic::Opens(steps)) = mics.first_mut() {
        steps.extend(sentence());
    }
    let rig = talking_over(mics);
    rig.serve_with(&Arc::new(Hears::new(
        &["Yeah but wait, open the logs.", "in the build fleet"],
        Duration::ZERO,
    )));
    assert_eq!(
        rig.said(),
        vec![
            "[spoken] Yeah but wait, open the logs.",
            "[spoken] in the build fleet"
        ]
    );
}

#[test]
fn words_over_a_reply_that_cannot_be_heard_leave_it_stopped_and_say_so() {
    struct Down;
    impl Hearing for Down {
        fn hear(&self, _: &Utterance, _: &[String]) -> Result<String, Fault> {
            Err(Fault::Failed("The voice engine did not answer".into()))
        }
    }
    let (reply, _rendering) = reply_of(&[SHORT, LONG]);
    let rig = talking_over(spoken_over(vec![reply], &Arc::default()));
    rig.serve_with(&Arc::new(Down));
    assert_eq!(rig.played(), vec![SHORT, LONG, mark(Phrase::Missed)]);
    assert!(rig.said().is_empty());
}

const PAST_A_PIECE: usize = PIECE_MOST_FRAMES + 500;

#[test]
fn speech_over_a_reply_past_sixty_seconds_is_heard_in_pieces_and_reaches_voyager_in_order() {
    let (reply, _rendering) = reply_of(&[SHORT, LONG]);
    let mut steps = frames(quiet, 20);
    steps.push(Step::Reply(reply));
    steps.extend(frames(quiet, 2));
    steps.push(Step::Wait(Duration::from_millis(40)));
    steps.extend(spoken(PAST_A_PIECE));
    steps.extend(frames(quiet, TURN_END));
    let rig = talking_over(vec![Mic::Opens(steps)]);
    let hearing = Arc::new(Pieces::answering(vec![
        Ok("open the roadmap"),
        Ok("in the build fleet"),
    ]));
    rig.serve_with(&hearing);
    let heard = hearing.heard();
    assert_eq!(heard.len(), 2, "{heard:?}");
    assert_eq!(heard[0], PIECE_MOST_FRAMES);
    assert!(heard.iter().all(|frames| *frames <= PIECE_MOST_FRAMES));
    assert_eq!(
        rig.said(),
        vec!["[spoken] open the roadmap in the build fleet"]
    );
    assert_eq!(rig.played(), vec![SHORT, LONG, mark(Phrase::Sent)]);
    assert_eq!(rig.notes(), vec![REPLY]);
}

#[test]
fn a_reply_nobody_talks_over_plays_to_its_end_and_the_same_microphone_hears_the_next_request() {
    let (reply, rendering) = reply_of(&[SHORT, LONG, LAST]);
    drop(rendering);
    let mut steps = frames(quiet, 20);
    steps.push(Step::Reply(reply));
    steps.extend(frames(quiet, 2));
    steps.push(Step::QuietUntil(Phase::Listening, 3000));
    steps.extend(sentence());
    let rig = talking_over(vec![Mic::Opens(steps)]);
    rig.serve("open the roadmap");
    assert_eq!(rig.played(), vec![SHORT, LONG, LAST, mark(Phrase::Sent)]);
    assert_eq!(rig.audio.cut.lock().unwrap().first(), Some(&false));
    assert_eq!(rig.said(), vec!["[spoken] open the roadmap"]);
    assert_eq!(rig.opened(), 1);
}

#[test]
fn a_click_off_while_a_reply_plays_with_the_microphone_open_lets_every_piece_finish() {
    let (reply, rendering) = reply_of(&[SHORT, LONG]);
    let mut steps = frames(quiet, 20);
    steps.push(Step::Reply(reply));
    steps.extend(frames(quiet, 2));
    steps.push(Step::Click);
    steps.extend(sentence());
    let rig = talking_over(vec![Mic::Opens(steps)]);
    rig.shared.update(|state| state.snapshot.on = true);
    thread::scope(|scope| {
        scope.spawn(|| rig.serve_with(&Arc::new(Heard("open the roadmap"))));
        let paused = reaches(|| {
            let snapshot = rig.snapshot();
            !snapshot.on && snapshot.phase == Phase::Speaking && rig.played().len() == 2
        });
        rendering.send(Ok((piece(LAST), String::new()))).unwrap();
        drop(rendering);
        let off = reaches(|| rig.snapshot().phase == Phase::Ready);
        rig.shared.update(|state| state.shutdown = true);
        assert!(paused, "the reply did not go on with the microphone paused");
        assert!(off, "voice did not turn off after the reply");
    });
    assert_eq!(rig.played(), vec![SHORT, LONG, LAST]);
    assert_eq!(rig.audio.cut.lock().unwrap().clone(), vec![false]);
    assert!(rig.said().is_empty());
    assert_eq!(rig.opened(), 1);
}

pub(super) struct Hears {
    words: Mutex<VecDeque<&'static str>>,
    lengths: Mutex<Vec<usize>>,
    takes: Duration,
}

impl Hears {
    pub(super) fn new(words: &[&'static str], takes: Duration) -> Self {
        Self {
            words: Mutex::new(words.iter().copied().collect()),
            lengths: Mutex::default(),
            takes,
        }
    }

    fn lengths(&self) -> Vec<usize> {
        self.lengths.lock().unwrap().clone()
    }
}

impl Hearing for Hears {
    fn hear(&self, utterance: &Utterance, _: &[String]) -> Result<String, Fault> {
        thread::sleep(self.takes);
        self.lengths.lock().unwrap().push(utterance.samples.len());
        Ok(self
            .words
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or("more")
            .into())
    }
}

fn paused_then_resumed() -> Vec<Step> {
    let mut steps = frames(quiet, 20);
    steps.extend(spoken(20));
    steps.extend(frames(quiet, PAUSE_FRAMES));
    steps.extend(spoken(20));
    steps.extend(frames(quiet, TURN_END));
    steps
}

#[test]
fn speech_that_resumes_while_the_turn_is_heard_is_the_next_turn_and_no_audio_is_heard_twice() {
    let rig = Rig::new(
        vec![Mic::Opens(paused_then_resumed())],
        Standing::Idle,
        false,
    );
    let hearing = Arc::new(Hears::new(
        &["open the roadmap", "in the build fleet"],
        SLOW,
    ));
    rig.serve_with(&hearing);
    assert_eq!(hearing.lengths().len(), 2);
    assert_eq!(
        rig.said(),
        vec!["[spoken] open the roadmap", "[spoken] in the build fleet"]
    );
}

#[test]
fn a_stop_word_after_the_send_goes_as_its_own_turn() {
    let rig = Rig::new(vec![Mic::Opens(sentences(2))], Standing::Idle, false);
    rig.serve_with(&Arc::new(Hears::new(
        &["open the roadmap", "never mind"],
        Duration::ZERO,
    )));
    assert_eq!(
        rig.said(),
        vec!["[spoken] open the roadmap", "[spoken] never mind"]
    );
}

#[test]
fn speech_after_the_first_reply_started_is_a_new_request() {
    let rig = Rig::new(vec![Mic::Opens(sentences(2))], Standing::Idle, false);
    rig.serve_with(&Arc::new(Hears::new(
        &["open the roadmap", "rename the fleet"],
        Duration::ZERO,
    )));
    assert_eq!(
        rig.said(),
        vec!["[spoken] open the roadmap", "[spoken] rename the fleet"]
    );
    assert_eq!(rig.played(), vec![mark(Phrase::Sent), mark(Phrase::Sent)]);
}

struct Until {
    played: Arc<Mutex<Vec<usize>>>,
    cut: Arc<Mutex<Vec<bool>>>,
}

impl Speaker for Until {
    fn play(self: Box<Self>, clips: Clips) -> Finish {
        self.played
            .lock()
            .unwrap()
            .extend(clips.map(|clip| clip.pcm.len()));
        Box::new(move |cut| {
            let began = Instant::now();
            let mut stopped = false;
            while !stopped && began.elapsed() < Duration::from_millis(400) {
                thread::sleep(Duration::from_millis(1));
                stopped = cut();
            }
            self.cut.lock().unwrap().push(stopped);
        })
    }
}

struct Lasting<'a>(&'a Fake);

impl Audio for Lasting<'_> {
    fn microphone(&self) -> io::Result<Box<dyn Frames>> {
        self.0.microphone()
    }

    fn speaker(&self, _: u32) -> io::Result<Box<dyn Speaker>> {
        Ok(Box::new(Until {
            played: self.0.played.clone(),
            cut: self.0.cut.clone(),
        }))
    }

    fn detector(&self) -> Box<dyn SpeechDetector> {
        Box::new(MurmurIsUnsure)
    }
}

struct MurmurIsUnsure;

impl SpeechDetector for MurmurIsUnsure {
    fn probability(&mut self, frame: &[i16]) -> f32 {
        match plain_level(frame) {
            level if level > 500.0 => 1.0,
            level if level > 50.0 => 0.2,
            _ => 0.0,
        }
    }

    fn reset(&mut self) {}
}

fn murmur() -> Vec<i16> {
    vec![100; FRAME]
}

fn on_speakers(steps: Vec<Step>, words: &[&'static str]) -> Rig {
    let rig = Rig::new(vec![Mic::Opens(steps)], Standing::Idle, false);
    let hearing = Arc::new(Hears::new(words, SLOW));
    let vocabulary: Vocabulary = Arc::new(Vec::new);
    rig.shared.update(|state| state.snapshot.on = true);
    let lasting = Lasting(&rig.audio);
    Exchange {
        audio: &lasting,
        ..rig.exchange(hearing, &vocabulary)
    }
    .serve(Duration::from_millis(5));
    rig
}

#[test]
fn speech_that_has_only_begun_when_the_words_are_sent_is_heard_before_sent_is_said() {
    let mut steps = sentence();
    steps.extend(spoken(4));
    steps.push(Step::Wait(SLOW * 2));
    steps.extend(spoken(20));
    steps.extend(frames(quiet, TURN_END));
    let rig = on_speakers(steps, &["open the roadmap", "in the build fleet"]);
    assert_eq!(
        rig.said(),
        vec!["[spoken] open the roadmap", "[spoken] in the build fleet"]
    );
    assert_eq!(rig.played(), vec![mark(Phrase::Sent)]);
}

#[test]
fn a_murmur_that_never_becomes_speech_holds_sent_back_only_briefly() {
    let seen = Arc::default();
    let mut steps = sentence();
    steps.push(Step::Wait(SLOW * 2));
    for frame in frames(murmur, 75) {
        steps.extend([Step::Wait(Duration::from_millis(2)), frame]);
    }
    steps.push(Step::See(Arc::clone(&seen)));
    let rig = on_speakers(steps, &["open the roadmap"]);
    assert_eq!(*seen.lock().unwrap(), vec![Phase::Acknowledging]);
    assert_eq!(rig.said(), vec!["[spoken] open the roadmap"]);
    assert_eq!(rig.played(), vec![mark(Phrase::Sent)]);
}

fn during_the_clip(gap: Option<Duration>) -> Vec<Step> {
    let mut steps = frames(quiet, 20);
    steps.extend(spoken(20));
    steps.extend(frames(quiet, PAUSE_FRAMES));
    steps.extend(gap.map(Step::Wait));
    steps.extend(frames(quiet, 2));
    steps.extend(spoken(20));
    steps.extend(frames(quiet, TURN_END));
    steps
}

pub(super) const ESCAPE: &str = "<Escape>";

pub(super) fn refusal(voyager: &Standin) -> Option<SendFailure> {
    let core = voyager
        .core_readings
        .lock()
        .unwrap()
        .as_mut()
        .map(|queue| queue.pop_front().unwrap_or(voyager.standing));
    let now = core.or_else(|| voyager.readings.lock().unwrap().front().copied());
    let blocked = now.unwrap_or(voyager.standing) == Standing::Blocked;
    voyager
        .failure
        .or_else(|| blocked.then_some(SendFailure::Refused(Refusal::NeedsYou)))
}

pub(super) fn prompts(writes: &[String]) -> Vec<String> {
    writes
        .iter()
        .filter(|write| *write != ESCAPE)
        .cloned()
        .collect()
}

impl Rig {
    fn writes(&self) -> Vec<String> {
        self.voyager.0.writes.lock().unwrap().clone()
    }

    fn reads(&self, readings: &[Standing]) {
        *self.voyager.0.readings.lock().unwrap() = readings.iter().copied().collect();
    }
}

fn clip_turn(words: &'static str, gap: Option<Duration>) -> Rig {
    let mut rig = Rig::new(
        vec![Mic::Opens(during_the_clip(gap))],
        Standing::Idle,
        false,
    );
    rig.talk_over = LiveTalkOver::fixed(TalkOver::On);
    let hearing = Arc::new(Hears::new(&["open the roadmap", words], Duration::ZERO));
    let vocabulary: Vocabulary = Arc::new(Vec::new);
    rig.shared.update(|state| state.snapshot.on = true);
    let lasting = Lasting(&rig.audio);
    Exchange {
        audio: &lasting,
        ..rig.exchange(hearing, &vocabulary)
    }
    .serve(Duration::from_millis(5));
    rig
}

#[test]
fn speech_during_the_clip_stops_it_and_its_words_go_as_a_new_turn() {
    let rig = clip_turn("yeah", None);
    assert_eq!(
        rig.said(),
        vec!["[spoken] open the roadmap", "[spoken] yeah"]
    );
    assert_eq!(rig.audio.cut.lock().unwrap().first(), Some(&true));
    assert_eq!(rig.opened(), 1);
}

#[test]
fn speech_after_the_clip_ended_on_the_open_microphone_is_a_new_turn() {
    let rig = clip_turn("in the build fleet", Some(Duration::from_millis(600)));
    assert_eq!(
        rig.said(),
        vec!["[spoken] open the roadmap", "[spoken] in the build fleet"]
    );
    assert_eq!(rig.audio.cut.lock().unwrap().first(), Some(&false));
    assert_eq!(rig.opened(), 1);
}

#[test]
fn a_voyager_blocked_when_its_spoken_turn_would_be_stopped_gets_no_escape_and_nothing_is_sent() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Blocked, false);
    rig.replies.accept_with(
        voyager_contract::reply::ReplyEvent::Text {
            turn: "p0".into(),
            message: "m1".into(),
            index: 0,
            last: false,
            text: "[vy] Working on it.".into(),
        },
        |_| crate::spoken::Kind::Spoken,
    );
    rig.reads(&[Standing::Working]);
    rig.serve("rename the fleet");
    assert!(rig.writes().is_empty());
    assert_eq!(rig.played(), vec![mark(Phrase::NeedsYou)]);
}

#[test]
fn a_voyager_that_always_reads_unknown_still_gets_its_request() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Unknown, false);
    rig.serve("open the roadmap");
    assert_eq!(rig.writes(), vec!["[spoken] open the roadmap"]);
}

fn a_reply_waits_in_a_quiet_room() -> Vec<Step> {
    let mut steps = frames(quiet, 20);
    steps.push(Step::WaitingReply);
    steps.extend(frames(quiet, 20));
    steps
}

#[test]
fn talk_over_on_plays_a_waiting_reply_with_the_microphone_open_and_off_steps_aside_first() {
    let vocabulary: Vocabulary = Arc::new(Vec::new);
    let off = Rig::new(
        vec![Mic::Opens(a_reply_waits_in_a_quiet_room())],
        Standing::Idle,
        false,
    );
    off.shared.update(|state| state.snapshot.on = true);
    let listened = off.exchange(Arc::new(Heard("x")), &vocabulary).listen();
    assert!(matches!(listened, Listened::StepAside));
    assert!(off.played().is_empty());
    let mut on = Rig::new(
        vec![Mic::Opens(a_reply_waits_in_a_quiet_room())],
        Standing::Idle,
        false,
    );
    on.talk_over = LiveTalkOver::fixed(TalkOver::On);
    on.shared.update(|state| state.snapshot.on = true);
    let listened = on.exchange(Arc::new(Heard("x")), &vocabulary).listen();
    assert!(matches!(listened, Listened::Shutdown));
    assert_eq!(on.played(), vec![WAITING_CLIP]);
    assert_eq!(on.opened(), 1);
}

#[test]
fn a_reply_with_the_microphone_paused_plays_every_piece_in_order_and_listening_resumes() {
    let (rendering, rest) = mpsc::channel();
    for length in [11, 13] {
        rendering.send(Ok((piece(length), String::new()))).unwrap();
    }
    drop(rendering);
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Idle, false);
    rig.waiting.push(Reply {
        text: SpokenText::from_reply(REPLY),
        label: REPLY.into(),
        first: (piece(7), String::new()),
        rest,
    });
    rig.serve("open the roadmap");
    assert_eq!(rig.played(), vec![7, 11, 13, mark(Phrase::Sent)]);
    assert_eq!(rig.notes(), vec![REPLY]);
    assert_eq!(rig.said(), vec!["[spoken] open the roadmap"]);
}

#[test]
fn with_the_microphone_open_a_reply_cut_by_a_backchannel_stays_stopped() {
    let (rig, _) = talked_over("Yeah.");
    let played = rig.played();
    let long = played.iter().filter(|length| **length == LONG).count();
    assert_eq!(long, 1, "the cut piece played again: {played:?}");
    assert_eq!(rig.audio.cut.lock().unwrap().first(), Some(&true));
}

serves!(
    Principle::EveryEffectIsKnown,
    a_voyager_blocked_when_its_spoken_turn_would_be_stopped_gets_no_escape_and_nothing_is_sent
);
serves!(
    Principle::ResponsiveAtAnyLoad,
    a_reply_with_the_microphone_paused_plays_every_piece_in_order_and_listening_resumes
);
serves!(
    Principle::VoiceIsThePersons,
    a_cough_over_a_reply_leaves_it_stopped_and_sends_nothing,
    a_reply_with_the_microphone_paused_plays_every_piece_in_order_and_listening_resumes,
    speech_over_a_reply_drops_the_replies_waiting_behind_it_and_keeps_them_in_the_chat,
    speech_over_a_reply_stops_it_where_it_is_and_the_words_go_as_a_new_turn,
    speech_that_resumes_while_the_turn_is_heard_is_the_next_turn_and_no_audio_is_heard_twice,
    talk_over_on_plays_a_waiting_reply_with_the_microphone_open_and_off_steps_aside_first,
    with_the_microphone_open_a_reply_cut_by_a_backchannel_stays_stopped,
    words_over_a_reply_and_words_after_it_are_two_new_turns_sent_in_order_once_each
);

use super::*;
use crate::audio_io::PIECE_MOST_FRAMES;
use crate::spoken::strip_reply_marker;
use crate::voice_parts::Rendered;
use std::sync::mpsc::{self, Sender};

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
const TAGGED: &str = "Let me check the fleets first.\n[vy] One. Two. Three.";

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
        turn: "t1".into(),
        text: SpokenText::from_reply(text).unwrap(),
        first: piece(rendered[0]),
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

fn spoken_over(reply: Reply, seen: &Arc<Mutex<Vec<Phase>>>) -> Vec<Mic> {
    let mut steps = frames(quiet, 20);
    steps.push(Step::Reply(reply));
    steps.extend(frames(quiet, 2));
    steps.push(Step::See(seen.clone()));
    steps.push(Step::Wait(Duration::from_millis(40)));
    steps.extend(spoken(20));
    steps.push(Step::See(seen.clone()));
    steps.extend(frames(quiet, 80));
    steps.push(Step::See(seen.clone()));
    steps.extend(frames(quiet, 2));
    vec![Mic::Opens(steps)]
}

fn talked_over(heard: &'static str) -> (Rig, Vec<Phase>) {
    talked_over_reply(REPLY, heard)
}

fn talked_over_reply(text: &str, heard: &'static str) -> (Rig, Vec<Phase>) {
    let (reply, _rendering) = reply_from(text, &[SHORT, LONG]);
    let seen = Arc::default();
    let mut rig = Rig::new(spoken_over(reply, &seen), Standing::Idle, false);
    rig.audio.live = true;
    rig.serve(heard);
    let seen = seen.lock().unwrap().clone();
    (rig, seen)
}

#[test]
fn speech_over_a_reply_stops_it_and_a_backchannel_resumes_at_the_piece_it_cut() {
    for heard in ["Yeah.", "mm-hm", " ... "] {
        let (rig, seen) = talked_over(heard);
        assert_eq!(rig.played(), vec![SHORT, LONG, LONG], "{heard}");
        assert_eq!(
            seen,
            vec![Phase::SpeakingOpen, Phase::Listening, Phase::SpeakingOpen],
            "{heard}"
        );
        assert!(rig.said().is_empty(), "{heard}");
        assert_eq!(rig.notes(), vec![REPLY], "{heard}");
    }
}

#[test]
fn a_lone_hmm_over_a_reply_lets_the_reply_carry_on_from_the_piece_it_cut() {
    let (rig, seen) = talked_over("Hmm.");
    assert_eq!(rig.played(), vec![SHORT, LONG, LONG]);
    assert_eq!(
        seen,
        vec![Phase::SpeakingOpen, Phase::Listening, Phase::SpeakingOpen]
    );
    assert!(rig.said().is_empty());
    assert_eq!(rig.notes(), vec![REPLY]);
}

#[test]
fn a_resumed_reply_never_reaches_text_from_before_its_reply_tag() {
    let reply = strip_reply_marker(TAGGED);
    let (rig, seen) = talked_over_reply(&reply, "Yeah.");
    assert_eq!(rig.played(), vec![SHORT, LONG, LONG]);
    assert_eq!(
        seen,
        vec![Phase::SpeakingOpen, Phase::Listening, Phase::SpeakingOpen]
    );
    assert!(rig.said().is_empty());
    assert_eq!(rig.notes(), vec![REPLY]);
    let (rig, _) = talked_over_reply(&reply, "Open the logs.");
    assert_eq!(
        rig.said(),
        vec![
            "[spoken] [cut off] You were saying: \"Two.\". Not heard: 1 more sentences. They say: Open the logs."
        ]
    );
}

#[test]
fn a_bare_stop_leaves_the_reply_stopped_with_the_unspoken_rest_in_the_chat() {
    let (rig, seen) = talked_over("Stop.");
    assert_eq!(rig.played(), vec![SHORT, LONG]);
    assert_eq!(rig.audio.cut.lock().unwrap().clone(), vec![true]);
    assert_eq!(
        seen,
        vec![Phase::SpeakingOpen, Phase::Listening, Phase::Listening]
    );
    assert!(rig.said().is_empty());
    assert_eq!(rig.notes(), vec![REPLY]);
    assert_eq!(rig.opened(), 1);
}

#[test]
fn other_words_over_a_reply_reach_voyager_once_as_a_cut_off_prompt() {
    let (rig, _) = talked_over("Yeah but wait, open the logs.");
    assert_eq!(
        rig.said(),
        vec![
            "[spoken] [cut off] You were saying: \"Two.\". Not heard: 1 more sentences. They say: Yeah but wait, open the logs."
        ]
    );
    assert_eq!(rig.played(), vec![SHORT, LONG]);
    assert_eq!(rig.notes(), vec![REPLY]);
}

#[test]
fn words_over_a_reply_and_words_after_it_are_two_new_turns_sent_in_order_once_each() {
    let (reply, _rendering) = reply_from(REPLY, &[SHORT, LONG]);
    let seen = Arc::default();
    let mut mics = spoken_over(reply, &seen);
    mics.push(Mic::Opens(sentence()));
    let mut rig = Rig::new(mics, Standing::Idle, false);
    rig.audio.live = true;
    rig.serve_with(&Arc::new(Hears::new(
        &["Yeah but wait, open the logs.", "in the build fleet"],
        Duration::ZERO,
    )));
    assert_eq!(
        rig.said(),
        vec![
            "[spoken] [cut off] You were saying: \"Two.\". Not heard: 1 more sentences. They say: Yeah but wait, open the logs.",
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
    let mut rig = Rig::new(spoken_over(reply, &Arc::default()), Standing::Idle, false);
    rig.audio.live = true;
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
    steps.extend(frames(quiet, 80));
    let mut rig = Rig::new(vec![Mic::Opens(steps)], Standing::Idle, false);
    rig.audio.live = true;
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
        vec![
            "[spoken] [cut off] You were saying: \"Two.\". Not heard: 1 more sentences. They say: open the roadmap in the build fleet"
        ]
    );
    assert_eq!(rig.played(), vec![SHORT, LONG]);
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
    let mut rig = Rig::new(vec![Mic::Opens(steps)], Standing::Idle, false);
    rig.audio.live = true;
    rig.serve("open the roadmap");
    assert_eq!(rig.played(), vec![SHORT, LONG, LAST, mark(Phrase::OneSec)]);
    assert_eq!(rig.audio.cut.lock().unwrap().clone(), vec![false, false]);
    assert_eq!(rig.said(), vec!["[spoken] open the roadmap"]);
    assert_eq!(rig.opened(), 2);
}

#[test]
fn a_click_off_while_a_reply_plays_with_the_microphone_open_lets_every_piece_finish() {
    let (reply, rendering) = reply_of(&[SHORT, LONG]);
    let mut steps = frames(quiet, 20);
    steps.push(Step::Reply(reply));
    steps.extend(frames(quiet, 2));
    steps.push(Step::Click);
    steps.extend(sentence());
    let mut rig = Rig::new(vec![Mic::Opens(steps)], Standing::Idle, false);
    rig.audio.live = true;
    rig.shared.update(|state| state.snapshot.on = true);
    thread::scope(|scope| {
        scope.spawn(|| rig.serve_with(&Arc::new(Heard("open the roadmap"))));
        let paused = reaches(|| {
            let snapshot = rig.snapshot();
            !snapshot.on && snapshot.phase == Phase::Speaking && rig.played().len() == 2
        });
        rendering.send(Ok((piece(LAST), String::new()))).unwrap();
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
    steps.extend(frames(quiet, 75));
    steps.extend(spoken(20));
    steps.extend(frames(quiet, 80));
    steps
}

#[test]
fn speech_that_resumes_while_the_turn_is_heard_is_sent_with_it_as_one_request() {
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
    assert_eq!(rig.said(), vec![format!("[spoken] {JOINED}")]);
    assert_eq!(rig.played(), vec![mark(Phrase::OneSec)]);
}

#[test]
fn a_resumed_part_adds_its_words_to_the_held_words_and_no_audio_is_heard_twice() {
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
    let lengths = hearing.lengths();
    assert_eq!(lengths.len(), 2, "{lengths:?}");
    assert_eq!(rig.said(), vec![format!("[spoken] {JOINED}")]);
}

#[test]
fn a_cancel_word_alone_never_asks_for_the_joined_hearing() {
    let rig = Rig::new(
        vec![Mic::Opens(paused_then_resumed())],
        Standing::Idle,
        false,
    );
    let hearing = Arc::new(Hears::new(&["open the roadmap", "never mind"], SLOW));
    rig.serve_with(&hearing);
    assert_eq!(hearing.lengths().len(), 2);
    assert!(rig.said().is_empty());
}
#[test]
fn a_cancel_word_alone_before_the_send_drops_the_held_request() {
    for cancel in [
        "never mind",
        "Stop.",
        "cancel",
        "forget it",
        "shush",
        "Sush.",
    ] {
        let rig = Rig::new(
            vec![Mic::Opens(paused_then_resumed())],
            Standing::Idle,
            false,
        );
        rig.serve_with(&Arc::new(Hears::new(&["open the roadmap", cancel], SLOW)));
        assert!(rig.said().is_empty(), "{cancel}");
        assert!(rig.played().is_empty(), "{cancel}");
    }
}

#[test]
fn wait_or_hold_on_alone_before_the_send_keeps_the_held_request() {
    for (still, whole) in [
        ("wait", "open the roadmap wait"),
        ("hold on", "open the roadmap hold on"),
        ("hang on", "open the roadmap hang on"),
    ] {
        let rig = Rig::new(
            vec![Mic::Opens(paused_then_resumed())],
            Standing::Idle,
            false,
        );
        let hearing = Arc::new(Hears::new(&["open the roadmap", still], SLOW));
        rig.serve_with(&hearing);
        assert_eq!(hearing.lengths().len(), 2, "{still}");
        assert_eq!(rig.said(), vec![format!("[spoken] {whole}")]);
    }
}
#[test]
fn a_stop_word_after_the_send_goes_as_the_rest_of_the_request() {
    let rig = Rig::new(
        vec![Mic::Opens(sentence()), Mic::Opens(sentence())],
        Standing::Idle,
        false,
    );
    rig.serve_with(&Arc::new(Hears::new(
        &["open the roadmap", "never mind"],
        Duration::ZERO,
    )));
    assert_eq!(
        rig.said(),
        vec![
            "[spoken] open the roadmap",
            crate::spoken::whole_prompt("open the roadmap never mind").as_str()
        ]
    );
}

#[test]
fn a_lone_hmm_before_the_send_is_not_added_and_the_held_request_goes_as_it_was() {
    let rig = Rig::new(
        vec![Mic::Opens(paused_then_resumed())],
        Standing::Idle,
        false,
    );
    let hearing = Arc::new(Hears::new(&["open the roadmap", "Hmm."], SLOW));
    rig.serve_with(&hearing);
    assert_eq!(hearing.lengths().len(), 2);
    assert_eq!(rig.said(), vec!["[spoken] open the roadmap"]);
}

#[test]
fn a_lone_backchannel_before_the_send_is_not_added_and_the_held_request_goes_as_it_was() {
    let rig = Rig::new(
        vec![Mic::Opens(paused_then_resumed())],
        Standing::Idle,
        false,
    );
    rig.serve_with(&Arc::new(Hears::new(&["open the roadmap", "mm-hm"], SLOW)));
    assert_eq!(rig.said(), vec!["[spoken] open the roadmap"]);
}

#[test]
fn a_lone_backchannel_after_the_send_with_talk_over_off_sends_nothing_and_the_first_reply_plays() {
    let mut rig = Rig::new(
        vec![Mic::Opens(sentence()), Mic::Opens(sentence())],
        Standing::Idle,
        false,
    );
    rig.voyager.0.arrivals = Some(rig.replies.joins().clone());
    rig.serve_with(&Arc::new(Hears::new(
        &["open the roadmap", "mm-hm"],
        Duration::ZERO,
    )));
    assert_eq!(rig.said(), vec!["[spoken] open the roadmap"]);
    assert_eq!(first_reply(&rig), Verdict::Speak);
}

#[test]
fn speech_after_the_send_and_before_the_reply_plays_is_sent_with_it_as_the_whole_request() {
    let rig = Rig::new(
        vec![Mic::Opens(sentence()), Mic::Opens(sentence())],
        Standing::Idle,
        false,
    );
    let hearing = Arc::new(Hears::new(
        &["open the roadmap", "in the build fleet"],
        Duration::ZERO,
    ));
    rig.serve_with(&hearing);
    assert_eq!(
        rig.said(),
        vec![
            "[spoken] open the roadmap",
            crate::spoken::whole_prompt("open the roadmap in the build fleet").as_str()
        ]
    );
    assert_eq!(rig.played(), vec![mark(Phrase::OneSec)]);
}

#[test]
fn speech_after_the_first_reply_started_is_a_new_request() {
    let mut rig = Rig::new(
        vec![Mic::Opens(sentence()), Mic::Opens(sentence())],
        Standing::Idle,
        false,
    );
    rig.voyager.0.replies = Some(rig.replies.joins().clone());
    rig.serve_with(&Arc::new(Hears::new(
        &["open the roadmap", "rename the fleet"],
        Duration::ZERO,
    )));
    assert_eq!(
        rig.said(),
        vec!["[spoken] open the roadmap", "[spoken] rename the fleet"]
    );
    assert_eq!(
        rig.played(),
        vec![mark(Phrase::OneSec), mark(Phrase::LetMeLook)]
    );
}

#[test]
fn an_offered_reply_the_whole_request_replaced_is_never_played_or_noted() {
    let (reply, _rendering) = reply_of(&[SHORT, LAST]);
    let mut steps = frames(quiet, 20);
    steps.push(Step::Reply(reply));
    steps.extend(frames(quiet, 10));
    let rig = Rig::new(vec![Mic::Opens(steps)], Standing::Idle, false);
    let joins = rig.replies.joins();
    let first = joins.sending();
    joins.arrived("t1");
    let opened = joins.open(first).unwrap();
    opened.replaced(joins.sending());
    joins.arrived("t2");
    rig.replies.accept_with(
        voyager_contract::reply::ReplyEvent::TurnEnd {
            turn: "t2".into(),
            text: "[vy] The whole answer.".into(),
        },
        |_| true,
    );
    rig.serve("nothing");
    assert!(rig.played().is_empty());
    assert!(rig.notes().is_empty());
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
        self.0.detector()
    }
}

fn during_the_clip(gap: Option<Duration>) -> Vec<Step> {
    let mut steps = frames(quiet, 20);
    steps.extend(spoken(20));
    steps.extend(frames(quiet, 75));
    steps.extend(gap.map(Step::Wait));
    steps.extend(frames(quiet, 2));
    steps.extend(spoken(20));
    steps.extend(frames(quiet, 80));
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
    voyager.failure.clone().or_else(|| {
        blocked.then(|| SendFailure {
            reason: "Not sent. Voyager is blocked".into(),
            refused: true,
            phrase: Phrase::NeedsYou,
        })
    })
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

    fn core_reads(&self, readings: &[Standing]) {
        *self.voyager.0.core_readings.lock().unwrap() = Some(readings.iter().copied().collect());
    }
}

const JOINED: &str = "open the roadmap in the build fleet";

fn clip_turn(words: &'static str, gap: Option<Duration>) -> Rig {
    let mut rig = Rig::new(
        vec![Mic::Opens(during_the_clip(gap))],
        Standing::Idle,
        false,
    );
    rig.talk_over = TalkOver::On;
    rig.voyager.0.arrivals = Some(rig.replies.joins().clone());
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

fn first_reply(rig: &Rig) -> Verdict {
    rig.replies.joins().verdict("p1", Instant::now())
}

#[test]
fn a_backchannel_during_the_clip_stops_it_sends_nothing_and_the_first_reply_plays() {
    let rig = clip_turn("yeah", None);
    assert_eq!(rig.said(), vec!["[spoken] open the roadmap"]);
    assert_eq!(rig.played(), vec![mark(Phrase::OneSec)]);
    assert_eq!(rig.audio.cut.lock().unwrap().clone(), vec![true]);
    assert_eq!(rig.opened(), 1);
    assert_eq!(first_reply(&rig), Verdict::Speak);
}

#[test]
fn never_mind_during_the_clip_goes_as_the_rest_of_the_request() {
    let rig = clip_turn("never mind", None);
    assert_eq!(
        rig.said(),
        vec![
            "[spoken] open the roadmap",
            crate::spoken::whole_prompt("open the roadmap never mind").as_str()
        ]
    );
    assert_eq!(rig.audio.cut.lock().unwrap().clone(), vec![true]);
    assert_eq!(first_reply(&rig), Verdict::Replaced(vec!["p2".into()]));
}

#[test]
fn a_backchannel_that_goes_on_during_the_clip_goes_as_the_rest_of_the_request() {
    let rig = clip_turn("yeah, and also the tests", None);
    assert_eq!(
        rig.said(),
        vec![
            "[spoken] open the roadmap",
            crate::spoken::whole_prompt("open the roadmap yeah, and also the tests").as_str()
        ]
    );
    assert_eq!(rig.played(), vec![mark(Phrase::OneSec)]);
}

#[test]
fn speech_after_the_clip_ended_on_the_open_microphone_is_the_rest_of_the_request() {
    let rig = clip_turn("in the build fleet", Some(Duration::from_millis(600)));
    assert_eq!(
        rig.said(),
        vec![
            "[spoken] open the roadmap",
            crate::spoken::whole_prompt(JOINED).as_str()
        ]
    );
    assert_eq!(rig.audio.cut.lock().unwrap().clone(), vec![false]);
    assert_eq!(rig.opened(), 1);
}

fn first_then_rest(readings: &[Standing], tail: Standing) -> Rig {
    first_then_rest_seen_by_core(readings, None, tail)
}

fn first_then_rest_seen_by_core(
    readings: &[Standing],
    core: Option<&[Standing]>,
    tail: Standing,
) -> Rig {
    let mut rig = Rig::new(
        vec![Mic::Opens(sentence()), Mic::Opens(sentence())],
        tail,
        false,
    );
    rig.voyager.0.arrivals = Some(rig.replies.joins().clone());
    rig.reads(readings);
    if let Some(core) = core {
        rig.core_reads(core);
    }
    rig.serve_with(&Arc::new(Hears::new(
        &["open the roadmap", "in the build fleet"],
        Duration::ZERO,
    )));
    rig
}

#[test]
fn a_rest_while_the_first_part_runs_presses_escape_once_then_sends_the_whole_request() {
    let rig = first_then_rest(&[], Standing::Idle);
    assert_eq!(
        rig.writes(),
        vec![
            "[spoken] open the roadmap",
            ESCAPE,
            crate::spoken::whole_prompt(JOINED).as_str()
        ]
    );
    assert_eq!(first_reply(&rig), Verdict::Replaced(vec!["p2".into()]));
}

#[test]
fn a_rest_after_the_first_part_ended_sends_the_whole_request_without_escape() {
    let mut rig = Rig::new(
        vec![Mic::Opens(sentence()), Mic::Opens(sentence())],
        Standing::Idle,
        false,
    );
    rig.voyager.0.arrivals = Some(rig.replies.joins().clone());
    rig.replies.accept_with(
        voyager_contract::reply::ReplyEvent::TurnEnd {
            turn: "p1".into(),
            text: "[vy] The roadmap is open.".into(),
        },
        |_| true,
    );
    rig.serve_with(&Arc::new(Hears::new(
        &["open the roadmap", "in the build fleet"],
        Duration::ZERO,
    )));
    assert_eq!(
        rig.writes(),
        vec![
            "[spoken] open the roadmap",
            crate::spoken::whole_prompt(JOINED).as_str()
        ]
    );
}

#[test]
fn a_rest_that_meets_a_blocked_voyager_presses_no_escape_and_the_first_reply_plays() {
    let rig = first_then_rest(&[Standing::Idle, Standing::Idle], Standing::Blocked);
    assert_eq!(rig.writes(), vec!["[spoken] open the roadmap"]);
    assert_eq!(
        rig.played(),
        vec![mark(Phrase::OneSec), mark(Phrase::NeedsYou)]
    );
    assert_eq!(first_reply(&rig), Verdict::Speak);
}

#[test]
fn a_rest_to_a_voyager_waiting_for_a_permission_sends_nothing_even_after_the_permission_clears() {
    let (idle, blocked) = (Standing::Idle, Standing::Blocked);
    let rig = first_then_rest_seen_by_core(&[idle, blocked], Some(&[idle]), idle);
    assert_eq!(rig.writes(), vec!["[spoken] open the roadmap"]);
    assert_eq!(
        rig.played(),
        vec![mark(Phrase::OneSec), mark(Phrase::NeedsYou)]
    );
    assert_eq!(first_reply(&rig), Verdict::Speak);
}

#[test]
fn a_voyager_blocked_after_the_escape_gets_no_whole_request_and_the_first_reply_plays() {
    let idle = Standing::Idle;
    let rig = first_then_rest(&[idle, idle, idle], Standing::Blocked);
    assert_eq!(rig.writes(), vec!["[spoken] open the roadmap", ESCAPE]);
    assert_eq!(rig.played().last(), Some(&mark(Phrase::NeedsYou)));
    assert_eq!(first_reply(&rig), Verdict::Speak);
}

#[test]
fn a_lost_read_before_the_escape_is_read_once_more_and_unknown_still_presses_it() {
    let (idle, unknown) = (Standing::Idle, Standing::Unknown);
    let rig = first_then_rest(&[idle, idle, unknown], Standing::Blocked);
    assert_eq!(rig.writes(), vec!["[spoken] open the roadmap"]);
    let rig = first_then_rest(&[idle, idle, unknown, unknown], Standing::Idle);
    assert_eq!(
        rig.writes(),
        vec![
            "[spoken] open the roadmap",
            ESCAPE,
            crate::spoken::whole_prompt(JOINED).as_str()
        ]
    );
}

#[test]
fn a_voyager_that_always_reads_unknown_still_gets_its_request() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Unknown, false);
    rig.serve("open the roadmap");
    assert_eq!(rig.writes(), vec!["[spoken] open the roadmap"]);
}

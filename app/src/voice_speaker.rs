use crate::{
    replies::Replies,
    speech::{CEILING_CUT, CUT_AT_LIMIT, Clip, Kept, Phrase, Speaking},
    spoken::Verdict,
    voice_adapter::{Event, Phase, Seam},
    voice_parts::{Audio, Floor, RATE_CHANGED, Rendered, Reply, Trace},
    voice_reply::{Line, PARTIAL, Watcher, settle},
    voice_settings::TalkOver,
    voyager_adapter::Voyager,
};
use std::{
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

const LOOK: Duration = Duration::from_millis(100);
const STANDING_EVERY: Duration = Duration::from_millis(250);

pub(crate) struct Parts {
    pub speaking: Arc<dyn Speaking>,
    pub clips: Kept,
    pub audio: Arc<dyn Audio>,
    pub voyager: Arc<dyn Voyager>,
    pub replies: Replies,
    pub trace: Trace,
    pub floor: Arc<Floor>,
    pub seam: Seam,
    pub talk_over: TalkOver,
}

pub(crate) fn spawn(parts: Parts) {
    let mut watcher = Watcher::starting_at(&parts.replies.snapshot().turns);
    thread::spawn(move || {
        let mut asked = Instant::now();
        let mut deferred: Vec<Line> = Vec::new();
        while !parts.seam.has_stopped() {
            thread::sleep(LOOK);
            let turns = parts.replies.snapshot().turns;
            let mut lines = std::mem::take(&mut deferred);
            if watcher.waiting_on_voyager(&turns) {
                lines.extend(watcher.lines(
                    &turns,
                    parts.replies.joins(),
                    Instant::now(),
                    |urgent| {
                        if urgent || asked.elapsed() >= STANDING_EVERY {
                            asked = Instant::now();
                            Some(parts.voyager.standing())
                        } else {
                            None
                        }
                    },
                ));
            }
            for line in lines {
                if matches!(line, Line::Partial) {
                    eprintln!("{}", PARTIAL);
                } else if matches!(line, Line::Dropped) {
                    parts.trace.mark("reply-dropped");
                } else if let Some(waiting) = say(&parts, line) {
                    deferred.push(waiting);
                }
            }
        }
    });
}

fn admit(parts: &Parts, line: &Line, start: bool) -> Verdict {
    let (turn, answers) = match line {
        Line::Reply { turn, .. } => (turn, true),
        Line::GoOn { turn } => (turn, false),
        _ => return Verdict::Speak,
    };
    let joins = parts.replies.joins();
    let verdict = settle(
        joins.verdict(turn, Instant::now()),
        &parts.replies.snapshot().turns,
    );
    if start && answers && matches!(verdict, Verdict::Speak | Verdict::Drop) {
        joins.answered(turn);
    }
    verdict
}

fn clip_of(parts: &Parts, line: &Line) -> Rendered {
    match line {
        Line::Reply { text, .. } => {
            let piece = text
                .pieces()
                .next()
                .ok_or_else(|| "The reply has nothing to speak".to_owned())?;
            let clip = parts
                .speaking
                .speak(piece)
                .map_err(|fault| fault.to_string())?;
            parts.trace.mark_words("piece-rendered", piece.as_str());
            Ok((clip, piece.as_str().to_owned()))
        }
        Line::Said(phrase) => kept(parts, *phrase),
        Line::GoOn { .. } => kept(parts, Phrase::GoOn),
        Line::Partial | Line::Dropped => Err(PARTIAL.to_owned()),
    }
}

fn kept(parts: &Parts, phrase: Phrase) -> Rendered {
    parts
        .clips
        .get(phrase)
        .map(|clip| (clip, phrase.key().to_owned()))
        .ok_or_else(|| "The clip is not kept".to_owned())
}

fn rest_of(parts: &Parts, line: &Line) -> Receiver<Rendered> {
    let (send, receive) = mpsc::channel();
    if let Line::Reply { text, .. } = line {
        let text = text.clone();
        let speaking = parts.speaking.clone();
        let seam = parts.seam.clone();
        let trace = parts.trace.clone();
        thread::spawn(move || {
            for piece in text.pieces().skip(1) {
                if seam.has_stopped() {
                    break;
                }
                let rendered = speaking
                    .speak(piece)
                    .map(|clip| {
                        trace.mark_words("piece-rendered", piece.as_str());
                        (clip, piece.as_str().to_owned())
                    })
                    .map_err(|fault| fault.to_string());
                if send.send(rendered).is_err() {
                    break;
                }
            }
        });
    }
    receive
}

fn note_unspoken(parts: &Parts, line: &Line) {
    if let Line::Reply { text, .. } = line {
        parts.trace.mark("reply-unspoken");
        parts.seam.report(Event::Chat(text.as_str().to_owned()));
    }
}

fn label_of(line: &Line, first: &str) -> String {
    match line {
        Line::Reply { text, .. } => text.as_str().to_owned(),
        Line::Said(_) | Line::Partial | Line::Dropped | Line::GoOn { .. } => first.to_owned(),
    }
}

fn mic_stays_open(parts: &Parts) -> bool {
    parts
        .talk_over
        .keeps_microphone_open(|| parts.audio.headphones())
}

fn say(parts: &Parts, line: Line) -> Option<Line> {
    match admit(parts, &line, !parts.seam.is_on()) {
        Verdict::Wait | Verdict::Replaced(_) => return Some(line),
        Verdict::Drop => {
            admit(parts, &line, true);
            parts.trace.mark("reply-dropped");
            return None;
        }
        Verdict::Speak => {}
    }
    if !parts.seam.is_on() {
        note_unspoken(parts, &line);
        return None;
    }
    if let Line::Reply { text, .. } = &line {
        if text.cut_at_ceiling() {
            eprintln!("{CEILING_CUT}");
        }
        if text.cut_at_limit() {
            eprintln!("{CUT_AT_LIMIT}");
        }
    }
    let (_floor, first, rest) = match (&line, clip_of(parts, &line)) {
        (Line::Reply { turn, text }, Ok((first, words))) if mic_stays_open(parts) => {
            let reply = Reply {
                turn: turn.clone(),
                text: text.clone(),
                first,
                rest: rest_of(parts, &line),
            };
            let (floor, reply) = parts.floor.offer(reply)?;
            (floor, Ok((reply.first, words)), Some(reply.rest))
        }
        (_, first) => (parts.floor.take(), first, None),
    };
    if parts.seam.has_stopped() {
        return None;
    }
    match admit(parts, &line, true) {
        Verdict::Wait | Verdict::Replaced(_) => return Some(line),
        Verdict::Drop => {
            parts.trace.mark("reply-dropped");
            return None;
        }
        Verdict::Speak => {}
    }
    if !parts.seam.is_on() {
        note_unspoken(parts, &line);
        return None;
    }
    parts.seam.report(Event::Status(Phase::Speaking, None));
    let notice = match first {
        Err(reason) => Some(reason),
        Ok(first) => {
            let rest = rest.unwrap_or_else(|| rest_of(parts, &line));
            play_all(parts, &line, first, rest)
        }
    };
    let after = if parts.seam.is_on() {
        Phase::Connecting
    } else {
        Phase::Ready
    };
    parts.seam.report(Event::Status(after, notice));
    None
}

fn play_all(
    parts: &Parts,
    line: &Line,
    (first, words): (Clip, String),
    rest: Receiver<Rendered>,
) -> Option<String> {
    let speaker = match parts.audio.speaker(first.rate) {
        Err(error) => return Some(format!("The speaker could not be opened: {error}")),
        Ok(speaker) => speaker,
    };
    let reply = matches!(line, Line::Reply { .. });
    parts
        .trace
        .mark_words("speech-started", &label_of(line, &words));
    parts.trace.mark("speaker-opened");
    if reply {
        parts.trace.mark_words("piece-started", &words);
    }
    let failure: Arc<Mutex<Option<String>>> = Arc::default();
    let reported = failure.clone();
    let trace = parts.trace.clone();
    let rate = first.rate;
    let next = rest.into_iter().map_while(move |rendered| {
        let reason = match rendered {
            Ok((clip, words)) if clip.rate == rate => {
                if reply {
                    trace.mark_words("piece-started", &words);
                }
                return Some(clip);
            }
            Ok(_) => RATE_CHANGED.to_owned(),
            Err(reason) => reason,
        };
        *reported.lock().unwrap_or_else(PoisonError::into_inner) = Some(reason);
        None
    });
    let finish = speaker.play(Box::new(std::iter::once(first).chain(next)));
    note_unspoken(parts, line);
    finish(&|| parts.seam.has_stopped());
    parts.trace.mark("speech-ended");
    failure
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        speech::{Fault, Phrase, Piece, Standing},
        voice_adapter::Shared,
        voice_parts::{Frames, Speaker},
    };
    use std::{
        io,
        path::PathBuf,
        sync::{
            Mutex,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
    };
    use voyager_contract::reply::ReplyEvent;

    static TRACES: AtomicUsize = AtomicUsize::new(0);

    struct Voice(
        Arc<Mutex<Vec<usize>>>,
        Arc<Mutex<Vec<bool>>>,
        Arc<AtomicBool>,
    );

    impl Speaker for Voice {
        fn play(
            self: Box<Self>,
            mut clips: crate::voice_parts::Clips,
        ) -> crate::voice_parts::Finish {
            if let Some(clip) = clips.next() {
                self.0.lock().unwrap().push(clip.pcm.len());
            }
            Box::new(move |cut| {
                if self.2.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(300));
                }
                self.0
                    .lock()
                    .unwrap()
                    .extend(clips.map(|clip| clip.pcm.len()));
                self.1.lock().unwrap().push(cut());
            })
        }
    }

    #[derive(Default)]
    struct Ears {
        worn: AtomicBool,
        asked: AtomicUsize,
    }

    struct Out(
        Arc<Mutex<Vec<usize>>>,
        Arc<Mutex<Vec<bool>>>,
        Arc<AtomicBool>,
        Arc<AtomicUsize>,
        Arc<Ears>,
    );

    impl Audio for Out {
        fn microphone(&self) -> io::Result<Box<dyn Frames>> {
            Err(io::Error::other("the speaker watcher never listens"))
        }

        fn speaker(&self, _: u32) -> io::Result<Box<dyn Speaker>> {
            self.3.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(Voice(
                self.0.clone(),
                self.1.clone(),
                self.2.clone(),
            )))
        }

        fn detector(&self) -> Box<dyn crate::audio_io::SpeechDetector> {
            Box::new(crate::audio_io::Loudness)
        }

        fn headphones(&self) -> bool {
            self.4.asked.fetch_add(1, Ordering::SeqCst);
            self.4.worn.load(Ordering::SeqCst)
        }
    }

    struct Reader;

    impl Speaking for Reader {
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

    struct Here(Standing);

    impl Voyager for Here {
        fn standing(&self) -> Standing {
            self.0
        }

        fn say(&self, _: &str) -> Result<(), crate::voice_parts::SendFailure> {
            Ok(())
        }

        fn prepare_rest(
            &self,
            _: crate::voyager_adapter::FirstPart,
        ) -> Result<crate::voyager_adapter::Prepared, crate::voyager_adapter::Blocked> {
            Ok(crate::voyager_adapter::Prepared::Whole)
        }

        fn say_rest(
            &self,
            _: &str,
            _: crate::voyager_adapter::Prepared,
        ) -> Result<(), crate::voice_parts::SendFailure> {
            Ok(())
        }

        fn interrupt(&self) -> Option<String> {
            None
        }
    }

    struct Rig {
        played: Arc<Mutex<Vec<usize>>>,
        opened: Arc<AtomicUsize>,
        replies: Replies,
        floor: Arc<Floor>,
        shared: Arc<Shared>,
        noted: Arc<Mutex<Vec<(String, usize)>>>,
        cut: Arc<Mutex<Vec<bool>>>,
        slow: Arc<AtomicBool>,
        ears: Arc<Ears>,
        trace: PathBuf,
    }

    impl Rig {
        fn start(standing: Standing) -> Self {
            Self::talking_over(standing, TalkOver::Auto)
        }

        fn talking_over(standing: Standing, talk_over: TalkOver) -> Self {
            let played: Arc<Mutex<Vec<usize>>> = Arc::default();
            let opened = Arc::new(AtomicUsize::new(0));
            let replies = Replies::default();
            let noted: Arc<Mutex<Vec<(String, usize)>>> = Arc::default();
            let cut: Arc<Mutex<Vec<bool>>> = Arc::default();
            let slow = Arc::new(AtomicBool::new(false));
            let floor = Arc::new(Floor::default());
            let shared = Arc::new(Shared::new(Phase::Ready));
            shared.update(|state| state.snapshot.on = true);
            let (heard, noting) = (played.clone(), noted.clone());
            let seam = Seam {
                shared: shared.clone(),
                chat: Arc::new(move |line: &str| {
                    let started = heard.lock().unwrap().len();
                    noting.lock().unwrap().push((line.to_owned(), started));
                }),
            };
            let ears: Arc<Ears> = Arc::default();
            let trace = std::env::temp_dir().join(format!(
                "voyager-speaker-trace-{}-{}",
                std::process::id(),
                TRACES.fetch_add(1, Ordering::SeqCst)
            ));
            let _ = std::fs::remove_file(&trace);
            spawn(Parts {
                speaking: Arc::new(Reader),
                clips: Phrase::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(index, phrase)| {
                        (
                            phrase,
                            Clip {
                                rate: 24_000,
                                pcm: vec![0; 1000 + index],
                            },
                        )
                    })
                    .collect(),
                audio: Arc::new(Out(
                    played.clone(),
                    cut.clone(),
                    slow.clone(),
                    opened.clone(),
                    ears.clone(),
                )),
                voyager: Arc::new(Here(standing)),
                replies: replies.clone(),
                trace: Trace::to_file(trace.clone()),
                floor: floor.clone(),
                seam,
                talk_over,
            });
            Self {
                played,
                opened,
                replies,
                floor,
                shared,
                noted,
                cut,
                slow,
                ears,
                trace,
            }
        }

        fn offered(&self) -> Reply {
            let until = Instant::now() + Duration::from_secs(3);
            loop {
                if let Some(reply) = self.floor.accept() {
                    return reply;
                }
                assert!(Instant::now() < until, "no reply was offered");
                thread::sleep(Duration::from_millis(5));
            }
        }

        fn say(&self, turn: &str, spoken: bool, words: &str) {
            let text = ReplyEvent::Text {
                turn: turn.into(),
                message: format!("m-{turn}"),
                index: 0,
                last: true,
                text: words.into(),
            };
            let end = ReplyEvent::TurnEnd {
                turn: turn.into(),
                text: words.into(),
            };
            self.replies.accept_with(text, |_| {
                if spoken {
                    crate::spoken::Kind::Spoken
                } else {
                    crate::spoken::Kind::Typed
                }
            });
            self.replies.accept(end);
        }

        fn wait_for(&self, count: usize) {
            let until = Instant::now() + Duration::from_secs(3);
            while self.played.lock().unwrap().len() < count && Instant::now() < until {
                thread::sleep(Duration::from_millis(10));
            }
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            self.shared
                .update(|state| state.snapshot.phase = Phase::Stopped);
        }
    }

    #[test]
    fn a_spoken_reply_is_read_aloud_and_listening_resumes() {
        let rig = Rig::start(Standing::Idle);
        rig.say("p1", true, "Renamed it.\n\nMore.");
        rig.wait_for(2);
        let heard = vec!["Renamed it.".len(), "More.".len()];
        assert_eq!(rig.played.lock().unwrap().clone(), heard);
        thread::sleep(Duration::from_millis(250));
        assert_eq!(
            rig.shared.reported.lock().unwrap().clone(),
            vec![Phase::Speaking, Phase::Connecting]
        );
    }

    #[test]
    fn a_long_reply_is_played_one_piece_at_a_time_in_order_through_one_speaker() {
        let rig = Rig::start(Standing::Idle);
        rig.say("p1", true, "One two. Three four five!\n\nSix?");
        rig.wait_for(3);
        thread::sleep(Duration::from_millis(250));
        let pieces = ["One two.", "Three four five!", "Six?"]
            .map(str::len)
            .to_vec();
        assert_eq!(rig.played.lock().unwrap().clone(), pieces);
        assert_eq!(rig.opened.load(Ordering::SeqCst), 1);
        assert_eq!(
            rig.shared.reported.lock().unwrap().clone(),
            vec![Phase::Speaking, Phase::Connecting]
        );
    }

    #[test]
    fn a_spoken_reply_after_voice_was_clicked_off_is_noted_in_the_chat_and_not_played() {
        let rig = Rig::start(Standing::Idle);
        rig.shared.update(|state| state.snapshot.on = false);
        rig.say("p1", true, "Renamed it.");
        let until = Instant::now() + Duration::from_secs(3);
        while rig.noted.lock().unwrap().is_empty() && Instant::now() < until {
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(250));
        assert_eq!(
            rig.noted.lock().unwrap().clone(),
            vec![("Renamed it.".to_owned(), 0)]
        );
        assert!(rig.played.lock().unwrap().is_empty());
    }

    #[test]
    fn a_reply_that_arrives_while_voice_is_off_is_traced_as_unspoken() {
        let rig = Rig::start(Standing::Idle);
        rig.shared.update(|state| state.snapshot.on = false);
        rig.say("p1", true, "Renamed it.");
        let until = Instant::now() + Duration::from_secs(3);
        while rig.noted.lock().unwrap().is_empty() && Instant::now() < until {
            thread::sleep(Duration::from_millis(10));
        }
        let trace = std::fs::read_to_string(&rig.trace).unwrap_or_default();
        assert!(trace.contains("\"reply-unspoken\""), "{trace}");
        assert!(!trace.contains("\"speech-started\""), "{trace}");
    }

    #[test]
    fn a_reply_asks_the_listener_for_the_floor_while_it_waits() {
        let rig = Rig::start(Standing::Idle);
        let held = rig.floor.hold();
        rig.say("p1", true, "Done.");
        let until = Instant::now() + Duration::from_secs(3);
        while !rig.floor.is_wanted() && Instant::now() < until {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(rig.floor.is_wanted());
        drop(held);
        rig.wait_for(1);
        assert!(!rig.floor.is_wanted());
    }

    fn wait_for_finish(rig: &Rig) {
        let until = Instant::now() + Duration::from_secs(3);
        while rig.cut.lock().unwrap().is_empty() && Instant::now() < until {
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_click_off_while_a_reply_plays_lets_it_finish() {
        let rig = Rig::start(Standing::Idle);
        rig.slow.store(true, Ordering::SeqCst);
        rig.say("p1", true, "Renamed it. Then I tidied the tabs.");
        rig.wait_for(1);
        rig.shared.update(|state| state.snapshot.on = false);
        wait_for_finish(&rig);
        assert_eq!(rig.cut.lock().unwrap().clone(), vec![false]);
        assert_eq!(
            rig.played.lock().unwrap().clone(),
            vec!["Renamed it.".len(), "Then I tidied the tabs.".len()],
            "every piece of the playing reply is played after the click"
        );
        thread::sleep(Duration::from_millis(250));
        assert_eq!(
            rig.shared.reported.lock().unwrap().last(),
            Some(&Phase::Ready)
        );
    }

    #[test]
    fn stopping_the_voice_layer_while_a_reply_plays_cuts_it() {
        let rig = Rig::start(Standing::Idle);
        rig.slow.store(true, Ordering::SeqCst);
        rig.say("p1", true, "Renamed it. Then I tidied the tabs.");
        rig.wait_for(1);
        rig.shared
            .update(|state| state.snapshot.phase = Phase::Stopped);
        wait_for_finish(&rig);
        assert_eq!(rig.cut.lock().unwrap().clone(), vec![true]);
    }

    #[test]
    fn the_spoken_reply_is_noted_in_the_chat_only_after_its_audio_has_started() {
        let rig = Rig::start(Standing::Idle);
        rig.say("p1", true, "Renamed it. Then I tidied the tabs.");
        rig.wait_for(1);
        thread::sleep(Duration::from_millis(250));
        assert_eq!(
            rig.noted.lock().unwrap().clone(),
            vec![("Renamed it. Then I tidied the tabs.".to_owned(), 1)]
        );
    }

    #[test]
    fn a_typed_reply_adds_nothing_to_the_chat() {
        let rig = Rig::start(Standing::Idle);
        rig.say("t1", false, "Typed answer.");
        thread::sleep(Duration::from_millis(500));
        assert!(rig.noted.lock().unwrap().is_empty());
    }

    #[test]
    fn a_typed_reply_makes_no_sound() {
        let rig = Rig::start(Standing::Idle);
        rig.say("t1", false, "Typed answer.");
        thread::sleep(Duration::from_millis(500));
        assert!(rig.played.lock().unwrap().is_empty());
    }

    #[test]
    fn a_failed_spoken_turn_plays_the_failure_clip() {
        let rig = Rig::start(Standing::Idle);
        rig.replies.accept_with(
            ReplyEvent::Text {
                turn: "p1".into(),
                message: "m1".into(),
                index: 0,
                last: true,
                text: "Working.".into(),
            },
            |_| crate::spoken::Kind::Spoken,
        );
        rig.replies.accept(ReplyEvent::TurnFailed {
            turn: Some("p1".into()),
            error: "rate_limit".into(),
        });
        rig.wait_for(1);
        let failed = 1000
            + Phrase::ALL
                .iter()
                .position(|p| *p == Phrase::Failed)
                .unwrap();
        assert_eq!(rig.played.lock().unwrap().clone(), vec![failed]);
    }

    #[test]
    fn a_blocked_voyager_is_announced_once_while_its_spoken_turn_is_open() {
        let rig = Rig::start(Standing::Blocked);
        rig.replies.accept_with(
            ReplyEvent::Text {
                turn: "p1".into(),
                message: "m1".into(),
                index: 0,
                last: false,
                text: "Starting.".into(),
            },
            |_| crate::spoken::Kind::Spoken,
        );
        rig.wait_for(1);
        thread::sleep(Duration::from_millis(800));
        let blocked = 1000
            + Phrase::ALL
                .iter()
                .position(|p| *p == Phrase::NeedsYou)
                .unwrap();
        assert_eq!(rig.played.lock().unwrap().clone(), vec![blocked]);
    }

    #[test]
    fn a_stateless_answer_from_core_never_speaks() {
        let rig = Rig::start(crate::voyager_adapter::standing_of(true, None));
        assert_eq!(
            crate::voyager_adapter::standing_of(true, None),
            Standing::Unknown
        );
        rig.say("p1", true, "Done.");
        thread::sleep(Duration::from_millis(700));
        assert!(rig.played.lock().unwrap().is_empty());
    }

    #[test]
    fn a_flicker_that_speaks_the_first_stop_then_reopening_speaks_nothing_more() {
        let rig = Rig::start(Standing::Idle);
        rig.say("p1", true, "Part one.");
        rig.wait_for(1);
        rig.replies.accept(ReplyEvent::Text {
            turn: "p1".into(),
            message: "m2".into(),
            index: 0,
            last: true,
            text: "Part two.".into(),
        });
        rig.replies.accept(ReplyEvent::TurnEnd {
            turn: "p1".into(),
            text: "Part one. Part two.".into(),
        });
        thread::sleep(Duration::from_millis(700));
        assert_eq!(rig.played.lock().unwrap().len(), 1);
    }

    #[test]
    fn speech_waits_for_the_floor_while_an_exchange_holds_it() {
        let rig = Rig::start(Standing::Idle);
        let held = rig.floor.hold();
        rig.say("p1", true, "Done.");
        thread::sleep(Duration::from_millis(500));
        assert!(rig.played.lock().unwrap().is_empty());
        drop(held);
        rig.wait_for(1);
        assert_eq!(rig.played.lock().unwrap().len(), 1);
    }

    #[test]
    fn with_headphones_each_reply_is_offered_to_the_listener_and_the_headphones_are_read_once() {
        let rig = Rig::start(Standing::Idle);
        rig.ears.worn.store(true, Ordering::SeqCst);
        let listening = rig.floor.hold();
        rig.say("p1", true, "Renamed it. Then I tidied the tabs.");
        let first = rig.offered();
        assert_eq!(first.text.as_str(), "Renamed it. Then I tidied the tabs.");
        assert_eq!(first.first.pcm.len(), "Renamed it.".len());
        let rest = first.rest.recv().unwrap().unwrap();
        assert_eq!(rest.0.pcm.len(), "Then I tidied the tabs.".len());
        rig.say("p2", true, "Done.");
        assert_eq!(rig.offered().text.as_str(), "Done.");
        thread::sleep(Duration::from_millis(250));
        assert_eq!(rig.ears.asked.load(Ordering::SeqCst), 2);
        assert!(rig.played.lock().unwrap().is_empty());
        assert!(rig.shared.reported.lock().unwrap().is_empty());
        drop(listening);
    }

    #[test]
    fn talk_over_on_offers_the_reply_and_off_never_does_without_reading_the_headphones() {
        let on = Rig::talking_over(Standing::Idle, TalkOver::On);
        let listening = on.floor.hold();
        on.say("p1", true, "Renamed it.");
        assert_eq!(on.offered().text.as_str(), "Renamed it.");
        assert_eq!(on.ears.asked.load(Ordering::SeqCst), 0);
        drop(listening);
        let off = Rig::talking_over(Standing::Idle, TalkOver::Off);
        off.ears.worn.store(true, Ordering::SeqCst);
        let listening = off.floor.hold();
        off.say("p1", true, "Done.");
        thread::sleep(Duration::from_millis(500));
        assert!(off.floor.accept().is_none());
        assert!(off.floor.is_wanted());
        drop(listening);
        off.wait_for(1);
        assert_eq!(off.played.lock().unwrap().clone(), vec!["Done.".len()]);
        assert_eq!(off.ears.asked.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn an_offered_reply_that_no_listener_takes_is_played_with_the_microphone_paused() {
        let rig = Rig::talking_over(Standing::Idle, TalkOver::On);
        rig.say("p1", true, "Renamed it. More.");
        rig.wait_for(2);
        thread::sleep(Duration::from_millis(250));
        assert_eq!(
            rig.played.lock().unwrap().clone(),
            vec!["Renamed it.".len(), "More.".len()]
        );
        assert_eq!(
            rig.shared.reported.lock().unwrap().clone(),
            vec![Phase::Speaking, Phase::Connecting]
        );
    }

    #[test]
    fn an_offered_reply_left_waiting_at_a_click_off_is_noted_in_the_chat_and_not_played() {
        let rig = Rig::talking_over(Standing::Idle, TalkOver::On);
        let listening = rig.floor.hold();
        rig.say("p1", true, "Renamed it.");
        let until = Instant::now() + Duration::from_secs(3);
        while !rig.floor.is_wanted() && Instant::now() < until {
            thread::sleep(Duration::from_millis(10));
        }
        rig.shared.update(|state| state.snapshot.on = false);
        drop(listening);
        let until = Instant::now() + Duration::from_secs(3);
        while rig.noted.lock().unwrap().is_empty() && Instant::now() < until {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            rig.noted.lock().unwrap().clone(),
            vec![("Renamed it.".to_owned(), 0)]
        );
        assert!(rig.played.lock().unwrap().is_empty());
    }
}

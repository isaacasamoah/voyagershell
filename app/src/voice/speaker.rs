use crate::{
    replies::{Replies, Turn},
    voice::adapter::{Event, Seam},
    voice::parts::{Rendered, Reply, Trace, Waiting},
    voice::reply::{Line, Watcher},
    voice::speech::{CUT_AT_LIMIT, Kept, Phrase, Speaking, SpokenText, Standing},
    voyager_adapter::Voyager,
};
use std::{
    sync::{
        Arc,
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
    pub voyager: Arc<dyn Voyager>,
    pub replies: Replies,
    pub trace: Trace,
    pub waiting: Arc<Waiting>,
    pub seam: Seam,
}

pub(crate) fn spawn(parts: Parts) {
    let mut watcher = Watcher::starting_at(&parts.replies.snapshot().turns);
    thread::spawn(move || {
        let mut asked = Instant::now();
        while !parts.seam.has_stopped() {
            thread::sleep(LOOK);
            let turns = parts.replies.snapshot().turns;
            if !parts.waiting.holding() && !watcher.waiting_on_voyager(&turns) {
                continue;
            }
            let standing = (asked.elapsed() >= STANDING_EVERY).then(|| {
                asked = Instant::now();
                (parts.voyager.standing(), asked)
            });
            look(&parts, &mut watcher, &turns, standing);
        }
    });
}

fn look(
    parts: &Parts,
    watcher: &mut Watcher,
    turns: &[Turn],
    standing: Option<(Standing, Instant)>,
) {
    for line in watcher.lines(turns, || standing.map(|(standing, _)| standing)) {
        say(parts, line);
    }
    if let Some((standing, asked)) = standing {
        parts.waiting.release_after_rest(standing, asked, turns);
    }
}

fn clip_of(parts: &Parts, line: &Line) -> Rendered {
    match line {
        Line::Reply { text, .. } | Line::ReadAloud { text, .. } => {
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
    if let Some(text) = line.text().cloned() {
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

pub(crate) fn unspoken(seam: &Seam, trace: &Trace, text: &str) {
    trace.mark("reply-unspoken");
    seam.report(Event::Chat(text.to_owned()));
}

fn say(parts: &Parts, line: Line) {
    if line.is_joined() {
        for earlier in parts.waiting.take_joined() {
            parts.trace.mark("reply-joined");
            if let Some(text) = earlier.line.for_the_chat() {
                parts.seam.report(Event::Chat(text.to_owned()));
            }
        }
    }
    if !parts.seam.is_on() {
        if let Some(text) = line.for_the_chat() {
            unspoken(&parts.seam, &parts.trace, text);
        }
        return;
    }
    if line.text().is_some_and(SpokenText::cut_at_limit) {
        eprintln!("{CUT_AT_LIMIT}");
    }
    parts.waiting.set_rendering(Some(&line));
    let first = match clip_of(parts, &line) {
        Ok(first) => first,
        Err(reason) => {
            parts.waiting.set_rendering(None);
            eprintln!("The reply could not be spoken: {reason}");
            if let Some(text) = line.for_the_chat() {
                unspoken(&parts.seam, &parts.trace, text);
            }
            return;
        }
    };
    let label = match line.text() {
        Some(text) => text.as_str().to_owned(),
        None => first.1.clone(),
    };
    let rest = rest_of(parts, &line);
    parts.waiting.push(Reply {
        line,
        label,
        first,
        rest,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::parts::RESTED;
    use crate::{
        voice::adapter::{Phase, Shared},
        voice::speech::{Clip, Fault, Phrase, Piece, Standing},
    };
    use std::{
        path::PathBuf,
        sync::{
            Mutex,
            atomic::{AtomicUsize, Ordering},
        },
    };
    use voyager_contract::reply::ReplyEvent;
    use voyager_principles::serves;

    static TRACES: AtomicUsize = AtomicUsize::new(0);

    const SLOW_TO_RENDER: &str = "A slow tower.";
    const NOT_RENDERED: &str = "A lost tower.";

    struct Reader;

    impl Speaking for Reader {
        fn render(&self, _: Phrase) -> Result<Clip, Fault> {
            Err(Fault::Unavailable("unused".into()))
        }

        fn speak(&self, piece: Piece<'_>) -> Result<Clip, Fault> {
            if piece.as_str() == SLOW_TO_RENDER {
                thread::sleep(Duration::from_millis(500));
            }
            if piece.as_str() == NOT_RENDERED {
                return Err(Fault::Unavailable("no engine".into()));
            }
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

        fn say(&self, _: &str) -> Result<(), crate::voice::parts::SendFailure> {
            Ok(())
        }

        fn interrupt(&self) -> Option<String> {
            None
        }
    }

    struct Rig {
        replies: Replies,
        waiting: Arc<Waiting>,
        shared: Arc<Shared>,
        noted: Arc<Mutex<Vec<String>>>,
        trace: PathBuf,
    }

    impl Rig {
        fn start(standing: Standing) -> Self {
            let (rig, parts) = Self::unwatched(standing);
            spawn(parts);
            rig
        }

        fn unwatched(standing: Standing) -> (Self, Parts) {
            let replies = Replies::default();
            let noted: Arc<Mutex<Vec<String>>> = Arc::default();
            let waiting = Arc::new(Waiting::default());
            let shared = Arc::new(Shared::new(Phase::Ready));
            shared.update(|state| state.snapshot.on = true);
            let noting = noted.clone();
            let seam = Seam {
                shared: shared.clone(),
                chat: Arc::new(move |line: &str| noting.lock().unwrap().push(line.to_owned())),
            };
            let trace = std::env::temp_dir().join(format!(
                "voyager-speaker-trace-{}-{}",
                std::process::id(),
                TRACES.fetch_add(1, Ordering::SeqCst)
            ));
            let _ = std::fs::remove_file(&trace);
            let parts = Parts {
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
                voyager: Arc::new(Here(standing)),
                replies: replies.clone(),
                trace: Trace::to_file(trace.clone()),
                waiting: waiting.clone(),
                seam,
            };
            let rig = Self {
                replies,
                waiting,
                shared,
                noted,
                trace,
            };
            (rig, parts)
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

        fn queued(&self, count: usize) -> Vec<Reply> {
            let until = Instant::now() + Duration::from_secs(3);
            let mut queued = Vec::new();
            while queued.len() < count && Instant::now() < until {
                queued.extend(self.waiting.all());
                thread::sleep(Duration::from_millis(10));
            }
            thread::sleep(Duration::from_millis(300));
            queued.extend(self.waiting.all());
            queued
        }

        fn noted(&self) -> Vec<String> {
            self.noted.lock().unwrap().clone()
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            self.shared
                .update(|state| state.snapshot.phase = Phase::Stopped);
        }
    }

    fn lengths(reply: Reply) -> Vec<usize> {
        let mut lengths = vec![reply.first.0.pcm.len()];
        lengths.extend(
            reply
                .rest
                .into_iter()
                .map(|rendered| rendered.unwrap().0.pcm.len()),
        );
        lengths
    }

    fn clip_length(phrase: Phrase) -> usize {
        1000 + Phrase::ALL.iter().position(|each| *each == phrase).unwrap()
    }

    #[test]
    fn a_spoken_reply_waits_for_the_voice_thread_with_every_piece_in_order() {
        let rig = Rig::start(Standing::Idle);
        rig.say("p1", true, "One two. Three four five!\n\nSix?");
        let queued = rig.queued(1);
        assert_eq!(queued.len(), 1);
        let reply = queued.into_iter().next().unwrap();
        assert_eq!(
            reply.line.for_the_chat(),
            Some("One two. Three four five! Six?")
        );
        assert_eq!(
            lengths(reply),
            ["One two.", "Three four five!", "Six?"]
                .map(str::len)
                .to_vec()
        );
        assert!(rig.noted().is_empty());
        assert!(rig.shared.reported.lock().unwrap().is_empty());
    }

    #[test]
    fn a_spoken_reply_after_voice_was_clicked_off_is_noted_in_the_chat_and_never_queued() {
        let rig = Rig::start(Standing::Idle);
        rig.shared.update(|state| state.snapshot.on = false);
        rig.say("p1", true, "Renamed it.");
        assert!(rig.queued(1).is_empty());
        assert_eq!(rig.noted(), vec!["Renamed it."]);
        let trace = std::fs::read_to_string(&rig.trace).unwrap_or_default();
        assert!(trace.contains("\"reply-unspoken\""), "{trace}");
        assert!(!trace.contains("\"speech-started\""), "{trace}");
    }

    #[test]
    fn a_typed_reply_is_never_queued_and_adds_nothing_to_the_chat() {
        let rig = Rig::start(Standing::Idle);
        rig.say("t1", false, "Typed answer.");
        assert!(rig.queued(1).is_empty());
        assert!(rig.noted().is_empty());
    }

    fn earlier(turn: &str) -> std::collections::HashSet<String> {
        [turn.to_owned()].into()
    }

    fn heard_next(waiting: &Waiting, within: Duration) -> Option<String> {
        let until = Instant::now() + within;
        while !waiting.any() && Instant::now() < until {
            thread::sleep(Duration::from_millis(10));
        }
        waiting.next().map(|reply| reply.label)
    }

    #[test]
    fn one_answer_to_a_whole_request_is_heard_and_the_answer_it_replaces_goes_to_the_chat() {
        for spoken in [true, false] {
            let rig = Rig::start(Standing::Working);
            rig.waiting.hold(earlier("p1"));
            rig.say("p1", true, "[vy] [aloud] A tower.");
            assert_eq!(heard_next(&rig.waiting, Duration::from_millis(500)), None);
            rig.say("p2", spoken, "[vy] [aloud] [joined] A tower and a tide.");
            let heard = heard_next(&rig.waiting, Duration::from_secs(3));
            assert_eq!(heard.as_deref(), Some("A tower and a tide."));
            assert!(rig.waiting.all().is_empty());
            assert_eq!(rig.noted(), vec!["A tower."]);
        }
    }

    #[test]
    fn a_whole_answer_written_in_the_turn_of_the_first_words_is_heard() {
        let rig = Rig::start(Standing::Working);
        rig.waiting.hold(earlier("p1"));
        rig.say("p1", true, "[vy] [aloud] [joined] Both are done.");
        let heard = heard_next(&rig.waiting, Duration::from_secs(3));
        assert_eq!(heard.as_deref(), Some("Both are done."));
        assert!(rig.noted().is_empty());
    }

    #[test]
    fn an_answer_counts_as_waiting_while_its_first_words_are_rendered() {
        let rig = Rig::start(Standing::Idle);
        assert!(!rig.waiting.has_answer());
        rig.say("p1", true, SLOW_TO_RENDER);
        thread::sleep(Duration::from_millis(300));
        assert!(rig.waiting.has_answer() && !rig.waiting.any());
        assert!(heard_next(&rig.waiting, Duration::from_secs(3)).is_some());
        assert!(!rig.waiting.has_answer());
    }

    #[test]
    fn an_answer_that_could_not_be_rendered_is_in_the_chat_and_no_longer_waits() {
        let rig = Rig::start(Standing::Idle);
        rig.say("p1", true, NOT_RENDERED);
        assert!(rig.queued(1).is_empty());
        assert_eq!(rig.noted(), vec![NOT_RENDERED]);
        assert!(!rig.waiting.has_answer());
    }

    #[test]
    fn an_answer_that_nothing_replaces_is_heard_once_voyager_rests() {
        let rig = Rig::start(Standing::Idle);
        rig.waiting.hold(earlier("p1"));
        rig.say("p1", true, "[vy] [aloud] A tower.");
        rig.say("p2", true, "[vy] [aloud] A tide.");
        let within = Duration::from_secs(3);
        assert_eq!(heard_next(&rig.waiting, within).as_deref(), Some("A tide."));
        let released = heard_next(&rig.waiting, RESTED + within);
        assert_eq!(released.as_deref(), Some("A tower."));
        assert!(rig.noted().is_empty());
    }

    #[test]
    fn a_held_answer_is_released_only_after_three_seconds_without_work() {
        let waiting = Waiting::default();
        waiting.hold(earlier("p1"));
        let start = Instant::now();
        for (standing, seconds, held) in [
            (Standing::Idle, 0, true),
            (Standing::Working, 4, true),
            (Standing::Idle, 5, true),
            (Standing::Blocked, 9, true),
            (Standing::Unknown, 10, true),
            (Standing::NotRunning, 13, false),
        ] {
            waiting.release_after_rest(standing, start + Duration::from_secs(seconds), &[]);
            assert_eq!(waiting.holding(), held, "{standing:?} at {seconds}");
        }
    }

    #[test]
    fn a_busy_voyager_does_not_keep_a_held_answer_once_the_added_words_turn_ended() {
        use crate::{replies::Ending, spoken::Kind};
        for (turn, kind, ended, held) in [
            ("p1", Kind::Spoken, true, true),
            ("p2", Kind::Spoken, false, true),
            ("a1", Kind::App, true, true),
            ("p2", Kind::Spoken, true, false),
        ] {
            let waiting = Waiting::default();
            waiting.hold(earlier("p1"));
            let start = Instant::now();
            let turns = [Turn {
                id: turn.into(),
                kind,
                ending: ended.then_some(Ending::Lost),
                ..Turn::default()
            }];
            waiting.release_after_rest(Standing::Working, start, &turns);
            assert!(waiting.holding(), "{turn} {ended}");
            waiting.release_after_rest(Standing::Blocked, start + RESTED, &turns);
            assert_eq!(waiting.holding(), held, "{turn} {ended}");
        }
    }

    #[test]
    fn a_joined_answer_that_comes_as_the_rest_ends_still_replaces_the_held_one() {
        let (rig, parts) = Rig::unwatched(Standing::Idle);
        let mut watcher = Watcher::default();
        rig.waiting.hold(earlier("p1"));
        let start = Instant::now();
        let mut look_at = |asked| {
            let turns = rig.replies.snapshot().turns;
            look(&parts, &mut watcher, &turns, Some((Standing::Idle, asked)));
        };
        rig.say("p1", true, "[vy] [aloud] A tower.");
        look_at(start);
        rig.say("p2", true, "[vy] [aloud] [joined] A tower and a tide.");
        look_at(start + RESTED);
        let heard: Vec<String> = rig.waiting.all().into_iter().map(|r| r.label).collect();
        assert_eq!(heard, vec!["A tower and a tide."]);
        assert_eq!(rig.noted(), vec!["A tower."]);
    }

    #[test]
    fn a_status_read_before_the_words_were_added_does_not_count_as_rest() {
        let waiting = Waiting::default();
        let before = Instant::now();
        waiting.hold(earlier("p1"));
        waiting.release_after_rest(Standing::Idle, before, &[]);
        waiting.release_after_rest(Standing::Idle, before + RESTED, &[]);
        assert!(waiting.holding());
    }

    #[test]
    fn words_added_again_hold_the_answer_for_three_seconds_of_their_own() {
        for rested in [2, 3] {
            let waiting = Waiting::default();
            waiting.hold(earlier("p1"));
            let start = Instant::now();
            let after = |seconds| start + Duration::from_secs(seconds);
            waiting.release_after_rest(Standing::Idle, start, &[]);
            waiting.release_after_rest(Standing::Idle, after(rested), &[]);
            waiting.hold(earlier("p1"));
            waiting.release_after_rest(Standing::Idle, after(4), &[]);
            assert!(waiting.holding(), "{rested}");
        }
    }

    #[test]
    fn a_held_answer_stays_when_the_person_talks_over_another() {
        let rig = Rig::start(Standing::Working);
        rig.waiting.hold(earlier("p1"));
        rig.say("p1", true, "[vy] [aloud] A tower.");
        rig.say("p2", true, "[vy] [aloud] A tide.");
        let until = Instant::now() + Duration::from_secs(3);
        while !rig.waiting.any() && Instant::now() < until {
            thread::sleep(Duration::from_millis(10));
        }
        let labels = |replies: Vec<Reply>| -> Vec<String> {
            replies.into_iter().map(|reply| reply.label).collect()
        };
        assert_eq!(labels(rig.waiting.take_talked_over()), vec!["A tide."]);
        assert_eq!(labels(rig.waiting.all()), vec!["A tower."]);
    }

    #[test]
    fn a_permission_a_spoken_turn_needs_before_it_writes_is_said_aloud() {
        let rig = Rig::start(Standing::Blocked);
        rig.replies.prompt_arrived("p1");
        rig.replies.spoken_arrived("p1");
        let heard = heard_next(&rig.waiting, Duration::from_secs(3));
        assert_eq!(heard.as_deref(), Some(Phrase::NeedsYou.key()));
    }

    #[test]
    fn a_failed_spoken_turn_queues_the_failure_clip() {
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
        let queued = rig.queued(1);
        let lengths: Vec<Vec<usize>> = queued.into_iter().map(lengths).collect();
        assert_eq!(
            lengths,
            vec![vec!["Working.".len()], vec![clip_length(Phrase::Failed)]]
        );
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
        thread::sleep(Duration::from_millis(500));
        let queued = rig.queued(1);
        let lengths: Vec<Vec<usize>> = queued.into_iter().map(lengths).collect();
        assert_eq!(lengths, vec![vec![clip_length(Phrase::NeedsYou)]]);
    }

    #[test]
    fn a_complete_message_is_queued_even_when_core_cannot_say_how_voyager_stands() {
        let rig = Rig::start(crate::voyager_adapter::standing_of(true, None));
        assert_eq!(
            crate::voyager_adapter::standing_of(true, None),
            Standing::Unknown
        );
        rig.say("p1", true, "Done.");
        assert_eq!(rig.queued(1).len(), 1);
    }

    #[test]
    fn a_turn_that_carries_on_after_its_stop_queues_only_its_new_message() {
        let rig = Rig::start(Standing::Idle);
        rig.say("p1", true, "Part one.");
        let first = rig.queued(1);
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
        thread::sleep(Duration::from_millis(400));
        assert_eq!(first.len() + rig.queued(1).len(), 2);
    }

    serves!(
        Principle::VoiceIsThePersons,
        one_answer_to_a_whole_request_is_heard_and_the_answer_it_replaces_goes_to_the_chat,
        a_whole_answer_written_in_the_turn_of_the_first_words_is_heard,
        an_answer_that_nothing_replaces_is_heard_once_voyager_rests
    );
}

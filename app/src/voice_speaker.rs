use crate::{
    replies::Replies,
    speech::{CUT_AT_LIMIT, Kept, Phrase, Speaking},
    voice_adapter::{Event, Seam},
    voice_parts::{Rendered, Reply, Trace, Waiting},
    voice_reply::{Line, Watcher},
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
            if !watcher.waiting_on_voyager(&turns) {
                continue;
            }
            let lines = watcher.lines(&turns, || {
                if asked.elapsed() >= STANDING_EVERY {
                    asked = Instant::now();
                    Some(parts.voyager.standing())
                } else {
                    None
                }
            });
            for line in lines {
                say(&parts, &line);
            }
        }
    });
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

pub(crate) fn unspoken(seam: &Seam, trace: &Trace, text: &str) {
    trace.mark("reply-unspoken");
    seam.report(Event::Chat(text.to_owned()));
}

fn say(parts: &Parts, line: &Line) {
    let (turn, text) = match line {
        Line::Reply { turn, text } => (Some(turn), Some(text)),
        Line::Said(_) => (None, None),
    };
    if !parts.seam.is_on() || turn.is_some_and(|turn| parts.waiting.is_closed(turn)) {
        if let Some(text) = text {
            unspoken(&parts.seam, &parts.trace, text.as_str());
        }
        return;
    }
    if text.is_some_and(|text| text.cut_at_limit()) {
        eprintln!("{CUT_AT_LIMIT}");
    }
    let first = match clip_of(parts, line) {
        Ok(first) => first,
        Err(reason) => {
            eprintln!("The reply could not be spoken: {reason}");
            if let Some(text) = text {
                unspoken(&parts.seam, &parts.trace, text.as_str());
            }
            return;
        }
    };
    let label = match text {
        Some(text) => text.as_str().to_owned(),
        None => first.1.clone(),
    };
    let refused = parts.waiting.push(Reply {
        turn: turn.cloned(),
        text: text.cloned(),
        label,
        first,
        rest: rest_of(parts, line),
    });
    if let Some(text) = refused {
        unspoken(&parts.seam, &parts.trace, text.as_str());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        speech::{Clip, Fault, Phrase, Piece, SpokenText, Standing},
        voice_adapter::{Phase, Shared},
    };
    use std::{
        path::PathBuf,
        sync::{
            Mutex,
            atomic::{AtomicUsize, Ordering},
        },
    };
    use voyager_contract::reply::ReplyEvent;

    static TRACES: AtomicUsize = AtomicUsize::new(0);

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
                voyager: Arc::new(Here(standing)),
                replies: replies.clone(),
                trace: Trace::to_file(trace.clone()),
                waiting: waiting.clone(),
                seam,
            });
            Self {
                replies,
                waiting,
                shared,
                noted,
                trace,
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
            reply.text.as_ref().map(SpokenText::as_str),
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
}

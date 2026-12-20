use crate::{
    audio_io::{Capture, Playing, SpeechDetector},
    silero::Silero,
    speech::{Clip, Phrase, Refusal, SpokenText},
};
use std::{
    collections::{HashSet, VecDeque},
    fs::OpenOptions,
    io::{self, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU8, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

pub type Vocabulary = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

pub const TRACE_VARIABLE: &str = "VOYAGER_VOICE_TRACE";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SendFailure {
    Refused(Refusal),
    Uncertain,
}

impl SendFailure {
    pub fn phrase(self) -> Phrase {
        match self {
            Self::Refused(refusal) => refusal.phrase(),
            Self::Uncertain => Phrase::Unconfirmed,
        }
    }

    pub fn reason(self) -> String {
        match self {
            Self::Refused(refusal) => format!("Not sent. {}", refusal.phrase().words()),
            Self::Uncertain => Phrase::Unconfirmed.words().to_owned(),
        }
    }
}

pub trait Frames {
    fn frame(&mut self) -> io::Result<Vec<i16>>;
}

pub type Finish = Box<dyn FnOnce(&dyn Fn() -> bool) + Send>;
pub type Clips = Box<dyn Iterator<Item = Clip> + Send>;
pub(crate) type Rendered = Result<(Clip, String), String>;

pub(crate) const RATE_CHANGED: &str = "The voice engine changed its sample rate within a reply";

pub(crate) struct Reply {
    pub turn: Option<String>,
    pub text: Option<SpokenText>,
    pub label: String,
    pub first: (Clip, String),
    pub rest: Receiver<Rendered>,
}

#[derive(Default)]
struct Queue {
    replies: VecDeque<Reply>,
    started: bool,
    closed: HashSet<String>,
}

#[derive(Default)]
pub(crate) struct Waiting(Mutex<Queue>);

impl Waiting {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn push(&self, reply: Reply) -> Option<SpokenText> {
        let mut queue = self.queue();
        if reply
            .turn
            .as_ref()
            .is_some_and(|turn| queue.closed.contains(turn))
        {
            return reply.text;
        }
        queue.replies.push_back(reply);
        None
    }

    pub fn next(&self) -> Option<Reply> {
        let mut queue = self.queue();
        let reply = queue.replies.pop_front()?;
        queue.started |= reply.text.is_some();
        Some(reply)
    }

    pub fn joins(&self, running: bool) -> bool {
        let queue = self.queue();
        !queue.started && (running || !queue.replies.is_empty())
    }

    pub fn sent(&self, closing: Option<HashSet<String>>) -> Vec<Reply> {
        let mut queue = self.queue();
        queue.started = false;
        match closing {
            Some(closing) => {
                let (joined, kept): (Vec<Reply>, Vec<Reply>) =
                    queue.replies.drain(..).partition(|reply| {
                        reply
                            .turn
                            .as_ref()
                            .is_some_and(|turn| closing.contains(turn))
                    });
                queue.replies = kept.into();
                queue.closed = closing;
                joined
            }
            None => Vec::new(),
        }
    }

    pub fn is_closed(&self, turn: &str) -> bool {
        self.queue().closed.contains(turn)
    }

    #[cfg(test)]
    pub fn queued(&self) -> usize {
        self.queue().replies.len()
    }

    pub fn any(&self) -> bool {
        !self.queue().replies.is_empty()
    }

    pub fn all(&self) -> Vec<Reply> {
        self.queue().replies.drain(..).collect()
    }
}

pub trait Speaker: Send {
    fn play(self: Box<Self>, clips: Clips) -> Finish;
}

pub trait Audio: Send + Sync {
    fn microphone(&self) -> io::Result<Box<dyn Frames>>;
    fn speaker(&self, rate: u32) -> io::Result<Box<dyn Speaker>>;
    fn detector(&self) -> Box<dyn SpeechDetector>;
    fn headphones(&self) -> bool {
        false
    }
}

pub struct Headphones {
    ask: Option<mpsc::Sender<()>>,
    answer: Arc<AtomicU8>,
}

const UNKNOWN: u8 = 0;
const SPEAKERS: u8 = 1;
const HEADPHONES: u8 = 2;

impl Headphones {
    pub fn probe(audio: Arc<dyn Audio>) -> Self {
        let (ask, asked) = mpsc::channel::<()>();
        let answer = Arc::new(AtomicU8::new(UNKNOWN));
        let written = answer.clone();
        thread::spawn(move || {
            while asked.recv().is_ok() {
                while asked.try_recv().is_ok() {}
                let found = if audio.headphones() {
                    HEADPHONES
                } else {
                    SPEAKERS
                };
                written.store(found, Ordering::SeqCst);
            }
        });
        Self {
            ask: Some(ask),
            answer,
        }
    }

    pub fn fixed(headphones: bool) -> Self {
        let found = if headphones { HEADPHONES } else { SPEAKERS };
        Self {
            ask: None,
            answer: Arc::new(AtomicU8::new(found)),
        }
    }

    pub fn ask(&self) {
        if let Some(ask) = &self.ask {
            let _ = ask.send(());
        }
    }

    pub fn latest(&self) -> bool {
        self.answer.load(Ordering::SeqCst) == HEADPHONES
    }
}

pub struct System;

impl Frames for Capture {
    fn frame(&mut self) -> io::Result<Vec<i16>> {
        Capture::frame(self)
    }
}

impl Audio for System {
    fn microphone(&self) -> io::Result<Box<dyn Frames>> {
        Capture::open().map(|capture| Box::new(capture) as Box<dyn Frames>)
    }

    fn speaker(&self, rate: u32) -> io::Result<Box<dyn Speaker>> {
        Playing::open(rate).map(|playing| Box::new(playing) as Box<dyn Speaker>)
    }

    fn detector(&self) -> Box<dyn SpeechDetector> {
        Box::new(Silero::new())
    }

    fn headphones(&self) -> bool {
        crate::audio_io::headphones_in_use()
    }
}

impl Speaker for Playing {
    fn play(mut self: Box<Self>, clips: Clips) -> Finish {
        Playing::play(&mut self, clips.map(|clip| clip.pcm));
        Box::new(move |cut| {
            let _ = self.finish(cut);
        })
    }
}

struct Sink {
    path: PathBuf,
    lock: Mutex<()>,
}

#[derive(Clone)]
pub struct Trace(Option<Arc<Sink>>);

impl Trace {
    pub fn from_environment() -> Self {
        Self(std::env::var_os(TRACE_VARIABLE).map(|path| Self::sink(PathBuf::from(path))))
    }

    pub fn off() -> Self {
        Self(None)
    }

    #[cfg(test)]
    pub(crate) fn to_file(path: PathBuf) -> Self {
        Self(Some(Self::sink(path)))
    }

    fn sink(path: PathBuf) -> Arc<Sink> {
        Arc::new(Sink {
            path,
            lock: Mutex::new(()),
        })
    }

    pub fn mark(&self, event: &str) {
        self.record(event, None);
    }

    pub fn mark_words(&self, event: &str, words: &str) {
        self.record(event, Some(words));
    }

    fn record(&self, event: &str, words: Option<&str>) {
        let Some(sink) = &self.0 else {
            return;
        };
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis())
            .unwrap_or(0);
        let line = match words {
            Some(words) => serde_json::json!({"event": event, "atMs": at, "words": words}),
            None => serde_json::json!({"event": event, "atMs": at}),
        };
        let line = format!("{line}\n");
        let _held = sink.lock.lock().unwrap_or_else(PoisonError::into_inner);
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&sink.path)
        {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_from_many_threads_each_land_as_one_whole_line() {
        let path =
            std::env::temp_dir().join(format!("voyager-trace-lines-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let trace = Trace(Some(Trace::sink(path.clone())));
        let writers: Vec<_> = (0..8)
            .map(|writer| {
                let trace = trace.clone();
                thread::spawn(move || {
                    for index in 0..200 {
                        trace.mark_words(
                            "piece-rendered",
                            &format!("Writer {writer}, piece {index}: \"quoted\" words."),
                        );
                        trace.mark("listening");
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 8 * 200 * 2);
        for line in lines {
            let parsed: serde_json::Value = serde_json::from_str(line).unwrap();
            assert!(parsed["event"].is_string(), "{line}");
        }
    }

    fn waiting(turn: Option<&str>, text: Option<&str>) -> Reply {
        let (_, rest) = mpsc::channel();
        Reply {
            turn: turn.map(str::to_owned),
            text: text.and_then(SpokenText::from_reply),
            label: String::new(),
            first: (
                Clip {
                    rate: 24_000,
                    pcm: Vec::new(),
                },
                String::new(),
            ),
            rest,
        }
    }

    fn closing(turns: &[&str]) -> Option<HashSet<String>> {
        Some(turns.iter().map(|turn| (*turn).to_owned()).collect())
    }

    #[test]
    fn words_before_any_answer_plays_join_and_take_the_waiting_answers() {
        let queue = Waiting::default();
        assert!(!queue.joins(false));
        assert!(queue.joins(true));
        assert!(queue.push(waiting(Some("a"), Some("Done."))).is_none());
        assert!(queue.joins(false));
        let joined = queue.sent(closing(&["a"]));
        assert_eq!(joined.len(), 1);
        assert!(!queue.any());
        assert!(queue.is_closed("a"));
        assert!(queue.push(waiting(Some("a"), Some("Late."))).is_some());
        assert!(queue.push(waiting(Some("b"), Some("Next."))).is_none());
    }

    #[test]
    fn an_answer_whose_turn_began_during_the_send_is_kept_to_be_spoken() {
        let queue = Waiting::default();
        assert!(queue.push(waiting(Some("a"), Some("Done."))).is_none());
        assert!(queue.push(waiting(Some("b"), Some("Joined."))).is_none());
        let joined = queue.sent(closing(&["a"]));
        assert_eq!(joined.len(), 1);
        assert!(!queue.is_closed("b"));
        assert_eq!(
            queue
                .next()
                .and_then(|reply| reply.text)
                .map(|text| text.as_str().to_owned()),
            Some("Joined.".to_owned())
        );
    }

    #[test]
    fn once_an_answer_starts_playing_the_next_words_join_nothing_until_the_next_send() {
        let queue = Waiting::default();
        assert!(queue.push(waiting(Some("a"), Some("Done."))).is_none());
        assert!(queue.push(waiting(Some("a"), Some("More."))).is_none());
        assert!(queue.next().is_some());
        assert!(!queue.joins(true));
        assert!(queue.sent(None).is_empty());
        assert!(queue.any());
        assert!(queue.joins(false));
    }

    #[test]
    fn a_said_line_is_not_an_answer_starting() {
        let queue = Waiting::default();
        assert!(queue.push(waiting(None, None)).is_none());
        assert!(queue.next().is_some());
        assert!(queue.joins(true));
    }
}

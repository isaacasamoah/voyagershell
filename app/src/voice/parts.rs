use crate::{
    replies::Turn,
    spoken::Kind,
    voice::audio_io::{Capture, Playing, SpeechDetector},
    voice::reply::Line,
    voice::silero::Silero,
    voice::speech::{Clip, Phrase, Standing},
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
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub type Vocabulary = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

pub use crate::voyager_adapter::SendFailure;

pub const TRACE_VARIABLE: &str = "VOYAGER_VOICE_TRACE";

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
    pub line: Line,
    pub label: String,
    pub first: (Clip, String),
    pub rest: Receiver<Rendered>,
}

pub(crate) const RESTED: Duration = Duration::from_secs(3);

#[derive(Default)]
struct Queue {
    replies: VecDeque<Reply>,
    held: HashSet<String>,
    held_at: Option<Instant>,
    resting_since: Option<Instant>,
    rendering: bool,
}

impl Queue {
    fn holds(&self, reply: &Reply) -> bool {
        matches!(&reply.line, Line::Reply { turn, .. } if self.held.contains(turn))
    }

    fn later_spoken_turn_ended(&self, turns: &[Turn]) -> bool {
        turns.iter().any(|turn| {
            turn.kind == Kind::Spoken && turn.ending.is_some() && !self.held.contains(&turn.id)
        })
    }

    fn take(&mut self, which: impl Fn(&Self, &Reply) -> bool) -> Vec<Reply> {
        let (taken, kept): (Vec<Reply>, Vec<Reply>) = std::mem::take(&mut self.replies)
            .into_iter()
            .partition(|reply| which(self, reply));
        self.replies = kept.into();
        taken
    }
}

#[derive(Default)]
pub(crate) struct Waiting(Mutex<Queue>);

impl Waiting {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_rendering(&self, line: Option<&Line>) {
        self.queue().rendering = matches!(line, Some(Line::Reply { .. }));
    }

    pub fn push(&self, reply: Reply) {
        let mut queue = self.queue();
        queue.rendering = false;
        queue.replies.push_back(reply);
    }

    pub fn next(&self) -> Option<Reply> {
        let mut queue = self.queue();
        let ready = queue.replies.iter().position(|reply| !queue.holds(reply))?;
        queue.replies.remove(ready)
    }

    pub fn any(&self) -> bool {
        let queue = self.queue();
        queue.replies.iter().any(|reply| !queue.holds(reply))
    }

    pub fn all(&self) -> Vec<Reply> {
        self.queue().replies.drain(..).collect()
    }

    pub fn has_answer(&self) -> bool {
        let queue = self.queue();
        let answers = |reply: &Reply| matches!(reply.line, Line::Reply { .. });
        queue.rendering || queue.replies.iter().any(answers)
    }

    pub fn take_talked_over(&self) -> Vec<Reply> {
        self.queue().take(|queue, reply| {
            !queue.holds(reply) && !matches!(reply.line, Line::ReadAloud { .. })
        })
    }

    pub fn hold(&self, turns: HashSet<String>) -> HashSet<String> {
        let mut queue = self.queue();
        let newly = &turns - &queue.held;
        queue.held.extend(turns);
        queue.held_at = Some(Instant::now());
        queue.resting_since = None;
        newly
    }

    pub fn let_go(&self, turns: &HashSet<String>) {
        self.queue().held.retain(|turn| !turns.contains(turn));
    }

    pub fn release_after_rest(&self, standing: Standing, asked: Instant, turns: &[Turn]) {
        let mut queue = self.queue();
        if queue.held_at.is_some_and(|held_at| asked < held_at) {
            return;
        }
        let busy = matches!(standing, Standing::Working | Standing::Blocked);
        if busy && !queue.later_spoken_turn_ended(turns) {
            queue.resting_since = None;
            return;
        }
        let since = *queue.resting_since.get_or_insert(asked);
        if asked.duration_since(since) >= RESTED {
            queue.held.clear();
        }
    }

    pub fn holding(&self) -> bool {
        !self.queue().held.is_empty()
    }

    pub fn take_joined(&self) -> Vec<Reply> {
        let mut queue = self.queue();
        let taken = queue.take(Queue::holds);
        queue.held.clear();
        taken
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
        crate::voice::audio_io::headphones_in_use()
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
}

use crate::{
    audio_io::{Capture, Playing, SpeechDetector},
    silero::Silero,
    speech::{Clip, Phrase, SpokenText, Standing},
};
use std::{
    fs::OpenOptions,
    io::{self, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, TryLockError,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const TRACE_VARIABLE: &str = "VOYAGER_VOICE_TRACE";
const FLOOR_LOOK: Duration = Duration::from_millis(10);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SendFailure {
    pub reason: String,
    pub refused: bool,
    pub phrase: Phrase,
}

pub trait Voyager: Send + Sync {
    fn standing(&self) -> Standing;
    fn say(&self, text: &str) -> Result<(), SendFailure>;
    fn interrupt(&self) -> Option<String> {
        None
    }
    fn note(&self, _line: &str) {}
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Phase {
    Starting,
    Ready,
    Connecting,
    Listening,
    NoMicrophone,
    Hearing,
    Acknowledging,
    Speaking,
    SpeakingOpen,
    Unavailable(String),
    Stopped,
}

pub trait Frames {
    fn frame(&mut self) -> io::Result<Vec<i16>>;
}

pub type Finish = Box<dyn FnOnce(&dyn Fn() -> bool) + Send>;
pub type Clips = Box<dyn Iterator<Item = Clip> + Send>;
pub(crate) type Rendered = Result<(Clip, String), String>;

pub(crate) const RATE_CHANGED: &str = "The voice engine changed its sample rate within a reply";

pub(crate) struct Reply {
    pub turn: String,
    pub text: SpokenText,
    pub first: Clip,
    pub rest: Receiver<Rendered>,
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

#[derive(Default)]
pub struct Floor {
    lock: Mutex<()>,
    pub(crate) wanted: AtomicBool,
    offered: Mutex<Option<Reply>>,
}

impl Floor {
    pub fn take(&self) -> MutexGuard<'_, ()> {
        self.wanted.store(true, Ordering::SeqCst);
        let guard = self
            .lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.wanted.store(false, Ordering::SeqCst);
        guard
    }

    pub fn hold(&self) -> MutexGuard<'_, ()> {
        while self.wanted.load(Ordering::SeqCst) {
            thread::sleep(FLOOR_LOOK);
        }
        self.lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn is_wanted(&self) -> bool {
        self.wanted.load(Ordering::SeqCst) || self.offered().is_some()
    }

    fn offered(&self) -> MutexGuard<'_, Option<Reply>> {
        self.offered.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn offer(&self, reply: Reply) -> Option<(MutexGuard<'_, ()>, Reply)> {
        *self.offered() = Some(reply);
        loop {
            if self.offered().is_none() {
                return None;
            }
            let floor = match self.lock.try_lock() {
                Ok(floor) => floor,
                Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
                Err(TryLockError::WouldBlock) => {
                    thread::sleep(FLOOR_LOOK);
                    continue;
                }
            };
            return self.offered().take().map(|reply| (floor, reply));
        }
    }

    pub(crate) fn offered_turn(&self) -> Option<String> {
        self.offered().as_ref().map(|reply| reply.turn.clone())
    }

    pub(crate) fn accept(&self) -> Option<Reply> {
        self.offered().take()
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
}

use crate::speech::Clip;
use crate::voice_parts::{RATE_CHANGED, Rendered, Reply, Speaker, Trace};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const BACKCHANNELS: [&str; 11] = [
    "yeah", "mm-hm", "mm-hmm", "mhm", "hmm", "uh-huh", "okay", "ok", "right", "sure", "got it",
];
const STOPS: [&str; 6] = ["stop", "wait", "hang on", "hold on", "never mind", "shush"];
const CANCELS: [&str; 6] = ["stop", "never mind", "cancel", "forget it", "shush", "sush"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Interjection {
    Backchannel,
    Stop,
    Steer,
}

fn letters(words: &str) -> String {
    words
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn whole(heard: &str, table: &[&str]) -> bool {
    let heard = letters(heard);
    table.iter().any(|entry| letters(entry) == heard)
}

pub fn interjection(heard: &str) -> Interjection {
    if whole(heard, &BACKCHANNELS) {
        Interjection::Backchannel
    } else if whole(heard, &STOPS) {
        Interjection::Stop
    } else {
        Interjection::Steer
    }
}

pub fn cancels(heard: &str) -> bool {
    whole(heard, &CANCELS)
}

pub(crate) struct Held {
    text: String,
    words: Vec<String>,
    clips: Vec<Clip>,
    rest: Receiver<Rendered>,
    pub failed: Option<String>,
}

impl Held {
    pub fn new(reply: Reply) -> Self {
        Self {
            text: reply.text.as_str().to_owned(),
            words: reply
                .text
                .pieces()
                .map(|piece| piece.as_str().to_owned())
                .collect(),
            clips: vec![reply.first],
            rest: reply.rest,
            failed: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn rate(&self) -> u32 {
        self.clips[0].rate
    }

    pub fn piece(&self, at: usize) -> &str {
        &self.words[at]
    }

    pub fn unheard(&self, at: usize) -> usize {
        self.words.len().saturating_sub(at + 1)
    }

    fn gather(&mut self) {
        while self.failed.is_none() && self.clips.len() < self.words.len() {
            match self.rest.try_recv() {
                Ok(Ok((clip, _))) if clip.rate == self.rate() => self.clips.push(clip),
                Ok(Ok(_)) => self.failed = Some(RATE_CHANGED.to_owned()),
                Ok(Err(reason)) => self.failed = Some(reason),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.words.truncate(self.clips.len()),
            }
        }
    }

    fn renders_no_more(&self) -> bool {
        self.failed.is_some() || self.clips.len() == self.words.len()
    }
}

fn length(clip: &Clip) -> Duration {
    Duration::from_secs_f64(clip.pcm.len() as f64 / 2.0 / f64::from(clip.rate.max(1)))
}

pub(crate) struct Sounding {
    cut: Arc<AtomicBool>,
    ended: JoinHandle<()>,
}

impl Sounding {
    pub fn start(speaker: Box<dyn Speaker>, clip: Clip) -> Self {
        let finish = speaker.play(Box::new(std::iter::once(clip)));
        let cut = Arc::new(AtomicBool::new(false));
        let asked = cut.clone();
        let ended = thread::spawn(move || finish(&|| asked.load(Ordering::SeqCst)));
        Self { cut, ended }
    }

    pub fn ended(&self) -> bool {
        self.ended.is_finished()
    }

    pub fn stop(self) {
        self.cut.store(true, Ordering::SeqCst);
        let _ = self.ended.join();
    }

    pub fn wait(self) {
        let _ = self.ended.join();
    }
}

pub(crate) struct Playing {
    from: usize,
    starts: Vec<Instant>,
    until: Instant,
    feed: Option<Sender<Clip>>,
    cut: Arc<AtomicBool>,
    ended: JoinHandle<()>,
}

impl Playing {
    pub fn start(speaker: Box<dyn Speaker>, from: usize) -> Self {
        let (feed, clips) = mpsc::channel();
        let finish = speaker.play(Box::new(clips.into_iter()));
        let cut = Arc::new(AtomicBool::new(false));
        let asked = cut.clone();
        let ended = thread::spawn(move || finish(&|| asked.load(Ordering::SeqCst)));
        Self {
            from,
            starts: Vec::new(),
            until: Instant::now(),
            feed: Some(feed),
            cut,
            ended,
        }
    }

    pub fn feed(&mut self, held: &mut Held, trace: &Trace) {
        held.gather();
        let Some(feed) = &self.feed else {
            return;
        };
        while let Some(clip) = held.clips.get(self.from + self.starts.len()) {
            trace.mark_words("piece-started", held.piece(self.from + self.starts.len()));
            let start = self.until.max(Instant::now());
            self.until = start + length(clip);
            self.starts.push(start);
            let _ = feed.send(clip.clone());
        }
        if held.renders_no_more() {
            self.feed = None;
        }
    }

    pub fn ended(&self) -> bool {
        self.ended.is_finished()
    }

    pub fn cut(self) -> usize {
        let now = Instant::now();
        self.cut.store(true, Ordering::SeqCst);
        drop(self.feed);
        let _ = self.ended.join();
        let sounding = self.starts.iter().rposition(|start| *start <= now);
        self.from + sounding.unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmm_is_a_backchannel_so_a_reply_it_cuts_carries_on() {
        assert_eq!(interjection("Hmm."), Interjection::Backchannel);
        assert_eq!(interjection("hmm"), Interjection::Backchannel);
    }

    #[test]
    fn sush_is_a_cancel_word_and_not_a_talk_over_stop() {
        assert!(cancels("Sush."));
        assert!(cancels("Shush."));
        assert_eq!(interjection("Sush."), Interjection::Steer);
    }

    #[test]
    fn a_backchannel_or_a_stop_is_the_whole_utterance_whatever_its_case_and_punctuation() {
        for heard in [
            "yeah", "Yeah.", " Mm-hm. ", "mm hm", "Mm-hmm.", "Mhm.", "Uh-huh!", "Okay", "OK.",
            "right?", "Sure.", "Got it.",
        ] {
            assert_eq!(interjection(heard), Interjection::Backchannel, "{heard}");
        }
        for heard in [
            "Stop.",
            "wait",
            "Hang on!",
            "hold on",
            "Never mind.",
            "Shush",
        ] {
            assert_eq!(interjection(heard), Interjection::Stop, "{heard}");
        }
    }

    #[test]
    fn a_sentence_that_holds_a_listed_word_steers() {
        for heard in [
            "yeah but wait, open the logs",
            "Yeah, yeah.",
            "Stop the build.",
            "wait for the tests",
            "okay now open the roadmap",
            "OK, open the logs",
            "mhm, and the tests",
            "right click it",
        ] {
            assert_eq!(interjection(heard), Interjection::Steer, "{heard}");
        }
    }
}

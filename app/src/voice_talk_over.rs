use crate::speech::Clip;
use crate::voice_parts::{Clips, RATE_CHANGED, Reply, Speaker, Trace};
use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

type Failure = Arc<Mutex<Option<String>>>;

pub(crate) struct Sounding {
    cut: Arc<AtomicBool>,
    ended: JoinHandle<()>,
    failure: Failure,
    reply: bool,
}

impl Sounding {
    pub fn start(speaker: Box<dyn Speaker>, clip: Clip) -> Self {
        Self::play(
            speaker,
            Box::new(std::iter::once(clip)),
            Failure::default(),
            false,
        )
    }

    pub fn reply(speaker: Box<dyn Speaker>, reply: Reply, trace: &Trace) -> Self {
        let failure = Failure::default();
        let reported = failure.clone();
        let marking = trace.clone();
        let spoken = reply.text.is_some();
        let (first, words) = reply.first;
        let rate = first.rate;
        if spoken {
            trace.mark_words("piece-started", &words);
        }
        let rest = reply.rest.into_iter().map_while(move |rendered| {
            let reason = match rendered {
                Ok((clip, words)) if clip.rate == rate => {
                    if spoken {
                        marking.mark_words("piece-started", &words);
                    }
                    return Some(clip);
                }
                Ok(_) => RATE_CHANGED.to_owned(),
                Err(reason) => reason,
            };
            *reported.lock().unwrap_or_else(PoisonError::into_inner) = Some(reason);
            None
        });
        Self::play(
            speaker,
            Box::new(std::iter::once(first).chain(rest)),
            failure,
            true,
        )
    }

    fn play(speaker: Box<dyn Speaker>, clips: Clips, failure: Failure, reply: bool) -> Self {
        let finish = speaker.play(clips);
        let cut = Arc::new(AtomicBool::new(false));
        let asked = cut.clone();
        let ended = thread::spawn(move || finish(&|| asked.load(Ordering::SeqCst)));
        Self {
            cut,
            ended,
            failure,
            reply,
        }
    }

    pub fn is_reply(&self) -> bool {
        self.reply
    }

    pub fn ended(&self) -> bool {
        self.ended.is_finished()
    }

    pub fn failure(&self) -> Option<String> {
        self.failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    pub fn stop(self) {
        self.cut.store(true, Ordering::SeqCst);
        let _ = self.ended.join();
    }

    pub fn wait(self) {
        let _ = self.ended.join();
    }
}

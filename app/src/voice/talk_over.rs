use crate::voice::parts::{Clips, RATE_CHANGED, Rendered, Reply, Speaker, Trace};
use crate::voice::speech::Clip;
use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const PIECE_LOOK: Duration = Duration::from_millis(20);

type Failure = Arc<Mutex<Option<String>>>;

pub(crate) struct Sounding {
    cut: Arc<AtomicBool>,
    ended: JoinHandle<()>,
    failure: Failure,
    reply: bool,
}

fn until_cut(rest: Receiver<Rendered>, cut: Arc<AtomicBool>) -> impl Iterator<Item = Rendered> {
    std::iter::from_fn(move || {
        while !cut.load(Ordering::SeqCst) {
            match rest.recv_timeout(PIECE_LOOK) {
                Ok(rendered) => return Some(rendered),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
        None
    })
}

impl Sounding {
    pub fn start(speaker: Box<dyn Speaker>, clip: Clip) -> Self {
        let cut = Arc::new(AtomicBool::new(false));
        let clips = Box::new(std::iter::once(clip));
        Self::play(speaker, clips, cut, Failure::default(), false)
    }

    pub fn reply(speaker: Box<dyn Speaker>, reply: Reply, trace: &Trace) -> Self {
        let cut = Arc::new(AtomicBool::new(false));
        let failure = Failure::default();
        let reported = failure.clone();
        let marking = trace.clone();
        let spoken = reply.line.text().is_some();
        let (first, words) = reply.first;
        let rate = first.rate;
        if spoken {
            trace.mark_words("piece-started", &words);
        }
        let rest = until_cut(reply.rest, cut.clone()).map_while(move |rendered| {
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
        let clips = Box::new(std::iter::once(first).chain(rest));
        Self::play(speaker, clips, cut, failure, true)
    }

    fn play(
        speaker: Box<dyn Speaker>,
        clips: Clips,
        cut: Arc<AtomicBool>,
        failure: Failure,
        reply: bool,
    ) -> Self {
        let finish = speaker.play(clips);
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

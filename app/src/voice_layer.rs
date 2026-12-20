use crate::{
    audio_io::{Gate, Heard as GateHeard},
    client::Client,
    omni::{self, Clips, Settings},
    replies::Replies,
    speech::{
        Acknowledgement, Clip, Fault, Hearing, Kept, Phrase, Refusal, Speaking, Standing,
        acknowledge, heard_nothing,
    },
    spoken,
    voice_adapter::{Adapter, Event, Phase, Seam, Wanted},
    voice_parts::{Audio, Finish, Frames, Headphones, Reply, SendFailure, Speaker, Trace, Waiting},
    voice_pieces::{Ear, Hearer, Tries},
    voice_settings::TalkOver,
    voice_speaker,
    voice_talk_over::Sounding,
    voyager_adapter::Voyager,
};
use std::{
    collections::{HashSet, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

pub use crate::voice_parts::Vocabulary;

const READY_POLL: Duration = Duration::from_millis(100);
const MICROPHONE_RETRY: Duration = Duration::from_secs(3);
const REPLY_WAIT_FRAMES: usize = 150;
const PLAY_OUT_LOOK: Duration = Duration::from_millis(20);
const FRAME_TIME: Duration = Duration::from_millis(20);
const PROMPT_QUIT_HEARING: Duration = Duration::from_secs(5);

struct Exchange<'a> {
    hearing: Arc<dyn Hearing>,
    clips: &'a Kept,
    audio: &'a dyn Audio,
    voyager: &'a dyn Voyager,
    vocabulary: &'a Vocabulary,
    trace: &'a Trace,
    seam: &'a Seam,
    waiting: &'a Waiting,
    replies: &'a Replies,
    backlog: Mutex<VecDeque<Vec<i16>>>,
    talk_over: TalkOver,
    headphones: &'a Headphones,
}

enum Decided {
    Nothing,
    Missed(Fault),
    Voyager(String),
}

enum Listened {
    Off,
    Shutdown,
    StepAside,
    NoMicrophone(String),
    Turn(Turn),
    Handled,
}

struct Turn {
    standing: Standing,
    decided: Decided,
    speaker: Option<Box<dyn Speaker>>,
}

enum Acted {
    Listening(Option<Sounding>),
    Away,
}

impl Exchange<'_> {
    fn ear(&self) -> Ear {
        Ear {
            hearing: self.hearing.clone(),
            vocabulary: self.vocabulary.clone(),
            trace: self.trace.clone(),
        }
    }

    fn listen(&self) -> Listened {
        self.listen_with(&mut Hearer::start(self.ear()))
    }

    fn backlog(&self) -> MutexGuard<'_, VecDeque<Vec<i16>>> {
        self.backlog.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn listen_with(&self, hearer: &mut Hearer) -> Listened {
        self.seam.report(Event::Phase(Phase::Connecting));
        let mut microphone = match self.audio.microphone() {
            Ok(microphone) => microphone,
            Err(error) => return Listened::NoMicrophone(error.to_string()),
        };
        self.trace.mark("capture-open");
        if self.talk_over == TalkOver::Auto {
            self.headphones.ask();
        }
        let rate = self.clips.rate().unwrap_or(24_000);
        let mut speaker = self.audio.speaker(rate).ok();
        let mut gate = Gate::new(self.audio.detector());
        let mut waited = 0;
        let mut sounding: Option<Sounding> = None;
        loop {
            let wanted = self.seam.wanted();
            if wanted != Wanted::On {
                match sounding.take() {
                    Some(playing) if wanted == Wanted::Shutdown => playing.stop(),
                    Some(playing) if playing.is_reply() => {
                        drop(microphone);
                        self.play_out(playing);
                        return self.leave(&mut gate, hearer, speaker, Listened::Off);
                    }
                    _ => {}
                }
                let away = match wanted {
                    Wanted::Shutdown => Listened::Shutdown,
                    Wanted::On | Wanted::Off => Listened::Off,
                };
                return self.leave(&mut gate, hearer, speaker, away);
            }
            if let Some(ended) = sounding.take_if(|playing| playing.ended()) {
                self.ended(ended);
            }
            waited = if self.waiting.any() { waited + 1 } else { 0 };
            let waited_long = waited > REPLY_WAIT_FRAMES && !gate.speaking();
            let free = sounding.is_none() && self.backlog().is_empty();
            if waited > 0 && free && (gate.quiet() || waited_long) {
                if !self.microphone_stays_open() {
                    return Listened::StepAside;
                }
                sounding = self
                    .waiting
                    .next()
                    .and_then(|reply| self.start_reply(reply, Phase::SpeakingOpen));
                waited = 0;
                continue;
            }
            let kept = self.backlog().pop_front();
            let live = kept.is_none();
            let Ok(frame) = kept.map_or_else(|| microphone.frame(), Ok) else {
                if let Some(playing) = sounding.take() {
                    playing.wait();
                }
                let lost = Listened::NoMicrophone("The microphone stream ended".into());
                return self.leave(&mut gate, hearer, speaker, lost);
            };
            let echo = sounding.as_ref().is_some_and(|playing| !playing.ended());
            if live && echo && !self.microphone_stays_open() {
                continue;
            }
            let was_speaking = gate.speaking();
            match gate.push(frame) {
                Some(GateHeard::Settled) => {
                    self.trace.mark("listening");
                    self.seam.report(Event::Phase(Phase::Listening));
                }
                Some(GateHeard::Piece) => {
                    let speech = gate.holds_speech();
                    self.close(hearer, speech, gate.take_piece(), Tries::Twice);
                }
                Some(GateHeard::Ended) => {
                    let standing = self.voyager.standing();
                    let speech = gate.holds_speech();
                    self.close(hearer, speech, gate.take(), Tries::Twice);
                    self.trace.mark("utterance-ended");
                    self.seam.report(Event::Status(Phase::Hearing, None));
                    if self.talk_over == TalkOver::Auto {
                        self.headphones.ask();
                    }
                    let heard = Turn {
                        standing,
                        decided: self.hear(hearer, &mut microphone),
                        speaker: speaker.take(),
                    };
                    match self.act(heard, Some(&mut microphone)) {
                        Acted::Listening(playing) => sounding = playing,
                        Acted::Away => return Listened::Handled,
                    }
                }
                None => {}
            }
            if !was_speaking
                && gate.speaking()
                && let Some(playing) = sounding.take()
            {
                let reply = playing.is_reply();
                playing.stop();
                if reply {
                    self.trace.mark("speech-cut");
                    self.drop_waiting();
                } else {
                    self.trace.mark("acknowledgement-cut");
                }
                self.seam.report(Event::Phase(Phase::Listening));
            }
        }
    }

    fn close(&self, hearer: &mut Hearer, speech: bool, samples: Vec<i16>, tries: Tries) {
        if speech {
            hearer.close(samples, tries);
            self.trace.mark("piece-closed");
        }
    }

    fn leave(
        &self,
        gate: &mut Gate,
        hearer: &mut Hearer,
        speaker: Option<Box<dyn Speaker>>,
        otherwise: Listened,
    ) -> Listened {
        let quitting = self.seam.wanted() == Wanted::Shutdown;
        let tries = match quitting {
            true => Tries::Once,
            false => Tries::Twice,
        };
        let kept: Vec<Vec<i16>> = self.backlog().drain(..).collect();
        for frame in kept {
            let taken = match gate.push(frame) {
                Some(GateHeard::Piece) => Some(gate.take_piece()),
                Some(GateHeard::Ended) => Some(gate.take()),
                _ => None,
            };
            if let Some(samples) = taken {
                self.close(hearer, true, samples, tries);
            }
        }
        let speech = gate.holds_speech();
        self.close(hearer, speech, gate.take(), tries);
        let record = match quitting {
            true => hearer.record_by(Instant::now() + PROMPT_QUIT_HEARING),
            false => hearer.record(),
        };
        if record.is_empty() {
            return otherwise;
        }
        let decided = match record.unheard() {
            Some(_) if quitting => Decided::Voyager(record.text("")),
            _ => self.decide(record),
        };
        self.seam.report(Event::Status(Phase::Hearing, None));
        Listened::Turn(Turn {
            standing: self.voyager.standing(),
            decided,
            speaker,
        })
    }

    fn hear(&self, hearer: &mut Hearer, microphone: &mut Box<dyn Frames>) -> Decided {
        self.keep_hearing(microphone, || self.decide(hearer.record()))
    }

    fn keep_hearing<T: Send>(
        &self,
        microphone: &mut Box<dyn Frames>,
        work: impl FnOnce() -> T + Send,
    ) -> T {
        thread::scope(|scope| {
            let (done, finished) = mpsc::channel();
            let worker = scope.spawn(move || {
                let value = work();
                let _ = done.send(());
                value
            });
            let mut listening = true;
            let mut wait = FRAME_TIME;
            while finished.recv_timeout(wait) == Err(RecvTimeoutError::Timeout) {
                listening &= self.seam.wanted() == Wanted::On;
                let Some(frame) = listening.then(|| microphone.frame().ok()).flatten() else {
                    listening = false;
                    wait = FRAME_TIME;
                    continue;
                };
                wait = Duration::ZERO;
                self.backlog().push_back(frame);
            }
            worker
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        })
    }

    fn heard_backlog(&self) -> Option<Turn> {
        if self.backlog().is_empty() {
            return None;
        }
        let mut gate = Gate::new(self.audio.detector());
        let mut hearer = Hearer::start(self.ear());
        match self.leave(&mut gate, &mut hearer, None, Listened::Off) {
            Listened::Turn(turn) => Some(turn),
            _ => None,
        }
    }

    fn sound(&self, phrase: Phrase, speaker: Option<Box<dyn Speaker>>) -> Option<Sounding> {
        if !self.seam.is_on() {
            return None;
        }
        let clip = self.clips.get(phrase)?;
        let speaker = speaker.or_else(|| self.audio.speaker(clip.rate).ok())?;
        let sounding = Sounding::start(speaker, clip);
        self.trace
            .mark_words("acknowledgement-started", phrase.key());
        Some(sounding)
    }

    fn microphone_stays_open(&self) -> bool {
        self.talk_over
            .keeps_microphone_open(|| self.headphones.latest())
    }

    fn start_reply(&self, reply: Reply, phase: Phase) -> Option<Sounding> {
        let speaker = match self.audio.speaker(reply.first.0.rate) {
            Ok(speaker) => speaker,
            Err(error) => {
                let notice = format!("The speaker could not be opened: {error}");
                if let Some(text) = &reply.text {
                    self.seam.report(Event::Chat(text.as_str().to_owned()));
                }
                self.seam
                    .report(Event::Status(Phase::Listening, Some(notice)));
                return None;
            }
        };
        self.trace.mark_words("speech-started", &reply.label);
        self.trace.mark("speaker-opened");
        let text = reply.text.clone();
        let sounding = Sounding::reply(speaker, reply, self.trace);
        if let Some(text) = text {
            self.seam.report(Event::Chat(text.as_str().to_owned()));
        }
        self.seam.report(Event::Status(phase, None));
        Some(sounding)
    }

    fn listening_again(&self) {
        self.trace.mark("listening");
        self.seam.report(Event::Status(Phase::Listening, None));
    }

    fn ended(&self, sounding: Sounding) {
        if !sounding.is_reply() {
            self.listening_again();
            return;
        }
        self.trace.mark("speech-ended");
        self.seam
            .report(Event::Status(Phase::Listening, sounding.failure()));
    }

    fn play_out(&self, sounding: Sounding) -> Option<String> {
        self.seam.report(Event::Status(Phase::Speaking, None));
        while !sounding.ended() {
            if self.seam.wanted() == Wanted::Shutdown {
                sounding.stop();
                return None;
            }
            thread::sleep(PLAY_OUT_LOOK);
        }
        self.trace.mark("speech-ended");
        sounding.failure()
    }

    fn drop_waiting(&self) {
        for reply in self.waiting.all() {
            self.trace.mark("reply-dropped");
            if let Some(text) = reply.text {
                self.seam.report(Event::Chat(text.as_str().to_owned()));
            }
        }
    }

    fn spoken_turns(&self) -> HashSet<String> {
        self.replies
            .snapshot()
            .turns
            .into_iter()
            .filter(|turn| turn.kind == spoken::Kind::Spoken)
            .map(|turn| turn.id)
            .collect()
    }

    fn joined(&self, closing: Option<HashSet<String>>) {
        for reply in self.waiting.sent(closing) {
            self.trace.mark("reply-joined");
            if let Some(text) = reply.text {
                self.seam.report(Event::Chat(text.as_str().to_owned()));
            }
        }
    }

    fn unspoken_waiting(&self) {
        for reply in self.waiting.all() {
            if let Some(text) = reply.text {
                voice_speaker::unspoken(self.seam, self.trace, text.as_str());
            }
        }
    }

    fn speak_waiting(&self) {
        while self.seam.wanted() != Wanted::Shutdown
            && let Some(reply) = self.waiting.next()
        {
            if !self.seam.is_on() {
                if let Some(text) = reply.text {
                    voice_speaker::unspoken(self.seam, self.trace, text.as_str());
                }
                continue;
            }
            let Some(sounding) = self.start_reply(reply, Phase::Speaking) else {
                continue;
            };
            let notice = self.play_out(sounding);
            let after = match self.seam.is_on() {
                true => Phase::Connecting,
                false => Phase::Ready,
            };
            self.seam.report(Event::Status(after, notice));
        }
    }

    fn play(&self, phrase: Phrase, ready: Option<Box<dyn Speaker>>) -> Option<Finish> {
        self.play_clips(vec![self.clips.get(phrase)?], ready)
    }

    fn play_clips(&self, clips: Vec<Clip>, ready: Option<Box<dyn Speaker>>) -> Option<Finish> {
        if !self.seam.is_on() {
            return None;
        }
        let rate = clips.first()?.rate;
        let speaker = ready.or_else(|| self.audio.speaker(rate).ok())?;
        Some(speaker.play(Box::new(clips.into_iter())))
    }

    fn finish(&self, finish: Option<Finish>) {
        if let Some(done) = finish {
            done(&|| self.seam.wanted() == Wanted::Shutdown);
        }
    }

    fn say_once(&self, phrase: Phrase) {
        let finish = self.play(phrase, None);
        self.trace.mark_words("notice-started", phrase.key());
        self.finish(finish);
    }

    fn not_sent(&self, failure: SendFailure) -> Option<Finish> {
        self.seam.report(Event::Chat(failure.reason()));
        let finish = self.play(failure.phrase(), None);
        self.trace
            .mark_words("refusal-started", failure.phrase().key());
        finish
    }

    fn act(&self, heard: Turn, microphone: Option<&mut Box<dyn Frames>>) -> Acted {
        let Turn {
            standing,
            decided,
            speaker,
        } = heard;
        let listening = microphone.is_some();
        let mut notice = None;
        let finish = match decided {
            Decided::Nothing if listening => {
                self.listening_again();
                return Acted::Listening(None);
            }
            Decided::Nothing => None,
            Decided::Missed(fault) => {
                notice = Some(fault.to_string());
                let finish = self.play(Phrase::Missed, speaker);
                self.trace
                    .mark_words("acknowledgement-started", Phrase::Missed.key());
                finish
            }
            Decided::Voyager(words) => {
                let running = self.replies.spoken_turn_running();
                let interrupting = standing == Standing::Working && running;
                let joins = self.waiting.joins(running);
                let prompt = match joins {
                    true => spoken::joined_prompt(&words),
                    false => spoken::prompt(&words),
                };
                let closing = joins.then(|| self.spoken_turns());
                let standing = match interrupting {
                    true => Standing::Idle,
                    false => standing,
                };
                let said = match acknowledge(standing) {
                    Acknowledgement::Send => {
                        let send = || self.deliver(&prompt, interrupting);
                        match microphone {
                            Some(microphone) => self.keep_hearing(microphone, send),
                            None => send(),
                        }
                        .map(|()| {
                            self.joined(closing);
                            Phrase::Sent
                        })
                    }
                    Acknowledgement::Refuse(refusal) => Ok(refusal.phrase()),
                };
                match said {
                    Err(failure) => {
                        notice = Some(failure.reason());
                        self.not_sent(failure)
                    }
                    Ok(phrase) if listening => {
                        let sounding = self.sound(phrase, speaker);
                        match (sounding.is_some(), self.microphone_stays_open()) {
                            (true, true) => {
                                self.seam.report(Event::Status(Phase::SpeakingOpen, notice))
                            }
                            (true, false) => self
                                .seam
                                .report(Event::Status(Phase::Acknowledging, notice)),
                            (false, _) => self.listening_again(),
                        }
                        return Acted::Listening(sounding);
                    }
                    Ok(phrase) => self.play_acknowledgement(phrase, speaker),
                }
            }
        };
        self.seam
            .report(Event::Status(Phase::Acknowledging, notice.clone()));
        self.finish(finish);
        self.seam.report(Event::Status(Phase::Connecting, notice));
        Acted::Away
    }

    fn play_acknowledgement(
        &self,
        phrase: Phrase,
        speaker: Option<Box<dyn Speaker>>,
    ) -> Option<Finish> {
        let finish = self.play(phrase, speaker);
        if finish.is_some() {
            self.trace
                .mark_words("acknowledgement-started", phrase.key());
        }
        finish
    }

    fn serve(&self, retry: Duration) {
        let mut said_no_microphone = false;
        let mut was_off = false;
        loop {
            if self.seam.wanted() == Wanted::Off {
                if let Some(heard) = self.heard_backlog() {
                    self.act(heard, None);
                }
                self.unspoken_waiting();
                self.seam.report(Event::Status(Phase::Ready, None));
                said_no_microphone = false;
                was_off = true;
            }
            if self.seam.wait_while_off() == Wanted::Shutdown {
                if let Some(heard) = self.heard_backlog() {
                    self.act(heard, None);
                }
                return;
            }
            if std::mem::take(&mut was_off) {
                self.unspoken_waiting();
            }
            if !self.microphone_stays_open() {
                self.speak_waiting();
            }
            if self.seam.wanted() != Wanted::On {
                continue;
            }
            match self.listen() {
                Listened::Off | Listened::Handled => {}
                Listened::StepAside => self.speak_waiting(),
                Listened::Shutdown => return,
                Listened::Turn(heard) => {
                    said_no_microphone = false;
                    self.act(heard, None);
                }
                Listened::NoMicrophone(reason) => {
                    self.seam.report(Event::Status(
                        Phase::NoMicrophone,
                        Some(format!("Can't hear the microphone: {reason}")),
                    ));
                    if !said_no_microphone {
                        said_no_microphone = true;
                        self.say_once(Phrase::NoMicrophone);
                    }
                    self.speak_waiting();
                    if self.seam.wait_while_on(retry) == Wanted::Shutdown {
                        return;
                    }
                }
            }
        }
    }
}

struct Ready<E> {
    engine: Arc<E>,
    store: Clips,
    voyager: Arc<dyn Voyager>,
    replies: Replies,
    vocabulary: Vocabulary,
    audio: Arc<dyn Audio>,
    trace: Trace,
    talk_over: TalkOver,
}

fn serve_ready<E>(seam: &Seam, ready: Ready<E>)
where
    E: Hearing + Speaking + Send + Sync + 'static,
{
    let kept = Kept::default();
    let (engine, filling, marking) = (ready.engine.clone(), kept.clone(), ready.trace.clone());
    thread::spawn(
        move || match omni::prepare_clips(engine.as_ref(), &ready.store, &filling) {
            Ok(()) => marking.mark("clips-kept"),
            Err(fault) => eprintln!("The voice clips were not all kept: {fault}"),
        },
    );
    seam.report(Event::Status(Phase::Ready, None));
    let waiting = Arc::new(Waiting::default());
    let replies = ready.replies.clone();
    let headphones = match ready.talk_over {
        TalkOver::Auto => Headphones::probe(ready.audio.clone()),
        TalkOver::On | TalkOver::Off => Headphones::fixed(false),
    };
    voice_speaker::spawn(voice_speaker::Parts {
        speaking: ready.engine.clone(),
        clips: kept.clone(),
        voyager: ready.voyager.clone(),
        replies: ready.replies,
        trace: ready.trace.clone(),
        waiting: waiting.clone(),
        seam: seam.clone(),
    });
    Exchange {
        hearing: ready.engine.clone(),
        clips: &kept,
        audio: ready.audio.as_ref(),
        voyager: ready.voyager.as_ref(),
        vocabulary: &ready.vocabulary,
        trace: &ready.trace,
        seam,
        waiting: &waiting,
        replies: &replies,
        backlog: Mutex::default(),
        talk_over: ready.talk_over,
        headphones: &headphones,
    }
    .serve(MICROPHONE_RETRY);
}

pub struct Local {
    client: Client,
    settings: Settings,
    voyager: Arc<dyn Voyager>,
    replies: Replies,
    vocabulary: Vocabulary,
    audio: Arc<dyn Audio>,
    trace: Trace,
    talk_over: TalkOver,
}

impl Local {
    pub fn new(
        client: Client,
        settings: Settings,
        voyager: Arc<dyn Voyager>,
        replies: Replies,
        vocabulary: Vocabulary,
        audio: Arc<dyn Audio>,
        trace: Trace,
    ) -> Self {
        Self {
            client,
            settings,
            voyager,
            replies,
            vocabulary,
            audio,
            trace,
            talk_over: TalkOver::from_environment(),
        }
    }
}

impl Adapter for Local {
    fn run(self: Box<Self>, seam: Seam) {
        let Local {
            client,
            settings,
            voyager,
            replies,
            vocabulary,
            audio,
            trace,
            talk_over,
        } = *self;
        while !client.wait_ready(READY_POLL) {
            if seam.shutting_down() {
                return;
            }
        }
        let engine = match omni::bring_up(&client, &settings) {
            Ok(engine) => engine,
            Err(reason) => {
                seam.report(Event::Status(Phase::Unavailable(reason), None));
                let _ = seam.wait_while_off();
                return;
            }
        };
        serve_ready(
            &seam,
            Ready {
                engine: engine.omni.clone(),
                store: Clips::new(&settings, &engine.files),
                voyager,
                replies,
                vocabulary,
                audio,
                trace,
                talk_over,
            },
        );
        if let Err(error) = omni::stop(&engine.client, &engine.running, &engine.files) {
            eprintln!("Voice engine stop was not confirmed: {error:?}");
        }
    }
}

#[path = "voice_layer_decide.rs"]
mod decide;

#[cfg(test)]
#[path = "voice_layer_tests.rs"]
mod tests;

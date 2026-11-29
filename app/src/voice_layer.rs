use crate::{
    audio_io::{Gate, Heard as GateHeard},
    client::Client,
    omni::{self, Clips, Settings},
    replies::Replies,
    speech::{
        Ack, Clip, Fault, Hearing, Kept, Phrase, Speaking, SpokenText, Standing, Utterance,
        acknowledge, heard_nothing,
    },
    spoken::{self, Joins, Opened, SendNo, Verdict},
    voice_parts::{
        Audio, Finish, Floor, Frames, Headphones, Phase, Reply, SendFailure, Speaker, Trace,
        Voyager,
    },
    voice_route::{self, Route, Routing},
    voice_settings::TalkOver,
    voice_speaker,
    voice_talk_over::{Held, Interjection, Playing, Sounding, cancels, interjection},
};
use std::{
    sync::{
        Arc, Condvar, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

pub type Vocabulary = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

const READY_POLL: Duration = Duration::from_millis(100);
const MICROPHONE_RETRY: Duration = Duration::from_secs(3);
const REPLY_WAIT_FRAMES: usize = 150;
const PLAY_OUT_LOOK: Duration = Duration::from_millis(20);
const FRAME_TIME: Duration = Duration::from_millis(20);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub version: u64,
    pub phase: Phase,
    pub notice: Option<String>,
    pub on: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Wanted {
    On,
    Off,
    Shutdown,
}

struct State {
    snapshot: Snapshot,
    shutdown: bool,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn new(phase: Phase) -> Self {
        Self {
            state: Mutex::new(State {
                snapshot: Snapshot {
                    version: 0,
                    phase,
                    notice: None,
                    on: false,
                },
                shutdown: false,
            }),
            changed: Condvar::new(),
        }
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        if let Ok(mut state) = self.state.lock() {
            change(&mut state);
            state.snapshot.version += 1;
            self.changed.notify_all();
        }
    }

    fn has_stopped(&self) -> bool {
        self.state
            .lock()
            .map(|state| state.snapshot.phase == Phase::Stopped)
            .unwrap_or(true)
    }

    fn set(&self, phase: Phase, notice: Option<String>) {
        self.update(|state| {
            state.snapshot.phase = phase;
            state.snapshot.notice = notice;
        });
    }

    fn phase(&self, phase: Phase) {
        self.update(|state| state.snapshot.phase = phase);
    }

    fn wanted(&self) -> Wanted {
        match self.state.lock() {
            Ok(state) if state.shutdown => Wanted::Shutdown,
            Ok(state) if state.snapshot.on => Wanted::On,
            Ok(_) => Wanted::Off,
            Err(_) => Wanted::Shutdown,
        }
    }

    fn is_on(&self) -> bool {
        self.wanted() == Wanted::On
    }

    fn shutting_down(&self) -> bool {
        self.state.lock().map_or(true, |state| state.shutdown)
    }

    fn wait_while_off(&self) -> Wanted {
        let Ok(state) = self.state.lock() else {
            return Wanted::Shutdown;
        };
        match self
            .changed
            .wait_while(state, |state| !state.shutdown && !state.snapshot.on)
        {
            Ok(state) if state.shutdown => Wanted::Shutdown,
            Ok(_) => Wanted::On,
            Err(_) => Wanted::Shutdown,
        }
    }

    fn wait_while_on(&self, within: Duration) -> Wanted {
        let Ok(state) = self.state.lock() else {
            return Wanted::Shutdown;
        };
        match self
            .changed
            .wait_timeout_while(state, within, |state| !state.shutdown && state.snapshot.on)
        {
            Ok((state, _)) if state.shutdown => Wanted::Shutdown,
            Ok((state, _)) if state.snapshot.on => Wanted::On,
            Ok(_) => Wanted::Off,
            Err(_) => Wanted::Shutdown,
        }
    }
}

#[derive(Clone)]
pub struct Layer {
    shared: Arc<Shared>,
}

impl Layer {
    pub fn snapshot(&self) -> Snapshot {
        self.shared
            .state
            .lock()
            .map(|state| state.snapshot.clone())
            .unwrap_or(Snapshot {
                version: 0,
                phase: Phase::Unavailable("Voice state is unavailable".into()),
                notice: None,
                on: false,
            })
    }

    pub fn wait_changed(&self, seen: u64, within: Duration) -> Snapshot {
        let Ok(state) = self.shared.state.lock() else {
            return self.snapshot();
        };
        self.shared
            .changed
            .wait_timeout_while(state, within, |state| state.snapshot.version == seen)
            .map(|(state, _)| state.snapshot.clone())
            .unwrap_or_else(|_| self.snapshot())
    }

    pub fn click(&self) {
        self.shared.update(|state| {
            let usable = !matches!(
                state.snapshot.phase,
                Phase::Starting | Phase::Unavailable(_) | Phase::Stopped
            );
            if usable {
                state.snapshot.on = !state.snapshot.on;
            }
        });
    }

    pub fn shutdown(&self, within: Duration) {
        self.shared.update(|state| state.shutdown = true);
        let _ = self.wait_stopped(within);
    }

    fn wait_stopped(&self, within: Duration) -> bool {
        let Ok(state) = self.shared.state.lock() else {
            return false;
        };
        self.shared
            .changed
            .wait_timeout_while(state, within, |state| {
                state.snapshot.phase != Phase::Stopped
            })
            .map(|(state, _)| state.snapshot.phase == Phase::Stopped)
            .unwrap_or(false)
    }
}

struct Exchange<'a> {
    hearing: &'a dyn Hearing,
    routing: &'a dyn Routing,
    speaking: &'a dyn Speaking,
    clips: &'a Kept,
    audio: &'a dyn Audio,
    voyager: &'a dyn Voyager,
    vocabulary: &'a Vocabulary,
    trace: &'a Trace,
    shared: &'a Shared,
    floor: &'a Floor,
    joins: &'a Joins,
    last: Mutex<Option<SendNo>>,
    talk_over: TalkOver,
    headphones: &'a Headphones,
    turns: AtomicU64,
}

enum Decided {
    Nothing,
    Missed(Fault),
    Chat(SpokenText, Vec<Clip>),
    Voyager(String, Ack),
}

enum Listened {
    Off,
    Shutdown,
    StepAside,
    NoMicrophone(String),
    Turn(Turn),
    Decided(Decided),
    Handled,
}

struct Turn {
    standing: Standing,
    decided: Decided,
    continues: Option<Opened>,
    speaker: Option<Box<dyn Speaker>>,
}

enum Deciding {
    Decided(Decided),
    Resumed(Option<String>),
}

struct HeldRequest {
    samples: Vec<i16>,
    words: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Request,
    Continued,
}

enum Acted {
    Listening(Option<Sounding>),
    Away,
}

enum Stage {
    Playing(Playing),
    Cut { at: usize },
    Listening,
    Answering(Decided),
}

enum Talked {
    Through(Box<dyn Frames>),
    Away(Listened),
}

impl Exchange<'_> {
    fn listen(&self) -> Listened {
        self.shared.phase(Phase::Connecting);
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
        let mut held: Option<HeldRequest> = None;
        let mut joined: Option<Opened> = None;
        let mut sounding: Option<Sounding> = None;
        loop {
            let wanted = self.shared.wanted();
            if wanted != Wanted::On {
                drop(joined.take());
                if let Some(playing) = sounding.take().filter(|_| wanted == Wanted::Shutdown) {
                    playing.stop();
                }
                let away = match wanted {
                    Wanted::Shutdown => Listened::Shutdown,
                    Wanted::On | Wanted::Off => Listened::Off,
                };
                return self.leave(held, speaker, away);
            }
            if sounding.as_ref().is_some_and(Sounding::ended) {
                sounding = None;
                self.shared.phase(Phase::Listening);
            }
            waited = self.floor.is_wanted().then_some(waited + 1).unwrap_or(0);
            let waited_long = waited > REPLY_WAIT_FRAMES && !gate.speaking();
            let joining = joined.is_some() || held.is_some() || sounding.is_some();
            if waited > 0 && !joining && (gate.quiet() || waited_long) {
                match self.floor.offered_turn() {
                    None => return Listened::StepAside,
                    Some(turn) => match self.joins.start(&turn, Instant::now()) {
                        Verdict::Wait => {}
                        Verdict::Drop => {
                            drop(self.floor.accept());
                            self.trace.mark("reply-dropped");
                            waited = 0;
                            continue;
                        }
                        Verdict::Speak => {
                            let Some(reply) = self.floor.accept() else {
                                continue;
                            };
                            microphone = match self.talk_over(reply, microphone, &mut gate) {
                                Talked::Through(microphone) => microphone,
                                Talked::Away(listened) => return listened,
                            };
                            waited = 0;
                            continue;
                        }
                    },
                }
            }
            let Ok(frame) = microphone.frame() else {
                drop(joined.take());
                if let Some(playing) = sounding.take() {
                    playing.wait();
                }
                let lost = Listened::NoMicrophone("The microphone stream ended".into());
                return self.leave(held, speaker, lost);
            };
            let was_speaking = gate.speaking();
            match gate.push(frame) {
                Some(GateHeard::Settled) => {
                    self.trace.mark("listening");
                    self.shared.phase(Phase::Listening);
                }
                Some(GateHeard::Ended(_)) => {
                    let standing = self.voyager.standing();
                    let utterance = Utterance {
                        samples: gate.take(),
                    };
                    self.trace.mark("utterance-ended");
                    self.shared.set(Phase::Hearing, None);
                    if self.talk_over == TalkOver::Auto {
                        self.headphones.ask();
                    }
                    let mode = match joined {
                        None => Mode::Request,
                        Some(_) => Mode::Continued,
                    };
                    let prefix = held.take();
                    match self.hear_while_listening(
                        &utterance,
                        prefix.as_ref(),
                        mode,
                        &mut microphone,
                        &mut gate,
                    ) {
                        Deciding::Resumed(words) => {
                            self.trace.mark("join-held");
                            self.shared.phase(Phase::Listening);
                            held = words.map(|words| {
                                let mut samples =
                                    prefix.map(|held| held.samples).unwrap_or_default();
                                samples.extend_from_slice(&utterance.samples);
                                HeldRequest { samples, words }
                            });
                        }
                        Deciding::Decided(decided) => {
                            let heard = Turn {
                                standing,
                                decided,
                                continues: joined.take(),
                                speaker: speaker.take(),
                            };
                            let headphones = || self.headphones.latest();
                            if !self.talk_over.keeps_microphone_open(headphones) {
                                return Listened::Turn(heard);
                            }
                            let turn = self.turns.fetch_add(1, Ordering::SeqCst);
                            match self.act(turn, heard, true) {
                                Acted::Listening(playing) => sounding = playing,
                                Acted::Away => return Listened::Handled,
                            }
                        }
                    }
                }
                None => {}
            }
            if !was_speaking && gate.speaking() {
                if let Some(playing) = sounding.take() {
                    playing.stop();
                    self.trace.mark("acknowledgement-cut");
                    self.shared.phase(Phase::Listening);
                }
                if held.is_none() && joined.is_none() {
                    joined = self.open_join();
                }
            }
        }
    }

    fn open_join(&self) -> Option<Opened> {
        let last = (*self.last.lock().unwrap_or_else(PoisonError::into_inner))?;
        let opened = self.joins.open(last)?;
        self.trace.mark("join-opened");
        Some(opened)
    }

    fn leave(
        &self,
        held: Option<HeldRequest>,
        speaker: Option<Box<dyn Speaker>>,
        otherwise: Listened,
    ) -> Listened {
        let Some(request) = held else {
            return otherwise;
        };
        self.shared.set(Phase::Hearing, None);
        Listened::Turn(Turn {
            standing: self.voyager.standing(),
            decided: self.choose(&request.words, Mode::Request),
            continues: None,
            speaker,
        })
    }

    fn hear_while_listening(
        &self,
        utterance: &Utterance,
        prefix: Option<&HeldRequest>,
        mode: Mode,
        microphone: &mut Box<dyn Frames>,
        gate: &mut Gate,
    ) -> Deciding {
        thread::scope(|scope| {
            let (send, decided) = mpsc::channel();
            scope.spawn(move || {
                let _ = send.send(self.decide(utterance, prefix, mode));
            });
            let mut listening = true;
            let mut wait = FRAME_TIME;
            loop {
                match decided.recv_timeout(wait) {
                    Ok((_, decided)) => return Deciding::Decided(decided),
                    Err(RecvTimeoutError::Disconnected) => {
                        return Deciding::Decided(Decided::Nothing);
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                }
                listening &= self.shared.wanted() == Wanted::On;
                let frame = listening.then(|| microphone.frame().ok()).flatten();
                let Some(frame) = frame else {
                    listening = false;
                    wait = FRAME_TIME;
                    continue;
                };
                wait = Duration::ZERO;
                gate.push(frame);
                if gate.speaking() {
                    let words = decided.recv().ok().and_then(|(words, _)| words);
                    return Deciding::Resumed(words);
                }
            }
        })
    }

    fn sound(&self, phrase: Phrase, speaker: Option<Box<dyn Speaker>>) -> Option<Sounding> {
        if !self.shared.is_on() {
            return None;
        }
        let clip = self.clips.get(phrase)?;
        let speaker = speaker.or_else(|| self.audio.speaker(clip.rate).ok())?;
        let sounding = Sounding::start(speaker, clip);
        self.trace
            .mark_words("acknowledgement-started", phrase.key());
        Some(sounding)
    }

    fn play_from(&self, held: &mut Held, at: usize) -> Stage {
        let speaker = match self.audio.speaker(held.rate()) {
            Ok(speaker) => speaker,
            Err(error) => {
                held.failed = Some(format!("The speaker could not be opened: {error}"));
                return Stage::Listening;
            }
        };
        self.trace.mark("speaker-opened");
        let mut playing = Playing::start(speaker, at);
        playing.feed(held, self.trace);
        self.shared.set(Phase::SpeakingOpen, None);
        Stage::Playing(playing)
    }

    fn play_out(&self, stage: Stage, held: &mut Held) {
        let Stage::Playing(mut playing) = stage else {
            return;
        };
        self.shared.set(Phase::Speaking, None);
        while !playing.ended() {
            if self.shared.wanted() == Wanted::Shutdown {
                playing.cut();
                return;
            }
            playing.feed(held, self.trace);
            thread::sleep(PLAY_OUT_LOOK);
        }
        self.trace.mark("speech-ended");
    }

    fn after_cut(&self, utterance: &Utterance, held: &mut Held, at: usize) -> Stage {
        self.trace.mark("utterance-ended");
        self.shared.set(Phase::Hearing, None);
        let names = (self.vocabulary)();
        let heard = match self.hearing.hear(utterance, &names) {
            Ok(heard) => heard,
            Err(fault) => return Stage::Answering(Decided::Missed(fault)),
        };
        self.trace.mark_words("heard", &heard);
        if heard_nothing(&heard) {
            return self.play_from(held, at);
        }
        match interjection(&heard) {
            Interjection::Backchannel => self.play_from(held, at),
            Interjection::Stop => Stage::Listening,
            Interjection::Steer => Stage::Answering(Decided::Voyager(
                spoken::cut_off_prompt(held.piece(at), held.unheard(at), &heard),
                Ack::None,
            )),
        }
    }

    fn talk_over(&self, reply: Reply, mut microphone: Box<dyn Frames>, gate: &mut Gate) -> Talked {
        let mut held = Held::new(reply);
        self.trace.mark_words("speech-started", held.text());
        let mut stage = self.play_from(&mut held, 0);
        self.voyager.note(held.text());
        loop {
            match (self.shared.wanted(), stage) {
                (_, Stage::Answering(decided)) => {
                    return Talked::Away(Listened::Decided(decided));
                }
                (_, Stage::Listening) => {
                    self.shared.set(Phase::Listening, held.failed.take());
                    return Talked::Through(microphone);
                }
                (Wanted::Shutdown, Stage::Playing(playing)) => {
                    playing.cut();
                    return Talked::Away(Listened::Shutdown);
                }
                (Wanted::Shutdown, Stage::Cut { .. }) => return Talked::Away(Listened::Shutdown),
                (Wanted::Off, current) => {
                    drop(microphone);
                    self.play_out(current, &mut held);
                    return Talked::Away(Listened::Off);
                }
                (Wanted::On, current) => stage = current,
            }
            let Ok(frame) = microphone.frame() else {
                drop(microphone);
                self.play_out(stage, &mut held);
                return Talked::Away(Listened::NoMicrophone("The microphone stream ended".into()));
            };
            let ended = matches!(gate.push(frame), Some(GateHeard::Ended(_)));
            stage = match stage {
                Stage::Playing(mut playing) => {
                    playing.feed(&mut held, self.trace);
                    if gate.speaking() {
                        let at = playing.cut();
                        self.trace.mark_words("speech-cut", held.piece(at));
                        self.shared.set(Phase::Listening, None);
                        Stage::Cut { at }
                    } else if playing.ended() {
                        self.trace.mark("speech-ended");
                        Stage::Listening
                    } else {
                        Stage::Playing(playing)
                    }
                }
                Stage::Cut { at } if ended => {
                    let utterance = Utterance {
                        samples: gate.take(),
                    };
                    self.after_cut(&utterance, &mut held, at)
                }
                waiting => waiting,
            };
        }
    }

    fn play(&self, phrase: Phrase, ready: Option<Box<dyn Speaker>>) -> Option<Finish> {
        self.play_clips(vec![self.clips.get(phrase)?], ready)
    }

    fn play_clips(&self, clips: Vec<Clip>, ready: Option<Box<dyn Speaker>>) -> Option<Finish> {
        if !self.shared.is_on() {
            return None;
        }
        let rate = clips.first()?.rate;
        let speaker = ready.or_else(|| self.audio.speaker(rate).ok())?;
        Some(speaker.play(Box::new(clips.into_iter())))
    }

    fn finish(&self, finish: Option<Finish>) {
        if let Some(done) = finish {
            done(&|| self.shared.wanted() == Wanted::Shutdown);
        }
    }

    fn say_once(&self, phrase: Phrase) {
        let finish = self.play(phrase, None);
        self.trace.mark_words("notice-started", phrase.key());
        self.finish(finish);
    }

    fn decide(
        &self,
        utterance: &Utterance,
        prefix: Option<&HeldRequest>,
        mode: Mode,
    ) -> (Option<String>, Decided) {
        let names = (self.vocabulary)();
        let heard = match (self.hearing.hear(utterance, &names), prefix) {
            (Ok(heard), _) => Some(heard),
            (Err(_), Some(_)) => None,
            (Err(fault), None) => return (None, Decided::Missed(fault)),
        };
        if let Some(heard) = &heard {
            self.trace.mark_words("heard", heard);
        }
        let words = match (prefix, heard) {
            (None, heard) => heard.unwrap_or_default(),
            (Some(_), Some(heard)) if cancels(&heard) => {
                self.trace.mark("join-cancelled");
                return (None, Decided::Nothing);
            }
            (Some(held), Some(heard))
                if heard_nothing(&heard) || interjection(&heard) == Interjection::Backchannel =>
            {
                self.trace.mark("backchannel");
                held.words.clone()
            }
            (Some(held), _) => {
                let whole = Utterance {
                    samples: [held.samples.as_slice(), utterance.samples.as_slice()].concat(),
                };
                match self.hearing.hear(&whole, &names) {
                    Ok(words) => {
                        self.trace.mark_words("joined", &words);
                        words
                    }
                    Err(fault) => return (None, Decided::Missed(fault)),
                }
            }
        };
        let decided = self.choose(&words, mode);
        (Some(words), decided)
    }

    fn choose(&self, heard: &str, mode: Mode) -> Decided {
        if heard_nothing(heard) {
            self.trace.mark("dropped");
            return Decided::Nothing;
        }
        match mode {
            Mode::Request => {}
            Mode::Continued if interjection(heard) == Interjection::Backchannel => {
                self.trace.mark("backchannel");
                return Decided::Nothing;
            }
            Mode::Continued => {
                return Decided::Voyager(spoken::continued_prompt(heard), Ack::None);
            }
        }
        let text = match voice_route::route_traced(self.routing, self.trace, heard) {
            Route::Chat(text) => text,
            Route::Voyager(ack) => return Decided::Voyager(spoken::prompt(heard), ack),
        };
        let clips: Result<Vec<Clip>, Fault> = text
            .pieces()
            .map(|piece| self.speaking.speak(piece))
            .collect();
        match clips {
            Ok(clips) => Decided::Chat(text, clips),
            Err(fault) => {
                self.trace.mark_words("chat-failed", &fault.to_string());
                Decided::Voyager(spoken::prompt(heard), Ack::None)
            }
        }
    }

    fn send(&self, prompt: &str, continues: Option<Opened>) -> Result<(), SendFailure> {
        let sending = self.joins.sending();
        let sent = self.voyager.say(prompt);
        if sent.as_ref().is_err_and(|failure| failure.refused) {
            self.joins.unsent(sending);
        } else {
            if let Some(opened) = continues {
                opened.continued(sending);
            }
            *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some(sending);
        }
        if sent.is_ok() {
            self.trace.mark("sent");
        }
        sent
    }

    fn refused(&self, failure: &SendFailure) -> Option<Finish> {
        self.voyager.note(&failure.reason);
        let finish = self.play(failure.phrase, None);
        self.trace
            .mark_words("refusal-started", failure.phrase.key());
        finish
    }

    fn act(&self, turn: u64, heard: Turn, listening: bool) -> Acted {
        let Turn {
            standing,
            decided,
            continues,
            speaker,
        } = heard;
        let mut notice = None;
        let finish = match decided {
            Decided::Nothing if listening => {
                self.shared.phase(Phase::Listening);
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
            Decided::Chat(text, clips) => {
                let finish = self.play_clips(clips, speaker);
                self.trace.mark_words("chat-started", text.as_str());
                self.voyager.note(text.as_str());
                finish
            }
            Decided::Voyager(prompt, ack) => {
                self.trace.mark_words("acknowledgement-chosen", ack.key());
                let held = acknowledge(standing, ack, turn);
                let (sounding, mut finish) = match held.phrase {
                    Some(phrase) if listening => (self.sound(phrase, speaker), None),
                    Some(phrase) => (None, self.play_acknowledgement(phrase, speaker)),
                    None => (None, None),
                };
                let sent = match held.send {
                    true => self.send(&prompt, continues),
                    false => Ok(()),
                };
                match sent {
                    Err(failure) if failure.refused => {
                        if let Some(playing) = sounding {
                            playing.wait();
                        }
                        self.finish(finish.take());
                        notice = Some(failure.reason.clone());
                        self.refused(&failure)
                    }
                    sent => {
                        notice = sent.err().map(|failure| failure.reason);
                        if listening {
                            let phase = match sounding {
                                Some(_) => Phase::SpeakingOpen,
                                None => Phase::Listening,
                            };
                            self.shared.set(phase, notice);
                            return Acted::Listening(sounding);
                        }
                        finish
                    }
                }
            }
        };
        self.shared.set(Phase::Acknowledging, notice.clone());
        self.finish(finish);
        self.shared.set(Phase::Connecting, notice);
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
        loop {
            if self.shared.wanted() == Wanted::Off {
                self.shared.set(Phase::Ready, None);
                said_no_microphone = false;
                *self.last.lock().unwrap_or_else(PoisonError::into_inner) = None;
            }
            if self.shared.wait_while_off() == Wanted::Shutdown {
                return;
            }
            let floor = self.floor.hold();
            if self.shared.wanted() != Wanted::On {
                continue;
            }
            match self.listen() {
                Listened::Off | Listened::StepAside | Listened::Handled => {}
                Listened::Shutdown => return,
                Listened::Turn(heard) => {
                    said_no_microphone = false;
                    self.act(self.turns.fetch_add(1, Ordering::SeqCst), heard, false);
                }
                Listened::Decided(decided) => {
                    let heard = Turn {
                        standing: self.voyager.standing(),
                        decided,
                        continues: None,
                        speaker: None,
                    };
                    self.act(self.turns.load(Ordering::SeqCst), heard, false);
                }
                Listened::NoMicrophone(reason) => {
                    self.shared.set(
                        Phase::NoMicrophone,
                        Some(format!("Can't hear the microphone: {reason}")),
                    );
                    if !said_no_microphone {
                        said_no_microphone = true;
                        self.say_once(Phrase::NoMicrophone);
                    }
                    drop(floor);
                    if self.shared.wait_while_on(retry) == Wanted::Shutdown {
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

fn serve_ready<E>(owner: &Arc<Shared>, ready: Ready<E>)
where
    E: Hearing + Routing + Speaking + Send + Sync + 'static,
{
    let kept = Kept::default();
    let (engine, filling, marking) = (ready.engine.clone(), kept.clone(), ready.trace.clone());
    thread::spawn(
        move || match omni::prepare_clips(engine.as_ref(), &ready.store, &filling) {
            Ok(()) => marking.mark("clips-kept"),
            Err(fault) => eprintln!("The voice clips were not all kept: {fault}"),
        },
    );
    owner.set(Phase::Ready, None);
    let floor = Arc::new(Floor::default());
    let joins = ready.replies.joins().clone();
    let headphones = match ready.talk_over {
        TalkOver::Auto => Headphones::probe(ready.audio.clone()),
        TalkOver::On | TalkOver::Off => Headphones::fixed(false),
    };
    let (status, stopped, listening) = (owner.clone(), owner.clone(), owner.clone());
    voice_speaker::spawn(voice_speaker::Parts {
        speaking: ready.engine.clone(),
        clips: kept.clone(),
        audio: ready.audio.clone(),
        voyager: ready.voyager.clone(),
        replies: ready.replies,
        trace: ready.trace.clone(),
        floor: floor.clone(),
        status: Arc::new(move |phase, notice| status.set(phase, notice)),
        stopped: Arc::new(move || stopped.has_stopped()),
        on: Arc::new(move || listening.is_on()),
        talk_over: ready.talk_over,
    });
    Exchange {
        hearing: ready.engine.as_ref(),
        routing: ready.engine.as_ref(),
        speaking: ready.engine.as_ref(),
        clips: &kept,
        audio: ready.audio.as_ref(),
        voyager: ready.voyager.as_ref(),
        vocabulary: &ready.vocabulary,
        trace: &ready.trace,
        shared: owner,
        floor: &floor,
        joins: &joins,
        last: Mutex::new(None),
        talk_over: ready.talk_over,
        headphones: &headphones,
        turns: AtomicU64::new(0),
    }
    .serve(MICROPHONE_RETRY);
}

pub fn start(
    client: Client,
    settings: Settings,
    voyager: Arc<dyn Voyager>,
    replies: Replies,
    vocabulary: Vocabulary,
    audio: Arc<dyn Audio>,
    trace: Trace,
) -> Layer {
    let shared = Arc::new(Shared::new(Phase::Starting));
    let owner = shared.clone();
    let talk_over = TalkOver::from_environment();
    thread::spawn(move || {
        while !client.wait_ready(READY_POLL) {
            if owner.shutting_down() {
                owner.set(Phase::Stopped, None);
                return;
            }
        }
        let engine = match omni::bring_up(&client, &settings) {
            Ok(engine) => engine,
            Err(reason) => {
                owner.set(Phase::Unavailable(reason), None);
                let _ = owner.wait_while_off();
                owner.set(Phase::Stopped, None);
                return;
            }
        };
        serve_ready(
            &owner,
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
        owner.set(Phase::Stopped, None);
    });
    Layer { shared }
}

#[cfg(test)]
#[path = "voice_layer_tests.rs"]
mod tests;

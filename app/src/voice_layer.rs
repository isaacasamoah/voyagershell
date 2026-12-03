use crate::{
    audio_io::{Gate, Heard as GateHeard},
    client::Client,
    omni::{self, Clips, Settings},
    replies::Replies,
    speech::{
        Ack, Clip, Fault, Hearing, Kept, Phrase, Speaking, SpokenText, Standing, acknowledge,
        heard_nothing,
    },
    spoken::{self, Opened, SendNo, Verdict},
    voice_adapter::{Adapter, Event, Phase, Seam, Wanted},
    voice_parts::{Audio, Finish, Floor, Frames, Headphones, Reply, SendFailure, Speaker, Trace},
    voice_pieces::{Ear, Hearer, Tries},
    voice_reply::settle,
    voice_route::{self, Route, Routing},
    voice_settings::TalkOver,
    voice_speaker,
    voice_talk_over::{Held, Interjection, Playing, Sounding, cancels, interjection},
    voyager_adapter::{Blocked, FirstPart, Prepared, Voyager, refusal_note},
};
use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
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
    routing: &'a dyn Routing,
    speaking: &'a dyn Speaking,
    clips: &'a Kept,
    audio: &'a dyn Audio,
    voyager: &'a dyn Voyager,
    vocabulary: &'a Vocabulary,
    trace: &'a Trace,
    seam: &'a Seam,
    floor: &'a Floor,
    replies: &'a Replies,
    last: Mutex<Option<SendNo>>,
    requests: Mutex<Requests>,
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
    Decided(Option<String>, Decided),
    Resumed(Option<String>),
}

#[derive(Clone)]
struct HeldRequest {
    words: String,
}

#[derive(Default)]
struct Requests {
    deciding: Option<HeldRequest>,
    sent: Option<HeldRequest>,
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
        let ear = Ear {
            hearing: self.hearing.clone(),
            vocabulary: self.vocabulary.clone(),
            trace: self.trace.clone(),
        };
        self.listen_with(&mut Hearer::start(ear))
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
        let mut held: Option<HeldRequest> = None;
        let mut joined: Option<Opened> = None;
        let mut sounding: Option<Sounding> = None;
        loop {
            let wanted = self.seam.wanted();
            if wanted != Wanted::On {
                drop(joined.take());
                if let Some(playing) = sounding.take().filter(|_| wanted == Wanted::Shutdown) {
                    playing.stop();
                }
                let away = match wanted {
                    Wanted::Shutdown => Listened::Shutdown,
                    Wanted::On | Wanted::Off => Listened::Off,
                };
                return self.leave(held, &mut gate, hearer, speaker, away);
            }
            if sounding.as_ref().is_some_and(Sounding::ended) {
                sounding = None;
                self.seam.report(Event::Phase(Phase::Listening));
            }
            waited = if self.floor.is_wanted() {
                waited + 1
            } else {
                0
            };
            let waited_long = waited > REPLY_WAIT_FRAMES && !gate.speaking();
            let joining = joined.is_some() || held.is_some() || sounding.is_some();
            if waited > 0 && !joining && (gate.quiet() || waited_long) {
                match self.floor.offered_turn() {
                    None => return Listened::StepAside,
                    Some(turn) => match settle(
                        self.replies.joins().start(&turn, Instant::now()),
                        &self.replies.snapshot().turns,
                    ) {
                        Verdict::Wait | Verdict::Replaced(_) => {}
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
                            let talked = self.talk_over(reply, microphone, &mut gate, hearer);
                            microphone = match talked {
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
                return self.leave(held, &mut gate, hearer, speaker, lost);
            };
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
                    let mode = match joined {
                        None => Mode::Request,
                        Some(_) => Mode::Continued,
                    };
                    let holding = held.is_some();
                    let prefix = held.take().or_else(|| match mode {
                        Mode::Continued => self.requests().sent.clone(),
                        Mode::Request => None,
                    });
                    match self.hear_while_listening(
                        hearer,
                        prefix.as_ref(),
                        (mode, holding),
                        &mut microphone,
                        &mut gate,
                    ) {
                        Deciding::Resumed(words) => {
                            self.trace.mark("join-held");
                            self.seam.report(Event::Phase(Phase::Listening));
                            held = words.map(|words| HeldRequest { words });
                        }
                        Deciding::Decided(words, decided) => {
                            self.requests().deciding = words.map(|words| HeldRequest { words });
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
                    self.seam.report(Event::Phase(Phase::Listening));
                }
                if held.is_none() && joined.is_none() {
                    joined = self.open_join();
                }
            }
        }
    }

    fn close(&self, hearer: &mut Hearer, speech: bool, samples: Vec<i16>, tries: Tries) {
        if speech {
            hearer.close(samples, tries);
            self.trace.mark("piece-closed");
        }
    }

    fn open_join(&self) -> Option<Opened> {
        let last = (*self.last.lock().unwrap_or_else(PoisonError::into_inner))?;
        let opened = self.replies.joins().open(last)?;
        self.trace.mark("join-opened");
        Some(opened)
    }

    fn leave(
        &self,
        held: Option<HeldRequest>,
        gate: &mut Gate,
        hearer: &mut Hearer,
        speaker: Option<Box<dyn Speaker>>,
        otherwise: Listened,
    ) -> Listened {
        let speech = gate.holds_speech();
        let quitting = self.seam.wanted() == Wanted::Shutdown;
        let record = match self.seam.wanted() {
            Wanted::Shutdown => {
                let quit_by = Instant::now() + PROMPT_QUIT_HEARING;
                self.close(hearer, speech, gate.take(), Tries::Once);
                hearer.record_by(quit_by)
            }
            Wanted::On | Wanted::Off => {
                self.close(hearer, speech, gate.take(), Tries::Twice);
                hearer.record()
            }
        };
        let decided = match (record.is_empty(), &held) {
            (true, None) => return otherwise,
            (true, Some(request)) => self.choose(&request.words, Mode::Request),
            (false, None) if quitting && record.unheard().is_some() => {
                Decided::Voyager(spoken::prompt(&record.text("")), Ack::None)
            }
            (false, _) => {
                let mode = (Mode::Request, held.is_some());
                self.decide(record, held.as_ref(), mode).1
            }
        };
        self.seam.report(Event::Status(Phase::Hearing, None));
        Listened::Turn(Turn {
            standing: self.voyager.standing(),
            decided,
            continues: None,
            speaker,
        })
    }

    fn hear_while_listening(
        &self,
        hearer: &mut Hearer,
        prefix: Option<&HeldRequest>,
        mode: (Mode, bool),
        microphone: &mut Box<dyn Frames>,
        gate: &mut Gate,
    ) -> Deciding {
        thread::scope(|scope| {
            let (send, decided) = mpsc::channel();
            scope.spawn(move || {
                let _ = send.send(self.decide(hearer.record(), prefix, mode));
            });
            let mut listening = true;
            let mut wait = FRAME_TIME;
            loop {
                match decided.recv_timeout(wait) {
                    Ok((words, decided)) => return Deciding::Decided(words, decided),
                    Err(RecvTimeoutError::Disconnected) => {
                        return Deciding::Decided(None, Decided::Nothing);
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                }
                listening &= self.seam.wanted() == Wanted::On;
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
        self.seam.report(Event::Status(Phase::SpeakingOpen, None));
        Stage::Playing(playing)
    }

    fn play_out(&self, stage: Stage, held: &mut Held) {
        let Stage::Playing(mut playing) = stage else {
            return;
        };
        self.seam.report(Event::Status(Phase::Speaking, None));
        while !playing.ended() {
            if self.seam.wanted() == Wanted::Shutdown {
                playing.cut();
                return;
            }
            playing.feed(held, self.trace);
            thread::sleep(PLAY_OUT_LOOK);
        }
        self.trace.mark("speech-ended");
    }

    fn after_cut(&self, hearer: &mut Hearer, held: &mut Held, at: usize) -> Stage {
        self.trace.mark("utterance-ended");
        self.seam.report(Event::Status(Phase::Hearing, None));
        let record = hearer.record();
        if let Some(fault) = record.unheard() {
            return Stage::Answering(Decided::Missed(fault));
        }
        let heard = record.text("");
        self.trace.mark_words("heard", &heard);
        if heard_nothing(&heard) {
            return self.play_from(held, at);
        }
        match interjection(&heard) {
            Interjection::Backchannel => self.play_from(held, at),
            Interjection::Stop => Stage::Listening,
            Interjection::Steer => {
                self.requests().deciding = Some(HeldRequest {
                    words: heard.clone(),
                });
                Stage::Answering(Decided::Voyager(
                    spoken::cut_off_prompt(held.piece(at), held.unheard(at), &heard),
                    Ack::None,
                ))
            }
        }
    }

    fn talk_over(
        &self,
        reply: Reply,
        mut microphone: Box<dyn Frames>,
        gate: &mut Gate,
        hearer: &mut Hearer,
    ) -> Talked {
        let mut held = Held::new(reply);
        self.trace.mark_words("speech-started", held.text());
        let mut stage = self.play_from(&mut held, 0);
        self.seam.report(Event::Chat(held.text().to_owned()));
        loop {
            match (self.seam.wanted(), stage) {
                (_, Stage::Answering(decided)) => {
                    return Talked::Away(Listened::Decided(decided));
                }
                (_, Stage::Listening) => {
                    self.seam
                        .report(Event::Status(Phase::Listening, held.failed.take()));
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
            let heard = gate.push(frame);
            if heard == Some(GateHeard::Piece) {
                let speech = gate.holds_speech();
                self.close(hearer, speech, gate.take_piece(), Tries::Twice);
            }
            stage = match stage {
                Stage::Playing(mut playing) => {
                    playing.feed(&mut held, self.trace);
                    if gate.speaking() {
                        let at = playing.cut();
                        self.trace.mark_words("speech-cut", held.piece(at));
                        self.seam.report(Event::Status(Phase::Listening, None));
                        Stage::Cut { at }
                    } else if playing.ended() {
                        self.trace.mark("speech-ended");
                        Stage::Listening
                    } else {
                        Stage::Playing(playing)
                    }
                }
                Stage::Cut { at } if heard == Some(GateHeard::Ended) => {
                    let speech = gate.holds_speech();
                    self.close(hearer, speech, gate.take(), Tries::Twice);
                    self.after_cut(hearer, &mut held, at)
                }
                waiting => waiting,
            };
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

    fn refused(&self, failure: &SendFailure) -> Option<Finish> {
        self.seam.report(Event::Chat(failure.reason.clone()));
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
                self.seam.report(Event::Phase(Phase::Listening));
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
                self.seam.report(Event::Chat(text.as_str().to_owned()));
                finish
            }
            Decided::Voyager(prompt, ack) => {
                self.trace.mark_words("acknowledgement-chosen", ack.key());
                let standing = match (&continues, standing) {
                    (Some(_), Standing::Working) => Standing::Idle,
                    (_, standing) => standing,
                };
                let held = acknowledge(standing, ack, turn);
                let (sounding, mut finish) = match held.phrase {
                    Some(phrase) if listening => (self.sound(phrase, speaker), None),
                    Some(phrase) => (None, self.play_acknowledgement(phrase, speaker)),
                    None => (None, None),
                };
                let sent = match held.send {
                    true => self.deliver(&prompt, continues),
                    false => Ok(()),
                };
                match sent {
                    Err(failure) => {
                        if let Some(playing) = sounding {
                            playing.wait();
                        }
                        self.finish(finish.take());
                        notice = Some(failure.reason.clone());
                        self.refused(&failure)
                    }
                    Ok(()) => {
                        if listening {
                            let phase = match sounding {
                                Some(_) => Phase::SpeakingOpen,
                                None => Phase::Listening,
                            };
                            self.seam.report(Event::Status(phase, notice));
                            return Acted::Listening(sounding);
                        }
                        finish
                    }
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
        loop {
            if self.seam.wanted() == Wanted::Off {
                self.seam.report(Event::Status(Phase::Ready, None));
                said_no_microphone = false;
                *self.last.lock().unwrap_or_else(PoisonError::into_inner) = None;
            }
            if self.seam.wait_while_off() == Wanted::Shutdown {
                return;
            }
            let floor = self.floor.hold();
            if self.seam.wanted() != Wanted::On {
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
                    self.seam.report(Event::Status(
                        Phase::NoMicrophone,
                        Some(format!("Can't hear the microphone: {reason}")),
                    ));
                    if !said_no_microphone {
                        said_no_microphone = true;
                        self.say_once(Phrase::NoMicrophone);
                    }
                    drop(floor);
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
    seam.report(Event::Status(Phase::Ready, None));
    let floor = Arc::new(Floor::default());
    let replies = ready.replies.clone();
    let headphones = match ready.talk_over {
        TalkOver::Auto => Headphones::probe(ready.audio.clone()),
        TalkOver::On | TalkOver::Off => Headphones::fixed(false),
    };
    voice_speaker::spawn(voice_speaker::Parts {
        speaking: ready.engine.clone(),
        clips: kept.clone(),
        audio: ready.audio.clone(),
        voyager: ready.voyager.clone(),
        replies: ready.replies,
        trace: ready.trace.clone(),
        floor: floor.clone(),
        seam: seam.clone(),
        talk_over: ready.talk_over,
    });
    Exchange {
        hearing: ready.engine.clone(),
        routing: ready.engine.as_ref(),
        speaking: ready.engine.as_ref(),
        clips: &kept,
        audio: ready.audio.as_ref(),
        voyager: ready.voyager.as_ref(),
        vocabulary: &ready.vocabulary,
        trace: &ready.trace,
        seam,
        floor: &floor,
        replies: &replies,
        last: Mutex::new(None),
        requests: Mutex::default(),
        talk_over: ready.talk_over,
        headphones: &headphones,
        turns: AtomicU64::new(0),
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

#[path = "voice_layer_join.rs"]
mod join;

#[cfg(test)]
#[path = "voice_layer_tests.rs"]
mod tests;

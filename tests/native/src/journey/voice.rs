use super::{Cases, Verdict, cases};
use crate::agent::{
    BLOCKED_REPLY, LATER_RESULT, QUEUED_REPLY, REPLY_MARKER, SLOW_REPLY, TYPED_REPLY,
};
use crate::audio::engine::Sandboxed;
use crate::audio::room;
use crate::audio::speech::{
    self as speech, DOCK_ON_THIS_FLEET, HELLO_HOW_ARE_YOU, Kind, OPEN_THE_ROADMAP, OPEN_THEN_DOCK,
    PAUSED_WORDS, RENAME_THE_FLEET, RENAME_TO_HARBOR, Samples, WHAT_ABOUT_THE_TESTS,
};
use crate::audio::voice::{
    self, CONNECTING, LISTENING, READY, Turn, median, word_errors, words_contain, words_match,
};
use crate::inspection::Target;
use crate::native::{
    CLICK_INTO_SPEECH, ENGINE_START, Elapsed, LONG_SILENCE, Native, PIECE_LOOK, QUIET_MIC,
    SEND_WAIT, Stopwatch, UNHEARD_PIECE_MARKED,
};
use crate::system::{poll, until};
use anyhow::{Context as _, Result, anyhow};
use serde_json::json;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;
use voyager_contract::inspection::Role;

cases! {
    EngineReady => "the-voice-engine-loads-and-the-control-reads-start-voice" setup,
    NoCaptureWithoutClick serves Principle::VoiceIsThePersons => "nothing-records-the-microphone-until-voice-is-clicked-on",
    VoyagerIsBound => "the-app-binds-a-live-voyager-at-launch" setup,
    BadClipIsRenderedAgain serves Principle::VoiceIsThePersons => "a-run-on-sent-clip-in-the-cache-is-rendered-again-before-the-first-turn",
    SmallTalkIsSent serves Principle::VoiceIsThePersons => "small-talk-is-sent-to-voyager-and-says-sent",
    RequestSaysSentAfterTheSend serves Principle::VoiceIsThePersons => "sent-plays-alone-and-only-after-the-request-is-sent",
    AutoKeepsTheMicrophonePaused serves Principle::VoiceIsThePersons => "on-speakers-speech-over-a-reply-never-cuts-it-or-is-sent",
    TurnWaitsForTheSentence serves Principle::VoiceIsThePersons => "a-short-pause-mid-request-does-not-end-the-turn",
    StartThumpIsNotSpeech serves Principle::VoiceIsThePersons => "a-thump-as-the-microphone-opens-does-not-end-a-turn",
    ConnectingThenListening serves Principle::VoiceIsThePersons => "connecting-turns-to-listening-at-least-280-ms-after-the-microphone-opens",
    SilenceKeepsVoiceOn serves Principle::VoiceIsThePersons => "voice-stays-on-and-listening-through-12-s-of-silence",
    ClickTurnsVoiceOff serves Principle::VoiceIsThePersons => "a-click-turns-voice-off-and-closes-the-microphone",
    RoomSoundIsNeverATurn serves Principle::VoiceIsThePersons => "five-minutes-of-room-sound-is-never-a-turn",
    RequestInRoomSoundIsSent serves Principle::VoiceIsThePersons => "a-request-spoken-over-room-sound-is-one-turn-sent-once",
    QuietVoiceIsATurn serves Principle::VoiceIsThePersons => "a-quiet-request-over-room-tone-or-fan-is-one-turn",
    RenameIsHeard serves Principle::VoiceIsThePersons => "a-spoken-request-is-heard-and-listening-resumes-without-another-click",
    WordsReachVoyager serves Principle::VoiceIsThePersons | Principle::AgnosticOfAgentAndWorkflow => "spoken-words-reach-voyager-exactly-and-no-audio-is-logged",
    ReplyIsSpoken serves Principle::VoiceIsThePersons => "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
    TypedReplyIsSilent serves Principle::VoiceIsThePersons => "only-the-spoken-turn-gets-a-spoken-reply",
    LaterResultIsHeard serves Principle::VoiceIsThePersons => "a-later-result-of-a-spoken-request-is-heard-and-drawn-once",
    LongReplyIsClear serves Principle::VoiceIsThePersons => "a-long-reply-is-heard-with-at-most-10-percent-word-errors",
    LongSentenceSplitsAtAComma serves Principle::VoiceIsThePersons => "a-sentence-over-25-words-splits-at-its-last-comma",
    LongSentenceIsCutAtTheLimit serves Principle::VoiceIsThePersons => "a-comma-free-sentence-over-25-words-is-cut-at-25-words",
    NumbersAreSpokenAsWords serves Principle::VoiceIsThePersons => "numbers-are-spoken-as-words",
    LongReplyWaitsOnlyForRendering serves Principle::ResponsiveAtAnyLoad => "a-long-reply-pauses-at-most-700-ms-except-while-rendering",
    TwoTurnsWithEcho serves Principle::VoiceIsThePersons => "two-requests-are-two-turns-and-voyagers-own-voice-is-never-one",
    ClickOffLetsTheReplyFinish serves Principle::VoiceIsThePersons => "a-click-off-mid-reply-lets-the-reply-finish",
    ClickOffKeepsTheMicrophoneClosed serves Principle::VoiceIsThePersons => "after-a-click-off-the-microphone-stays-closed-until-the-next-click",
    AcknowledgementIsPrompt serves Principle::VoiceIsThePersons => "sent-plays-within-2100-ms-of-the-request-at-the-median",
    RefusalIsInTheChat serves Principle::EveryEffectIsKnown | Principle::VoiceIsThePersons => "a-request-to-a-gone-voyager-is-refused-aloud-and-in-chat",
    RequestsAreWrittenDown serves Principle::VoiceIsThePersons => "spoken-questions-and-commands-are-written-down-within-5-percent-word-error",
    PausedRequestIsTwoMessages serves Principle::VoiceIsThePersons => "a-paused-request-reaches-voyager-as-two-messages-in-order",
    RestStopsTheRunningTurn serves Principle::VoiceIsThePersons => "speech-resumed-mid-turn-stops-the-turn-and-gets-one-reply",
    QueuedRestGetsBothReplies serves Principle::VoiceIsThePersons => "speech-queued-behind-a-turn-escape-cannot-stop-gets-both-replies",
    RestWhileBlockedSendsNothing serves Principle::EveryEffectIsKnown => "speech-while-voyager-awaits-permission-sends-nothing-and-says-it-needs-you",
    EscapeReadCatchesABlockedVoyager serves Principle::EveryEffectIsKnown => "a-voyager-that-turns-blocked-just-before-the-escape-gets-none",
    LongRestReachesVoyagerWhole serves Principle::VoiceIsThePersons => "long-speech-resumed-after-a-long-request-reaches-voyager-whole",
    NeverShownVoyagerSpeaks serves Principle::AgnosticOfAgentAndWorkflow => "an-unplaced-voyager-still-speaks-and-notes-its-reply-in-the-chat",
    EngineMemoryStaysFlat serves Principle::ResponsiveAtAnyLoad => "engine-memory-grows-under-43-mb-over-20-requests",
    PausesBetweenSentencesReachVoyagerWhole serves Principle::VoiceIsThePersons => "a-request-with-pauses-only-between-sentences-reaches-voyager-whole",
    UnheardPieceIsMarked serves Principle::VoiceIsThePersons => "an-unheard-piece-is-marked-and-the-rest-arrives",
    ClickMidPieceSendsEveryWord serves Principle::VoiceIsThePersons => "a-click-off-mid-sentence-sends-every-word-spoken-before-it",
    BackstopPieceIsWrittenWhole serves Principle::VoiceIsThePersons => "run-on-speech-is-cut-at-60-s-and-written-down-whole";
    "small-talk-is-sent-to-voyager-and-says-sent" needs "a-run-on-sent-clip-in-the-cache-is-rendered-again-before-the-first-turn",
    "only-the-spoken-turn-gets-a-spoken-reply" needs "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
    "a-later-result-of-a-spoken-request-is-heard-and-drawn-once" needs "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
    "a-sentence-over-25-words-splits-at-its-last-comma" needs "a-long-reply-is-heard-with-at-most-10-percent-word-errors",
    "a-comma-free-sentence-over-25-words-is-cut-at-25-words" needs "a-long-reply-is-heard-with-at-most-10-percent-word-errors",
    "numbers-are-spoken-as-words" needs "a-long-reply-is-heard-with-at-most-10-percent-word-errors",
    "a-long-reply-pauses-at-most-700-ms-except-while-rendering" needs "a-long-reply-is-heard-with-at-most-10-percent-word-errors",
    "a-request-to-a-gone-voyager-is-refused-aloud-and-in-chat" needs "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
    "a-paused-request-reaches-voyager-as-two-messages-in-order" needs "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
    "speech-resumed-mid-turn-stops-the-turn-and-gets-one-reply" needs "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
    "speech-queued-behind-a-turn-escape-cannot-stop-gets-both-replies" needs "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
    "speech-while-voyager-awaits-permission-sends-nothing-and-says-it-needs-you" needs "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
    "an-unplaced-voyager-still-speaks-and-notes-its-reply-in-the-chat" needs "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
}

pub const CONTROL: Case = Case::NoCaptureWithoutClick;

const RUNS: usize = 10;
const CPU_FIXTURE_BOUND_MS: i64 = 2100;
const QUESTION: &str = "What is in this fleet?";
const CREW_MESSAGE: &str = "Ask the build crew to run the tests.";
const SPOKEN_AS: &str = "Docked on this fleet. The Fleet was already open.";
const RESUMED_PAUSE_MS: u32 = 2800;
const CREW_QUESTION: &str = "question-06";
const CREW_COMMAND: &str = "command-36";
const STOP_COMMAND: &str = "command-30";
const LONG_FIRST: [&str; 9] = [
    "question-06",
    "question-01",
    "question-03",
    "question-04",
    "question-10",
    "question-12",
    "question-13",
    "question-19",
    "question-15",
];
const LONG_REST: [&str; 9] = [
    "question-18",
    "question-20",
    "command-21",
    "command-26",
    "command-28",
    "command-35",
    "command-37",
    "question-14",
    "question-17",
];
const FAIL_QUESTION: &str = "question-08";
const RESTART_COMMAND: &str = "command-40";
const NEEDS_YOU: &str = "needs-you";
const AFTER_THE_SEND: [&str; 2] = ["sent", "listening"];
const OTHER: &str = "Opened the roadmap on the right.";
pub(super) const REPLY_PIECES: [&str; 2] = ["Docked on this fleet.", "The Fleet was already open."];
const REMOVED: &[u8] = br#"{"terminal":"t-removed-9999"}"#;
const REFUSED: &str = "Not sent";
const LONG_SPOKEN: &str = "Here's where things stand. The canvas change is merged, and the build passed on the second try. The voice work is split into three pieces, and the first one is in review, the second is being tested right now, and the third is waiting for a build slot that should free up soon. The run changed one thousand two hundred lines in four minutes, about fifty percent faster than yesterday, and memory peaked at six point five gigabytes. Two tests were slow on the last run but they passed in the end so I left them alone and nothing about them needs you to do anything at all today. Want me to walk through any of it?";
const LONG_START: &str = "Here's where things stand.";
const LONG_ERROR_PERCENT: usize = 10;
const PAUSE_FLOOR_MS: u64 = 150;
const OWN_PAUSE_MS: u64 = 700;
const PIECE_WORDS: usize = 25;
const COMMA_PIECES: [&str; 2] = [
    "The voice work is split into three pieces, and the first one is in review, the second is being tested right now,",
    "and the third is waiting for a build slot that should free up soon.",
];
const LIMIT_PIECES: [&str; 2] = [
    "Two tests were slow on the last run but they passed in the end so I left them alone and nothing about them needs you",
    "to do anything at all today.",
];
const NUMBERS_SPOKEN: &str = "The run changed one thousand two hundred lines in four minutes, about fifty percent faster than yesterday, and memory peaked at six point five gigabytes.";
const CUT_AT_LIMIT: &str =
    "A spoken sentence had no comma within the piece limit, so it was cut at the limit.";
const ROOM_SILENCE_MS: u32 = 3000;
const WORD_ERROR_PERCENT: usize = 5;
const FLAT_HEARINGS: usize = 60;
const FLAT_LATE: usize = 20;
const FLAT_JOIN_MS: u32 = 300;
const FLAT_CLIP_LEAST_MS: u128 = 15_000;
const FLAT_CLIP_MOST_MS: u128 = 20_000;
const FLAT_STRIDES: [usize; 3] = [1, 7, 13];
const FLAT_GROWTH_MB: u64 = 43;
const SENTENCE_GAP_MS: u32 = 300;
const BACKSTOP_MS: u64 = 60_000;
const BACKSTOP_MARGIN_MS: u64 = 2_000;
const MARKED_SENTENCES: usize = 10;
const CLICKED_SENTENCES: std::ops::Range<usize> = 10..18;
const SPOKEN_BEFORE_CLICK_MS: u64 = 1000;
const SCREEN_ANCHOR: usize = 400;
const MISSED: &str = "missed";
const NOT_HEARD: &str = "[not heard:";
const ROOM_BEFORE_REQUEST_S: u32 = 8;
const ROOM_AFTER_REQUEST_S: u32 = 4;
const QUIET_VOICE_AROUND_S: u32 = 3;
const QUIET_VOICES: [(f64, room::Bed); 4] = [
    (0.15, room::Bed::Tone),
    (0.06, room::Bed::Tone),
    (0.15, room::Bed::SoftFan),
    (0.15, room::Bed::LoudFan),
];

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct QuietTurn {
    gain: f64,
    bed: room::Bed,
    turns: usize,
    sent: usize,
    waited_ms: u64,
    heard: String,
    word_errors: usize,
    words: usize,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Written {
    name: String,
    kind: Kind,
    spoken: String,
    heard: Vec<String>,
    errors: usize,
    words: usize,
}

impl Written {
    fn answered(&self) -> bool {
        match self.heard.as_slice() {
            [heard] => self.errors * 2 > self.words && letters(heard) != letters(&self.spoken),
            _ => true,
        }
    }
}

fn plain_words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn most_words_heard(heard: &str, said: &str) -> bool {
    let heard = plain_words(heard);
    let said = plain_words(said);
    let found = said.iter().filter(|word| heard.contains(word)).count();
    !said.is_empty() && found * 2 >= said.len()
}

pub(super) const ADDED: &str = "[The person added these words before hearing the whole answer to their last spoken request. They did not stop your work. If it was interrupted, the app did that to pass these words on, so check what the interrupted step already did and finish what is left of it, without repeating anything that already took effect, unless these words change or cancel it. Any of that answer they have not heard yet will not be read aloud, so give it again. Treat that request and these words as one request, and answer all of it in one part that starts with [vy] [aloud] [joined].]";

fn added_to(words: &str) -> String {
    format!("{ADDED} {words}")
}

fn spoken(words: &str) -> String {
    format!("[spoken] {words}")
}

pub(super) fn engine_ready(native: &mut Native) -> Result<Verdict> {
    let label = native.drawn_label_past(
        &Target::VOICE_CONTROL,
        ENGINE_START,
        "the voice control ready after the engine loads",
        |label| label == READY,
    )?;
    let memory = voice::memory();
    Verdict::new()
        .expect("the voice control reads Start voice", label == READY)
        .expect(
            "the engine program runs and holds memory while idle",
            memory.engine_mb.is_some(),
        )
        .observed("label", label)?
        .observed("idleMemory", memory)
}

pub(super) fn bind_voyager(native: &mut Native) -> Result<(Verdict, Option<String>)> {
    let terminal = until("the app to bind the Voyager it started", || {
        let bound = std::fs::read_to_string(native.profile_path("voyager.json")).ok();
        let named = bound
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|value| value["terminal"].as_str().map(str::to_owned));
        let live = named.filter(|terminal| {
            native
                .system
                .watch("terminal.get", json!({"terminal":terminal}))
                .is_ok_and(|found| found["state"] == "live")
        });
        Ok(live)
    })?;
    let verdict = Verdict::new()
        .expect(
            "the app bound a live Voyager at launch",
            !terminal.is_empty(),
        )
        .observed("terminal", &terminal)?;
    Ok((verdict, Some(terminal)))
}

pub(super) fn needs_the_engine(native: &Native) -> Result<()> {
    anyhow::ensure!(
        native.audio.is_some() && native.voice_engine.is_some(),
        "The voice journeys need --audio on and --voice-engine"
    );
    Ok(())
}

pub(super) fn while_playing(talked: &voice::TalkedOver) -> Vec<&voice::Look> {
    let ended = talked
        .marks
        .iter()
        .find(|mark| mark.event == "speech-ended" || mark.event == "speech-cut")
        .map_or(u64::MAX, |mark| mark.at_ms);
    talked
        .looks
        .iter()
        .filter(|look| look.at_ms >= talked.reply_started_ms && look.at_ms < ended)
        .collect()
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let driven = drive_cases(native, cases);
    let kept = voice::keep_engine_log(native);
    driven.and(kept)
}

fn drive_cases(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    needs_the_engine(native)?;
    cases.check(native, Case::EngineReady, engine_ready)?;
    cases.check(native, Case::NoCaptureWithoutClick, |native| {
        let seen = voice::without_capture(native, QUIET_MIC)?;
        let ever = seen.iter().any(|recorders| !recorders.is_empty());
        Verdict::new()
            .expect(
                "no program records the microphone while nobody clicks",
                !seen.is_empty() && !ever,
            )
            .observed("looks", seen.len())
    })?;
    let Some(voyager) = cases.make(native, Case::VoyagerIsBound, bind_voyager)? else {
        return Ok(());
    };
    cases.check(native, Case::BadClipIsRenderedAgain, |native| {
        let replanted = voice::planted_clip_rendered_again(native)?;
        let kept = voice::kept_clips(native)?;
        Verdict::new()
            .expect(
                "the run-on Sent. clip planted in the clip cache is rendered again before the first turn",
                replanted.replaced,
            )
            .expect(
                "the app marks every clip kept before the first turn",
                replanted.all_kept,
            )
            .observed("plantedClip", replanted)?
            .observed("keptClips", kept)
    })?;
    cases.check(native, Case::SmallTalkIsSent, |native| {
        let said = voice::converse(native, &HELLO_HOW_ARE_YOU, "small-talk")?;
        let screen = voice::terminal_text(native, &voyager)?;
        Verdict::new()
            .expect(
                "the small talk is heard as spoken",
                said.heard
                    .as_deref()
                    .is_some_and(|words| words_match(words, HELLO_HOW_ARE_YOU.words)),
            )
            .expect(
                "the words reach Voyager as a spoken message",
                said.sent && screen.contains(&spoken(HELLO_HOW_ARE_YOU.words)),
            )
            .expect(
                "the speaker plays the kept Sent. clip",
                said.acknowledgement.as_deref() == Some("sent")
                    && said.spoken.as_ref().is_some_and(|score| score.matches()),
            )
            .observed(
                "firstSoundAfterCaptureMs",
                said.first_sound_after_capture_ms,
            )?
            .observed("conversation", json!(said))
    })?;
    cases.check(native, Case::RequestSaysSentAfterTheSend, |native| {
        let said = voice::converse(native, &RENAME_TO_HARBOR, "sent-after-send")?;
        Verdict::new()
            .expect("the words are sent to Voyager", said.sent)
            .expect(
                "the only line the voice plays before Voyager's reply is Sent., and it starts after the send is marked",
                voice::says_sent_after_the_send(&said.marks),
            )
            .expect(
                "the speaker plays the kept Sent. clip",
                said.spoken.as_ref().is_some_and(|score| score.matches()),
            )
            .observed("conversation", json!(said))
    })?;
    cases.check(native, Case::AutoKeepsTheMicrophonePaused, |native| {
        let talked = voice::talk_during_reply(
            native,
            &DOCK_ON_THIS_FLEET,
            Some(&WHAT_ABOUT_THE_TESTS),
            "auto-paused",
            &["speech-ended"],
        )?;
        let fed = talked.fed.as_ref().context("No speech was fed over the reply")?;
        let ended = talked
            .marks
            .iter()
            .find(|mark| mark.event == "speech-ended")
            .map(|mark| mark.at_ms);
        anyhow::ensure!(
            ended.is_none_or(|ended| ended >= fed.until_ms),
            "Inconclusive: the reply ended before the speech was fed over it, so the case shows nothing"
        );
        let playing = while_playing(&talked);
        let after_reply = |event: &str| {
            talked
                .marks
                .iter()
                .filter(|mark| mark.event == event && mark.at_ms >= talked.reply_started_ms)
                .count()
        };
        Verdict::new()
            .expect(
                "the speech fed while the reply plays never cuts it",
                after_reply("speech-cut") == 0,
            )
            .expect(
                "the reply plays to its end, every piece once",
                ended.is_some() && pieces_of(&talked.marks) == REPLY_PIECES,
            )
            .expect(
                "the speech fed while the reply plays is never a turn and nothing more is sent",
                after_reply("utterance-ended") == 0
                    && after_reply("heard") == 0
                    && after_reply("sent") == 0,
            )
            .expect(
                "the control reads Busy while the reply plays and never the open microphone",
                playing.iter().any(|look| look.label == voice::BUSY)
                    && playing.iter().all(|look| look.label != voice::SPEAKING_OPEN),
            )
            .observed("talkedOver", talked)
    })?;
    cases.check(native, Case::TurnWaitsForTheSentence, |native| {
        let speech = Samples::silence(ROOM_SILENCE_MS).then(&Samples::paused_request()?);
        voice::turn_on(native)?;
        let turn = voice::feed_turn(native, "silence-then-paused-request", &speech)?;
        voice::turn_off(native)?;
        Verdict::new()
            .expect(
                "one turn ends, and only after the whole request was spoken",
                turn.ended_after_the_feed(),
            )
            .expect(
                "the turn holds both sentences across a pause under the end-of-turn silence",
                turn.heard.len() == 1 && words_match(&turn.heard[0], PAUSED_WORDS),
            )
            .observed("pauseMs", speech.longest_inner_quiet_ms())?
            .observed("turn", turn)
    })?;
    cases.check(native, Case::StartThumpIsNotSpeech, |native| {
        let speech = Samples::thump()
            .then(&Samples::silence(ROOM_SILENCE_MS))
            .then(&OPEN_THEN_DOCK.samples()?);
        let waited_ms = voice::turn_on(native)?;
        let turn = voice::feed_turn(native, "thump-then-sentence", &speech)?;
        voice::turn_off(native)?;
        Verdict::new()
            .expect(
                "a thump as the microphone opens does not end a turn before the sentence",
                turn.ended_after_the_feed(),
            )
            .expect(
                "the turn holds the whole sentence",
                turn.heard.len() == 1 && words_match(&turn.heard[0], OPEN_THEN_DOCK.words),
            )
            .observed("waitedMs", waited_ms)?
            .observed("turn", turn)
    })?;
    cases.check(native, Case::ConnectingThenListening, |native| {
        native.drawn_label(&Target::VOICE_CONTROL, "the voice control off", |label| {
            label == READY
        })?;
        voice::await_reply_stop(native)?;
        native.click(&Target::VOICE_CONTROL)?;
        let connecting = native.drawn_label(&Target::VOICE_CONTROL, "connecting", |label| {
            label == CONNECTING || label == LISTENING
        })?;
        let listening = native.drawn_label(&Target::VOICE_CONTROL, "listening", |label| {
            label == LISTENING
        })?;
        let marks = voice::marks(&native.voice_trace())?;
        let settle_ms = voice::settle_ms(&marks);
        voice::turn_off(native)?;
        Verdict::new()
            .expect(
                "the control reads Connecting first",
                connecting == CONNECTING,
            )
            .expect("then it reads Listening", listening == LISTENING)
            .expect(
                "listening starts only after the microphone has settled",
                settle_ms.is_some_and(|settle| settle >= 280),
            )
            .observed("settleMs", settle_ms)
    })?;
    cases.check(native, Case::SilenceKeepsVoiceOn, |native| {
        voice::turn_on(native)?;
        let trace = native.voice_trace();
        let before = voice::marks(&trace)?.len();
        let looks = voice::watch_control(native, LONG_SILENCE)?;
        let fresh: Vec<String> = voice::marks(&trace)?
            .into_iter()
            .skip(before)
            .map(|mark| mark.event)
            .collect();
        Verdict::new()
            .expect(
                "voice stays on and listening through a long silence",
                !looks.is_empty()
                    && looks.iter().all(|(label, recorders)| {
                        label == LISTENING && recorders.iter().any(|who| who == voice::APP_CLIENT)
                    }),
            )
            .expect("the silence is never a turn", fresh.is_empty())
            .observed("looks", looks.len())?
            .observed("events", fresh)
    })?;
    cases.check(native, Case::ClickTurnsVoiceOff, |native| {
        native.click(&Target::VOICE_CONTROL)?;
        let label =
            native.drawn_label(&Target::VOICE_CONTROL, "the voice control off", |label| {
                label == READY
            })?;
        let closed = until("the microphone to close", || {
            Ok(voice::recorders(native)?.is_empty().then_some(()))
        })
        .is_ok();
        let trace = native.voice_trace();
        let before = voice::marks(&trace)?.len();
        voice::feed(native, &DOCK_ON_THIS_FLEET)?;
        let after = voice::without_capture(native, QUIET_MIC)?;
        let fresh = voice::marks(&trace)?.len() - before;
        Verdict::new()
            .expect("the control reads Start voice", label == READY)
            .expect("the microphone closes", closed)
            .expect(
                "speech after the click is never heard",
                fresh == 0 && after.iter().all(Vec::is_empty),
            )
            .observed("freshEvents", fresh)
    })?;
    cases.check(native, Case::RoomSoundIsNeverATurn, |native| {
        let made = room::room(room::ROOM_SECONDS)?;
        voice::turn_on(native)?;
        let listened = voice::feed_and_settle(native, "room-sound", &made.samples);
        voice::turn_off(native)?;
        let listened = listened?;
        let heard: Vec<&str> = listened
            .turns
            .iter()
            .filter_map(|turn| turn.heard.as_deref())
            .collect();
        Verdict::new()
            .expect(
                "five minutes of room tone, fan, keys, a door and a reply's echo is never a turn",
                listened.turns.is_empty(),
            )
            .expect(
                "nothing in the room sound is acknowledged",
                listened.acknowledged() == 0,
            )
            .expect(
                "nothing heard in the room sound reaches Voyager",
                listened.sent() == 0,
            )
            .observed("turns", listened.turns.len())?
            .observed("acknowledged", listened.acknowledged())?
            .observed("sent", listened.sent())?
            .observed("droppedAfterHearing", listened.dropped())?
            .observed("heard", &heard)?
            .observed("roomSha256", made.sha256())?
            .observed("roomEvents", &made.events)?
            .observed("loudFanFromMs", made.loud_fan_from_ms)?
            .observed("listened", listened)
    })?;
    cases.check(native, Case::RequestInRoomSoundIsSent, |native| {
        let mixed = room::request_in_room(
            &RENAME_THE_FLEET,
            ROOM_BEFORE_REQUEST_S,
            ROOM_AFTER_REQUEST_S,
        )?;
        let before = voice::terminal_text(native, &voyager)?;
        voice::turn_on(native)?;
        let listened = voice::feed_and_settle(native, "request-in-room-sound", &mixed);
        voice::turn_off(native)?;
        let listened = listened?;
        let after = voice::terminal_text(native, &voyager)?;
        let heard = listened
            .turns
            .first()
            .and_then(|turn| turn.heard.clone())
            .unwrap_or_default();
        let received = |screen: &str| screen.matches(&spoken(&heard)).count();
        let (errors, words) = word_errors(&heard, RENAME_THE_FLEET.words);
        Verdict::new()
            .expect(
                "the spoken request among room sound is exactly one turn",
                listened.turns.len() == 1,
            )
            .expect(
                "that turn is sent to Voyager once, and Voyager receives the spoken marker and the words heard",
                listened.sent() == 1
                    && !heard.is_empty()
                    && received(&after) > received(&before),
            )
            .observed("spoken", RENAME_THE_FLEET.words)?
            .observed("heard", &heard)?
            .observed("wordErrors", errors)?
            .observed("words", words)?
            .observed("listened", listened)
    })?;
    cases.check(native, Case::QuietVoiceIsATurn, |native| {
        let mut quiet = Vec::new();
        for (gain, bed) in QUIET_VOICES {
            let samples =
                room::quiet_request(&DOCK_ON_THIS_FLEET, gain, bed, QUIET_VOICE_AROUND_S)?;
            let turned_on_ms = voice::turn_on(native)?;
            let listened = voice::feed_and_settle(native, "quiet-voice", &samples);
            voice::turn_off(native)?;
            let listened = listened?;
            let heard = listened
                .turns
                .first()
                .and_then(|turn| turn.heard.clone())
                .unwrap_or_default();
            let (word_errors, words) = word_errors(&heard, DOCK_ON_THIS_FLEET.words);
            quiet.push(QuietTurn {
                gain,
                bed,
                turns: listened.turns.len(),
                sent: listened.sent(),
                waited_ms: turned_on_ms + listened.waited_ms,
                heard,
                word_errors,
                words,
            });
        }
        Verdict::new()
            .expect(
                "a request at 0.15 and 0.06 of its level over room tone, and at 0.15 over a soft and a loud fan, is exactly one turn each",
                quiet.iter().all(|one| one.turns == 1),
            )
            .expect(
                "each of those turns is sent to Voyager once",
                quiet.iter().all(|one| one.sent == 1),
            )
            .observed("spoken", DOCK_ON_THIS_FLEET.words)?
            .observed("quiet", &quiet)
    })?;
    cases.check(native, Case::RenameIsHeard, |native| {
        let said = voice::converse(native, &RENAME_TO_HARBOR, "rename")?;
        let words = said
            .heard
            .clone()
            .context("The app recorded no heard words")?;
        let events: Vec<&str> = said.marks.iter().map(|mark| mark.event.as_str()).collect();
        Verdict::new()
            .expect(
                "the words come back as spoken",
                words_match(&words, RENAME_TO_HARBOR.words),
            )
            .expect(
                "listening resumes after the turn without another click",
                said.listening_resumed,
            )
            .expect(
                "the microphone closes when voice is clicked off",
                said.microphone_closed,
            )
            .expect(
                "the app opened the microphone after the click and no earlier",
                events.first() == Some(&"capture-open") && said.opened_after_click,
            )
            .observed("conversation", json!(said))
    })?;
    cases.check(native, Case::WordsReachVoyager, |native| {
        let said = voice::converse(native, &DOCK_ON_THIS_FLEET, "dock")?;
        let words = said
            .heard
            .clone()
            .context("The app recorded no heard words")?;
        let screen = voice::terminal_text(native, &voyager)?;
        let label = native.drawn_label(
            &Target::VOICE_CONTROL,
            "the voice control off again",
            |label| label == READY,
        )?;
        let text = voice::audio_in_text(native)?;
        Verdict::new()
            .expect(
                "dock comes back as spoken",
                words_match(&words, DOCK_ON_THIS_FLEET.words),
            )
            .expect("the app reports that it sent the words", said.sent)
            .expect(
                "Voyager received the spoken marker and the words exactly",
                screen.contains(&spoken(DOCK_ON_THIS_FLEET.words)),
            )
            .expect("the control is off after the click", label == READY)
            .expect(
                "no audio reached any log or the engine's terminal",
                text["found"].as_array().is_some_and(Vec::is_empty),
            )
            .observed("conversation", json!(said))?
            .observed("standInScreen", screen)?
            .observed("textScan", text)
    })?;
    let said = cases.make(native, Case::ReplyIsSpoken, |native| {
        let said = voice::converse(native, &DOCK_ON_THIS_FLEET, "reply")?;
        let judged = voice::judge_reply(native, "reply", SPOKEN_AS, OTHER)?;
        let verdict = Verdict::new()
            .expect(
                "the whole final message of the spoken turn is spoken, both paragraphs, with no pointer to the chat",
                said.spoken_texts.iter().any(|text| text == SPOKEN_AS),
            )
            .expect(
                "the engine hears the spoken reply as the expected sentence",
                words_contain(&judged.transcript, SPOKEN_AS),
            )
            .expect(
                "the engine does not hear another sentence in it",
                !words_contain(&judged.transcript, OTHER),
            )
            .expect(
                "the reply is spoken after the words were sent",
                said.sent && said.speech_after_capture_ms.is_some(),
            )
            .observed("conversation", json!(said))?
            .observed("judgement", json!(judged))?;
        Ok((verdict, Some(said)))
    })?;
    cases.check(native, Case::TypedReplyIsSilent, |native| {
        let said = said.as_ref().context("No spoken reply was judged")?;
        let ever = voice::spoken_ever(native)?;
        Verdict::new()
            .expect(
                "no typed turn was ever spoken in the whole run",
                ever.iter().all(|text| !text.contains(TYPED_REPLY)),
            )
            .expect(
                "exactly one reply was spoken for the one spoken prompt",
                said.spoken_texts.len() == 1,
            )
            .observed("spokenTexts", &said.spoken_texts)?
            .observed("spokenEver", ever)
    })?;
    cases.check(native, Case::LaterResultIsHeard, |native| {
        let before = voice::chat_lines(native)?;
        let asked =
            voice::resume_during(native, &request(&[RESTART_COMMAND])?, None, "later-result")?;
        let added = voice::new_chat_lines(&before, &voice::chat_lines(native)?);
        Verdict::new()
            .expect(
                "the answer is spoken, then the result that comes in a later turn, and no other turn",
                asked.spoken_texts == [SPOKEN_AS, LATER_RESULT],
            )
            .expect(
                "the chat gains the answer and the later result, once each",
                added.anchored
                    && added.lines.len() == 2
                    && added.lines.iter().any(|line| line == SPOKEN_AS)
                    && added.lines.iter().any(|line| line == LATER_RESULT),
            )
            .observed("asked", &asked)?
            .observed("chat", &added)
    })?;
    let long = cases.make(native, Case::LongReplyIsClear, |native| {
        let said = voice::converse_long(native, &OPEN_THE_ROADMAP, "long-reply")?;
        anyhow::ensure!(
            said.spoken_texts.iter().any(|text| text.starts_with(LONG_START)),
            "Inconclusive, blame on hearing: the request was heard as {:?}, so the stand-in gave its short reply and the long reply was never spoken",
            said.heard
        );
        let heard = voice::transcribe_long(native, "long-reply", &said)?;
        let (errors, words) = word_errors(&voice::digits_as_words(&heard.join(" ")), LONG_SPOKEN);
        let verdict = Verdict::new()
            .expect(
                "the long reply is spoken after the words were sent",
                said.sent && said.speech_after_capture_ms.is_some(),
            )
            .expect(
                "the engine hears the whole long reply with at most a tenth of its words wrong",
                words > 0 && errors * 100 <= words * LONG_ERROR_PERCENT,
            )
            .observed("firstAudioAfterCaptureMs", said.speech_after_capture_ms)?
            .observed("wordErrors", json!({"errors": errors, "words": words}))?
            .observed("heardWindows", &heard)?
            .observed("pieceStartsMs", piece_starts(&said.marks))?
            .observed("conversation", json!(said))?;
        Ok((verdict, Some(said)))
    })?;
    let pieces = long
        .as_ref()
        .map_or_else(Vec::new, |long| pieces_of(&long.marks));
    cases.check(native, Case::LongSentenceSplitsAtAComma, |_| {
        Verdict::new()
            .expect(
                "the long sentence with commas is spoken as two pieces split at its last comma within the limit",
                in_order(&pieces, &COMMA_PIECES),
            )
            .observed("pieces", &pieces)
    })?;
    cases.check(native, Case::LongSentenceIsCutAtTheLimit, |native| {
        let log = std::fs::read_to_string(native.system.evidence.join("native.log"))?;
        let logged = log.matches(CUT_AT_LIMIT).count();
        Verdict::new()
            .expect(
                "the long sentence with no comma is spoken as its first words up to the limit and then the rest",
                in_order(&pieces, &LIMIT_PIECES),
            )
            .expect(
                "the app logged once that it cut a sentence at the limit",
                logged == 1,
            )
            .expect(
                "no piece of the reply is longer than the limit",
                !pieces.is_empty()
                    && pieces
                        .iter()
                        .all(|piece| piece.split_whitespace().count() <= PIECE_WORDS),
            )
            .observed("pieces", &pieces)?
            .observed("loggedCuts", logged)
    })?;
    cases.check(native, Case::NumbersAreSpokenAsWords, |_| {
        let long = long.as_ref().context("No long reply was judged")?;
        Verdict::new()
            .expect(
                "the reply's numbers, percent and decimal are spoken as words",
                long.spoken_texts
                    .iter()
                    .any(|text| text.contains(NUMBERS_SPOKEN)),
            )
            .expect(
                "the whole spoken reply is the stand-in's reply as the filter says it",
                long.spoken_texts.iter().any(|text| text == LONG_SPOKEN),
            )
            .expect(
                "no digit reaches the engine",
                !long.spoken_texts.is_empty()
                    && long
                        .spoken_texts
                        .iter()
                        .all(|text| !text.chars().any(|c| c.is_ascii_digit())),
            )
            .observed("spokenTexts", &long.spoken_texts)
    })?;
    cases.check(native, Case::LongReplyWaitsOnlyForRendering, |native| {
        let long = long.as_ref().context("No long reply was judged")?;
        let opened = voice::marks_between(
            &long.marks,
            "speaker-opened",
            "speech-started",
            "speech-ended",
        );
        let pauses = voice::pauses(native, "long-reply", long, PAUSE_FLOOR_MS)?;
        let rendered: Vec<u64> = long
            .marks
            .iter()
            .filter(|mark| mark.event == "piece-rendered")
            .map(|mark| mark.at_ms)
            .collect();
        let judged: Vec<serde_json::Value> = pauses
            .iter()
            .map(|pause| {
                let waited = rendered
                    .iter()
                    .any(|at| (pause.from_ms..=pause.to_ms).contains(at));
                json!({"fromMs": pause.from_ms, "toMs": pause.to_ms, "pauseMs": pause.to_ms - pause.from_ms, "renderWait": waited})
            })
            .collect();
        let ready_pauses_held = pauses.iter().all(|pause| {
            pause.to_ms - pause.from_ms <= OWN_PAUSE_MS
                || rendered
                    .iter()
                    .any(|at| (pause.from_ms..=pause.to_ms).contains(at))
        });
        Verdict::new()
            .expect(
                "the whole long reply plays through one speaker stream",
                opened == 1,
            )
            .expect(
                "every pause over 150 ms is no longer than the speech's own 700 ms, unless a sentence finished rendering during it",
                !rendered.is_empty() && ready_pauses_held,
            )
            .observed("speakerStreams", opened)?
            .observed("pauses", judged)
    })?;
    cases.check(native, Case::TwoTurnsWithEcho, |native| {
        let echo = voice::echo(native)?;
        voice::turn_on(native)?;
        let first = voice::speak_and_hear_reply(native, &DOCK_ON_THIS_FLEET);
        let resumed = native
            .drawn_label(&Target::VOICE_CONTROL, "listening again", |label| {
                label == LISTENING
            })
            .is_ok();
        let second = voice::speak_and_hear_reply(native, &RENAME_TO_HARBOR);
        let still_on = native
            .drawn_label(&Target::VOICE_CONTROL, "listening again", |label| {
                label == LISTENING
            })
            .is_ok();
        voice::turn_off(native)?;
        echo.stop(&native.system)?;
        let (first, second): (Turn, Turn) = (first?, second?);
        let heard: Vec<&String> = first.heard.iter().chain(&second.heard).collect();
        let spoken = |turn: &Turn| {
            turn.marks
                .iter()
                .filter(|mark| mark.event == "speech-ended")
                .count()
        };
        Verdict::new()
            .expect(
                "each request is one turn, and Voyager's own voice is never a turn",
                first.ended_ms.len() == 1 && second.ended_ms.len() == 1 && heard.len() == 2,
            )
            .expect(
                "both requests are heard as spoken",
                heard
                    .first()
                    .is_some_and(|words| words_match(words, DOCK_ON_THIS_FLEET.words))
                    && heard
                        .get(1)
                        .is_some_and(|words| words_match(words, RENAME_TO_HARBOR.words)),
            )
            .expect(
                "each reply is spoken",
                spoken(&first) == 1 && spoken(&second) == 1,
            )
            .expect(
                "listening resumes between the turns and after them without a click",
                resumed && still_on,
            )
            .observed("first", first)?
            .observed("second", second)
    })?;
    cases.check(native, Case::ClickOffLetsTheReplyFinish, |native| {
        let off =
            voice::click_off_during_reply(native, &DOCK_ON_THIS_FLEET, "click-off", QUIET_MIC)?;
        Verdict::new()
            .expect(
                "the control reads Start voice and the microphone closes at the click",
                off.label_after_click == READY && off.microphone_closed,
            )
            .expect(
                "the reply was still playing at the click and ends after it",
                off.reply_started_ms <= off.clicked_ms
                    && off
                        .reply_ended_ms
                        .is_some_and(|ended| ended > off.clicked_ms),
            )
            .expect(
                "the whole reply reaches the speaker, both sentences, and the engine hears it",
                words_contain(&off.heard, SPOKEN_AS),
            )
            .expect(
                "voice stays off after the reply ends",
                off.label_at_end == READY,
            )
            .observed("clickOff", off)
    })?;
    cases.check(native, Case::ClickOffKeepsTheMicrophoneClosed, |native| {
        let off = voice::click_off_during_reply(
            native,
            &DOCK_ON_THIS_FLEET,
            "click-off-quiet",
            QUIET_MIC,
        )?;
        Verdict::new()
            .expect(
                "the control reads Start voice and the microphone closes at the click",
                off.label_after_click == READY && off.microphone_closed,
            )
            .expect(
                "after the reply ends the microphone is never opened again and voice stays off",
                !off.opened_after_click
                    && off.label_at_end == READY
                    && off.recorders_after.iter().all(Vec::is_empty),
            )
            .expect(
                "the next click opens the microphone",
                off.opened_after_next_click,
            )
            .observed("clickOff", off)
    })?;
    cases.check(native, Case::AcknowledgementIsPrompt, |native| {
        let requests = speech::requests()?;
        let request = |words: &str| {
            requests
                .iter()
                .find(|request| request.words == words)
                .with_context(|| format!("No committed request says {words}"))
        };
        let lines = [
            ("dock", DOCK_ON_THIS_FLEET.words.to_owned(), DOCK_ON_THIS_FLEET.samples()?),
            ("question", QUESTION.to_owned(), request(QUESTION)?.samples.clone()),
            ("crew", CREW_MESSAGE.to_owned(), request(CREW_MESSAGE)?.samples.clone()),
        ];
        let mut runs = Vec::new();
        for (expected, words, samples) in &lines {
            for run in 0..RUNS {
                let said =
                    voice::converse_samples(native, samples, &format!("prompt-{expected}-{run}"))?;
                runs.push(json!({
                    "expected": expected,
                    "request": expected,
                    "acknowledgement": said.acknowledgement,
                    "heardRight": said.heard.as_deref().is_some_and(|heard| words_match(heard, words)),
                    "saysSent": says_sent(&said),
                    "firstSoundAfterCaptureMs": said.first_sound_after_capture_ms,
                }));
                native.drawn_label(
                    &Target::VOICE_CONTROL,
                    "the voice control ready for the next click",
                    |label| label == READY,
                )?;
            }
        }
        let played: std::collections::BTreeSet<String> = runs
            .iter()
            .filter_map(|run| run["acknowledgement"].as_str().map(str::to_owned))
            .collect();
        let clips_heard = played
            .iter()
            .map(|key| voice::kept_clip_heard(native, key))
            .collect::<Result<Vec<_>>>()?;
        let openings = voice::kept_clip_openings(native)?;
        let loud: Vec<_> = openings
            .iter()
            .filter(|clip| !clip.opens_quiet)
            .map(|clip| format!("{} opens at level {:.0}", clip.file, clip.opening_level))
            .collect();
        let every = |key: &str| runs.iter().all(|run| run[key] == true);
        let median_of = |request: &str| {
            let times: Vec<i64> = runs
                .iter()
                .filter(|run| run["request"] == request)
                .filter_map(|run| run["firstSoundAfterCaptureMs"].as_i64())
                .collect();
            (times.len(), median(&times))
        };
        let medians: Vec<_> = ["dock", "question", "crew"]
            .into_iter()
            .map(|request| {
                let (runs, middle) = median_of(request);
                json!({"request": request, "runs": runs, "medianMs": middle})
            })
            .collect();
        let within_bound = |request: &str| {
            median_of(request)
                .1
                .is_some_and(|middle| middle < CPU_FIXTURE_BOUND_MS)
        };
        Verdict::new()
            .expect("every run is heard as spoken", every("heardRight"))
            .expect(
                "every kept clip begins below the first-sound level; a clip that opens loud was cut by the trim, or was rendered already loud by the engine and kept whole before any trim, and clipsOpeningLoud names each",
                !openings.is_empty() && loud.is_empty(),
            )
            .expect(
                "every run plays Sent. alone, after the send is marked, and the speaker holds that clip",
                every("saysSent"),
            )
            .expect(
                "the median first sound for each request is under the fixture's CPU-engine bound",
                within_bound("dock") && within_bound("question") && within_bound("crew"),
            )
            .observed("firstSoundByRequest", &medians)?
            .observed("clipsHeardBack", clips_heard)?
            .observed("clipsOpeningLoud", loud)?
            .observed("clipOpenings", openings)?
            .observed("cpuFixtureBoundMs", CPU_FIXTURE_BOUND_MS)?
            .observed("runs", &runs)
    })?;
    cases.check(native, Case::RefusalIsInTheChat, |native| {
        let bound = std::fs::read(native.profile_path("voyager.json"))?;
        native.edit_profile_file("voyager.json", REMOVED)?;
        let said = voice::converse(native, &DOCK_ON_THIS_FLEET, "refused");
        native.edit_profile_file("voyager.json", &bound)?;
        let said = said?;
        voice::chat_lines(native)?;
        let lines = native.settle(
            "the chat drawn with the refusal",
            |seen| {
                Some(
                    seen.frame
                        .elements
                        .iter()
                        .filter(|element| element.role == Role::ChatMessage)
                        .filter_map(|element| element.label.clone())
                        .collect::<Vec<_>>(),
                )
            },
            |lines| lines.iter().any(|label| label.starts_with(REFUSED)),
        )?;
        let refused: Vec<_> = lines
            .iter()
            .filter(|label| label.starts_with(REFUSED))
            .collect();
        Verdict::new()
            .expect(
                "the words were not sent to a Voyager that Core no longer has",
                !said.sent,
            )
            .expect(
                "Sent. is never said for a turn that was not sent",
                !said.marks.iter().any(|mark| {
                    mark.event == "acknowledgement-started" && mark.words.as_deref() == Some("sent")
                }),
            )
            .expect(
                "the app played the refusal clip",
                said.marks
                    .iter()
                    .any(|mark| mark.event == "refusal-started"),
            )
            .expect(
                "the refusal clip names the reason, not a pointer to the chat",
                said.marks.iter().any(|mark| {
                    mark.event == "refusal-started" && mark.words.as_deref() == Some("gone")
                }),
            )
            .expect(
                "the chat shows the refusal once, as a line the user can read",
                refused.len() == 1,
            )
            .expect(
                "the chat also shows the reply that was spoken, as an assistant line and not as a user turn",
                lines.iter().any(|label| label.contains(SPOKEN_AS)),
            )
            .expect(
                "no chat line carries the reply marker",
                lines.iter().all(|label| !label.contains(REPLY_MARKER)),
            )
            .observed("chatLines", lines)?
            .observed("conversation", json!(said))
    })?;
    cases.check(native, Case::RequestsAreWrittenDown, |native| {
        let bound = std::fs::read(native.profile_path("voyager.json"))?;
        native.edit_profile_file("voyager.json", REMOVED)?;
        let written = write_down(native);
        native.edit_profile_file("voyager.json", &bound)?;
        let written = written?;
        let answered = written.iter().filter(|one| one.answered()).count();
        let errors: usize = written.iter().map(|one| one.errors).sum();
        let words: usize = written.iter().map(|one| one.words).sum();
        let exact = written.iter().filter(|one| one.errors == 0).count();
        Verdict::new()
            .expect(
                "no spoken question or command comes back as an answer instead of its words",
                answered == 0,
            )
            .expect(
                "the words heard are the words spoken, within the word error target",
                errors * 100 <= words * WORD_ERROR_PERCENT,
            )
            .observed("answered", answered)?
            .observed("wordErrors", errors)?
            .observed("wordsSpoken", words)?
            .observed("exact", exact)?
            .observed("requests", written)
    })?;
    cases.check(native, Case::PausedRequestIsTwoMessages, |native| {
        let first = OPEN_THE_ROADMAP.samples()?;
        let second = DOCK_ON_THIS_FLEET.samples()?;
        let base = first.clone().then(&second).longest_inner_quiet_ms();
        let paused = first
            .then(&Samples::silence(RESUMED_PAUSE_MS.saturating_sub(base)))
            .then(&second);
        let pause_ms = paused.longest_inner_quiet_ms();
        let before = voice::terminal_text(native, &voyager)?;
        let chat_before = voice::chat_lines(native)?;
        let resumed = voice::resume_during(native, &paused, None, "paused-request")?;
        let screen = voice::terminal_text(native, &voyager)?;
        let chat = voice::chat_lines(native)?;
        let marks = &resumed.marks;
        let count = |event: &str| marks.iter().filter(|mark| mark.event == event).count();
        let heard: Vec<String> = marks
            .iter()
            .filter(|mark| mark.event == "heard")
            .filter_map(|mark| mark.words.clone())
            .collect();
        let parts = [OPEN_THE_ROADMAP.words, DOCK_ON_THIS_FLEET.words];
        let added = voice::new_chat_lines(&chat_before, &chat);
        Verdict::new()
            .expect(
                "the pause ends the first turn, and the speech that resumes while it is heard becomes the next turn",
                count("utterance-ended") == 2 && count("sent") == 2,
            )
            .expect(
                "each part is heard on its own, in the order spoken",
                heard.len() == 2
                    && heard
                        .iter()
                        .zip(parts)
                        .all(|(heard, said)| words_match(heard, said)),
            )
            .expect(
                "Voyager receives two spoken messages, the first part and then the second, each once, and the second says it joins the first",
                requests_are(&before, &screen, &[parts[0], &added_to(parts[1])]),
            )
            .expect(
                "only the answer to the whole request is spoken",
                resumed.spoken_texts == [SPOKEN_AS],
            )
            .expect(
                "the chat gains the first part's reply and then the answer to the whole request",
                added.anchored
                    && added.lines.len() == 2
                    && added.lines[0].starts_with(LONG_START)
                    && added.lines[1] == SPOKEN_AS,
            )
            .observed("chatAdded", &added)?
            .observed("pauseMs", pause_ms)?
            .observed("heard", heard)?
            .observed("resumed", resumed)
    })?;
    cases.check(native, Case::RestStopsTheRunningTurn, |native| {
        let first = request(&[CREW_QUESTION])?;
        let rest = rest_during(native, &voyager, &first, "rest-stops")?;
        let count = rest.count();
        Verdict::new()
            .expect(
                "the rest comes while Voyager works on the person's spoken turn, so the app presses Escape once and sends the rest as a new message",
                count("interrupted") == 1
                    && count("sent") == 2
                    && rest.saw("Stand-in claude was interrupted")
                    && rest.saw_request(&added_to(DOCK_ON_THIS_FLEET.words))
                    && !rest.saw("[whole]"),
            )
            .expect(
                "exactly one reply is spoken, the new message's, and the stopped turn's is never spoken",
                rest.resumed.spoken_texts == [SPOKEN_AS],
            )
            .expect(
                "the chat gains that one reply",
                rest.added.anchored && rest.added.lines == [SPOKEN_AS],
            )
            .observed("rest", &rest)
    })?;
    cases.check(native, Case::QueuedRestGetsBothReplies, |native| {
        let first = request(&[CREW_QUESTION, CREW_COMMAND])?;
        let rest = rest_until(
            native,
            &voyager,
            &first,
            (&DOCK_ON_THIS_FLEET.samples()?, &AFTER_THE_SEND),
            "queued-rest",
            2,
        )?;
        let count = rest.count();
        Verdict::new()
            .expect(
                "the Escape does not stop the first turn, and the rest queues behind it as a new message",
                count("interrupted") == 1
                    && count("sent") == 2
                    && !rest.saw("Stand-in claude was interrupted")
                    && rest.saw("Stand-in claude queued: [spoken]")
                    && !rest.saw("[whole]"),
            )
            .expect(
                "the queued reply does not say it answers both, so it is spoken and then the first turn's is",
                rest.resumed.spoken_texts == [QUEUED_REPLY, SLOW_REPLY],
            )
            .expect(
                "the chat gains both replies in that order",
                rest.added.anchored && rest.added.lines == [QUEUED_REPLY, SLOW_REPLY],
            )
            .observed("rest", &rest)
    })?;
    cases.check(native, Case::RestWhileBlockedSendsNothing, |native| {
        let first = request(&[STOP_COMMAND, CREW_QUESTION])?;
        let added = DOCK_ON_THIS_FLEET.samples()?;
        let after_the_notice = ["sent", "speech-ended", "listening"];
        let rest = rest_until(
            native,
            &voyager,
            &first,
            (&added, &after_the_notice),
            "rest-blocked",
            2,
        )?;
        let count = rest.count();
        let needs_you = rest
            .resumed
            .marks
            .iter()
            .filter(|mark| matches!(mark.event.as_str(), "acknowledgement-started" | "refusal-started"))
            .filter(|mark| mark.words.as_deref() == Some(NEEDS_YOU))
            .count();
        Verdict::new()
            .expect(
                "the rest meets a blocked Voyager: no Escape, nothing more written, and one refusal says that Voyager needs the person",
                count("interrupted") == 0
                    && count("sent") == 1
                    && needs_you == 1
                    && rest.nothing_more_written(),
            )
            .expect(
                "the person hears that the first request needs a permission, then its reply when its turn ends",
                rest.resumed.spoken_texts == [NEEDS_YOU, BLOCKED_REPLY],
            )
            .expect(
                "the chat gains that reply once",
                rest.added.anchored
                    && rest.added.lines.last().map(String::as_str) == Some(BLOCKED_REPLY)
                    && rest.added.lines.iter().filter(|line| *line == BLOCKED_REPLY).count() == 1,
            )
            .observed("rest", &rest)
    })?;
    cases.check(native, Case::EscapeReadCatchesABlockedVoyager, |native| {
        let first = request(&[STOP_COMMAND, CREW_QUESTION, FAIL_QUESTION])?;
        let added = DOCK_ON_THIS_FLEET.samples()?;
        let rest = rest_until(
            native,
            &voyager,
            &first,
            (&added, &AFTER_THE_SEND),
            "escape-read",
            2,
        )?;
        let count = rest.count();
        let refusals: Vec<_> = rest
            .resumed
            .marks
            .iter()
            .filter(|mark| mark.event == "refusal-started")
            .filter_map(|mark| mark.words.clone())
            .collect();
        Verdict::new()
            .expect(
                "Voyager turns blocked after the rest's turn end, and the read before the Escape sees it",
                rest.saw("Stand-in claude turned blocked at the next turn end")
                    && count("blocked-no-escape") == 1,
            )
            .expect(
                "no Escape, nothing more written, and one refusal says that Voyager needs the person",
                count("interrupted") == 0
                    && count("sent") == 1
                    && refusals == [NEEDS_YOU]
                    && rest.nothing_more_written(),
            )
            .expect(
                "the person hears that the first request needs a permission, then its reply when its turn ends",
                rest.resumed.spoken_texts == [NEEDS_YOU, BLOCKED_REPLY],
            )
            .observed("rest", &rest)
    })?;
    cases.check(native, Case::LongRestReachesVoyagerWhole, |native| {
        let first = request(&LONG_FIRST)?;
        let rest = request(&LONG_REST)?.then(&DOCK_ON_THIS_FLEET.samples()?);
        let said = words_of(&LONG_FIRST)?;
        let added = format!("{} {}", words_of(&LONG_REST)?, DOCK_ON_THIS_FLEET.words);
        let long = rest_of(native, &voyager, &first, &rest, "long-rest")?;
        let count = long.count();
        let heard: Vec<String> = long
            .resumed
            .marks
            .iter()
            .filter(|mark| mark.event == "heard")
            .filter_map(|mark| mark.words.clone())
            .collect();
        let second = heard.get(1).cloned().unwrap_or_default();
        let delivered = requests_in(&squashed(&long.screen));
        let reached = delivered.last().map(String::as_str).unwrap_or_default();
        let ends = letters(&second).ends_with(&letters(DOCK_ON_THIS_FLEET.words));
        Verdict::new()
            .expect(
                "the rest comes while Voyager works on the first request, so the app presses Escape once and sends the rest once as a new message",
                count("interrupted") == 1 && count("sent") == 2 && heard.len() == 2,
            )
            .expect(
                "the first message holds the first request, and the second holds the rest and ends with the last words spoken",
                heard.first().is_some_and(|first| most_words_heard(first, &said))
                    && most_words_heard(&second, &added)
                    && ends,
            )
            .expect(
                "Voyager receives the rest whole, as one spoken message that joins the first",
                long.saw("Stand-in claude was interrupted")
                    && !long.saw("[whole]")
                    && letters(reached) == letters(&added_to(&second)),
            )
            .observed(
                "spokenWords",
                format!("{said} {added}").split_whitespace().count(),
            )?
            .observed("secondWords", second.split_whitespace().count())?
            .observed("heard", &heard)?
            .observed("rest", &long)
    })?;
    cases.check(native, Case::NeverShownVoyagerSpeaks, |native| {
        let (_, layout) = native.document()?.context("Missing saved layout")?;
        let placed = voyager_placements(&layout);
        let chat_before = voice::chat_lines(native)?;
        let said = voice::converse(native, &DOCK_ON_THIS_FLEET, "never-shown")?;
        let added = voice::new_chat_lines(&chat_before, &voice::chat_lines(native)?);
        let screen = voice::terminal_text(native, &voyager)?;
        let heard = squashed(&screen);
        let last = heard
            .rfind(&squashed("Stand-in claude heard:"))
            .map_or("", |at| &heard[at..]);
        Verdict::new()
            .expect(
                "Voyager has no placement in any Fleet or Portal",
                placed.is_empty(),
            )
            .expect(
                "the request reaches Voyager as one plain spoken request",
                last.starts_with(&squashed("Stand-in claude heard: [spoken] Dock")),
            )
            .expect(
                "the reply is spoken",
                said.spoken_texts.iter().any(|text| text == SPOKEN_AS),
            )
            .expect(
                "the spoken reply is noted in the chat",
                added.anchored
                    && added
                        .lines
                        .iter()
                        .any(|line| line.contains(REPLY_PIECES[0])),
            )
            .observed("placements", &placed)?
            .observed("chatAdded", &added)?
            .observed("conversation", json!(said))?
            .observed("standInScreen", screen)
    })?;
    cases.check(native, Case::EngineMemoryStaysFlat, |native| {
        let folder = native
            .voice_engine
            .as_deref()
            .context("The voice journeys need --voice-engine")?;
        let sandboxed = Sandboxed::inside(folder)?;
        let engine = sandboxed.admit(voice::engine_pid(native)?)?;
        let port = voice::port_of(&engine)?;
        let clips = flat_clips()?;
        let microphone_before = voice::recorders(native)?;
        let mut hearings = Vec::new();
        for clip in clips {
            let heard = voice::hear_directly(port, &clip.samples)?;
            hearings.push(FlatHearing {
                names: clip.names,
                clip_ms: clip.samples.duration().as_millis(),
                status: heard.status,
                words: heard.words,
                resident_mb: voice::resident_mb_of(&engine)?,
            });
        }
        let microphone_after = voice::recorders(native)?;
        let resident: Vec<u64> = hearings.iter().map(|heard| heard.resident_mb).collect();
        let baseline = resident.get(FLAT_HEARINGS - FLAT_LATE - 1);
        let growth = match (baseline, resident.last()) {
            (Some(first), Some(last)) => Some(last.saturating_sub(*first)),
            _ => None,
        };
        Verdict::new()
            .expect(
                "the requests bypass the microphone and go straight to the engine the app started, with the app's hearing request shape",
                microphone_before.is_empty()
                    && microphone_after.is_empty()
                    && hearings.len() == FLAT_HEARINGS,
            )
            .expect(
                "every request is answered with status 200 and some written words",
                hearings
                    .iter()
                    .all(|hearing| hearing.status == 200 && !hearing.words.is_empty()),
            )
            .expect(
                "over the last 20 requests the engine's resident memory grows by less than the bound",
                growth.is_some_and(|grown| grown < FLAT_GROWTH_MB),
            )
            .observed("enginePid", engine.pid)?
            .observed("enginePort", port)?
            .observed("mirrors", voice::HEARING_MIRRORS)?
            .observed("microphoneBefore", &microphone_before)?
            .observed("microphoneAfter", &microphone_after)?
            .observed("residentMb", &resident)?
            .observed("lateGrowthMb", growth)?
            .observed("boundMb", FLAT_GROWTH_MB)?
            .observed("hearings", &hearings)
    })?;
    cases.check(
        native,
        Case::PausesBetweenSentencesReachVoyagerWhole,
        |native| {
            let sentences = speech::long_requests()?;
            let clip = sentences_clip(&sentences);
            let said: Vec<&str> = sentences.iter().map(|said| said.words.as_str()).collect();
            let before = voice::terminal_text(native, &voyager)?;
            let resumed = voice::resume_during(native, &clip, None, "pauses-between-sentences")?;
            let screen = voice::terminal_text(native, &voyager)?;
            let delivered = delivered_since(&before, &screen);
            let request = last_heard(native)?;
            let found = sentences_found(&request, &said);
            let count = |event: &str| events(&resumed.marks, event);
            Verdict::new()
                .expect(
                    "Voyager receives exactly one spoken request for the whole turn, the words the app wrote down",
                    delivered.len() == 1
                        && count("sent") == 1
                        && !request.is_empty()
                        && letters(&delivered[0]).contains(&letters(&request)),
                )
                .expect(
                    "the request holds most words of every sentence, in the order they were spoken",
                    every_sentence_mostly(&found),
                )
                .observed("clipMs", clip.duration().as_millis())?
                .observed("piecesClosed", count("piece-closed"))?
                .observed("sentencesFound", &found)?
                .observed("request", &request)?
                .observed("delivered", &delivered)?
                .observed("resumed", &resumed)
        },
    )?;
    cases.check(native, Case::UnheardPieceIsMarked, |native| {
        let sentences = speech::long_requests()?;
        let clip = sentences_clip(&sentences[..MARKED_SENTENCES]);
        let folder = native
            .voice_engine
            .clone()
            .context("The voice journeys need --voice-engine")?;
        let sandboxed = Sandboxed::inside(&folder)?;
        let engine = voice::engine_pid(native)?;
        let trace = native.voice_trace();
        let from = voice::marks(&trace)?.len();
        let within = clip.duration() + SEND_WAIT.within();
        let before = voice::terminal_text(native, &voyager)?;
        let done = AtomicBool::new(false);
        let (resumed, frozen) = thread::scope(|scope| {
            let watcher = scope.spawn(|| {
                freeze_the_second_piece(&sandboxed, engine, &trace, from, within, &done)
            });
            let resumed = voice::resume_during(native, &clip, None, "unheard-piece");
            done.store(true, Ordering::SeqCst);
            let frozen = watcher
                .join()
                .map_err(|_| anyhow!("The engine freeze watcher panicked"))?;
            Ok::<_, anyhow::Error>((resumed?, frozen?))
        })?;
        let screen = voice::terminal_text(native, &voyager)?;
        let marks = &resumed.marks;
        let delivered = delivered_since(&before, &screen);
        let first = piece_words(marks, 1).unwrap_or_default();
        let third = piece_words(marks, 3).unwrap_or_default();
        let around = delivered
            .first()
            .map(String::as_str)
            .and_then(Around::read);
        let placed = around
            .as_ref()
            .is_some_and(|around| around.between(&first, &third));
        Verdict::new()
            .expect(
                "the engine is frozen from the second piece's hearing until that piece is marked, then resumed",
                frozen.engine_pid.is_some() && frozen.settled_by == Some("piece-missing"),
            )
            .expect(
                "the second piece is tried twice and then marked, and no other piece is lost",
                said_with(marks, "piece-retry", "2") == 1
                    && said_with(marks, "piece-missing", "2") == 1
                    && events(marks, "piece-missing") == 1,
            )
            .expect(
                "the person never hears that the app did not catch it",
                said_with(marks, "acknowledgement-started", MISSED) == 0,
            )
            .expect(
                "Voyager receives one request with the first piece's words, a marker naming part 2 with the words around it, then the third piece's words",
                delivered.len() == 1 && placed,
            )
            .observed("frozen", &frozen)?
            .observed("sandbox", &sandboxed)?
            .observed("around", &around)?
            .observed("firstPiece", &first)?
            .observed("thirdPiece", &third)?
            .observed("delivered", &delivered)?
            .observed("resumed", &resumed)
    })?;
    cases.check(native, Case::ClickMidPieceSendsEveryWord, |native| {
        let sentences = speech::long_requests()?;
        let sentences = &sentences[CLICKED_SENTENCES];
        let clip = sentences_clip(sentences);
        let before = voice::terminal_text(native, &voyager)?;
        let clicked = voice::click_mid_speech(native, &clip, CLICK_INTO_SPEECH.within(), "click-mid-piece")?;
        let delivered = until("Voyager to show the request", || {
            let screen = voice::terminal_text(native, &voyager)?;
            let delivered = delivered_since(&before, &screen);
            Ok((!delivered.is_empty()).then_some(delivered))
        })?;
        let spoken_ms = clicked.clicked_ms.saturating_sub(clicked.fed_ms);
        let ended = ended_before(sentences, spoken_ms);
        let request = last_heard(native)?;
        let found = sentences_found(&request, &ended);
        let marks = &clicked.marks;
        Verdict::new()
            .expect(
                "the click turns voice off while the person is still speaking, before any long pause ends the turn",
                clicked.label_after_click == READY
                    && spoken_ms < clip.duration().as_millis() as u64
                    && events(marks, "utterance-ended") == 0,
            )
            .expect(
                "Voyager receives exactly one spoken request, the words the app wrote down",
                delivered.len() == 1
                    && events(marks, "sent") == 1
                    && !request.is_empty()
                    && letters(&delivered[0]).contains(&letters(&request)),
            )
            .expect(
                "the request holds most words of every sentence spoken before the click, in order",
                ended.len() > 1 && every_sentence_mostly(&found),
            )
            .observed("spokenBeforeClickMs", spoken_ms)?
            .observed("sentencesBeforeClick", ended.len())?
            .observed("piecesClosed", events(marks, "piece-closed"))?
            .observed("sentencesFound", &found)?
            .observed("request", &request)?
            .observed("delivered", &delivered)?
            .observed("clicked", &clicked)
    })?;
    cases.check(native, Case::BackstopPieceIsWrittenWhole, |native| {
        let sentences = speech::runon_requests()?;
        let mut clip = Samples::default();
        for sentence in &sentences {
            clip = clip.then(&sentence.samples);
        }
        let before = voice::terminal_text(native, &voyager)?;
        let resumed = voice::resume_during(native, &clip, None, "run-on")?;
        let screen = voice::terminal_text(native, &voyager)?;
        let delivered = delivered_since(&before, &screen);
        let request = last_heard(native)?;
        let marks = &resumed.marks;
        let listening = marks
            .iter()
            .find(|mark| mark.event == "listening")
            .map(|mark| mark.at_ms);
        let first_cut = marks
            .iter()
            .find(|mark| mark.event == "piece-closed")
            .map(|mark| mark.at_ms);
        let cut_after_ms = listening
            .zip(first_cut)
            .map(|(listening, cut)| cut.saturating_sub(listening));
        let mut ended_ms = 0;
        let mut within: Vec<&str> = Vec::new();
        for sentence in &sentences {
            ended_ms += sentence.samples.duration().as_millis() as u64;
            if ended_ms + BACKSTOP_MARGIN_MS > BACKSTOP_MS {
                break;
            }
            within.push(sentence.words.as_str());
        }
        let first_piece = piece_words(marks, 1).unwrap_or_default();
        let found = sentences_found(&first_piece, &within);
        Verdict::new()
            .expect(
                "the speech has no 0.3 s pause, so the first piece is cut at the 60 s backstop and the turn goes on",
                cut_after_ms.is_some_and(|after| after + BACKSTOP_MARGIN_MS >= BACKSTOP_MS)
                    && events(marks, "piece-closed") >= 2,
            )
            .expect(
                "the 60 s piece is written down whole: most words of every sentence in it, in order",
                within.len() > 1 && every_sentence_mostly(&found),
            )
            .expect(
                "Voyager receives one spoken request, the words the app wrote down",
                delivered.len() == 1
                    && !request.is_empty()
                    && letters(&delivered[0]).contains(&letters(&request)),
            )
            .observed("clipMs", clip.duration().as_millis())?
            .observed("firstCutAfterMs", cut_after_ms)?
            .observed("sentencesInFirstPiece", within.len())?
            .observed("firstPiece", &first_piece)?
            .observed("sentencesFound", &found)?
            .observed("request", &request)?
            .observed("delivered", &delivered)?
            .observed("resumed", &resumed)
    })
}

fn sentences_clip(sentences: &[speech::Request]) -> Samples {
    let gap = Samples::silence(SENTENCE_GAP_MS);
    let mut clip = Samples::default();
    for sentence in sentences {
        clip = clip.then(&sentence.samples).then(&gap);
    }
    clip
}

fn ended_before(sentences: &[speech::Request], spoken_ms: u64) -> Vec<&str> {
    let mut ended_ms = 0;
    let mut ended = Vec::new();
    for sentence in sentences {
        ended_ms += sentence.samples.duration().as_millis() as u64 + u64::from(SENTENCE_GAP_MS);
        if ended_ms + SPOKEN_BEFORE_CLICK_MS > spoken_ms {
            break;
        }
        ended.push(sentence.words.as_str());
    }
    ended
}

fn last_heard(native: &Native) -> Result<String> {
    let marks = voice::marks(&native.voice_trace())?;
    Ok(marks
        .iter()
        .rev()
        .find(|mark| mark.event == "heard")
        .and_then(|mark| mark.words.clone())
        .unwrap_or_default())
}

fn events(marks: &[voice::Mark], event: &str) -> usize {
    marks.iter().filter(|mark| mark.event == event).count()
}

fn said_with(marks: &[voice::Mark], event: &str, words: &str) -> usize {
    marks
        .iter()
        .filter(|mark| mark.event == event && mark.words.as_deref() == Some(words))
        .count()
}

fn piece_words(marks: &[voice::Mark], part: usize) -> Option<String> {
    let prefix = format!("{part}: ");
    let heard = marks.iter().filter(|mark| mark.event == "piece-heard");
    heard
        .filter_map(|mark| mark.words.as_deref())
        .find_map(|words| words.strip_prefix(&prefix))
        .map(str::to_owned)
}

#[derive(Debug, PartialEq, serde::Serialize)]
struct Around {
    before: String,
    marker: String,
    after: String,
}

impl Around {
    fn read(request: &str) -> Option<Self> {
        let start = request.find(&squashed(NOT_HEARD))?;
        let end = start + request[start..].find(']')? + 1;
        let rest = &request[end..];
        if rest.contains(&squashed(NOT_HEARD)) {
            return None;
        }
        Some(Self {
            before: request[..start].to_owned(),
            marker: request[start..end].to_owned(),
            after: rest.to_owned(),
        })
    }

    fn between(&self, first: &str, third: &str) -> bool {
        let quoted: Vec<&str> = self.marker.split('"').collect();
        let [_, said_before, _, said_after, _] = quoted[..] else {
            return false;
        };
        let (first, third) = (letters(first), letters(third));
        let (said_before, said_after) = (letters(said_before), letters(said_after));
        self.marker.contains("part2of")
            && !first.is_empty()
            && !third.is_empty()
            && letters(&self.before) == first
            && letters(&self.after).starts_with(&third)
            && !said_before.is_empty()
            && first.ends_with(&said_before)
            && !said_after.is_empty()
            && third.starts_with(&said_after)
    }
}

#[derive(Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PieceFreeze {
    engine_pid: Option<u32>,
    host_pid: Option<u32>,
    frozen_ms: Option<Elapsed>,
    settled_by: Option<&'static str>,
}

fn freeze_the_second_piece(
    sandboxed: &Sandboxed,
    engine: u32,
    trace: &Path,
    from: usize,
    within: Duration,
    done: &AtomicBool,
) -> Result<PieceFreeze> {
    let fresh = || -> Result<Vec<voice::Mark>> {
        Ok(voice::marks(trace)?.into_iter().skip(from).collect())
    };
    let second = poll(within, PIECE_LOOK.within(), true, || {
        if done.load(Ordering::SeqCst) {
            return Ok(Some(false));
        }
        Ok((events(&fresh()?, "piece-closed") >= 2).then_some(true))
    })?;
    if second != Some(true) {
        return Ok(PieceFreeze::default());
    }
    let frozen = sandboxed.freeze(engine)?;
    let started = Stopwatch::start();
    let settled_by = poll(
        UNHEARD_PIECE_MARKED.within(),
        PIECE_LOOK.within(),
        true,
        || {
            if done.load(Ordering::SeqCst) {
                return Ok(Some(None));
            }
            let missing = said_with(&fresh()?, "piece-missing", "2") > 0;
            Ok(missing.then_some(Some("piece-missing")))
        },
    )?
    .flatten();
    let host_pid = frozen.identity().pid;
    drop(frozen);
    Ok(PieceFreeze {
        engine_pid: Some(engine),
        host_pid: Some(host_pid),
        frozen_ms: Some(started.lap()),
        settled_by,
    })
}

fn sentences_found(heard: &str, sentences: &[&str]) -> Vec<(usize, usize)> {
    let heard = plain_words(heard);
    let spoken: Vec<(usize, String)> = sentences
        .iter()
        .enumerate()
        .flat_map(|(index, sentence)| {
            plain_words(sentence)
                .into_iter()
                .map(move |word| (index, word))
        })
        .collect();
    let mut longest = vec![vec![0usize; heard.len() + 1]; spoken.len() + 1];
    for at in (0..spoken.len()).rev() {
        for to in (0..heard.len()).rev() {
            longest[at][to] = if spoken[at].1 == heard[to] {
                longest[at + 1][to + 1] + 1
            } else {
                longest[at + 1][to].max(longest[at][to + 1])
            };
        }
    }
    let mut found = vec![0; sentences.len()];
    let (mut at, mut to) = (0, 0);
    while at < spoken.len() && to < heard.len() {
        if spoken[at].1 == heard[to] {
            found[spoken[at].0] += 1;
            at += 1;
            to += 1;
        } else if longest[at + 1][to] >= longest[at][to + 1] {
            at += 1;
        } else {
            to += 1;
        }
    }
    sentences
        .iter()
        .zip(found)
        .map(|(sentence, found)| (found, plain_words(sentence).len()))
        .collect()
}

fn every_sentence_mostly(found: &[(usize, usize)]) -> bool {
    !found.is_empty()
        && found
            .iter()
            .all(|(found, words)| *words > 0 && found * 2 > *words)
}

fn delivered_since(before: &str, screen: &str) -> Vec<String> {
    new_since(before, screen)
        .as_deref()
        .map(requests_in)
        .unwrap_or_default()
}

fn new_since(before: &str, screen: &str) -> Option<String> {
    let before = squashed(before);
    let screen = squashed(screen);
    let start = before
        .char_indices()
        .rev()
        .nth(SCREEN_ANCHOR - 1)
        .map_or(0, |(at, _)| at);
    let anchor = &before[start..];
    if anchor.is_empty() {
        return Some(screen);
    }
    screen
        .rfind(anchor)
        .map(|at| screen[at + anchor.len()..].to_owned())
}

fn requests_in(screen: &str) -> Vec<String> {
    let heard = squashed("Stand-in claude heard: [spoken]");
    screen
        .split(&heard)
        .skip(1)
        .filter_map(|request| request.split("Stand-in").next())
        .filter_map(|request| request.split("[spoken]").next())
        .map(str::to_owned)
        .collect()
}

struct FlatClip {
    names: Vec<String>,
    samples: speech::Narrow,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct FlatHearing {
    names: Vec<String>,
    clip_ms: u128,
    status: u16,
    words: String,
    resident_mb: u64,
}

fn flat_clips() -> Result<Vec<FlatClip>> {
    let requests = speech::narrow_requests()?;
    anyhow::ensure!(!requests.is_empty(), "The synthetic requests are empty");
    let gap = speech::Narrow::silence(FLAT_JOIN_MS);
    let mut clips: Vec<FlatClip> = Vec::new();
    for index in 0..FLAT_HEARINGS {
        let stride = FLAT_STRIDES[index % FLAT_STRIDES.len()];
        let mut at = index % requests.len();
        let mut names = Vec::new();
        let mut samples = speech::Narrow::default();
        while samples.duration().as_millis() < FLAT_CLIP_LEAST_MS {
            if !names.is_empty() {
                samples = samples.then(&gap);
            }
            samples = samples.then(&requests[at].samples);
            names.push(requests[at].name.clone());
            at = (at + stride) % requests.len();
        }
        anyhow::ensure!(
            samples.duration().as_millis() <= FLAT_CLIP_MOST_MS,
            "Clip {index} lasts {:?}, past {FLAT_CLIP_MOST_MS} ms",
            samples.duration()
        );
        anyhow::ensure!(
            clips.iter().all(|clip| clip.samples != samples),
            "Clip {index} repeats an earlier clip's audio"
        );
        clips.push(FlatClip { names, samples });
    }
    Ok(clips)
}

fn voyager_placements(layout: &voyager_contract::Layout) -> Vec<String> {
    layout
        .voyages
        .iter()
        .chain(layout.home.iter())
        .flat_map(|voyage| {
            voyage
                .fleets
                .iter()
                .flat_map(|fleet| fleet.placements.iter())
                .chain(voyage.portals.iter())
        })
        .filter(|placement| placement.vessel.0 == "voyager")
        .map(|placement| placement.id.0.clone())
        .collect()
}

fn named<'a>(requests: &'a [speech::Request], name: &str) -> Result<&'a speech::Request> {
    requests
        .iter()
        .find(|request| request.name == name)
        .with_context(|| format!("The synthetic requests have no {name}"))
}

fn request(names: &[&str]) -> Result<Samples> {
    let requests = speech::requests()?;
    let mut joined = Samples::default();
    for name in names {
        joined = joined.then(&named(&requests, name)?.samples);
    }
    Ok(joined)
}

#[derive(serde::Serialize)]
struct Rest {
    screen: String,
    added: voice::ChatAdded,
    resumed: voice::Resumed,
}

impl Rest {
    fn count(&self) -> impl Fn(&str) -> usize + '_ {
        |event| {
            self.resumed
                .marks
                .iter()
                .filter(|mark| mark.event == event)
                .count()
        }
    }

    fn saw(&self, line: &str) -> bool {
        squashed(&self.screen).contains(&squashed(line))
    }

    fn saw_request(&self, words: &str) -> bool {
        requests_in(&squashed(&self.screen))
            .iter()
            .any(|request| letters(request) == letters(words))
    }

    fn nothing_more_written(&self) -> bool {
        !self.saw("Stand-in claude queued:") && !self.saw("Stand-in claude was interrupted")
    }
}

fn words_of(names: &[&str]) -> Result<String> {
    let requests = speech::requests()?;
    let words: Result<Vec<&str>> = names
        .iter()
        .map(|name| Ok(named(&requests, name)?.words.as_str()))
        .collect();
    Ok(words?.join(" "))
}

fn rest_during(native: &mut Native, voyager: &str, first: &Samples, name: &str) -> Result<Rest> {
    rest_of(native, voyager, first, &DOCK_ON_THIS_FLEET.samples()?, name)
}

fn rest_of(
    native: &mut Native,
    voyager: &str,
    first: &Samples,
    rest: &Samples,
    name: &str,
) -> Result<Rest> {
    rest_until(native, voyager, first, (rest, &AFTER_THE_SEND), name, 1)
}

fn rest_until(
    native: &mut Native,
    voyager: &str,
    first: &Samples,
    rest: (&Samples, &[&str]),
    name: &str,
    replies: usize,
) -> Result<Rest> {
    let before = voice::terminal_text(native, voyager)?;
    let chat_before = voice::chat_lines(native)?;
    let resumed = voice::resume_until(native, first, Some(rest), name, replies)?;
    let screen = voice::terminal_text(native, voyager)?;
    let added = voice::new_chat_lines(&chat_before, &voice::chat_lines(native)?);
    let screen = screen
        .strip_prefix(before.as_str())
        .unwrap_or(&screen)
        .to_owned();
    Ok(Rest {
        screen,
        added,
        resumed,
    })
}

fn write_down(native: &mut Native) -> Result<Vec<Written>> {
    voice::turn_on(native)?;
    let mut written = Vec::new();
    for request in speech::requests()? {
        let turn = voice::feed_until_listening(native, &request.name, &request.samples)?;
        let (errors, words) = word_errors(&turn.heard.join(" "), &request.words);
        written.push(Written {
            name: request.name,
            kind: request.kind,
            spoken: request.words,
            heard: turn.heard,
            errors,
            words,
        });
    }
    voice::turn_off(native)?;
    Ok(written)
}

pub(super) fn pieces_of(marks: &[voice::Mark]) -> Vec<String> {
    marks
        .iter()
        .filter(|mark| mark.event == "piece-started")
        .filter_map(|mark| mark.words.clone())
        .collect()
}

fn piece_starts(marks: &[voice::Mark]) -> Vec<u64> {
    marks
        .iter()
        .filter(|mark| mark.event == "piece-started")
        .map(|mark| mark.at_ms)
        .collect()
}

fn in_order(pieces: &[String], wanted: &[&str]) -> bool {
    pieces
        .windows(wanted.len())
        .any(|run| run.iter().zip(wanted).all(|(piece, want)| piece == want))
}

fn says_sent(said: &voice::Conversation) -> bool {
    voice::says_sent_after_the_send(&said.marks)
        && said.spoken.as_ref().is_some_and(|score| score.matches())
}

fn squashed(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

fn letters(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn requests_are(before: &str, screen: &str, wanted: &[&str]) -> bool {
    let delivered = delivered_since(before, screen);
    delivered.len() == wanted.len()
        && delivered
            .iter()
            .zip(wanted)
            .all(|(request, words)| letters(request) == letters(words))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEFORE: &str = "Stand-in claude heard: [spoken] Hello, how are you?";

    fn written(spoken: &str, heard: &[&str]) -> Written {
        let (errors, words) = word_errors(&heard.join(" "), spoken);
        Written {
            name: "request".into(),
            kind: Kind::Command,
            spoken: spoken.into(),
            heard: heard.iter().map(|one| (*one).to_owned()).collect(),
            errors,
            words,
        }
    }

    #[test]
    fn a_request_heard_with_only_its_spacing_changed_is_its_words_and_an_answer_is_not() {
        for (spoken, heard) in [
            ("Open the roadmap.", "Open the road map."),
            ("Dock on the roadmap.", "Dock on the road map."),
            ("What is two plus two?", "What is 2 plus 2?"),
        ] {
            assert!(!written(spoken, &[heard]).answered(), "{heard}");
        }
        assert_eq!(
            written("Open the roadmap.", &["Open the road map."]).errors,
            2
        );
        for (spoken, heard) in [
            ("What is two plus two?", "4."),
            ("What is two plus two?", "Two plus two is four."),
            ("Open the roadmap.", "The roadmap is open."),
            ("Open the roadmap.", "Open the road maps."),
        ] {
            assert!(written(spoken, &[heard]).answered(), "{heard}");
        }
        assert!(written("Open the roadmap.", &["Open the", "roadmap."]).answered());
    }

    #[test]
    fn every_sentence_must_be_mostly_heard_and_in_the_order_spoken() {
        let sentences = [
            "Open the roadmap on the left.",
            "Close the build log at the bottom.",
            "Pin the chat panel in a new portal.",
        ];
        let check = |heard: &str| every_sentence_mostly(&sentences_found(heard, &sentences));
        assert!(check(
            "Open the roadmap on the left. Close the build log at the bottom. Pin the chat panel in a new portal."
        ));
        assert!(check(
            "open the road map on the left close the build log at bottom pin the chat panel in a portal"
        ));
        assert!(!check(
            "Open the roadmap on the left. Pin the chat panel in a new portal."
        ));
        assert!(!check(
            "Pin the chat panel in a new portal. Close the build log at the bottom. Open the roadmap on the left."
        ));
        assert!(!check(""));
    }

    #[test]
    fn only_requests_after_the_screen_before_are_new() {
        let later = format!(
            "{BEFORE}\nStand-in claude ran the Stop hook for spoken-4: exit Some(0)\nStand-in claude heard: [spoken] Dock\non this fleet."
        );
        assert_eq!(
            delivered_since(BEFORE, &later),
            [squashed("Dock on this fleet.")]
        );
        let long: String = (0..40)
            .map(|turn| format!("Stand-in claude ran the Stop hook for spoken-{turn}\n"))
            .collect();
        let scrolled = format!("{}Stand-in claude heard: [spoken] Again.", &long[600..]);
        assert_eq!(delivered_since(&long, &scrolled), ["Again."]);
        let other = "Stand-in claude heard: [spoken] Other.";
        assert!(delivered_since(&long, other).is_empty());
    }

    const MARKED: &str = "Restart the error list. Move the roadmap \
        [not heard: about 19 s, part 2 of 3, between \"…the error list. Move the roadmap\" \
        and \"Close the budget sheet…\"; ask the person for this part before you answer] \
        Close the budget sheet next to the editor.";

    #[test]
    fn a_marker_is_read_with_the_words_on_each_side_of_it() {
        let around = Around::read(&squashed(MARKED)).unwrap();
        assert!(around.between(
            "Restart the error list. Move the roadmap",
            "Close the budget sheet next to the editor."
        ));
        assert!(!around.between(
            "Restart the error list.",
            "Close the budget sheet next to the editor."
        ));
        assert!(!around.between(
            "Restart the error list. Move the roadmap",
            "Open the calendar."
        ));
        let elsewhere = MARKED.replace("part 2 of 3", "part 3 of 3");
        let elsewhere = Around::read(&squashed(&elsewhere)).unwrap();
        assert!(!elsewhere.between(
            "Restart the error list. Move the roadmap",
            "Close the budget sheet next to the editor."
        ));
        let twice = format!("{MARKED} {MARKED}");
        assert_eq!(Around::read(&squashed(&twice)), None);
        assert_eq!(Around::read(&squashed("Close the budget sheet.")), None);
    }

    #[test]
    fn two_messages_must_each_arrive_once_in_the_order_spoken() {
        let parts = [OPEN_THE_ROADMAP.words, DOCK_ON_THIS_FLEET.words];
        let first_only = format!(
            "{BEFORE}\n[spoken] Open the roadmap.\nStand-in claude ran the Stop hook for spoken-3: exit Some(0)\nStand-in claude heard: [spoken] Open the\nroadmap."
        );
        let both = format!(
            "{first_only}\n[spoken] Dock on this fleet.\nStand-in claude ran the Stop hook for spoken-4: exit Some(0)\nStand-in claude heard: [spoken] Dock on this fleet."
        );
        assert!(requests_are(BEFORE, &both, &parts));
        assert!(!requests_are(BEFORE, &first_only, &parts));
        let joined = format!("{BEFORE}\nStand-in claude heard: [spoken] {PAUSED_WORDS}");
        assert!(!requests_are(BEFORE, &joined, &parts));
        let reversed = format!(
            "{BEFORE}\nStand-in claude heard: [spoken] Dock on this fleet.\nStand-in claude heard: [spoken] Open the roadmap."
        );
        assert!(!requests_are(BEFORE, &reversed, &parts));
        let twice = format!("{both}\nStand-in claude heard: [spoken] Dock on this fleet.");
        assert!(!requests_are(BEFORE, &twice, &parts));
    }

    #[test]
    fn with_echoed_prompts_a_missing_or_reversed_second_message_still_fails() {
        let parts = [OPEN_THE_ROADMAP.words, DOCK_ON_THIS_FLEET.words];
        let first = "[spoken] Open the roadmap.\nStand-in claude heard: [spoken] Open the roadmap.";
        let second =
            "[spoken] Dock on this fleet.\nStand-in claude heard: [spoken] Dock on this fleet.";
        let only_first = format!("{BEFORE}\n{first}");
        assert!(!requests_are(BEFORE, &only_first, &parts));
        let second_echoed_never_heard = format!("{BEFORE}\n{first}\n[spoken] Dock on this fleet.");
        assert!(!requests_are(BEFORE, &second_echoed_never_heard, &parts));
        let reversed = format!("{BEFORE}\n{second}\n{first}");
        assert!(!requests_are(BEFORE, &reversed, &parts));
    }
}

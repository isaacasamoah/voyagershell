use super::voice::{ADDED, bind_voyager, engine_ready, needs_the_engine, pieces_of, while_playing};
use super::{Cases, Verdict, cases};
use crate::audio::speech::{
    self as speech, DOCK_ON_THIS_FLEET, OPEN_THE_ROADMAP, STOP, Speech, WHAT_ABOUT_THE_TESTS, YEAH,
};
use crate::audio::voice::{self, Mark, SPEAKING_OPEN, TalkedOver, words_match};
use crate::inspection::Target;
use crate::native::Native;
use anyhow::{Context as _, Result};
use voyager_contract::inspection::Role;

cases! {
    EngineReady => "the-voice-engine-loads-and-the-control-reads-start-voice" setup,
    VoyagerIsBound => "the-app-binds-a-live-voyager-at-launch" setup,
    MicrophoneStaysOpen serves Principle::VoiceIsThePersons => "the-microphone-stays-open-and-shown-listening-while-a-reply-plays",
    CutReplyStaysStopped serves Principle::VoiceIsThePersons => "a-cut-reply-stays-stopped-with-the-rest-in-the-chat",
    BackchannelIsSent serves Principle::VoiceIsThePersons => "saying-yeah-over-a-reply-cuts-it-and-sends-a-new-turn",
    WordsAreANewTurn serves Principle::VoiceIsThePersons => "words-over-a-reply-reach-voyager-as-a-new-turn",
    SpeechDuringTheAcknowledgement serves Principle::VoiceIsThePersons => "speech-during-the-acknowledgement-cuts-it-and-gets-one-answer",
}

pub const CONTROL: Case = Case::MicrophoneStaysOpen;

const HEARD: &str = "Stand-in claude heard: ";
const CUT_OFF: &str = "[cut off]";
const SPOKEN: &str = "[spoken]";
const LONG_START: &str = "Here's where things stand.";
const LONG_LAST: &str = "Want me to walk through any of it?";
const SPOKEN_AS: &str = "Docked on this fleet. The Fleet was already open.";
const ACKNOWLEDGED: &str = "acknowledgement-started";
const ROADMAP_QUESTION: &str = "question-07";

fn after<'a>(marks: &'a [Mark], event: &str) -> &'a [Mark] {
    marks
        .iter()
        .position(|mark| mark.event == event)
        .map_or(&[], |at| &marks[at + 1..])
}

fn first<'a>(marks: &'a [Mark], event: &str) -> Option<&'a Mark> {
    marks.iter().find(|mark| mark.event == event)
}

fn count(marks: &[Mark], event: &str) -> usize {
    marks.iter().filter(|mark| mark.event == event).count()
}

fn heard_over(talked: &TalkedOver, wanted: &Speech) -> Result<String> {
    let heard = first(after(&talked.marks, "speech-cut"), "heard")
        .and_then(|mark| mark.words.clone())
        .unwrap_or_default();
    anyhow::ensure!(
        first(&talked.marks, "speech-cut").is_none() || words_match(&heard, wanted.words),
        "Inconclusive, blame on hearing: {:?} was fed over the reply and heard as {heard:?}",
        wanted.words
    );
    Ok(heard)
}

fn squashed(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

fn occurrences(screen: &str, wanted: &str) -> usize {
    squashed(screen).matches(&squashed(wanted)).count()
}

fn heard_lines(screen: &str, starting: &str) -> usize {
    occurrences(screen, &format!("{HEARD}{starting}"))
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let driven = drive_cases(native, cases);
    let kept = voice::keep_engine_log(native);
    driven.and(kept)
}

fn drive_cases(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    needs_the_engine(native)?;
    cases.check(native, Case::EngineReady, engine_ready)?;
    let Some(voyager) = cases.make(native, Case::VoyagerIsBound, bind_voyager)? else {
        return Ok(());
    };
    cases.check(native, Case::MicrophoneStaysOpen, |native| {
        let talked = voice::talk_during_reply(
            native,
            &DOCK_ON_THIS_FLEET,
            None,
            "open-microphone",
            &["speech-ended"],
        )?;
        let playing = while_playing(&talked);
        Verdict::new()
            .expect(
                "while the reply plays the control is drawn listening while speaking, never busy",
                playing.iter().any(|look| look.label == SPEAKING_OPEN)
                    && playing.iter().all(|look| look.label != voice::BUSY),
            )
            .expect(
                "the app keeps recording the microphone while the reply plays",
                !playing.is_empty() && playing.iter().all(|look| look.recording),
            )
            .expect(
                "the reply plays to its end",
                talked.reached == ["speech-ended"] && count(&talked.marks, "speech-cut") == 0,
            )
            .observed("talkedOver", talked)
    })?;
    cases.check(native, Case::CutReplyStaysStopped, |native| {
        let talked = voice::talk_during_reply(
            native,
            &OPEN_THE_ROADMAP,
            Some(&STOP),
            "stop",
            &["heard"],
        )?;
        let long = first(&talked.marks, "speech-started")
            .and_then(|mark| mark.words.clone())
            .unwrap_or_default();
        anyhow::ensure!(
            long.starts_with(LONG_START),
            "Inconclusive, blame on hearing: the request was not heard as the roadmap, so the long reply was never spoken"
        );
        let heard = heard_over(&talked, &STOP)?;
        let stopped = after(&talked.marks, "speech-cut");
        native.click(&Target::CHAT_TOGGLE)?;
        let lines = native.settle(
            "the chat drawn with the long reply",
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
            |lines| lines.iter().any(|label| label.contains(LONG_START)),
        )?;
        Verdict::new()
            .expect(
                "the stop cuts the reply",
                first(&talked.marks, "speech-cut").is_some(),
            )
            .expect(
                "no piece of the cut reply plays again",
                pieces_of(stopped).iter().all(|piece| !long.contains(piece.as_str())),
            )
            .expect(
                "the speaker goes quiet after the stop",
                talked.silent_at_speaker_ms.is_some(),
            )
            .expect(
                "the reply's last sentence, never spoken, is in the chat",
                pieces_of(&talked.marks).iter().all(|piece| piece != LONG_LAST)
                    && lines.iter().any(|label| {
                        label.contains(LONG_START) && label.contains(LONG_LAST)
                    }),
            )
            .observed("heard", heard)?
            .observed("chatLines", lines)?
            .observed("talkedOver", talked)
    })?;
    cases.check(native, Case::BackchannelIsSent, |native| {
        let talked = voice::talk_during_reply(
            native,
            &DOCK_ON_THIS_FLEET,
            Some(&YEAH),
            "backchannel",
            &["sent"],
        )?;
        let heard = heard_over(&talked, &YEAH)?;
        let cut = first(&talked.marks, "speech-cut").is_some();
        let stopped = after(&talked.marks, "speech-cut");
        let until_sent = stopped
            .iter()
            .position(|mark| mark.event == "sent")
            .map_or(stopped, |at| &stopped[..at]);
        Verdict::new()
            .expect("the backchannel cuts the reply", cut)
            .expect(
                "the cut reply does not play again before the words are sent",
                count(until_sent, "piece-started") == 0 && count(until_sent, "speaker-opened") == 0,
            )
            .expect(
                "the backchannel is sent to Voyager once, as a new turn",
                count(stopped, "sent") == 1,
            )
            .observed("heard", heard)?
            .observed("onsetToSilenceAtSpeakerMs", talked.onset_to_silence_ms)?
            .observed("onsetToCutMs", talked.onset_to_cut_ms)?
            .observed("talkedOver", talked)
    })?;
    cases.check(native, Case::WordsAreANewTurn, |native| {
        let before = voice::terminal_text(native, &voyager)?;
        let talked = voice::talk_during_reply(
            native,
            &DOCK_ON_THIS_FLEET,
            Some(&WHAT_ABOUT_THE_TESTS),
            "steer",
            &["sent", "speech-ended"],
        )?;
        let screen = voice::terminal_text(native, &voyager)?;
        let cut = first(&talked.marks, "speech-cut").is_some();
        let heard = first(after(&talked.marks, "speech-cut"), "heard")
            .and_then(|mark| mark.words.clone());
        anyhow::ensure!(
            !cut || heard.is_some(),
            "Inconclusive, blame on hearing: the sentence fed over the reply cut it but was never heard"
        );
        let heard = heard.unwrap_or_default();
        let prompt = format!("{SPOKEN} {heard}");
        let received = occurrences(&screen, &format!("{HEARD}{prompt}"))
            - occurrences(&before, &format!("{HEARD}{prompt}"));
        let stopped = after(&talked.marks, "speech-cut");
        let until_answer = stopped
            .iter()
            .position(|mark| mark.event == "speech-started")
            .map_or(stopped, |at| &stopped[..at]);
        Verdict::new()
            .expect("the sentence cuts the reply", cut)
            .expect(
                "the stand-in receives the words once, as a plain spoken message",
                received == 1 && occurrences(&screen, CUT_OFF) == occurrences(&before, CUT_OFF),
            )
            .expect(
                "the app sends it once",
                count(after(&talked.marks, "speech-started"), "sent") == 1,
            )
            .expect(
                "the cut reply never resumes",
                count(until_answer, "piece-started") == 0,
            )
            .observed("expectedPrompt", &prompt)?
            .observed("standInScreen", screen)?
            .observed("talkedOver", talked)
    })?;
    cases.check(native, Case::SpeechDuringTheAcknowledgement, |native| {
        let before = voice::terminal_text(native, &voyager)?;
        let chat_before = voice::chat_lines(native)?;
        let question = speech::requests()?
            .into_iter()
            .find(|request| request.name == ROADMAP_QUESTION)
            .context("The synthetic requests have no roadmap question")?;
        let rest = DOCK_ON_THIS_FLEET.samples()?.trimmed_to_onset();
        let resumed = voice::resume_during(
            native,
            &question.samples,
            Some((&rest, &[ACKNOWLEDGED])),
            "speech-during-acknowledgement",
        )?;
        anyhow::ensure!(
            resumed.resumed_at_ms.is_some(),
            "Inconclusive, blame on the clip: the Sent. clip never started, so nothing was fed during one"
        );
        let screen = voice::terminal_text(native, &voyager)?;
        let added = voice::new_chat_lines(&chat_before, &voice::chat_lines(native)?);
        let marks = &resumed.marks;
        let spoken = &resumed.spoken_texts;
        let joining = format!("{SPOKEN} {ADDED}");
        Verdict::new()
            .expect(
                "speech during the acknowledgement stops it",
                first(marks, "acknowledgement-cut").is_some(),
            )
            .expect(
                "Voyager receives the question and then the speech, which says it joins the question",
                heard_lines(&screen, SPOKEN) == heard_lines(&before, SPOKEN) + 2
                    && heard_lines(&screen, &joining) == heard_lines(&before, &joining) + 1
                    && occurrences(&screen, "[whole]") == occurrences(&before, "[whole]")
                    && count(marks, "sent") == 2,
            )
            .expect(
                "only the answer to the whole request is spoken",
                spoken.len() == 1 && spoken[0] == SPOKEN_AS,
            )
            .expect(
                "the chat gains the question's reply and then the answer to the whole request",
                added.anchored
                    && added.lines.len() == 2
                    && added.lines[0].contains(LONG_START)
                    && added.lines[1] == SPOKEN_AS,
            )
            .observed("chatAdded", &added)?
            .observed("standInScreen", screen)?
            .observed("resumed", resumed)
    })
}

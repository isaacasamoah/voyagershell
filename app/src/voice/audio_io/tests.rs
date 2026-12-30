use super::*;
use crate::voice::silero::{Silero, hearing_clip};
use voyager_principles::serves;

fn loud() -> Vec<i16> {
    (0..FRAME)
        .map(|index| {
            let at = index as f32 / SAMPLE_RATE as f32;
            (4000.0 * (std::f32::consts::TAU * 1000.0 * at).sin()) as i16
        })
        .collect()
}

fn quiet() -> Vec<i16> {
    vec![10; FRAME]
}

fn spoken(count: usize) -> impl Iterator<Item = Vec<i16>> {
    const SYLLABLES: [f32; 5] = [1.0, 0.7, 0.35, 0.9, 0.3];
    (0..count).map(|index| {
        let strength = SYLLABLES[index % SYLLABLES.len()];
        loud()
            .into_iter()
            .map(|sample| (f32::from(sample) * strength) as i16)
            .collect()
    })
}

struct Listened {
    heard: Vec<Heard>,
    ended_at: Option<usize>,
    gate: Gate,
}

fn listen(
    detector: Box<dyn SpeechDetector>,
    frames: impl IntoIterator<Item = Vec<i16>>,
) -> Listened {
    let mut gate = Gate::new(detector);
    let mut heard = Vec::new();
    let mut ended_at = None;
    for (number, frame) in frames.into_iter().enumerate() {
        if let Some(event) = gate.push(frame) {
            heard.push(event);
            if event == Heard::Ended {
                ended_at = Some(number);
                break;
            }
        }
    }
    Listened {
        heard,
        ended_at,
        gate,
    }
}

fn run(frames: impl IntoIterator<Item = Vec<i16>>) -> (Vec<Heard>, Gate) {
    let listened = listen(Box::new(Loudness), frames);
    (listened.heard, listened.gate)
}

fn heard_by_the_model(frames: impl IntoIterator<Item = Vec<i16>>) -> Listened {
    listen(Box::new(Silero::new()), frames)
}

fn settled() -> impl Iterator<Item = Vec<i16>> {
    std::iter::repeat_n(quiet(), SETTLE_FRAMES)
}

fn framed(samples: &[i16]) -> Vec<Vec<i16>> {
    samples.chunks(FRAME).map(<[i16]>::to_vec).collect()
}

fn voice(name: &str, percent: i32) -> Vec<i16> {
    hearing_clip(name)
        .iter()
        .map(|sample| (i32::from(*sample) * percent / 100) as i16)
        .collect()
}

fn voiced(samples: &[i16]) -> std::ops::Range<usize> {
    let levels: Vec<f32> = samples.chunks(FRAME).map(plain_level).collect();
    let loudest = levels.iter().copied().fold(0.0, f32::max);
    let loud = |level: &f32| *level > loudest * 0.05;
    let first = levels.iter().position(loud).unwrap_or(0);
    let last = levels.iter().rposition(loud).unwrap_or(0);
    first..last + 1
}

fn first_voiced_frame(samples: &[i16]) -> usize {
    voiced(samples).start
}

fn trimmed(samples: &[i16]) -> &[i16] {
    let span = voiced(samples);
    &samples[span.start * FRAME..(span.end * FRAME).min(samples.len())]
}

fn hiss(count: usize, level: f32) -> Vec<Vec<i16>> {
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let samples: Vec<i16> = (0..count * FRAME)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let unit = (state >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0;
            (unit * level * 3f32.sqrt()) as i16
        })
        .collect();
    framed(&samples)
}

fn fan(count: usize, level: f32) -> Vec<Vec<i16>> {
    const POLES: [(f32, f32); 3] = [(0.99765, 0.0990), (0.963, 0.2965), (0.57, 1.0527)];
    const THROUGH: f32 = 0.1848;
    let mut held = [0.0f32; POLES.len()];
    let rumble: Vec<f32> = hiss(count, 1000.0)
        .concat()
        .into_iter()
        .map(|sample| {
            let white = f32::from(sample);
            for (held, (keep, add)) in held.iter_mut().zip(POLES) {
                *held = *held * keep + white * add;
            }
            held.iter().sum::<f32>() + white * THROUGH
        })
        .collect();
    let power = rumble.iter().map(|sample| sample * sample).sum::<f32>() / rumble.len() as f32;
    let scale = level / power.sqrt();
    let samples: Vec<i16> = rumble
        .iter()
        .map(|sample| (sample * scale) as i16)
        .collect();
    framed(&samples)
}

fn thud(frames: usize, hertz: f32, peak: f32, decay: f32) -> Vec<Vec<i16>> {
    let samples: Vec<i16> = (0..frames * FRAME)
        .map(|index| {
            let at = index as f32 / SAMPLE_RATE as f32;
            (peak * (-at / decay).exp() * (std::f32::consts::TAU * hertz * at).sin()) as i16
        })
        .collect();
    framed(&samples)
}

fn mixed(under: &mut [Vec<i16>], from: usize, over: &[i16]) {
    for (frame, part) in under[from..].iter_mut().zip(over.chunks(FRAME)) {
        for (sample, add) in frame.iter_mut().zip(part) {
            *sample = sample.saturating_add(*add);
        }
    }
}

fn one_whole_turn(frames: Vec<Vec<i16>>, voice_from: usize, voice_to: usize) {
    let mut listened = heard_by_the_model(frames);
    assert_eq!(listened.heard, vec![Heard::Settled, Heard::Ended]);
    let ended = listened.ended_at.unwrap();
    let kept = listened.gate.take().len() / FRAME;
    assert!(
        ended + 1 - kept <= voice_from,
        "kept from {} voice from {voice_from}",
        ended + 1 - kept
    );
    assert!(ended >= voice_to, "ended {ended} voice to {voice_to}");
}

#[test]
fn listening_starts_only_once_the_floor_has_settled() {
    let (heard, _) = run(std::iter::repeat_n(quiet(), SETTLE_FRAMES - 1));
    assert!(heard.is_empty());
    let (heard, _) = run(settled());
    assert_eq!(heard, vec![Heard::Settled]);
}

#[test]
fn a_long_pause_after_speech_ends_the_utterance() {
    let speech = settled()
        .chain(spoken(20))
        .chain(std::iter::repeat_n(quiet(), PAUSE_FRAMES));
    let (heard, mut gate) = run(speech);
    assert_eq!(heard, vec![Heard::Settled, Heard::Ended]);
    assert_eq!(gate.take().len(), (20 + PAUSE_FRAMES) * FRAME);
}

#[test]
fn a_turn_ends_after_two_and_a_half_seconds_of_quiet_and_not_before() {
    let frames = |millis: usize| millis / 20;
    let paused = settled()
        .chain(spoken(20))
        .chain(std::iter::repeat_n(quiet(), frames(2_480)))
        .chain(spoken(20));
    assert_eq!(run(paused).0, vec![Heard::Settled]);
    let ended = settled()
        .chain(spoken(20))
        .chain(std::iter::repeat_n(quiet(), frames(2_500)));
    assert_eq!(run(ended).0, vec![Heard::Settled, Heard::Ended]);
}

#[test]
fn a_pause_just_under_the_end_of_turn_silence_does_not_end_it() {
    let words = settled()
        .chain(spoken(20))
        .chain(std::iter::repeat_n(quiet(), PAUSE_FRAMES - 1))
        .chain(spoken(20));
    assert_eq!(run(words).0, vec![Heard::Settled]);
}

#[test]
fn the_room_is_quiet_only_after_the_end_of_turn_silence_since_any_sound() {
    let (_, gate) = run(settled());
    assert!(gate.quiet());
    let (_, gate) = run(settled().chain(std::iter::repeat_n(loud(), 3)));
    assert!(!gate.quiet());
    let (_, gate) = run(settled()
        .chain(std::iter::repeat_n(loud(), 3))
        .chain(std::iter::repeat_n(quiet(), PAUSE_FRAMES - 1)));
    assert!(!gate.quiet());
    let (_, gate) = run(settled()
        .chain(std::iter::repeat_n(loud(), 3))
        .chain(std::iter::repeat_n(quiet(), PAUSE_FRAMES)));
    assert!(gate.quiet());
}

#[test]
fn a_silent_room_keeps_listening_and_keeps_only_the_lead_in() {
    let (heard, mut gate) = run(settled().chain(std::iter::repeat_n(quiet(), 5000)));
    assert_eq!(heard, vec![Heard::Settled]);
    assert_eq!(gate.take().len(), LEAD_FRAMES * FRAME);
}

#[test]
fn speech_keeps_the_lead_in_before_its_onset() {
    let speech = settled()
        .chain(std::iter::repeat_n(quiet(), 200))
        .chain(spoken(20))
        .chain(std::iter::repeat_n(quiet(), PAUSE_FRAMES));
    let (_, mut gate) = run(speech);
    let kept = gate.take();
    let lead = LEAD_FRAMES + 1 - ONSET_FRAMES;
    assert_eq!(kept.len(), (lead + 20 + PAUSE_FRAMES) * FRAME);
    assert!(
        kept[..(lead - 1) * FRAME]
            .iter()
            .all(|sample| *sample == 10)
    );
}

fn events(frames: impl IntoIterator<Item = Vec<i16>>) -> (Vec<(usize, Heard)>, Gate) {
    let mut gate = Gate::new(Box::new(Loudness));
    let mut events = Vec::new();
    for (number, frame) in frames.into_iter().enumerate() {
        if let Some(event) = gate.push(frame) {
            events.push((number, event));
        }
    }
    (events, gate)
}

fn only(events: &[(usize, Heard)]) -> Vec<Heard> {
    events.iter().map(|(_, event)| *event).collect()
}

#[test]
fn a_short_pause_before_fifteen_seconds_of_speech_never_closes_a_piece() {
    let talk = settled()
        .chain(spoken(PIECE_SPEECH_FRAMES - 50))
        .chain(std::iter::repeat_n(quiet(), PIECE_PAUSE_FRAMES + 5))
        .chain(spoken(40))
        .chain(std::iter::repeat_n(quiet(), PAUSE_FRAMES));
    let (events, _) = events(talk);
    assert_eq!(only(&events), vec![Heard::Settled, Heard::Ended]);
}

#[test]
fn after_fifteen_seconds_of_speech_a_short_pause_closes_a_piece_and_the_turn_goes_on() {
    let speech = PIECE_SPEECH_FRAMES + 10;
    let talk = settled()
        .chain(spoken(speech))
        .chain(std::iter::repeat_n(quiet(), PIECE_PAUSE_FRAMES + 5))
        .chain(spoken(100))
        .chain(std::iter::repeat_n(quiet(), PAUSE_FRAMES + 20));
    let mut gate = Gate::new(Box::new(Loudness));
    let mut events = Vec::new();
    let mut pieces = Vec::new();
    for (number, frame) in talk.enumerate() {
        let event = gate.push(frame);
        if let Some(event) = event {
            events.push((number, event));
        }
        match event {
            Some(Heard::Piece) => pieces.push((gate.holds_speech(), gate.take_piece().len())),
            Some(Heard::Ended) => {
                pieces.push((gate.holds_speech(), gate.take().len()));
                break;
            }
            _ => {}
        }
    }
    let piece_at = SETTLE_FRAMES + speech + PIECE_PAUSE_FRAMES - 1;
    let ended_at = SETTLE_FRAMES + speech + PIECE_PAUSE_FRAMES + 5 + 100 + PAUSE_FRAMES - 1;
    assert_eq!(
        events,
        vec![
            (SETTLE_FRAMES - 1, Heard::Settled),
            (piece_at, Heard::Piece),
            (ended_at, Heard::Ended),
        ]
    );
    assert_eq!(
        pieces,
        vec![
            (true, (speech + PIECE_PAUSE_FRAMES) * FRAME),
            (true, (5 + 100 + PAUSE_FRAMES) * FRAME),
        ]
    );
}

#[test]
fn the_turn_still_ends_after_the_long_pause_and_its_last_piece_holds_no_speech() {
    let talk = settled()
        .chain(spoken(PIECE_SPEECH_FRAMES + 10))
        .chain(std::iter::repeat_n(quiet(), PAUSE_FRAMES));
    let mut gate = Gate::new(Box::new(Loudness));
    let mut heard = Vec::new();
    for frame in talk {
        match gate.push(frame) {
            Some(Heard::Piece) => {
                heard.push((Heard::Piece, gate.holds_speech()));
                gate.take_piece();
            }
            Some(event) => heard.push((event, gate.holds_speech())),
            None => {}
        }
    }
    assert_eq!(
        heard,
        vec![
            (Heard::Settled, false),
            (Heard::Piece, true),
            (Heard::Ended, false),
        ]
    );
}

#[test]
fn speech_with_no_short_pause_is_cut_into_pieces_of_sixty_seconds_and_the_turn_never_ends() {
    let talk = (0..PIECE_MOST_FRAMES * 2 / 23 + 20)
        .flat_map(|_| spoken(20).chain(std::iter::repeat_n(quiet(), 3)));
    let (events, gate) = events(settled().chain(talk));
    assert_eq!(
        only(&events),
        vec![Heard::Settled, Heard::Piece, Heard::Piece]
    );
    let first = SETTLE_FRAMES + PIECE_MOST_FRAMES - 1;
    assert_eq!(events[1].0, first);
    assert_eq!(events[2].0, first + PIECE_MOST_FRAMES);
    assert!(gate.speaking());
}

#[test]
fn a_piece_cut_for_length_holds_sixty_seconds_of_audio_with_its_lead_in() {
    let talk = settled()
        .chain(std::iter::repeat_n(quiet(), 20))
        .chain(spoken(PIECE_MOST_FRAMES + 100));
    let mut gate = Gate::new(Box::new(Loudness));
    let mut pieces = Vec::new();
    for frame in talk {
        if gate.push(frame) == Some(Heard::Piece) {
            pieces.push(gate.take_piece().len());
        }
    }
    assert_eq!(pieces, vec![PIECE_MOST_FRAMES * FRAME]);
}

#[test]
fn a_new_gate_starts_its_detector_from_silence() {
    struct Remembers(bool);
    impl SpeechDetector for Remembers {
        fn probability(&mut self, _: &[i16]) -> f32 {
            if self.0 { 1.0 } else { 0.0 }
        }
        fn reset(&mut self) {
            self.0 = false;
        }
    }
    let listened = listen(
        Box::new(Remembers(true)),
        settled().chain(std::iter::repeat_n(quiet(), 100)),
    );
    assert_eq!(listened.heard, vec![Heard::Settled]);
    assert!(!listened.gate.speaking());
}

#[test]
fn a_quiet_voice_at_six_hundredths_of_its_level_is_one_whole_turn_with_its_first_word() {
    for name in ["question-02", "command-21", "command-28"] {
        let clip = voice(name, 6);
        let mut frames: Vec<Vec<i16>> = settled().chain(std::iter::repeat_n(quiet(), 50)).collect();
        let from = frames.len();
        frames.extend(framed(&clip));
        let to = frames.len();
        frames.extend(std::iter::repeat_n(quiet(), PAUSE_FRAMES + 25));
        one_whole_turn(frames, from + first_voiced_frame(&clip), to);
    }
}

#[test]
fn a_pause_of_one_point_four_seconds_mid_request_keeps_the_turn() {
    for percent in [100, 6] {
        let first = voice("command-21", percent);
        let second = voice("question-02", percent);
        let (first, second) = (trimmed(&first), trimmed(&second));
        let mut frames: Vec<Vec<i16>> = settled().chain(std::iter::repeat_n(quiet(), 50)).collect();
        let from = frames.len();
        frames.extend(framed(first));
        frames.extend(std::iter::repeat_n(quiet(), 70));
        frames.extend(framed(second));
        let to = frames.len();
        frames.extend(std::iter::repeat_n(quiet(), PAUSE_FRAMES + 25));
        one_whole_turn(frames, from, to);
    }
}

#[test]
fn a_thump_as_the_microphone_opens_is_not_speech() {
    let mut opening = thud(10, 120.0, 8000.0, 0.03);
    opening.extend(std::iter::repeat_n(quiet(), SETTLE_FRAMES + 300));
    let listened = heard_by_the_model(opening);
    assert_eq!(listened.heard, vec![Heard::Settled]);
}

#[test]
fn short_clicks_while_listening_are_not_speech() {
    let mut frames: Vec<Vec<i16>> = settled().collect();
    for _ in 0..40 {
        frames.extend(thud(2, 2500.0, 6000.0, 0.006));
        frames.extend(std::iter::repeat_n(quiet(), 8));
    }
    frames.extend(std::iter::repeat_n(quiet(), PAUSE_FRAMES * 2));
    let listened = heard_by_the_model(frames);
    assert_eq!(listened.heard, vec![Heard::Settled]);
    assert!(listened.gate.quiet());
}

#[test]
fn a_sound_that_switches_on_and_stays_is_not_a_turn() {
    let mut frames = hiss(200, 100.0);
    frames.extend(hiss(400, 400.0));
    let listened = heard_by_the_model(frames);
    assert_eq!(listened.heard, vec![Heard::Settled]);
    assert!(!listened.gate.speaking());
}

#[test]
fn speech_as_a_fan_switches_on_is_still_a_turn() {
    let clip = voice("question-04", 15);
    let mut frames = hiss(200, 100.0);
    frames.extend(hiss(300, 400.0));
    mixed(&mut frames, 190, &clip);
    one_whole_turn(
        frames,
        190 + first_voiced_frame(&clip),
        190 + clip.len() / FRAME,
    );
}

#[test]
fn a_steady_loud_hiss_is_never_speech() {
    let listened = heard_by_the_model(hiss(750, 1500.0));
    assert_eq!(listened.heard, vec![Heard::Settled]);
}

#[test]
fn a_low_thud_like_a_distant_door_is_not_speech() {
    let mut frames: Vec<Vec<i16>> = settled().collect();
    for _ in 0..6 {
        frames.extend(thud(60, 70.0, 3000.0, 0.12));
        frames.extend(std::iter::repeat_n(quiet(), PAUSE_FRAMES));
    }
    let listened = heard_by_the_model(frames);
    assert_eq!(listened.heard, vec![Heard::Settled]);
    assert!(listened.gate.quiet());
}

#[test]
fn a_quiet_voice_over_a_steady_hiss_is_still_heard() {
    let clip = voice("command-25", 15);
    let mut frames = hiss(400, 400.0);
    mixed(&mut frames, 100, &clip);
    one_whole_turn(
        frames,
        100 + first_voiced_frame(&clip),
        100 + clip.len() / FRAME,
    );
}

#[test]
fn a_quiet_voice_by_a_fan_is_heard_however_long_the_microphone_has_waited() {
    let missed: Vec<(&str, usize)> = [
        ("question-02", 50),
        ("question-02", 1500),
        ("command-21", 1540),
    ]
    .into_iter()
    .filter(|(name, waited)| {
        let clip = voice(name, 3);
        let from = SETTLE_FRAMES + waited;
        let to = from + clip.len() / FRAME;
        let mut frames = fan(to + PAUSE_FRAMES + 25, 60.0);
        mixed(&mut frames, from, &clip);
        let mut listened = heard_by_the_model(frames);
        let first_kept = listened
            .ended_at
            .map(|ended| ended + 1 - listened.gate.take().len() / FRAME);
        first_kept.is_none_or(|first| first > from + first_voiced_frame(&clip))
    })
    .collect();
    assert!(missed.is_empty(), "missed after waiting frames: {missed:?}");
}

#[test]
fn a_quiet_voice_by_a_fan_is_heard_soon_after_a_long_turn() {
    const LONG_TURN: [&str; 10] = [
        "question-01",
        "question-03",
        "question-04",
        "question-06",
        "question-10",
        "question-12",
        "question-15",
        "question-18",
        "command-22",
        "command-26",
    ];
    let long_turn: Vec<i16> = LONG_TURN.iter().flat_map(|name| voice(name, 25)).collect();
    let missed: Vec<&str> = ["question-02", "command-21", "command-28"]
        .into_iter()
        .filter(|name| {
            let clip = voice(name, 3);
            let after = PAUSE_FRAMES + 25 + clip.len() / FRAME;
            let mut frames = fan(SETTLE_FRAMES + long_turn.len() / FRAME + after, 60.0);
            mixed(&mut frames, SETTLE_FRAMES, &long_turn);
            let mut gate = Gate::new(Box::new(Silero::new()));
            let mut frames = frames.into_iter();
            assert!(frames.any(|frame| gate.push(frame) == Some(Heard::Ended)));
            gate.take();
            let mut rest: Vec<Vec<i16>> = frames.collect();
            assert!(rest.len() < after, "the long turn ended early");
            mixed(&mut rest, 25, &clip);
            !rest.into_iter().any(|frame| {
                gate.push(frame);
                gate.speaking()
            })
        })
        .collect();
    assert!(missed.is_empty(), "missed after a long turn: {missed:?}");
}

#[test]
fn a_murmur_is_not_cleared_from_the_detector_while_it_lasts() {
    struct LoudOnceCleared(usize);
    impl SpeechDetector for LoudOnceCleared {
        fn probability(&mut self, _: &[i16]) -> f32 {
            if self.0 > 1 {
                1.0
            } else {
                SPEAKING_PROBABILITY
            }
        }
        fn reset(&mut self) {
            self.0 += 1;
        }
    }
    let murmur = std::iter::repeat_n(quiet(), PAUSE_FRAMES * 3);
    let listened = listen(Box::new(LoudOnceCleared(0)), settled().chain(murmur));
    assert_eq!(listened.heard, vec![Heard::Settled]);
    assert!(!listened.gate.speaking());
}

fn scrap(name: &str, length: usize) -> (Vec<Vec<i16>>, usize) {
    let clip = voice(name, 25);
    let from = SETTLE_FRAMES + 400;
    let mut frames = hiss(from + length + PAUSE_FRAMES + 25, 10.0);
    mixed(&mut frames, from, &trimmed(&clip)[..length * FRAME]);
    (frames, from)
}

#[test]
fn a_scrap_of_voice_too_short_for_a_word_is_not_speech() {
    for name in ["question-02", "question-05", "question-09"] {
        let (frames, _) = scrap(name, 5);
        let listened = heard_by_the_model(frames);
        assert_eq!(listened.heard, vec![Heard::Settled], "{name}");
        assert!(!listened.gate.speaking(), "{name}");
    }
}

#[test]
fn a_single_short_word_is_a_whole_turn() {
    for name in ["question-02", "command-21", "command-28"] {
        let (frames, from) = scrap(name, 18);
        one_whole_turn(frames, from, from + 18);
    }
}

#[test]
fn a_steady_hum_is_not_speech() {
    let hum = vec![150i16; FRAME];
    let listened = heard_by_the_model(std::iter::repeat_n(hum, 600));
    assert_eq!(listened.heard, vec![Heard::Settled]);
}

#[test]
fn a_wave_file_round_trips_its_rate_and_samples() {
    let pcm = vec![1, 0, 2, 0, 255, 127];
    let clip = parse_wav(&wav(24_000, &pcm)).unwrap();
    assert_eq!((clip.rate, clip.pcm), (24_000, pcm));
}

#[test]
fn a_streaming_wave_header_with_an_unknown_length_reads_to_the_end() {
    let mut bytes = wav(24_000, &[1, 0, 2, 0]);
    bytes[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
    let clip = parse_wav(&bytes).unwrap();
    assert_eq!(clip.pcm, vec![1, 0, 2, 0]);
}

#[test]
fn stereo_or_non_wave_bytes_are_refused() {
    let mut bytes = wav(24_000, &[0, 0]);
    bytes[22] = 2;
    assert!(parse_wav(&bytes).is_none());
    assert!(parse_wav(b"nope").is_none());
}

#[test]
fn a_gate_that_gave_up_an_utterance_hears_the_next_one_without_settling_again() {
    let mut gate = Gate::new(Box::new(Loudness));
    let turn = |gate: &mut Gate| {
        let frames = spoken(20).chain((0..PAUSE_FRAMES).map(|_| quiet()));
        let ended: Vec<Heard> = frames.filter_map(|frame| gate.push(frame)).collect();
        assert_eq!(ended.last(), Some(&Heard::Ended));
        gate.take().len()
    };
    for _ in 0..SETTLE_FRAMES {
        gate.push(quiet());
    }
    let first = turn(&mut gate);
    assert!(!gate.speaking());
    assert_eq!(turn(&mut gate), first);
}

const SERVER: &str = r#"{"default_sink_name": "desk"}"#;

fn sinks(form: &str, active: &str) -> String {
    format!(
        r#"[{{"name": "other", "properties": {{"device.form_factor": "headset"}}, "active_port": null, "ports": []}},
        {{"name": "desk", "properties": {{{form}}}, "active_port": "{active}",
          "ports": [{{"name": "speaker", "type": "Speaker"}}, {{"name": "jack", "type": "Headphones"}}]}}]"#
    )
}

#[test]
fn the_default_output_counts_as_headphones_by_its_form_or_its_active_port() {
    for form in HEADPHONE_FORMS {
        let listed = sinks(&format!(r#""device.form_factor": "{form}""#), "speaker");
        let worn = default_sink_is_headphones(SERVER.as_bytes(), listed.as_bytes());
        assert_eq!(worn, Some(true), "{form}");
    }
    let by_port = sinks("", "jack");
    assert_eq!(
        default_sink_is_headphones(SERVER.as_bytes(), by_port.as_bytes()),
        Some(true)
    );
}

#[test]
fn a_speaker_another_sinks_headset_and_an_unreadable_answer_are_not_headphones() {
    for listed in [
        sinks("", "speaker"),
        sinks(r#""device.form_factor": "speaker""#, "speaker"),
        "[]".to_owned(),
        "not json".to_owned(),
    ] {
        let worn = default_sink_is_headphones(SERVER.as_bytes(), listed.as_bytes());
        assert_ne!(worn, Some(true), "{listed}");
    }
    let unnamed = default_sink_is_headphones(b"{}", sinks("", "jack").as_bytes());
    assert_eq!(unnamed, None);
}

#[test]
fn base64_matches_the_standard_vectors() {
    assert_eq!(base64(b""), "");
    assert_eq!(base64(b"f"), "Zg==");
    assert_eq!(base64(b"fo"), "Zm8=");
    assert_eq!(base64(b"foo"), "Zm9v");
    assert_eq!(base64(b"foobar"), "Zm9vYmFy");
}

serves!(
    Principle::VoiceIsThePersons,
    a_low_thud_like_a_distant_door_is_not_speech,
    a_pause_just_under_the_end_of_turn_silence_does_not_end_it,
    a_steady_loud_hiss_is_never_speech,
    a_thump_as_the_microphone_opens_is_not_speech,
    after_fifteen_seconds_of_speech_a_short_pause_closes_a_piece_and_the_turn_goes_on,
    speech_with_no_short_pause_is_cut_into_pieces_of_sixty_seconds_and_the_turn_never_ends
);

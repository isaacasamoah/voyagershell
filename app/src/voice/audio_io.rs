use crate::voice::speech::{Clip, SAMPLE_RATE};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    process::{Child, ChildStdin, Command, Stdio},
    thread::{self, JoinHandle},
    time::Duration,
};

pub const FRAME: usize = 320;
const SETTLE_FRAMES: usize = 15;
const ONSET_FRAMES: usize = 8;
pub(crate) const PAUSE_FRAMES: usize = 125;
const PIECE_SPEECH_FRAMES: usize = 750;
const PIECE_PAUSE_FRAMES: usize = 15;
pub(crate) const PIECE_MOST_FRAMES: usize = 3000;
const LEAD_FRAMES: usize = 50;
const FLOOR_FRAMES: usize = 100;
const MIN_THRESHOLD: f32 = 200.0;
const FLOOR_FACTOR: f32 = 3.0;
const START_PROBABILITY: f32 = 0.65;
const SPEAKING_PROBABILITY: f32 = 0.15;
const PLAYING_LOOK: Duration = Duration::from_millis(20);
const HEADPHONE_FORMS: [&str; 3] = ["headset", "headphone", "hands-free"];

pub trait SpeechDetector {
    fn probability(&mut self, frame: &[i16]) -> f32;
    fn reset(&mut self);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Heard {
    Settled,
    Piece,
    Ended,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Piece {
    frames: usize,
    speech: usize,
}

impl Piece {
    fn closes(self, quiet: usize) -> bool {
        (self.speech >= PIECE_SPEECH_FRAMES && quiet >= PIECE_PAUSE_FRAMES)
            || self.frames >= PIECE_MOST_FRAMES
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stage {
    Settling { seen: usize },
    Waiting { run: usize, silent: usize },
    Speaking { piece: Piece, quiet: usize },
}

pub struct Gate {
    detector: Box<dyn SpeechDetector>,
    floors: VecDeque<f32>,
    stage: Stage,
    kept: VecDeque<Vec<i16>>,
    kept_speech: bool,
    since_sound: usize,
}

impl Gate {
    pub fn new(mut detector: Box<dyn SpeechDetector>) -> Self {
        detector.reset();
        Self {
            detector,
            floors: VecDeque::new(),
            stage: Stage::Settling { seen: 0 },
            kept: VecDeque::new(),
            kept_speech: false,
            since_sound: PAUSE_FRAMES,
        }
    }

    pub fn push(&mut self, frame: Vec<i16>) -> Option<Heard> {
        let probability = self.detector.probability(&frame);
        let speech = probability >= SPEAKING_PROBABILITY;
        let sounding = above_floor(&mut self.floors, plain_level(&frame)) || speech;
        if !matches!(self.stage, Stage::Settling { .. }) {
            self.since_sound = if sounding { 0 } else { self.since_sound + 1 };
        }
        match &mut self.stage {
            Stage::Settling { seen } => {
                *seen += 1;
                if *seen < SETTLE_FRAMES {
                    None
                } else {
                    self.stage = Stage::Waiting { run: 0, silent: 0 };
                    Some(Heard::Settled)
                }
            }
            Stage::Waiting { run, silent } => {
                *run = if probability >= START_PROBABILITY {
                    *run + 1
                } else {
                    0
                };
                let run = *run;
                *silent = if speech { 0 } else { *silent + 1 };
                if *silent >= PAUSE_FRAMES {
                    *silent = 0;
                    self.detector.reset();
                }
                self.kept.push_back(frame);
                if run >= ONSET_FRAMES {
                    self.kept_speech = true;
                    self.stage = Stage::Speaking {
                        piece: Piece {
                            frames: self.kept.len(),
                            speech: run,
                        },
                        quiet: 0,
                    };
                } else if self.kept.len() > LEAD_FRAMES {
                    self.kept.pop_front();
                }
                None
            }
            Stage::Speaking { piece, quiet } => {
                piece.frames += 1;
                *quiet = if speech { 0 } else { *quiet + 1 };
                if speech {
                    piece.speech += 1;
                    self.kept_speech = true;
                }
                self.kept.push_back(frame);
                if *quiet >= PAUSE_FRAMES {
                    Some(Heard::Ended)
                } else if piece.closes(*quiet) {
                    *piece = Piece::default();
                    Some(Heard::Piece)
                } else {
                    None
                }
            }
        }
    }

    pub fn speaking(&self) -> bool {
        matches!(self.stage, Stage::Speaking { .. })
    }

    pub fn may_be_speaking(&self) -> bool {
        matches!(
            self.stage,
            Stage::Waiting { silent: 0, .. } | Stage::Speaking { .. }
        )
    }

    pub fn quiet(&self) -> bool {
        self.since_sound >= PAUSE_FRAMES && !matches!(self.stage, Stage::Speaking { .. })
    }

    pub fn holds_speech(&self) -> bool {
        self.kept_speech
    }

    pub fn take_piece(&mut self) -> Vec<i16> {
        self.kept_speech = false;
        self.kept.drain(..).flatten().collect()
    }

    pub fn take(&mut self) -> Vec<i16> {
        self.stage = Stage::Waiting { run: 0, silent: 0 };
        self.detector.reset();
        self.take_piece()
    }
}

fn above_floor(floors: &mut VecDeque<f32>, level: f32) -> bool {
    floors.push_back(level);
    if floors.len() > FLOOR_FRAMES {
        floors.pop_front();
    }
    let floor = floors.iter().copied().fold(f32::MAX, f32::min);
    level > (floor * FLOOR_FACTOR).max(MIN_THRESHOLD)
}

pub(crate) fn plain_level(frame: &[i16]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    let sum: f64 = frame.iter().map(|sample| f64::from(*sample).powi(2)).sum();
    (sum / frame.len() as f64).sqrt() as f32
}

pub struct Capture {
    child: Child,
}

impl Capture {
    pub fn open() -> io::Result<Self> {
        let child = Command::new("parec")
            .args([
                "--raw",
                "--format=s16le",
                &format!("--rate={SAMPLE_RATE}"),
                "--channels=1",
                "--latency-msec=20",
                "--client-name=voyager-voice",
                "--stream-name=voyager-voice",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self { child })
    }

    pub fn frame(&mut self) -> io::Result<Vec<i16>> {
        let output = self
            .child
            .stdout
            .as_mut()
            .ok_or_else(|| io::Error::other("The microphone stream has no output"))?;
        let mut bytes = [0u8; FRAME * 2];
        output.read_exact(&mut bytes)?;
        Ok(bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair))
            .collect())
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct Playing {
    child: Child,
    input: Option<ChildStdin>,
    writer: Option<JoinHandle<()>>,
}

impl Playing {
    pub fn open(rate: u32) -> io::Result<Self> {
        let mut child = Command::new("paplay")
            .args([
                "--raw",
                "--format=s16le",
                &format!("--rate={rate}"),
                "--channels=1",
                "--latency-msec=40",
                "--client-name=voyager-voice",
                "--stream-name=voyager-voice",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("The speaker stream has no input"))?;
        Ok(Self {
            child,
            input: Some(input),
            writer: None,
        })
    }

    pub fn play(&mut self, pieces: impl Iterator<Item = Vec<u8>> + Send + 'static) {
        if let Some(mut input) = self.input.take() {
            self.writer = Some(thread::spawn(move || {
                for pcm in pieces {
                    if input.write_all(&pcm).is_err() {
                        break;
                    }
                }
            }));
        }
    }

    pub fn finish(mut self, cut: &dyn Fn() -> bool) -> io::Result<()> {
        self.input = None;
        while self.child.try_wait()?.is_none() {
            if cut() {
                self.child.kill()?;
                self.child.wait()?;
                self.writer = None;
                return Ok(());
            }
            thread::sleep(PLAYING_LOOK);
        }
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
        Ok(())
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        if self.writer.is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

pub fn headphones_in_use() -> bool {
    let read = |arguments: &[&str]| {
        Command::new("pactl")
            .arg("--format=json")
            .args(arguments)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| output.stdout)
    };
    let (Some(server), Some(sinks)) = (read(&["info"]), read(&["list", "sinks"])) else {
        return false;
    };
    default_sink_is_headphones(&server, &sinks).unwrap_or(false)
}

fn default_sink_is_headphones(server: &[u8], sinks: &[u8]) -> Option<bool> {
    let server: serde_json::Value = serde_json::from_slice(server).ok()?;
    let sinks: serde_json::Value = serde_json::from_slice(sinks).ok()?;
    let name = server["default_sink_name"].as_str()?;
    let sink = sinks.as_array()?.iter().find(|sink| sink["name"] == name)?;
    let form = sink["properties"]["device.form_factor"].as_str();
    let active = sink["active_port"].as_str();
    let port = sink["ports"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|port| active.is_some_and(|active| port["name"] == active));
    Some(
        form.is_some_and(|form| HEADPHONE_FORMS.contains(&form))
            || port.is_some_and(|port| port["type"] == "Headphones"),
    )
}

pub fn wav(rate: u32, pcm: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(44 + pcm.len());
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    bytes.extend_from_slice(pcm);
    bytes
}

pub fn samples_wav(samples: &[i16]) -> Vec<u8> {
    let pcm: Vec<u8> = samples
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    wav(SAMPLE_RATE, &pcm)
}

pub fn parse_wav(bytes: &[u8]) -> Option<Clip> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut at = 12;
    let mut rate = None;
    while at + 8 <= bytes.len() {
        let name = &bytes[at..at + 4];
        let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?) as usize;
        let body = at + 8;
        match name {
            b"fmt " => {
                let format = bytes.get(body..body + 16)?;
                let channels = u16::from_le_bytes([format[2], format[3]]);
                let bits = u16::from_le_bytes([format[14], format[15]]);
                if channels != 1 || bits != 16 {
                    return None;
                }
                rate = Some(u32::from_le_bytes(format[4..8].try_into().ok()?));
            }
            b"data" => {
                let end = body.saturating_add(size).min(bytes.len());
                let mut pcm = bytes[body..end].to_vec();
                pcm.truncate(pcm.len() & !1);
                return Some(Clip { rate: rate?, pcm });
            }
            _ => {}
        }
        at = body.checked_add(size)?.checked_add(size & 1)?;
    }
    None
}

pub fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let value = group.iter().enumerate().fold(0u32, |value, (index, byte)| {
            value | u32::from(*byte) << (16 - 8 * index)
        });
        for index in 0..4 {
            if index <= group.len() {
                text.push(char::from(TABLE[(value >> (18 - 6 * index) & 63) as usize]));
            } else {
                text.push('=');
            }
        }
    }
    text
}

#[cfg(test)]
pub(crate) struct Loudness;

#[cfg(test)]
impl SpeechDetector for Loudness {
    fn probability(&mut self, frame: &[i16]) -> f32 {
        if plain_level(frame) > 500.0 { 1.0 } else { 0.0 }
    }

    fn reset(&mut self) {}
}

#[cfg(test)]
mod tests;

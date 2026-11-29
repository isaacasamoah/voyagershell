use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use voyager_app::{
    client::Client,
    core::Core,
    omni::Settings,
    speech::{Hearing, Standing, Utterance},
    voice_layer,
    voice_parts::{Phase, System, Trace, Voyager},
};

const SERVER: &str = r#"#!/usr/bin/env python3
import http.server, sys
port = int(sys.argv[sys.argv.index("--port") + 1])
class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Length", "2")
        self.end_headers()
        self.wfile.write(b"ok")
    def do_POST(self):
        self.send_response(500)
        self.send_header("Content-Length", "0")
        self.end_headers()
    def log_message(self, *arguments):
        pass
http.server.HTTPServer(("127.0.0.1", port), Handler).serve_forever()
"#;

struct Absent;

impl Voyager for Absent {
    fn standing(&self) -> Standing {
        Standing::NotRunning
    }

    fn say(&self, _: &str) -> Result<(), voyager_app::voice_parts::SendFailure> {
        Err(voyager_app::voice_parts::SendFailure {
            reason: "Not sent. Voyager is absent.".into(),
            refused: true,
            phrase: voyager_app::speech::Phrase::Gone,
        })
    }
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("voyager-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn engine_folder(root: &Path) -> Settings {
    let engine = root.join("engine");
    fs::create_dir_all(&engine).unwrap();
    let server = engine.join("llama-server");
    fs::write(&server, SERVER).unwrap();
    fs::set_permissions(&server, fs::Permissions::from_mode(0o755)).unwrap();
    for name in [
        "LFM3-Omni-2B-Q4_K_M.gguf",
        "mmproj-LFM3-Omni-2B-Q4_K_M.gguf",
    ] {
        fs::write(engine.join(name), b"stand-in model").unwrap();
    }
    Settings {
        cache: root.join("cache"),
        directory: engine,
        server: None,
        gpu_layers: 0,
        huggingface: root.join("hub"),
    }
}

fn live_engines(core: &mut Core) -> Vec<String> {
    core.terminal_list()
        .unwrap()
        .into_iter()
        .filter(|terminal| {
            terminal.is_live()
                && terminal.labels.get("voyager.service").map(String::as_str)
                    == Some("voice-engine")
        })
        .map(|terminal| terminal.address)
        .collect()
}

#[test]
fn an_engine_that_cannot_warm_up_is_stopped_and_the_reason_is_shown() {
    let session = format!("voyager-voice-engine-{}", std::process::id());
    let root = folder("voice-engine");
    let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let client = Client::open(session.clone(), root.to_string_lossy().into_owned());
        let layer = voice_layer::start(
            client,
            engine_folder(&root),
            Arc::new(Absent),
            voyager_app::replies::Replies::default(),
            Arc::new(Vec::<String>::new),
            Arc::new(System),
            Trace::off(),
        );
        let until = Instant::now() + Duration::from_secs(60);
        let mut state = layer.snapshot();
        while !matches!(state.phase, Phase::Unavailable(_)) {
            assert!(Instant::now() < until, "Voice never reported a failure");
            state = layer.wait_changed(state.version, Duration::from_millis(250));
        }
        let Phase::Unavailable(reason) = &state.phase else {
            unreachable!()
        };
        assert!(reason.contains("refused speech"), "{reason}");
        let mut core = Core::connect(&session).unwrap();
        assert_eq!(live_engines(&mut core), Vec::<String>::new());
    }));
    let mut cleanup = Core::connect(&session).unwrap();
    let _ = cleanup.server_stop();
    let _ = fs::remove_dir_all(&root);
    if let Err(failure) = checked {
        std::panic::resume_unwind(failure);
    }
}

const SPLIT_REQUESTS: usize = 12;
const FRAME: usize = 320;
const QUIET_LEVEL: f64 = 200.0;
const PAD: usize = 320;

fn split_requests() -> Vec<(String, String, Vec<i16>, Vec<i16>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/native/fixtures/hearing");
    let table = fs::read_to_string(root.join("hearing.tsv")).unwrap();
    let pcm = fs::read(root.join("hearing.s16")).unwrap();
    let mut at = 0;
    let mut split = Vec::new();
    for line in table.lines() {
        let fields: Vec<&str> = line.splitn(4, '\t').collect();
        let count: usize = fields[2].parse().unwrap();
        let samples: Vec<i16> = pcm[at..at + count * 2]
            .chunks(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        at += count * 2;
        if split.len() == SPLIT_REQUESTS || fields[3].split_whitespace().count() < 5 {
            continue;
        }
        let loud: Vec<bool> = samples
            .chunks(FRAME)
            .map(|chunk| {
                let sum: f64 = chunk.iter().map(|s| f64::from(*s).powi(2)).sum();
                (sum / chunk.len() as f64).sqrt() > QUIET_LEVEL
            })
            .collect();
        let (Some(first), Some(last)) = (
            loud.iter().position(|loud| *loud),
            loud.iter().rposition(|loud| *loud),
        ) else {
            continue;
        };
        let middle = (first + last) / 2;
        let Some(cut) = (first..=last)
            .filter(|index| !loud[*index])
            .min_by_key(|index| index.abs_diff(middle))
        else {
            continue;
        };
        let (head, tail) = samples.split_at(cut * FRAME);
        split.push((
            fields[0].to_owned(),
            fields[3].to_owned(),
            head.to_vec(),
            tail.to_vec(),
        ));
    }
    split
}

fn padded(samples: &[i16], frames: usize) -> Utterance {
    let mut samples = samples.to_vec();
    samples.extend(std::iter::repeat_n(0, frames * PAD));
    Utterance { samples }
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn word_errors(heard: &str, spoken: &str) -> usize {
    let (heard, spoken) = (words(heard), words(spoken));
    let mut row: Vec<usize> = (0..=heard.len()).collect();
    for (i, said) in spoken.iter().enumerate() {
        let mut next = vec![i + 1];
        for (j, got) in heard.iter().enumerate() {
            next.push(
                (row[j] + usize::from(said != got))
                    .min(row[j + 1] + 1)
                    .min(next[j] + 1),
            );
        }
        row = next;
    }
    row[heard.len()]
}

struct Engine {
    server: std::process::Child,
    omni: voyager_app::omni::Omni,
}

impl Engine {
    fn start(log: &str) -> Self {
        let folder = PathBuf::from(std::env::var_os("VOYAGER_OVERLAP_ENGINE").unwrap());
        let files = voyager_app::omni::Files {
            server: folder.join("llama-server"),
            model: folder.join("LFM3-Omni-2B-Q4_K_M.gguf"),
            projector: folder.join("mmproj-LFM3-Omni-2B-Q4_K_M.gguf"),
        };
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let arguments = voyager_app::omni::arguments(&files, port, 0);
        let log = fs::File::create(std::env::var_os(log).unwrap()).unwrap();
        let server = std::process::Command::new(&arguments[0])
            .args(&arguments[1..])
            .env("LD_LIBRARY_PATH", &folder)
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        println!("engine pid {}", server.id());
        let omni = voyager_app::omni::Omni::new(port);
        let until = Instant::now() + Duration::from_secs(180);
        while omni.warm().is_err() {
            assert!(Instant::now() < until, "the engine never warmed");
            std::thread::sleep(Duration::from_millis(500));
        }
        Self { server, omni }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

#[test]
#[ignore = "measures the real voice engine; run only under heavy voice with VOYAGER_OVERLAP_ENGINE set"]
fn the_resumed_part_and_the_whole_request_heard_in_sequence_or_together() {
    let engine = Engine::start("VOYAGER_OVERLAP_LOG");
    let omni = &engine.omni;
    let names: Vec<String> = Vec::new();
    let hear = |utterance: &Utterance| {
        let began = Instant::now();
        let heard = omni.hear(utterance, &names).unwrap_or_default();
        (heard, began.elapsed().as_millis())
    };
    let mut rows = Vec::new();
    for (round, (name, spoken, head, tail)) in split_requests().into_iter().enumerate() {
        let whole: Vec<i16> = [head.as_slice(), tail.as_slice()].concat();
        let mut alone = None;
        let mut sequence = None;
        let mut together = None;
        for step in 0..3 {
            match (step + round) % 3 {
                0 => alone = Some(hear(&padded(&whole, 0))),
                1 => {
                    let began = Instant::now();
                    let part = hear(&padded(&tail, 1));
                    let joined = hear(&padded(&whole, 1));
                    sequence = Some((part.0, joined.0, began.elapsed().as_millis()));
                }
                _ => {
                    let began = Instant::now();
                    let (part, joined) = std::thread::scope(|scope| {
                        let part = scope.spawn(|| hear(&padded(&tail, 2)));
                        let joined = hear(&padded(&whole, 2));
                        (part.join().unwrap(), joined)
                    });
                    together = Some((part.0, joined.0, began.elapsed().as_millis()));
                }
            }
        }
        let (alone, sequence, together) = (alone.unwrap(), sequence.unwrap(), together.unwrap());
        let row = serde_json::json!({
            "name": name,
            "spoken": spoken,
            "wholeAloneMs": alone.1,
            "wholeAloneHeard": alone.0,
            "wholeAloneErrors": word_errors(&alone.0, &spoken),
            "sequenceMs": sequence.2,
            "sequencePart": sequence.0,
            "sequenceHeard": sequence.1,
            "sequenceErrors": word_errors(&sequence.1, &spoken),
            "togetherMs": together.2,
            "togetherPart": together.0,
            "togetherHeard": together.1,
            "togetherErrors": word_errors(&together.1, &spoken),
        });
        println!("{row}");
        rows.push(row);
    }
    drop(engine);
    fs::write(
        std::env::var_os("VOYAGER_OVERLAP_OUT").unwrap(),
        serde_json::to_string_pretty(&rows).unwrap(),
    )
    .unwrap();
    assert_eq!(rows.len(), SPLIT_REQUESTS);
}

#[test]
#[ignore = "measures the real voice engine; run only under heavy voice with VOYAGER_OVERLAP_ENGINE set"]
fn short_words_spoken_by_the_engine_are_heard_alone_as_themselves() {
    use voyager_app::speech::{Speaking, SpokenText};
    let engine = Engine::start("VOYAGER_WORDS_LOG");
    let names: Vec<String> = Vec::new();
    let mut rows = Vec::new();
    for word in [
        "Stop.",
        "Never mind.",
        "Cancel.",
        "Forget it.",
        "Shush.",
        "Wait.",
        "Hang on.",
        "Hold on.",
        "Mm-hm.",
        "Yeah.",
        "Okay.",
    ] {
        let text = SpokenText::from_reply(word).unwrap();
        let clip = engine.omni.speak(text.pieces().next().unwrap()).unwrap();
        let wide: Vec<i16> = clip
            .pcm
            .chunks(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let step = f64::from(clip.rate) / 16_000.0;
        let mut samples = vec![0i16; 4_800];
        samples.extend(
            (0..(wide.len() as f64 / step) as usize)
                .map(|index| wide[(index as f64 * step) as usize]),
        );
        samples.extend(std::iter::repeat_n(0, 4_800));
        let heard = engine
            .omni
            .hear(&Utterance { samples }, &names)
            .unwrap_or_default();
        let row = serde_json::json!({"spoken": word, "rate": clip.rate, "heard": heard});
        println!("{row}");
        rows.push(row);
    }
    drop(engine);
    fs::write(
        std::env::var_os("VOYAGER_WORDS_OUT").unwrap(),
        serde_json::to_string_pretty(&rows).unwrap(),
    )
    .unwrap();
}

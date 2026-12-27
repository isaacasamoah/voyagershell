use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use voyager_app::{
    client::{Client, ProgramReply, ProgramRequest, ProgramSpec},
    core::Core,
    omni::Settings,
    speech::Standing,
    voice_adapter::{self, Phase},
    voice_layer::Local,
    voice_parts::{System, Trace},
    voyager_adapter::Voyager,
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
        Err(voyager_app::voice_parts::SendFailure::Refused(
            voyager_app::speech::Refusal::Gone,
        ))
    }

    fn interrupt(&self) -> Option<String> {
        None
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
        let layer = voice_adapter::start(
            Box::new(Local::new(
                client,
                engine_folder(&root),
                Arc::new(Absent),
                voyager_app::replies::Replies::default(),
                Arc::new(Vec::<String>::new),
                Arc::new(System),
                Trace::off(),
            )),
            Arc::new(|_: &str| {}),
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

fn with_core(name: &str, body: impl FnOnce(&Client, &mut Core, &Path)) {
    let session = format!("voyager-{name}-{}", std::process::id());
    let root = folder(name);
    let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let client = Client::open(session.clone(), root.to_string_lossy().into_owned());
        let mut core = Core::connect(&session).unwrap();
        body(&client, &mut core, &root);
    }));
    let mut cleanup = Core::connect(&session).unwrap();
    let _ = cleanup.server_stop();
    let _ = fs::remove_dir_all(&root);
    if let Err(failure) = checked {
        std::panic::resume_unwind(failure);
    }
}

#[test]
fn one_engine_runs_at_a_time_and_a_stop_ends_only_the_engine_it_names() {
    with_core("one-voice-engine", |client, core, root| {
        let start = || {
            let started = client.service(ProgramRequest::Start(ProgramSpec {
                service: "voice-engine".into(),
                name: "voice-engine".into(),
                argv: vec!["/bin/sleep".into(), "300".into()],
                cwd: root.to_string_lossy().into_owned(),
                env: Default::default(),
            }));
            match started.unwrap() {
                ProgramReply::Started(terminal) => terminal,
                other => panic!("{other:?}"),
            }
        };
        let stop = |terminal: &str, program: &str| {
            client
                .service(ProgramRequest::Stop {
                    terminal: terminal.into(),
                    service: "voice-engine".into(),
                    program: program.into(),
                })
                .unwrap()
        };
        let first = start();
        let second = start();
        assert_ne!(first, second);
        assert_eq!(live_engines(core), std::slice::from_ref(&second));
        let engine = core.terminal_get(&second).unwrap();
        assert_eq!(engine.labels.len(), 1, "{:?}", engine.labels);
        stop(&second, "/bin/other");
        assert_eq!(live_engines(core), std::slice::from_ref(&second));
        stop(&second, "/bin/sleep");
        assert_eq!(live_engines(core), Vec::<String>::new());
    });
}

mod agent;
#[cfg(test)]
mod alone;
mod audio;
mod battery;
mod check;
mod claude;
mod codex;
mod core_relay;
mod declared_invariants;
mod diagnosis;
mod features;
mod frames;
mod inputs;
mod inspection;
mod journey;
mod lifecycle;
mod lint;
mod manifest;
mod model;
mod native;
mod principles;
mod probe;
mod profile;
mod proof;
mod request_relay;
mod sandbox;
#[cfg(test)]
mod scratch;
mod stall;
mod system;
mod x11;

use anyhow::{Context, Result, bail, ensure};
use journey::{Journey, Outcomes, controls};
use lifecycle::{Event, Phase, Run};
use native::{Cause, Fault, Native, Surface};
use sandbox::{Observation, Resource, Sandbox};
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;
use system::{Pinned, System};

fn main() {
    if core_relay::invoked_as_relay() {
        std::process::exit(core_relay::relay());
    }
    if agent::invoked_as_codex() {
        std::process::exit(agent::codex());
    }
    if agent::invoked_as_agent() {
        std::process::exit(agent::run());
    }
    match entry() {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("Verification unavailable: {error:#}");
            std::process::exit(2);
        }
    }
}

fn entry() -> Result<i32> {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help") || args.is_empty() {
        println!(
            "VoyagerShell Rust verification\nCommands: doctor, check-lifecycle, run, battery, audio-selftest, codex-selftest, claude-selftest, probe, features, principles, lint, check, journeys, manifest, status\naudio-selftest --evidence NEW_ABSOLUTE_PATH starts a private audio server in the sandbox, feeds synthetic speech to a program's microphone path, captures what the program plays and judges both, then runs two controls that must fail. It needs no candidate and runs no app.\ncodex-selftest --codex PACKAGE_FOLDER --codex-sha256 HASH --evidence NEW_ABSOLUTE_PATH binds the Codex package read-only in the sandbox, points an empty Codex home at a loopback stand-in model, runs a turn with a command, a command that asks for approval and a turn held open through a Codex server on a private socket, then runs five controls that must each fail at their own check. It needs no candidate and runs no app.\nclaude-selftest --claude PACKAGE_FOLDER --claude-sha256 HASH --evidence NEW_ABSOLUTE_PATH binds the Claude Code package read-only in the sandbox, points an empty Claude home at a loopback stand-in that speaks the Messages wire, runs a turn and a turn with a Bash tool call in print mode, then runs two controls that must each fail at their own check. It needs no candidate and runs no app.\nbattery --base PATH --base-assets PATH --head PATH --head-assets PATH --evidence NEW_ABSOLUTE_PATH [--runs N] [--threshold FRACTION] [--history FILE] [--journeys a,b] [--fixtures DIR] runs every journey on both builds, interleaved, reruns a failure once, compares wall time and writes battery.json and battery.md. A journey that needs a fixture or a second build gets the other side\'s build and the committed fixtures; one the battery cannot supply is listed as not run with its reason.\nbattery --controls --checkout PATH --evidence NEW_ABSOLUTE_PATH [--journeys a,b] [--voice-engine DIR] [--codex PACKAGE_FOLDER --codex-sha256 HASH] [--claude PACKAGE_FOLDER --claude-sha256 HASH] runs every control row once. It refuses unless the verifier was built from the checkout's tests/native source. For each patch it applies the patch to the clean checkout, builds the app, reverts the patch, runs the row with run --control and deletes the build. A patch that cannot be reverted stops the battery with an error that names it. It writes one run folder with its checks.json for each row under controls/, then controls.json and controls.md, which list the caught rows, the uncaught rows with why, and the rows not run with their reason. It exits 0 when every row was caught.\nfeatures [--check | --changed GIT_RANGE [--journeys]] validates the registry and prints the coverage table, or selects features by diff. With --journeys and a BASE..HEAD range it prints the after-merge journey list, the core set plus every journey of a selected feature, on one journeys: line, then one case: journey/case line for each case that is new at HEAD or whose needs changed.\nprinciples lists each principle with the checks that name it in code, which are the journey cases that serve it, the unit tests that serves! names, and the architecture rules that carry its principle key. It fails when a principle has no check, a serves! names a missing test or an unknown principle, or a rule names no known principle, and it reports each principle with no registered control case.\ncheck [--base REV] [--only ID[,ID]] [--job node|rust|verifier|model] runs the checks CI runs, in CI's order and from the repository root, with the ambient Core and display variables removed. CI runs one job per group, in parallel, each as check --job NAME. It prints PASS or FAIL with the time for each, keeps going after a failure and ends with the failed ids. REV defaults to HEAD^1 and reaches the checks that read the diff. A check that needs certain files, as the model check does, prints SKIP when the diff touches none of them, unless --only names it. An empty or all-zero REV, which CI passes for a manual run or a push with no earlier commit, runs every check and leaves the checks that read the diff on HEAD^1. It exits 1 when a check failed and 2 for an unknown option, id or job.\nlint [--root DIR] fails with rule check-loosened on a Duration constructor, a sleep or a wall-clock reading in a journey file outside src/native/settle.rs, and names the fix.\njourneys prints each native journey with its cases, its external inputs, its required sidebar, its smallest window, the Core delay it runs under, the talk-over setting it launches the app with and each of its negative controls with the case and failure text it must show.\nrun --journey {} [--case NAME[,NAME]] [--control PATCH] --binary PATH --sha256 HASH --hc-sha256 HASH --evidence NEW_ABSOLUTE_PATH [--assets PATH] [--profile-fixture DIR] [--second-binary PATH --second-sha256 HASH [--second-assets PATH]] [--core-document NAME=JSON_FILE] [--fault kill:SECONDS|stop:SECONDS] [--core-delay METHOD=MS[,METHOD=MS]] [--window WIDTHxHEIGHT] [--sidebar open|collapsed] [--decorations server|client] [--role head|trunk|control|mutant] [--audio on] [--voice-engine DIR] [--video on] [--codex PACKAGE_FOLDER --codex-sha256 HASH] [--claude PACKAGE_FOLDER --claude-sha256 HASH] records the commit stamped in the candidate and the second build as sourceCommit and secondSourceCommit in checks.json. --control PATCH says the build was made with that patch applied. It finds the patch\'s row in the journey, refuses a --case list that is not the row\'s, takes role control and records control (patch, case, detail, caught) in checks.json. The control is caught when the row\'s own case failed as the product, by an unmet expectation or an error the case raised, with one of the row\'s texts in the failure detail. A candidate that exited, stopped responding or lost Core is not caught. run exits 0 for a pass, 1 for a failure in the app, which a caught control is, and 2 for no verdict. checks.json names the first failing check and whether the product, the fixture or the host is to blame, and bundle/ holds the last screen, logs and Core state.\nmanifest --folder VERDICT_FOLDER --input INPUT_JSON writes verdict.json in the folder. The input is {{\"pr\":1,\"head\":\"SHA\",\"runs\":[{{\"path\":\"workspace\"}}]}}, with each path relative to the folder and \"partial\":true on a run with --case. It lists the pull request, the head, every run folder with an optional role, and the gates, mutants, perf pairs and media. The writer refuses a run with no role (checks.json records it when run was given --role, otherwise the input must declare it), a control run that was not caught and any cited file that does not exist.\nstatus --folder VERDICT_FOLDER [--full] posts the journeys/merge status on the checked-out commit through gh, and with --full posts journeys/full after it. It refuses unless the verifier was built from the tests/native source of this checkout, the checkout is committed, verdict.json names that commit, every passing head run was recorded by this verifier and tested a voyager-shell whose sourceCommit stamp is that commit, and passing head runs on one build cover every case of each needed journey. journeys/merge needs the after-merge list when the branch changes any file the app is built or tested from since its merge base with origin/main, and nothing when every changed file is outside the app. journeys/full needs every journey. status --no-app-change BASE..HEAD --commit SHA posts journeys/merge on SHA when that range needs no journey, and otherwise prints the journeys it needs.\ndoctor --binary PATH --sha256 HASH --hc-sha256 HASH [--assets PATH]\ncheck-lifecycle exhaustively explores the actual finite run gate.\n--decorations client makes the owned display look composited so the app takes client-side decorations, and records the move, resize, minimise and maximise requests that clients send to the window manager.\nEach run is confined to a private user, mount, PID and network namespace.\nOnly owned Linux X11 is supported. No real display or model calls.",
            Journey::names().join("|")
        );
        return Ok(0);
    }
    let command = args.remove(0);
    ensure!(
        std::env::var("VOYAGER_SCROLL_AGENT").as_deref() != Ok("1"),
        "Actual Codex has not migrated to the Rust journey; use the retained explicit legacy route"
    );
    if command == "probe" {
        let (path, mode) = args
            .split_first()
            .context("Probe needs state path and mode")?;
        probe::run(Path::new(path), probe::Mode::parse(mode)?)?;
        return Ok(0);
    }
    if command == "lint" {
        return lint::run(&args);
    }
    if command == "check" {
        return check::run(&args);
    }
    if command == "features" {
        return features::run(&args);
    }
    if command == "principles" {
        return principles::run(&args);
    }
    if command == "manifest" {
        return manifest::run_command(&args);
    }
    if command == "status" {
        let root = manifest::repository()?;
        let source = checked_source(&root.join("tests/native"))?;
        return manifest::status_command(&args, &root, &source);
    }
    if command == "battery" {
        return battery::run(&args);
    }
    if command == "audio-selftest" {
        return audio::selftest::run(&args);
    }
    if command == "codex-selftest" {
        return codex::selftest::run(&args);
    }
    if command == "claude-selftest" {
        return claude::selftest::run(&args);
    }
    if command == "internal-claude" {
        ensure!(args.len() == 1, "Sandboxed Claude self-test needs its plan");
        return claude::selftest::internal(serde_json::from_str(&args[0])?);
    }
    if command == "internal-codex" {
        ensure!(args.len() == 1, "Sandboxed Codex self-test needs its plan");
        return codex::selftest::internal(serde_json::from_str(&args[0])?);
    }
    if command == "internal-audio" {
        ensure!(args.len() == 1, "Sandboxed audio self-test needs its plan");
        return audio::selftest::internal(serde_json::from_str(&args[0])?);
    }
    if command == "journeys" {
        ensure!(args.is_empty(), "Unexpected journeys options");
        println!("{}", serde_json::to_string_pretty(&Journey::listing())?);
        return Ok(0);
    }
    if command == "internal-canary" {
        ensure!(args.len() == 1, "Canary needs the host resources");
        let observed = sandbox::observe(serde_json::from_str(&args[0])?)?;
        println!("{}", serde_json::to_string(&observed)?);
        return Ok(0);
    }
    if command == "internal-run" {
        ensure!(args.len() == 1, "Sandboxed run needs its plan");
        return drive(serde_json::from_str(&args[0])?);
    }
    let source = current_source()?;
    if command == "check-lifecycle" {
        ensure!(args.is_empty(), "Unexpected lifecycle options");
        println!(
            "{}",
            json!({"check":"finite-lifecycle","verificationSource":source,"states":proof::check()?,"bounds":"All reachable values of the finite Run type and all eleven Event values; no external OS model"})
        );
        return Ok(0);
    }
    ensure!(
        ["doctor", "run"].contains(&command.as_str()),
        "Unknown command"
    );
    if command == "run" {
        let named = args
            .windows(2)
            .find(|pair| pair[0] == "--journey")
            .map(|pair| pair[1].clone())
            .context("Missing --journey")?;
        inputs::fill_committed(
            &mut args,
            Journey::parse(&named)?,
            Path::new(inputs::FIXTURES),
        )?;
    }
    let accepted = [
        "--journey",
        "--case",
        "--binary",
        "--sha256",
        "--hc-sha256",
        "--assets",
        "--evidence",
        "--fault",
        "--core-delay",
        "--window",
        "--sidebar",
        "--decorations",
        "--profile-fixture",
        "--second-binary",
        "--second-sha256",
        "--second-assets",
        "--core-document",
        "--role",
        "--control",
        "--probe",
        "--audio",
        "--voice-engine",
        "--video",
        "--codex",
        "--codex-sha256",
        "--claude",
        "--claude-sha256",
    ];
    ensure!(args.len().is_multiple_of(2), "Every option needs a value");
    for pair in args.as_chunks::<2>().0 {
        ensure!(
            accepted.contains(&pair[0].as_str()),
            "Unsupported option {}",
            pair[0]
        );
        ensure!(
            args.iter().filter(|arg| *arg == &pair[0]).count() == 1,
            "Duplicate option {}",
            pair[0]
        );
    }
    let get = |name: &str| -> Result<String> {
        args.windows(2)
            .find(|pair| pair[0] == name)
            .map(|pair| pair[1].clone())
            .context(format!("Missing {name}"))
    };
    let verifier = std::env::current_exe()?;
    let candidate =
        Pinned::check(Path::new(&get("--binary")?), &get("--sha256")?).context("Candidate")?;
    let hc = Pinned::check(&system::core_binary()?, &get("--hc-sha256")?).context("Core")?;
    let second = match (get("--second-binary").ok(), get("--second-sha256").ok()) {
        (Some(path), Some(hash)) => {
            Some(Pinned::check(Path::new(&path), &hash).context("Second candidate")?)
        }
        (None, None) => None,
        _ => bail!("--second-binary and --second-sha256 go together"),
    };
    ensure!(
        second.is_some() || get("--second-assets").is_err(),
        "--second-assets needs --second-binary"
    );
    let fixture = get("--profile-fixture")
        .ok()
        .map(|path| {
            std::fs::canonicalize(&path)
                .with_context(|| format!("Profile fixture {path} is not readable"))
        })
        .transpose()?;
    let assets_folder = get("--assets")
        .ok()
        .map(std::fs::canonicalize)
        .transpose()
        .context("Candidate assets")?;
    let assets = system::candidate_assets(&candidate.path, assets_folder.as_deref())
        .context("Candidate assets")?;
    let second_folder = match get("--second-assets") {
        Ok(path) => Some(std::fs::canonicalize(path).context("Second candidate assets")?),
        Err(_) => None,
    };
    let voice_engine = match get("--voice-engine") {
        Ok(path) => {
            let folder = std::fs::canonicalize(&path).context("Voice engine folder")?;
            ensure!(
                folder.join("llama-server").is_file(),
                "The voice engine folder {path} holds no llama-server"
            );
            Some(folder)
        }
        Err(_) => None,
    };
    let codex = match get("--codex") {
        Ok(path) => Some(
            codex::Package::open(Path::new(&path), &get("--codex-sha256")?)
                .context("Codex package")?,
        ),
        Err(_) => None,
    };
    let claude = match get("--claude") {
        Ok(path) => Some(
            claude::Package::open(Path::new(&path), &get("--claude-sha256")?)
                .context("Claude package")?,
        ),
        Err(_) => None,
    };
    let second_assets = match &second {
        Some(second) => {
            ensure!(
                second.path != candidate.path,
                "--second-binary is the same file as --binary"
            );
            Some(
                system::candidate_assets(
                    &second.path,
                    second_folder.as_deref().or(assets_folder.as_deref()),
                )
                .context(
                    "Second candidate assets; give --second-assets for a build from another checkout",
                )?,
            )
        }
        None => None,
    };
    let documents = match get("--core-document") {
        Ok(text) => {
            let (name, path) = text
                .split_once('=')
                .context("--core-document takes NAME=JSON_FILE")?;
            ensure!(!name.is_empty(), "--core-document needs a document name");
            let value: Value = serde_json::from_slice(
                &std::fs::read(path)
                    .with_context(|| format!("Core document file {path} is not readable"))?,
            )
            .with_context(|| format!("Core document file {path} is not JSON"))?;
            vec![(name.to_owned(), value)]
        }
        Err(_) => Vec::new(),
    };
    let mut readiness = system::doctor(&candidate, &hc)?;
    readiness["verificationSource"] = json!(source);
    readiness["verifierSha256"] = json!(system::digest(&verifier)?);
    readiness["assets"] = assets.evidence();
    if let Some(second_assets) = &second_assets {
        readiness["secondAssets"] = second_assets.evidence();
    }
    let host = sandbox::host_resources()?;
    let own = sandbox::text(&verifier)?;
    let confine = |evidence: Option<&Path>, with_command: bool, inner: &[&str]| {
        Sandbox {
            verifier: &verifier,
            candidate: Some(&candidate.path),
            core: Some(&hc.path),
            second: second.as_ref().map(|pinned| pinned.path.as_path()),
            assets: assets.folder(),
            second_assets: second_assets.as_ref().and_then(system::Assets::folder),
            voice: voice_engine.as_deref(),
            codex: codex.as_ref().map(|package| package.folder.as_path()),
            claude: claude.as_ref().map(|package| package.folder.as_path()),
            evidence,
            command: with_command,
        }
        .command(inner)
    };
    if command == "doctor" {
        let resources = serde_json::to_string(&host)?;
        let canary = confine(None, true, &[&own, "internal-canary", &resources])?;
        let output = sandbox::process(&canary).output()?;
        ensure!(
            output.status.success(),
            "Sandbox canary did not run: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        let containment: Vec<Observation> = serde_json::from_slice(&output.stdout)?;
        readiness["containment"] = json!(containment);
        println!("{}", serde_json::to_string_pretty(&readiness)?);
        sandbox::sealed(&containment)?;
        return Ok(0);
    }
    let journey = Journey::parse(&get("--journey")?)?;
    let asked: Vec<String> = get("--case")
        .map(|text| text.split(',').map(str::to_owned).collect())
        .unwrap_or_default();
    let control = get("--control")
        .ok()
        .map(|patch| controls::find(journey, &patch, &asked))
        .transpose()?;
    if let Some(row) = &control {
        ensure!(
            second.is_some() || row.build != controls::Patched::Second,
            "The control {} patches the second build, so --second-binary is the patched build",
            row.name()
        );
    }
    let role = run_role(control.as_ref(), get("--role").ok())?;
    let (cases, claude_default_mode) = journey.claude_home(asked)?;
    journey.select(&cases)?;
    let surface = Surface::parse(
        get("--window").ok().as_deref(),
        get("--sidebar").ok().as_deref(),
        get("--decorations").ok().as_deref(),
    )?
    .fitting(journey.sidebar(), journey.window())
    .with_context(|| format!("The {} journey cannot run as asked", journey.name()))?;
    let evidence = PathBuf::from(get("--evidence")?);
    sandbox::prepare(&evidence)?;
    if let Some(fixture) = &fixture {
        let seeded = profile::copy_fixture(fixture, &evidence.join("profile"))?;
        system::save(evidence.join(profile::MANIFEST), &seeded)?;
    }
    system::save(evidence.join("doctor.json"), &readiness)?;
    let probe_frames = match get("--probe").ok().as_deref() {
        None => false,
        Some("frame") => true,
        Some(other) => bail!("Unknown probe {other}; the only probe is frame"),
    };
    let audio = match get("--audio").ok().as_deref() {
        None => false,
        Some("on") => true,
        Some(other) => bail!("Unknown audio setting {other}; the only setting is on"),
    };
    let video = match get("--video").ok().as_deref() {
        None => false,
        Some("on") => true,
        Some(other) => bail!("Unknown video setting {other}; the only setting is on"),
    };
    let session = format!(
        "{}-{}-{:08x}",
        if probe_frames {
            "voyager-typing-verify"
        } else {
            "voyager-verify"
        },
        std::process::id(),
        system::stamp() as u32
    );
    let plan = json!({"journey":journey,"cases":cases,"surface":surface,"candidate":candidate,"second":second,"documents":documents,"hc":{"path":sandbox::CORE,"sha256":hc.sha256},"evidence":evidence,"session":session,"probeFrames":probe_frames,"audio":audio,"video":video,"voiceEngine":voice_engine,"codex":codex.is_some(),"claude":claude.is_some(),"claudeSha256":claude.as_ref().map(|package| package.entry.sha256.clone()),"claudeVersion":claude.as_ref().map(|package| package.version.clone()),"claudeDefaultMode":claude_default_mode,"host":host,"fault":get("--fault").ok().map(|text| Fault::parse(&text)).transpose()?,"coreDelay":get("--core-delay").ok().or_else(|| journey.core_delay().map(str::to_owned)).map(|text| core_relay::CoreDelay::parse(&text)).transpose()?,"role":role,"control":control});
    let command = confine(
        Some(&evidence),
        journey.beside_command(),
        &[
            "/usr/bin/dbus-run-session",
            "--",
            &own,
            "internal-run",
            &plan.to_string(),
        ],
    )?;
    system::save(
        evidence.join("sandbox.json"),
        &json!({"session":session,"command":command}),
    )?;
    system::listen_for_cancel()?;
    let mut child = sandbox::process(&command).spawn()?;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if system::interrupted() {
            sandbox::end(&mut child)?;
            bail!("Verification cancelled; the sandbox and every process in it ended");
        }
        sleep(Duration::from_millis(50));
    };
    ensure!(
        evidence.join("checks.json").is_file(),
        "The sandbox ended without a verdict: {status}"
    );
    Ok(status.code().unwrap_or(2))
}

#[derive(Deserialize)]
struct Plan {
    journey: Journey,
    cases: Vec<String>,
    candidate: Pinned,
    second: Option<Pinned>,
    documents: Vec<(String, Value)>,
    hc: Pinned,
    evidence: PathBuf,
    session: String,
    host: Vec<Resource>,
    fault: Option<Fault>,
    #[serde(rename = "coreDelay")]
    core_delay: Option<core_relay::CoreDelay>,
    surface: Surface,
    role: Option<manifest::Role>,
    #[serde(default)]
    control: Option<controls::Registered>,
    #[serde(rename = "probeFrames")]
    probe_frames: bool,
    audio: bool,
    video: bool,
    #[serde(rename = "voiceEngine")]
    voice_engine: Option<PathBuf>,
    #[serde(default)]
    codex: bool,
    #[serde(default)]
    claude: bool,
    #[serde(default, rename = "claudeVersion")]
    claude_version: Option<String>,
    #[serde(default, rename = "claudeDefaultMode")]
    claude_default_mode: bool,
    #[serde(default, rename = "claudeSha256")]
    claude_sha256: Option<String>,
}

fn journey(
    native: &mut Native,
    gate: &mut Run,
    driven: Journey,
    outcomes: &mut Outcomes,
    host: Vec<Resource>,
    fault: Option<&Fault>,
) -> Result<()> {
    let containment = sandbox::observe(host)?;
    system::save(
        native.system.evidence.join("containment.json"),
        &containment,
    )?;
    sandbox::sealed(&containment)?;
    native.prepare()?;
    gate.step(Event::Ready)?;
    gate.step(Event::Dispatch)?;
    native.system.mark_dispatch();
    if let Some(fault) = fault {
        native.inject(fault);
    }
    driven.drive(native, outcomes)?;
    let fired = fault.is_none() || native.withdraw_fault();
    ensure!(
        !native.halted(),
        "The candidate was not running when the journey ended"
    );
    ensure!(
        fired,
        "The injected fault never fired before the journey ended"
    );
    if let Some(case) = outcomes.unrun() {
        bail!("{}", outcomes.unrun_message(case));
    }
    acknowledge(gate, &native.system)?;
    gate.step(outcomes.observation())
}

fn acknowledge(gate: &mut Run, system: &System) -> Result<()> {
    if gate.phase == Phase::Dispatched && system.acknowledged_since_dispatch() {
        gate.step(Event::Acknowledge)?;
    }
    Ok(())
}

fn drive(plan: Plan) -> Result<i32> {
    system::listen_for_cancel()?;
    let mut system = System::new(plan.evidence, plan.session)?;
    if let Some(delay) = &plan.core_delay {
        system.delay_core(delay);
    }
    let mut outcomes = Outcomes::new(
        plan.journey,
        system.evidence.join("observations.json"),
        plan.journey.select(&plan.cases)?,
    );
    let tested = plan.candidate.clone();
    let source_commit = system::source_commit(&tested.path)?;
    let second_source_commit = plan
        .second
        .as_ref()
        .map(|second| system::source_commit(&second.path))
        .transpose()?
        .flatten();
    let claude_entry = plan.claude_sha256.as_deref().map(claude::bound_entry);
    let second = plan.second.clone();
    let mut native = Native::new(system, plan.candidate, plan.second, plan.hc, plan.surface);
    native.probe_frames = plan.probe_frames;
    native.trace_tools = plan.journey.traces_tools();
    native.audio_requested = plan.audio;
    native.video = plan.video;
    native.voice_engine = plan.voice_engine;
    native.codex = plan.codex;
    native.claude = plan.claude;
    native.claude_version = plan.claude_version;
    native.claude_default_mode = plan.claude_default_mode;
    native.talk_over = plan.journey.talk_over();
    native.installs = plan.journey.installs();
    native.seed_documents(plan.documents);
    let load_at_start = system::host_load();
    let mut gate = Run::default();
    let result = journey(
        &mut native,
        &mut gate,
        plan.journey,
        &mut outcomes,
        plan.host,
        plan.fault.as_ref(),
    );
    let frames = (plan.probe_frames && result.is_ok()).then(|| native.frame_summary());
    let ledgers = [plan.core_delay.as_ref().map(|delay| {
        (
            "core-relay-ledger",
            delay.audit_file(&native.system.evidence),
        )
    })];
    let ledger_fault = ledgers
        .into_iter()
        .flatten()
        .find_map(|(check, audit)| audit.err().map(|error| (check, format!("{error:#}"))))
        .or_else(|| {
            let error = frames.as_ref()?.as_ref().err()?;
            Some(("frame-probe", format!("{error:#}")))
        });
    let cause = match (result, &ledger_fault) {
        (_, Some((_, detail))) => Some(Cause::Fixture(detail.clone())),
        (Err(error), _) => Some(native.diagnose(&error)),
        (Ok(()), _) => None,
    };
    acknowledge(&mut gate, &native.system)?;
    let product_fault = matches!(cause, Some(Cause::Product(_) | Cause::Down(_)));
    match &cause {
        Some(Cause::Product(_) | Cause::Down(_)) if gate.step(Event::Crash).is_ok() => {}
        Some(_) => gate.step(Event::Unavailable)?,
        None => {}
    }
    let behaved = cause.is_none() && outcomes.passed();
    let snapshot_gaps = if behaved {
        Vec::new()
    } else {
        diagnosis::snapshot(&mut native)
    };
    let error = cause.as_ref().map(|cause| match cause {
        Cause::Product(detail) | Cause::Down(detail) | Cause::Fixture(detail) => detail.clone(),
    });
    let observations = native.system.evidence.join("observations.json");
    let recording = outcomes.save(error.as_deref());
    if recording.is_ok() {
        gate.step(Event::Evidence)?;
    } else {
        gate.step(Event::Unavailable)?;
    }
    let cleanup_errors = native.cleanup(product_fault);
    gate.step(if cleanup_errors.is_empty() {
        Event::Clean
    } else {
        Event::CleanupFailed
    })?;
    let identity_changed = [Some(&tested), second.as_ref()]
        .into_iter()
        .flatten()
        .chain(native.builds())
        .any(|build| build.verify().is_err())
        || native.hc.verify().is_err()
        || claude_entry
            .as_ref()
            .is_some_and(|entry| entry.verify().is_err());
    if identity_changed {
        gate.step(Event::Unavailable)?;
    }
    gate.step(Event::Finish)?;
    let evidence_retained = observations.is_file();
    let recording_error = recording.err().map(|e| e.to_string());
    let verdict = gate.verdict();
    let first_failure = match &ledger_fault {
        Some((check, detail)) => json!({"check":check,"blame":"fixture","detail":detail}),
        None => diagnosis::Findings {
            cause: cause.as_ref(),
            outcomes: &outcomes,
            recording_error: recording_error.as_deref(),
            cleanup_errors: &cleanup_errors,
            identity_changed,
        }
        .first_failing_check(),
    };
    let bundle = native.system.evidence.join("bundle");
    let bundled = verdict != "passed";
    if bundled {
        fs::create_dir_all(&bundle)?;
        system::save(
            bundle.join("summary.json"),
            &json!({"runtimeResult":verdict,"firstFailingCheck":first_failure,"snapshotGaps":snapshot_gaps,"files":{"candidateLog":"../native.log","displayLog":"../display.log","actions":"../actions.jsonl","observations":"../observations.json","processes":"processes.json","coreDocument":"core-doc.json","coreTerminals":"core-terminals.json","coreLogs":"core/","inspection":"inspection.json","captures":"captures/","finalScreen":"final-screen.png","ledgerTail":"actions-tail.jsonl"}}),
        )?;
    }
    let mut report = json!({"schema":3,"journey":plan.journey,"selection":outcomes.selection(),"role":plan.role,"runtimeResult":verdict,"lifecycle":gate,"error":error,"firstFailingCheck":first_failure,"bundle":bundled.then_some("bundle"),"fault":plan.fault,"audio":plan.audio,"coreDelay":plan.core_delay,"layout":plan.surface,"recordingError":recording_error,"cleanupErrors":cleanup_errors,"evidenceRetained":evidence_retained,"binary":tested.path,"sha256":tested.sha256,"sourceCommit":source_commit,"second":second,"secondSourceCommit":second_source_commit,"builds":native.builds(),"hcSha256":native.hc.sha256,"verificationSource":built_source(),"verifierSha256":system::digest(&std::env::current_exe()?)?,"session":native.system.session,"qualityResult":"independent ETC/ORTH/DRY review required","limits":system::LIMITS});
    report["host"] = json!({"cpus":system::host_cpus(),"loadAtStart":load_at_start,"loadAtEnd":system::host_load()});
    report["timed"] = outcomes.timed();
    if let Some(Ok(summary)) = frames {
        report["frames"] = summary;
    }
    let summary = outcomes.selection().summary();
    if let Some(line) = &summary {
        report["summary"] = json!(line);
    }
    if let Some(row) = &plan.control {
        let verdict = controls::judge(row, &controls::Observed::of(&report));
        report["control"] = controls::record(row, verdict);
        eprintln!(
            "Control {} is {} ({verdict:?})",
            row.patch,
            if verdict == controls::Verdict::Caught {
                "caught"
            } else {
                "not caught"
            }
        );
    }
    system::save(native.system.evidence.join("checks.json"), &report)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    if let Some(line) = &summary {
        eprintln!("{line}");
    }
    match verdict {
        "passed" => Ok(0),
        "failed" => Ok(1),
        "inconclusive" => Ok(2),
        _ => bail!("Unknown verification outcome"),
    }
}

const SOURCES: &[(&str, &[u8])] = &[
    ("src/main.rs", include_bytes!("main.rs")),
    ("src/agent.rs", include_bytes!("agent.rs")),
    ("src/alone.rs", include_bytes!("alone.rs")),
    ("src/audio.rs", include_bytes!("audio.rs")),
    ("src/audio/exchange.rs", include_bytes!("audio/exchange.rs")),
    ("src/audio/engine.rs", include_bytes!("audio/engine.rs")),
    ("src/audio/judge.rs", include_bytes!("audio/judge.rs")),
    ("src/audio/room.rs", include_bytes!("audio/room.rs")),
    ("src/audio/selftest.rs", include_bytes!("audio/selftest.rs")),
    ("src/audio/speech.rs", include_bytes!("audio/speech.rs")),
    ("src/audio/voice.rs", include_bytes!("audio/voice.rs")),
    ("src/battery.rs", include_bytes!("battery.rs")),
    (
        "src/battery/controls.rs",
        include_bytes!("battery/controls.rs"),
    ),
    ("src/check.rs", include_bytes!("check.rs")),
    ("src/claude.rs", include_bytes!("claude.rs")),
    (
        "src/claude/selftest.rs",
        include_bytes!("claude/selftest.rs"),
    ),
    ("src/claude/voyager.rs", include_bytes!("claude/voyager.rs")),
    ("src/codex.rs", include_bytes!("codex.rs")),
    ("src/codex/selftest.rs", include_bytes!("codex/selftest.rs")),
    ("src/codex/voyager.rs", include_bytes!("codex/voyager.rs")),
    ("src/core_relay.rs", include_bytes!("core_relay.rs")),
    ("src/diagnosis.rs", include_bytes!("diagnosis.rs")),
    (
        "src/declared_invariants.rs",
        include_bytes!("declared_invariants.rs"),
    ),
    ("src/features.rs", include_bytes!("features.rs")),
    ("src/frames.rs", include_bytes!("frames.rs")),
    ("src/inputs.rs", include_bytes!("inputs.rs")),
    ("src/inspection.rs", include_bytes!("inspection.rs")),
    ("src/journey.rs", include_bytes!("journey.rs")),
    (
        "src/journey/adopted_terminals.rs",
        include_bytes!("journey/adopted_terminals.rs"),
    ),
    (
        "src/journey/vessels_placed_by_agents.rs",
        include_bytes!("journey/vessels_placed_by_agents.rs"),
    ),
    (
        "src/journey/splits_and_arrangements.rs",
        include_bytes!("journey/splits_and_arrangements.rs"),
    ),
    (
        "src/journey/avatar_drag.rs",
        include_bytes!("journey/avatar_drag.rs"),
    ),
    (
        "src/journey/canvas_updates_by_voyager.rs",
        include_bytes!("journey/canvas_updates_by_voyager.rs"),
    ),
    ("src/journey/chat.rs", include_bytes!("journey/chat.rs")),
    (
        "src/journey/chat/look.rs",
        include_bytes!("journey/chat/look.rs"),
    ),
    (
        "src/journey/agents_list_and_exits.rs",
        include_bytes!("journey/agents_list_and_exits.rs"),
    ),
    (
        "src/journey/terminal_input.rs",
        include_bytes!("journey/terminal_input.rs"),
    ),
    (
        "src/journey/vessel_script.rs",
        include_bytes!("journey/vessel_script.rs"),
    ),
    (
        "src/journey/vessel_programs.rs",
        include_bytes!("journey/vessel_programs.rs"),
    ),
    (
        "src/journey/git_graph.rs",
        include_bytes!("journey/git_graph.rs"),
    ),
    ("src/journey/layout.rs", include_bytes!("journey/layout.rs")),
    (
        "src/journey/starting_and_switching_builds.rs",
        include_bytes!("journey/starting_and_switching_builds.rs"),
    ),
    (
        "src/journey/release_update.rs",
        include_bytes!("journey/release_update.rs"),
    ),
    (
        "src/journey/home_and_vessel_creation.rs",
        include_bytes!("journey/home_and_vessel_creation.rs"),
    ),
    (
        "src/journey/layout_from_a_newer_build.rs",
        include_bytes!("journey/layout_from_a_newer_build.rs"),
    ),
    (
        "src/journey/unreadable_layout.rs",
        include_bytes!("journey/unreadable_layout.rs"),
    ),
    (
        "src/journey/layout_needing_a_newer_build.rs",
        include_bytes!("journey/layout_needing_a_newer_build.rs"),
    ),
    (
        "src/journey/vessel_packages.rs",
        include_bytes!("journey/vessel_packages.rs"),
    ),
    (
        "src/journey/portals.rs",
        include_bytes!("journey/portals.rs"),
    ),
    (
        "src/journey/profile_theme.rs",
        include_bytes!("journey/profile_theme.rs"),
    ),
    (
        "src/journey/profile_updates.rs",
        include_bytes!("journey/profile_updates.rs"),
    ),
    (
        "src/journey/core_failures_and_refusals.rs",
        include_bytes!("journey/core_failures_and_refusals.rs"),
    ),
    (
        "src/journey/quit_and_restore.rs",
        include_bytes!("journey/quit_and_restore.rs"),
    ),
    (
        "src/journey/terminal_scrolling_and_exit.rs",
        include_bytes!("journey/terminal_scrolling_and_exit.rs"),
    ),
    (
        "src/journey/slow_core_terminal_list.rs",
        include_bytes!("journey/slow_core_terminal_list.rs"),
    ),
    (
        "src/journey/slow_core_save.rs",
        include_bytes!("journey/slow_core_save.rs"),
    ),
    (
        "src/journey/docking_and_keyboard_focus.rs",
        include_bytes!("journey/docking_and_keyboard_focus.rs"),
    ),
    (
        "src/journey/starting_agents_from_a_terminal.rs",
        include_bytes!("journey/starting_agents_from_a_terminal.rs"),
    ),
    ("src/journey/voice.rs", include_bytes!("journey/voice.rs")),
    (
        "src/journey/voice_talk_over.rs",
        include_bytes!("journey/voice_talk_over.rs"),
    ),
    (
        "src/journey/close_and_reopen_voyages.rs",
        include_bytes!("journey/close_and_reopen_voyages.rs"),
    ),
    (
        "src/journey/agent_plans.rs",
        include_bytes!("journey/agent_plans.rs"),
    ),
    (
        "src/journey/missing_voyager_command.rs",
        include_bytes!("journey/missing_voyager_command.rs"),
    ),
    (
        "src/journey/voyager_do.rs",
        include_bytes!("journey/voyager_do.rs"),
    ),
    (
        "src/journey/voyager_on_codex.rs",
        include_bytes!("journey/voyager_on_codex.rs"),
    ),
    (
        "src/journey/controls.rs",
        include_bytes!("journey/controls.rs"),
    ),
    (
        "src/journey/voyager_on_claude.rs",
        include_bytes!("journey/voyager_on_claude.rs"),
    ),
    (
        "src/journey/voyager_agent_switch.rs",
        include_bytes!("journey/voyager_agent_switch.rs"),
    ),
    (
        "src/journey/settings.rs",
        include_bytes!("journey/settings.rs"),
    ),
    (
        "src/journey/workspace.rs",
        include_bytes!("journey/workspace.rs"),
    ),
    (
        "src/journey/workspace/avatar.rs",
        include_bytes!("journey/workspace/avatar.rs"),
    ),
    (
        "src/journey/workspace/model.rs",
        include_bytes!("journey/workspace/model.rs"),
    ),
    (
        "src/journey/workspace/plan.rs",
        include_bytes!("journey/workspace/plan.rs"),
    ),
    (
        "src/journey/worktrees.rs",
        include_bytes!("journey/worktrees.rs"),
    ),
    ("src/lifecycle.rs", include_bytes!("lifecycle.rs")),
    ("src/lint.rs", include_bytes!("lint.rs")),
    ("src/manifest.rs", include_bytes!("manifest.rs")),
    ("src/model.rs", include_bytes!("model.rs")),
    ("src/native.rs", include_bytes!("native.rs")),
    ("src/native/avatar.rs", include_bytes!("native/avatar.rs")),
    ("src/native/input.rs", include_bytes!("native/input.rs")),
    ("src/native/install.rs", include_bytes!("native/install.rs")),
    (
        "src/native/loopback.rs",
        include_bytes!("native/loopback.rs"),
    ),
    ("src/native/settle.rs", include_bytes!("native/settle.rs")),
    (
        "src/native/terminal.rs",
        include_bytes!("native/terminal.rs"),
    ),
    ("src/principles.rs", include_bytes!("principles.rs")),
    (
        "src/principles/source.rs",
        include_bytes!("principles/source.rs"),
    ),
    ("src/probe.rs", include_bytes!("probe.rs")),
    ("src/profile.rs", include_bytes!("profile.rs")),
    ("src/proof.rs", include_bytes!("proof.rs")),
    ("src/request_relay.rs", include_bytes!("request_relay.rs")),
    ("src/sandbox.rs", include_bytes!("sandbox.rs")),
    ("src/scratch.rs", include_bytes!("scratch.rs")),
    ("src/stall.rs", include_bytes!("stall.rs")),
    ("src/system.rs", include_bytes!("system.rs")),
    ("src/x11.rs", include_bytes!("x11.rs")),
    ("src/x11/clipboard.rs", include_bytes!("x11/clipboard.rs")),
    ("src/x11/compositor.rs", include_bytes!("x11/compositor.rs")),
    ("src/x11/requests.rs", include_bytes!("x11/requests.rs")),
    ("Cargo.toml", include_bytes!("../Cargo.toml")),
    ("Cargo.lock", include_bytes!("../Cargo.lock")),
];

fn run_role(
    control: Option<&controls::Registered>,
    asked: Option<String>,
) -> Result<Option<manifest::Role>> {
    match (control, asked) {
        (Some(_), None) => Ok(Some(manifest::Role::Control)),
        (Some(_), Some(text)) => {
            ensure!(
                manifest::Role::parse(&text)? == manifest::Role::Control,
                "--control runs a control, so its role is control, not {text}"
            );
            Ok(Some(manifest::Role::Control))
        }
        (None, text) => text.map(|text| manifest::Role::parse(&text)).transpose(),
    }
}

fn built_source() -> String {
    use sha2::{Digest, Sha256};
    let mut built = Sha256::new();
    for (_, bytes) in SOURCES {
        built.update(bytes);
    }
    format!("{:x}", built.finalize())
}

fn source_in(folder: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut current = Sha256::new();
    for (name, _) in SOURCES {
        let file = folder.join(name);
        current
            .update(std::fs::read(&file).with_context(|| format!("Reading {}", file.display()))?);
    }
    Ok(format!("{:x}", current.finalize()))
}

fn checked_source(folder: &Path) -> Result<String> {
    let built = built_source();
    ensure!(
        built == source_in(folder)?,
        "The verifier was built from other source than {}; rebuild it from there",
        folder.display()
    );
    Ok(built)
}

fn current_source() -> Result<String> {
    checked_source(Path::new(env!("CARGO_MANIFEST_DIR")))
}

#[cfg(test)]
mod tests {
    use super::{SOURCES, checked_source, run_role};
    use crate::journey::Journey;
    use crate::manifest::Role;
    use crate::scratch::Scratch;
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;

    #[test]
    fn a_checkout_holding_other_verifier_source_is_refused() {
        let scratch = Scratch::new("verifier-source").unwrap();
        for (name, bytes) in SOURCES {
            let file = scratch.path().join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, bytes).unwrap();
        }
        assert!(checked_source(scratch.path()).is_ok());
        let changed = scratch.path().join("src/manifest.rs");
        let mut text = fs::read(&changed).unwrap();
        text.extend_from_slice(b"\n");
        fs::write(&changed, text).unwrap();
        let error = checked_source(scratch.path()).unwrap_err();
        assert!(
            error.to_string().contains("built from other source"),
            "{error:#}"
        );
    }

    #[test]
    fn a_control_run_takes_role_control_and_refuses_any_other() {
        let row = Journey::TerminalInput.controls().remove(0);
        assert_eq!(run_role(Some(&row), None).unwrap(), Some(Role::Control));
        assert_eq!(
            run_role(Some(&row), Some("control".to_owned())).unwrap(),
            Some(Role::Control)
        );
        for other in ["head", "trunk", "mutant"] {
            let error = run_role(Some(&row), Some(other.to_owned()))
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("its role is control") && error.contains(other),
                "{error}"
            );
        }
        assert_eq!(
            run_role(None, Some("head".to_owned())).unwrap(),
            Some(Role::Head)
        );
        assert_eq!(run_role(None, None).unwrap(), None);
    }

    fn sources(folder: &Path, found: &mut BTreeSet<String>) {
        for entry in fs::read_dir(folder).expect("a readable source folder") {
            let path = entry.expect("a readable source entry").path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let name = path
                    .strip_prefix(env!("CARGO_MANIFEST_DIR"))
                    .expect("a path inside the crate");
                found.insert(name.to_str().expect("a UTF-8 source path").to_owned());
            }
        }
    }

    #[test]
    fn every_source_file_is_fingerprinted() {
        let mut found = BTreeSet::new();
        sources(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut found,
        );
        let listed: BTreeSet<_> = SOURCES
            .iter()
            .map(|(name, _)| (*name).to_owned())
            .filter(|name| name.starts_with("src/"))
            .collect();
        assert_eq!(listed, found);
    }
}

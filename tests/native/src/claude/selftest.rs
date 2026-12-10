use super::*;
use crate::model::Model;
use crate::sandbox::{self, Resource, Sandbox};
use crate::system;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const REPLY: &str = "[vy] Stand-in reply.";
const OTHER_REPLY: &str = "[vy] Other words.";
const TOOL_REPLY: &str = "[vy] The command ran.";
const SIDE_REPLY: &str = "[vy] Stand-in side reply.";
const TURN_PROMPT: &str = "Say hello to the stand-in";
const TOOL_PROMPT: &str = "Run the stand-in command";
const RAN_FILE: &str = "/voyager/home/project/claude-ran";
const RAN: &str = "ran";
const MAIN_TOOL: &str = "Bash";
const WAIT: Duration = Duration::from_secs(120);
const LOOK: Duration = Duration::from_millis(100);
const LIMITS: &str = "The model is a loopback stand-in that speaks the Anthropic Messages wire, streamed and whole. It fakes the words, the timing and the tool calls, and cannot show how a real model behaves, real latency or a sign-in. Claude Code runs in print mode here, so this self-test shows the wire and the tool path, not the terminal interface. Linux only.";

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Turn,
    Tool,
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    OtherReply,
    NoCommand,
}

#[derive(Clone, Copy)]
struct Exchange {
    name: &'static str,
    kind: Kind,
    fault: Fault,
    expected_unmet: Option<&'static str>,
}

const EXCHANGES: [Exchange; 4] = [
    Exchange {
        name: "turn",
        kind: Kind::Turn,
        fault: Fault::None,
        expected_unmet: None,
    },
    Exchange {
        name: "tool",
        kind: Kind::Tool,
        fault: Fault::None,
        expected_unmet: None,
    },
    Exchange {
        name: "other-reply",
        kind: Kind::Turn,
        fault: Fault::OtherReply,
        expected_unmet: Some("reply-reached-the-cli"),
    },
    Exchange {
        name: "no-command",
        kind: Kind::Tool,
        fault: Fault::NoCommand,
        expected_unmet: Some("tool-result-reached-the-model"),
    },
];

#[derive(Deserialize)]
pub struct Plan {
    evidence: PathBuf,
    package: Value,
    host: Vec<Resource>,
}

#[derive(Serialize)]
struct Check {
    name: &'static str,
    met: bool,
    saw: Value,
}

#[derive(Serialize)]
struct Stage {
    stage: &'static str,
    expected_unmet: Option<&'static str>,
    first_unmet: Option<&'static str>,
    passed: bool,
    checks: Vec<Check>,
}

#[derive(Default, Serialize)]
struct Seen {
    main: usize,
    side: usize,
    streamed: usize,
    whole: usize,
    prompts: Vec<String>,
    tools: Vec<String>,
    results: Vec<String>,
    side_systems: Vec<String>,
}

fn is_main(request: &Request) -> bool {
    request.tool_names().iter().any(|name| name == MAIN_TOOL)
}

fn answer(request: Request, exchange: Exchange, seen: &mut Seen) -> Result<()> {
    if request.streams() {
        seen.streamed += 1;
    } else {
        seen.whole += 1;
    }
    if !is_main(&request) {
        seen.side += 1;
        seen.side_systems
            .push(request.system_text().chars().take(160).collect());
        return request.answer(SIDE_REPLY);
    }
    seen.main += 1;
    if seen.tools.is_empty() {
        seen.tools = request.tool_names();
    }
    if let Some(prompt) = request.last_user_text() {
        seen.prompts.push(prompt);
    }
    let results = request.tool_results();
    seen.results
        .extend(results.iter().map(|(_, text)| text.clone()));
    match (exchange.kind, exchange.fault, results.is_empty()) {
        (Kind::Turn, Fault::OtherReply, _) => request.answer(OTHER_REPLY),
        (Kind::Turn, _, _) => request.answer(REPLY),
        (Kind::Tool, Fault::NoCommand, _) => request.answer(TOOL_REPLY),
        (Kind::Tool, _, true) => request.tool_use(
            MAIN_TOOL,
            &json!({"command":format!("printf {RAN} > {RAN_FILE}"),"description":"Write the stand-in file"}),
        ),
        (Kind::Tool, _, false) => request.answer(TOOL_REPLY),
    }
}

fn start(exchange: Exchange, evidence: &Path) -> Result<Child> {
    let prompt = match exchange.kind {
        Kind::Turn => TURN_PROMPT,
        Kind::Tool => TOOL_PROMPT,
    };
    let mut command = Command::new(Path::new(PACKAGE).join(ENTRYPOINT));
    command.args(["-p", prompt]);
    if exchange.kind == Kind::Tool {
        command.args(["--allowedTools", MAIN_TOOL]);
    }
    command
        .current_dir(sandbox::PROJECT)
        .stdin(Stdio::null())
        .stdout(fs::File::create(
            evidence.join(format!("claude-{}.out", exchange.name)),
        )?)
        .stderr(fs::File::create(
            evidence.join(format!("claude-{}.err", exchange.name)),
        )?)
        .spawn()
        .context("Claude did not start")
}

fn exchange(model: &Model, exchange: Exchange, evidence: &Path) -> Result<(Seen, Value)> {
    let _ = fs::remove_file(RAN_FILE);
    let mut child = start(exchange, evidence)?;
    let mut seen = Seen::default();
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > WAIT {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Claude did not finish within {WAIT:?}");
        }
        if let Ok(request) = model.next(LOOK) {
            answer(request, exchange, &mut seen)?;
        }
    };
    let out = fs::read_to_string(evidence.join(format!("claude-{}.out", exchange.name)))?;
    Ok((seen, json!({"exit":status.code(),"stdout":out.trim_end()})))
}

fn checks(exchange: Exchange, seen: &Seen, ended: &Value) -> Vec<Check> {
    let stdout = ended["stdout"].as_str().unwrap_or_default();
    let prompt = match exchange.kind {
        Kind::Turn => TURN_PROMPT,
        Kind::Tool => TOOL_PROMPT,
    };
    let mut checks = vec![
        Check {
            name: "main-request-carries-the-tools",
            met: seen.main > 0 && seen.tools.iter().any(|name| name == MAIN_TOOL),
            saw: json!({"main":seen.main,"tools":seen.tools}),
        },
        Check {
            name: "every-request-streams-on-the-messages-wire",
            met: seen.whole == 0 && seen.streamed == seen.main + seen.side,
            saw: json!({"streamed":seen.streamed,"whole":seen.whole,"side":seen.side}),
        },
        Check {
            name: "prompt-reached-the-model",
            met: seen.prompts.iter().any(|text| text.contains(prompt)),
            saw: json!(seen.prompts),
        },
    ];
    if exchange.kind == Kind::Tool {
        let ran = fs::read_to_string(RAN_FILE).ok();
        checks.push(Check {
            name: "tool-result-reached-the-model",
            met: !seen.results.is_empty(),
            saw: json!(seen.results),
        });
        checks.push(Check {
            name: "command-ran-in-the-sandbox",
            met: ran.as_deref() == Some(RAN),
            saw: json!(ran),
        });
    }
    let expected = match exchange.kind {
        Kind::Turn => REPLY,
        Kind::Tool => TOOL_REPLY,
    };
    checks.push(Check {
        name: "reply-reached-the-cli",
        met: ended["exit"] == json!(0) && stdout == expected,
        saw: ended.clone(),
    });
    checks
}

fn judged(exchange: Exchange, checks: Vec<Check>) -> Stage {
    let first_unmet = checks
        .iter()
        .find(|check| !check.met)
        .map(|check| check.name);
    Stage {
        stage: exchange.name,
        expected_unmet: exchange.expected_unmet,
        first_unmet,
        passed: first_unmet == exchange.expected_unmet,
        checks,
    }
}

pub fn internal(plan: Plan) -> Result<i32> {
    system::listen_for_cancel()?;
    let containment = sandbox::observe(plan.host)?;
    system::save(plan.evidence.join("containment.json"), &containment)?;
    sandbox::sealed(&containment)?;
    let model = Model::listen(&plan.evidence.join("model.jsonl"))?;
    write_home(Path::new(sandbox::HOME), &model.origin())?;
    let mut done = Vec::new();
    let mut seen_all = Vec::new();
    let mut error = None;
    for exchange_plan in EXCHANGES {
        match exchange(&model, exchange_plan, &plan.evidence) {
            Ok((seen, ended)) => {
                done.push(judged(exchange_plan, checks(exchange_plan, &seen, &ended)));
                seen_all.push(json!({"stage":exchange_plan.name,"seen":seen}));
            }
            Err(failure) => {
                error = Some(format!("{}: {failure:#}", exchange_plan.name));
                break;
            }
        }
    }
    let keys = json!({"foreign":model.foreign_keys(),"authorization":model.credentials()});
    let clean = model.foreign_keys() == 0 && model.credentials() == 0;
    let result = if error.is_some() {
        "inconclusive"
    } else if clean && done.iter().all(|stage| stage.passed) {
        "passed"
    } else {
        "failed"
    };
    let report = json!({
        "schema": 1,
        "selftest": "claude",
        "result": result,
        "package": plan.package,
        "stages": done,
        "seen": seen_all,
        "keys": keys,
        "error": error,
        "limits": LIMITS,
    });
    system::save(plan.evidence.join("selftest.json"), &report)?;
    println!("{report}");
    Ok(match result {
        "passed" => 0,
        "failed" => 1,
        _ => 2,
    })
}

pub fn run(args: &[String]) -> Result<i32> {
    let value = |flag: &str| {
        args.iter()
            .position(|arg| arg == flag)
            .and_then(|index| args.get(index + 1))
            .with_context(|| format!("claude-selftest needs {flag}"))
    };
    ensure!(
        args.len() == 6,
        "claude-selftest takes --claude PACKAGE_FOLDER --claude-sha256 HASH --evidence NEW_ABSOLUTE_PATH"
    );
    let package = Package::open(Path::new(value("--claude")?), value("--claude-sha256")?)?;
    let verifier = std::env::current_exe()?;
    let evidence = PathBuf::from(value("--evidence")?);
    sandbox::prepare(&evidence)?;
    let plan = json!({
        "evidence": evidence,
        "package": package.evidence(),
        "host": sandbox::host_resources()?,
    });
    let command = Sandbox {
        verifier: &verifier,
        candidate: None,
        core: None,
        second: None,
        assets: None,
        second_assets: None,
        voice: None,
        codex: None,
        claude: Some(&package.folder),
        evidence: Some(&evidence),
        command: false,
    }
    .command(&[
        &sandbox::text(&verifier)?,
        "internal-claude",
        &plan.to_string(),
    ])?;
    system::save(evidence.join("sandbox.json"), &json!({"command":command}))?;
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
    package.entry.verify()?;
    evidence
        .join("selftest.json")
        .is_file()
        .then_some(())
        .with_context(|| format!("The sandbox ended without a result: {status}"))?;
    Ok(status.code().unwrap_or(2))
}

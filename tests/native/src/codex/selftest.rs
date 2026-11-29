use super::*;
use crate::model::Model;
use crate::sandbox::{self, Resource, Sandbox};
use crate::system;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

const CODEX_HOME: &str = "/voyager/home/.codex";
const RULES: &str = "STAND-IN RULES: start every reply with [vy].";
const REPLY: &str = "[vy] Stand-in reply.";
const RAN: &str = "ran";
const SLOW_FIRST: &str = "[vy] Slow";
const SLOW_REST: &str = " reply.";
const APPROVAL: &str = "item/commandExecution/requestApproval";
const LATE_CREDENTIAL: &str = "late-credential";
const LOOK: Duration = Duration::from_millis(100);
const LIMITS: &str = "The model is a loopback stand-in that speaks the Responses streaming wire. It fakes the words, the timing and the tool calls, and cannot show how a real model behaves, real latency or a sign-in. Linux only.";

fn credential_request(model: &str) -> Result<()> {
    let address = model
        .strip_prefix("http://")
        .and_then(|rest| rest.strip_suffix("/v1"))
        .context("The stand-in model's address is not a plain loopback URL")?;
    let mut stream = std::net::TcpStream::connect(address)?;
    write!(
        stream,
        "GET /v1/models HTTP/1.1\r\nhost: stand-in\r\nauthorization: Bearer stand-in-control\r\nconnection: close\r\n\r\n"
    )?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer)?;
    ensure!(
        answer.starts_with("HTTP/1.1 200"),
        "The stand-in model did not answer the control's request"
    );
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Command,
    Approval,
    Slow,
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    OtherReply,
    NoCommand,
    LateCredential,
    NoApproval,
    Released,
}

#[derive(Clone, Copy)]
struct Exchange {
    name: &'static str,
    kind: Kind,
    fault: Fault,
    expected_unmet: Option<&'static str>,
}

const EXCHANGES: [Exchange; 8] = [
    Exchange {
        name: "turn",
        kind: Kind::Command,
        fault: Fault::None,
        expected_unmet: None,
    },
    Exchange {
        name: "approval",
        kind: Kind::Approval,
        fault: Fault::None,
        expected_unmet: None,
    },
    Exchange {
        name: "slow",
        kind: Kind::Slow,
        fault: Fault::None,
        expected_unmet: None,
    },
    Exchange {
        name: "other-reply",
        kind: Kind::Command,
        fault: Fault::OtherReply,
        expected_unmet: Some("reply-reached-the-client"),
    },
    Exchange {
        name: "no-command",
        kind: Kind::Command,
        fault: Fault::NoCommand,
        expected_unmet: Some("command-ran-in-the-sandbox"),
    },
    Exchange {
        name: LATE_CREDENTIAL,
        kind: Kind::Command,
        fault: Fault::LateCredential,
        expected_unmet: Some("no-credential-was-sent"),
    },
    Exchange {
        name: "no-approval",
        kind: Kind::Approval,
        fault: Fault::NoApproval,
        expected_unmet: Some("approval-request-reached-the-client"),
    },
    Exchange {
        name: "released",
        kind: Kind::Slow,
        fault: Fault::Released,
        expected_unmet: Some("turn-stays-open-while-held"),
    },
];

#[derive(Serialize)]
struct Check {
    name: &'static str,
    met: bool,
    detail: Value,
}

#[derive(Serialize)]
struct Stage {
    stage: &'static str,
    control: bool,
    passed: bool,
    checks: Vec<Check>,
}

fn check(checks: &mut Vec<Check>, name: &'static str, met: bool, detail: Value) {
    checks.push(Check { name, met, detail });
}

fn exchange(model: &Model, exchange: Exchange, evidence: &Path) -> Result<Vec<Check>> {
    let mut checks = Vec::new();
    let marker = Path::new(sandbox::PROJECT).join(format!("{}-ran.txt", exchange.name));
    let credentials = model.credentials();
    let mut server = Server::start(&evidence.join(format!("codex-server-{}.log", exchange.name)))?;
    let (policy, permission) = match (exchange.kind, exchange.fault) {
        (Kind::Approval, Fault::NoApproval) => ("never", "read-only"),
        (Kind::Approval, _) => ("on-request", "read-only"),
        _ => ("never", "danger-full-access"),
    };
    let outcome = (|| -> Result<()> {
        let mut client = Client::connect(
            SERVER_SOCKET,
            &evidence.join(format!("codex-client-{}.jsonl", exchange.name)),
        )?;
        let hello = client.call(
            "initialize",
            json!({"clientInfo":{"name":"voyager_verification","version":"0"},"capabilities":{"experimentalApi":true}}),
        )?;
        check(
            &mut checks,
            "codex-home-is-the-sandbox-home",
            hello.get("codexHome").and_then(Value::as_str) == Some(CODEX_HOME),
            hello.get("codexHome").cloned().unwrap_or(Value::Null),
        );
        client.notify("initialized")?;
        let thread = client.call(
            "thread/start",
            json!({"cwd":sandbox::PROJECT,"approvalPolicy":policy,"sandbox":permission,"developerInstructions":RULES}),
        )?;
        let thread = thread
            .pointer("/thread/id")
            .and_then(Value::as_str)
            .context("thread/start gave no thread id")?
            .to_owned();
        client.call(
            "turn/start",
            json!({"threadId":thread,"input":[{"type":"text","text":"hello"}]}),
        )?;
        let request = model.next(WAIT)?;
        check(
            &mut checks,
            "rules-reached-the-model",
            request
                .developer_texts()
                .iter()
                .any(|text| text.contains(RULES)),
            json!(request.number),
        );
        check(
            &mut checks,
            "prompt-reached-the-model",
            request.user_texts().iter().any(|text| text == "hello"),
            json!(request.user_texts().last()),
        );
        request.reply(if exchange.fault == Fault::OtherReply {
            "[vy] Other words."
        } else {
            REPLY
        })?;
        let reply = reply_of(&client.until("turn/completed")?);
        if exchange.fault == Fault::LateCredential {
            credential_request(&model.base_url())?;
        }
        check(
            &mut checks,
            "reply-reached-the-client",
            reply.as_deref() == Some(REPLY),
            json!(reply),
        );
        let command = format!("printf {RAN} > {}", marker.display());
        match exchange.kind {
            Kind::Command => {
                command_turn(model, &mut client, &thread, &command, exchange, &mut checks)?
            }
            Kind::Approval => approval_turn(model, &mut client, &thread, &command, &mut checks)?,
            Kind::Slow => slow_turn(model, &mut client, &thread, exchange, &mut checks)?,
        }
        match exchange.kind {
            Kind::Command => {
                let ran = fs::read_to_string(&marker).unwrap_or_default();
                check(
                    &mut checks,
                    "command-ran-in-the-sandbox",
                    ran == RAN,
                    json!(ran),
                );
            }
            Kind::Approval => check(
                &mut checks,
                "declined-command-did-not-run",
                !marker.exists(),
                json!(marker.exists()),
            ),
            Kind::Slow => {}
        }
        let sent = model.credentials() - credentials;
        check(
            &mut checks,
            "no-credential-was-sent",
            sent == 0,
            json!({ "requestsWithAuthorization": sent }),
        );
        Ok(())
    })();
    if let Some(error) = server.stop() {
        bail!("The Codex server did not end: {error}");
    }
    outcome?;
    Ok(checks)
}

fn command_turn(
    model: &Model,
    client: &mut Client,
    thread: &str,
    command: &str,
    exchange: Exchange,
    checks: &mut Vec<Check>,
) -> Result<()> {
    client.call(
        "turn/start",
        json!({"threadId":thread,"input":[{"type":"text","text":"run the command"}]}),
    )?;
    let request = model.next(WAIT)?;
    if exchange.fault == Fault::NoCommand {
        request.reply("[vy] Nothing ran.")?;
    } else {
        request.command(command, false)?;
        let after = model.next(WAIT)?;
        check(
            checks,
            "command-output-reached-the-model",
            !after.outputs().is_empty(),
            json!(after.outputs()),
        );
        after.reply("[vy] Done.")?;
    }
    client.until("turn/completed")?;
    Ok(())
}

fn approval_turn(
    model: &Model,
    client: &mut Client,
    thread: &str,
    command: &str,
    checks: &mut Vec<Check>,
) -> Result<()> {
    client.call(
        "turn/start",
        json!({"threadId":thread,"input":[{"type":"text","text":"run the command that needs approval"}]}),
    )?;
    model.next(WAIT)?.command(command, true)?;
    let started = Instant::now();
    let mut asked = None;
    let after = loop {
        if let Some(request) = client.poll(APPROVAL, LOOK)? {
            client.respond(&request, json!({ "decision": "decline" }))?;
            asked = Some(request);
            continue;
        }
        if let Ok(after) = model.next(LOOK) {
            break after;
        }
        ensure!(
            started.elapsed() < WAIT,
            "Neither an approval request nor the command's result came in {WAIT:?}"
        );
    };
    after.reply("[vy] Not run.")?;
    client.until("turn/completed")?;
    let named = asked
        .as_ref()
        .and_then(|request| request.pointer("/params/command"))
        .map(|named| named.to_string().contains(RAN));
    check(
        checks,
        "approval-request-reached-the-client",
        named == Some(true),
        asked.map_or(Value::Null, |request| request["params"].clone()),
    );
    Ok(())
}

fn slow_turn(
    model: &Model,
    client: &mut Client,
    thread: &str,
    exchange: Exchange,
    checks: &mut Vec<Check>,
) -> Result<()> {
    let before = client.turns();
    let started = client.call(
        "turn/start",
        json!({"threadId":thread,"input":[{"type":"text","text":"answer slowly"}]}),
    )?;
    let turn = started
        .pointer("/turn/id")
        .and_then(Value::as_str)
        .context("turn/start gave no turn id")?
        .to_owned();
    let mut reply = model.next(WAIT)?.stream()?;
    reply.delta(SLOW_FIRST)?;
    let held = if exchange.fault == Fault::Released {
        reply.delta(SLOW_REST)?;
        reply.finish()?;
        Held::Finished(client.until("turn/completed")?)
    } else {
        Held::Open(reply)
    };
    let first = loop {
        let delta = client.until("item/agentMessage/delta")?;
        if delta.pointer("/params/turnId").and_then(Value::as_str) == Some(turn.as_str()) {
            break delta;
        }
    };
    check(
        checks,
        "turn-stays-open-while-held",
        client.turns().open_since(before),
        json!({"firstPiece":first.pointer("/params/delta"),"before":format!("{before:?}"),"now":format!("{:?}", client.turns())}),
    );
    let completed = match held {
        Held::Finished(completed) => completed,
        Held::Open(mut reply) => {
            reply.delta(SLOW_REST)?;
            reply.finish()?;
            client.until("turn/completed")?
        }
    };
    let whole = reply_of(&completed);
    check(
        checks,
        "held-reply-reached-the-client",
        whole.as_deref() == Some(&format!("{SLOW_FIRST}{SLOW_REST}")[..]),
        json!(whole),
    );
    Ok(())
}

enum Held {
    Open(crate::model::Reply),
    Finished(Value),
}

#[derive(Serialize)]
struct Credentials {
    counted: usize,
    intended: usize,
}

impl Credentials {
    fn matched(&self) -> bool {
        self.counted == self.intended
    }
}

fn judged(exchange: Exchange, checks: Vec<Check>) -> Stage {
    let first_unmet = checks
        .iter()
        .find(|check| !check.met)
        .map(|check| check.name);
    Stage {
        stage: exchange.name,
        control: exchange.expected_unmet.is_some(),
        passed: first_unmet == exchange.expected_unmet,
        checks,
    }
}

#[derive(Deserialize)]
pub struct Plan {
    evidence: PathBuf,
    package: Value,
    host: Vec<Resource>,
}

pub fn internal(plan: Plan) -> Result<i32> {
    system::listen_for_cancel()?;
    let containment = sandbox::observe(plan.host)?;
    system::save(plan.evidence.join("containment.json"), &containment)?;
    sandbox::sealed(&containment)?;
    let model = Model::listen(&plan.evidence.join("model.jsonl"))?;
    write_home(Path::new(sandbox::HOME), &model.base_url())?;
    let mut done = Vec::new();
    let mut error = None;
    for exchange_plan in EXCHANGES {
        match exchange(&model, exchange_plan, &plan.evidence) {
            Ok(checks) => done.push(judged(exchange_plan, checks)),
            Err(failure) => {
                error = Some(format!("{}: {failure:#}", exchange_plan.name));
                break;
            }
        }
    }
    let credentials = Credentials {
        counted: model.credentials(),
        intended: done
            .iter()
            .filter(|stage| stage.stage == LATE_CREDENTIAL)
            .count(),
    };
    let result = if error.is_some() {
        "inconclusive"
    } else if credentials.matched() && done.iter().all(|stage| stage.passed) {
        "passed"
    } else {
        "failed"
    };
    let report = json!({
        "schema": 1,
        "selftest": "codex",
        "result": result,
        "package": plan.package,
        "stages": done,
        "credentials": credentials,
        "error": error,
        "limits": LIMITS,
    });
    system::save(plan.evidence.join("selftest.json"), &report)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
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
            .with_context(|| format!("codex-selftest needs {flag}"))
    };
    ensure!(
        args.len() == 6,
        "codex-selftest takes --codex PACKAGE_FOLDER --codex-sha256 HASH --evidence NEW_ABSOLUTE_PATH"
    );
    let package = Package::open(Path::new(value("--codex")?), value("--codex-sha256")?)?;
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
        codex: Some(&package.folder),
        evidence: Some(&evidence),
        command: false,
    }
    .command(&[
        &sandbox::text(&verifier)?,
        "internal-codex",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_run_passes_only_when_the_counted_credentials_are_exactly_the_controls() {
        let counted = |counted, intended| Credentials { counted, intended }.matched();
        assert!(counted(1, 1));
        assert!(!counted(2, 1), "a real header beside the control's own");
        assert!(!counted(1, 0), "a header in a run whose control never ran");
        assert!(!counted(0, 1), "the control's own header went uncounted");
    }

    #[test]
    fn a_control_passes_only_when_its_own_check_is_the_first_unmet() {
        let checks = |unmet: &'static str| {
            [
                "rules-reached-the-model",
                "reply-reached-the-client",
                "command-ran-in-the-sandbox",
                "approval-request-reached-the-client",
                "turn-stays-open-while-held",
                "no-credential-was-sent",
            ]
            .map(|name| Check {
                name,
                met: name != unmet,
                detail: Value::Null,
            })
            .into()
        };
        let named = |name: &str| {
            EXCHANGES
                .into_iter()
                .find(|exchange| exchange.name == name)
                .expect("a listed exchange")
        };
        for (control, own) in [
            ("other-reply", "reply-reached-the-client"),
            ("no-command", "command-ran-in-the-sandbox"),
            ("late-credential", "no-credential-was-sent"),
            ("no-approval", "approval-request-reached-the-client"),
            ("released", "turn-stays-open-while-held"),
        ] {
            assert!(judged(named(control), checks(own)).passed, "{control}");
            assert!(
                !judged(named(control), checks("rules-reached-the-model")).passed,
                "{control}"
            );
        }
        assert!(!judged(named("turn"), checks("no-credential-was-sent")).passed);
        let all = ["rules-reached-the-model"].map(|name| Check {
            name,
            met: true,
            detail: Value::Null,
        });
        assert!(judged(EXCHANGES[0], all.into()).passed);
    }
}

use serde::{
    Deserialize,
    de::{IntoDeserializer, value},
};
use std::{
    io,
    process::ExitCode,
    time::{SystemTime, UNIX_EPOCH},
};
use voyager_app::{
    bus::{EXAMPLES, reading},
    client::CallError,
    voyager::agent::Hooked,
};
use voyager_contract::{
    Context, Outcome, Reply, Request, Unapplied,
    bus::{Say, SessionName},
    content,
    socket::{SendRequest, SocketReply, SocketRequest, VesselRequest},
    worktree,
};

const USAGE: &str = "Usage: voyager status
       voyager focus [--hook <agent>]
       voyager reply --hook <agent>
       voyager skills --hook <agent>
       voyager send '<entry json>'
       voyager send -
       voyager agents [<name>]
       voyager do workspace '<request json>'
       voyager do peek '<context json>'
       voyager do vessel '<request json>'
       voyager do worktree '<request json>'
       voyager do --help
       voyager --skill
       voyager --version
       voyager start
       voyager update [--from <build folder>]
       voyager rollback
       voyager uninstall
Run status, focus, reply, skills, send, agents and do inside a VoyagerShell Vessel. `voyager do --help` lists every change, with examples and who may make it.
send records an entry, such as your plan; `voyager --skill` shows each kind. `send -` reads the entry from standard input.
start, update, rollback and uninstall run from an installed build and need no Vessel.

Agent? Run: voyager --skill";

const HELP: &str = "Run `voyager do --help` for an example of each request";

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Verb {
    Status,
    Focus,
    Send,
    Agents,
    Do,
}

fn verb(word: &str) -> Option<Verb> {
    Verb::deserialize(IntoDeserializer::<value::Error>::into_deserializer(word)).ok()
}

fn asks_for_usage(arguments: &[String]) -> bool {
    let help = |flag: &str| flag == "--help" || flag == "-h";
    match arguments {
        [flag] => help(flag),
        [word, flag] => help(flag) && verb(word).is_some(),
        _ => false,
    }
}

fn parse(
    arguments: &[String],
    stdin: impl FnOnce() -> io::Result<String>,
) -> Result<SocketRequest, String> {
    let Some((word, rest)) = arguments.split_first() else {
        return Err(USAGE.into());
    };
    match (verb(word), rest) {
        (Some(Verb::Status), []) => Ok(SocketRequest::Overview),
        (Some(Verb::Focus), []) => Ok(SocketRequest::Focus {
            prompt: None,
            text: None,
        }),
        (Some(Verb::Agents), []) => Ok(SocketRequest::Agents { named: None }),
        (Some(Verb::Agents), [named]) => Ok(SocketRequest::Agents {
            named: Some(named.clone()),
        }),
        (Some(Verb::Send), [entry]) => entry_from(entry, stdin),
        (Some(Verb::Do), [family, request]) => change_from(family, request),
        _ => Err(USAGE.into()),
    }
}

fn entry_from(
    entry: &str,
    stdin: impl FnOnce() -> io::Result<String>,
) -> Result<SocketRequest, String> {
    let read;
    let entry = if entry == "-" {
        read = stdin().map_err(|error| {
            format!("Standard input could not be read: {error}. Nothing was sent")
        })?;
        &read
    } else {
        entry
    };
    serde_json::from_str::<Say>(entry)
        .map(|say| SocketRequest::Send {
            request: Box::new(SendRequest {
                request_id: request_id(),
                say,
            }),
        })
        .map_err(|error| format!("Invalid entry: {error}. Nothing was sent. {EXAMPLES}"))
}

fn change_from(family: &str, request: &str) -> Result<SocketRequest, String> {
    match family {
        "workspace" => serde_json::from_str::<Request>(request)
            .map(|request| SocketRequest::Workspace {
                request: Box::new(request),
            })
            .map_err(|error| format!("Invalid workspace request: {error}. {HELP}")),
        "peek" => serde_json::from_str::<Context>(request)
            .map(|target| SocketRequest::Peek { target })
            .map_err(|error| format!("Invalid peek target: {error}. {HELP}")),
        "vessel" => serde_json::from_str::<VesselRequest>(request)
            .map(|request| SocketRequest::Vessel {
                request: Box::new(request),
            })
            .map_err(|error| format!("Invalid vessel request: {error}. {HELP}")),
        "worktree" => serde_json::from_str::<worktree::Request>(request)
            .map(|request| SocketRequest::Worktree {
                request: Box::new(request),
            })
            .map_err(|error| format!("Invalid worktree request: {error}. {HELP}")),
        _ => Err(USAGE.into()),
    }
}

fn request_id() -> String {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("send-{since}-{}", std::process::id())
}

#[cfg(unix)]
fn ask(request: &SocketRequest) -> Result<SocketReply, CallError> {
    use std::io::{BufRead, BufReader, Write};
    let refused = CallError::Rejected;
    let uncertain = |error: io::Error| CallError::Unconfirmed(error.to_string());
    let variable = |name: &str| {
        std::env::var(name)
            .map_err(|_| refused(format!("{name} is unset; run voyager inside a Vessel")))
    };
    let (session, terminal) = (variable("HC_SESSION")?, variable("HC_TERMINAL_ID")?);
    let path = voyager_app::vessel_socket::path(&session, &terminal).ok_or_else(|| {
        refused(format!(
            "Terminal {terminal} in session {session} has no Vessel socket"
        ))
    })?;
    let mut stream = std::os::unix::net::UnixStream::connect(&path).map_err(|error| {
        refused(format!(
            "No Vessel socket for terminal {terminal}: {error}. Is it placed in a running VoyagerShell?"
        ))
    })?;
    let mut encoded = serde_json::to_vec(request).map_err(|error| refused(error.to_string()))?;
    encoded.push(b'\n');
    stream
        .write_all(&encoded)
        .map_err(|error| refused(format!("Nothing was sent: {error}")))?;
    let mut line = String::new();
    BufReader::new(&stream)
        .read_line(&mut line)
        .map_err(uncertain)?;
    serde_json::from_str(&line).map_err(|error| uncertain(io::Error::other(error)))
}

#[cfg(not(unix))]
fn ask(_: &SocketRequest) -> Result<SocketReply, CallError> {
    Err(CallError::Rejected(
        "The voyager command needs a Unix socket; this platform is not supported yet".into(),
    ))
}

fn delivered(
    request: &SocketRequest,
    mut ask: impl FnMut(&SocketRequest) -> Result<SocketReply, CallError>,
) -> Result<SocketReply, (ExitCode, String)> {
    let sent = match request {
        SocketRequest::Send { request } => Some(&request.say),
        _ => None,
    };
    let unconfirmed = |error: String| {
        let check = sent.map_or_else(|| "voyager status".into(), reading);
        (
            ExitCode::from(2),
            format!(
                "The request was sent but its result is unconfirmed: {error}. Run {check} before repeating it"
            ),
        )
    };
    match ask(request) {
        Ok(reply) => Ok(reply),
        Err(CallError::Rejected(message)) => Err((ExitCode::from(1), message)),
        Err(CallError::Unconfirmed(error)) if sent.is_none() => Err(unconfirmed(error)),
        Err(CallError::Unconfirmed(_)) => ask(request).map_err(|again| {
            let (CallError::Rejected(error) | CallError::Unconfirmed(error)) = again;
            unconfirmed(error)
        }),
    }
}

fn read_stdin() -> io::Result<String> {
    io::read_to_string(io::stdin())
}

fn code(reply: &SocketReply) -> ExitCode {
    let outcome = match reply {
        SocketReply::Status { .. }
        | SocketReply::Overview { .. }
        | SocketReply::Focus { .. }
        | SocketReply::Noted
        | SocketReply::Sent { .. }
        | SocketReply::Agents { .. } => Outcome::Applied,
        SocketReply::Refused { .. } => Outcome::Refused,
        SocketReply::Uncertain { .. } => Outcome::Uncertain,
        SocketReply::Vessel { response } => match **response {
            content::Response::Described { .. }
            | content::Response::State { .. }
            | content::Response::Invoked { .. } => Outcome::Applied,
            content::Response::Rejected { .. } | content::Response::Limited { .. } => {
                Outcome::Refused
            }
            content::Response::Uncertain { .. } => Outcome::Uncertain,
        },
        SocketReply::Worktree { response } => match response.status {
            worktree::Status::Applied => Outcome::Applied,
            worktree::Status::Rejected => Outcome::Refused,
            worktree::Status::Uncertain => Outcome::Uncertain,
        },
        SocketReply::Workspace {
            reply: Reply::Answered(response),
        } => response.status.clone(),
        SocketReply::Workspace {
            reply: Reply::Unanswered(unanswered),
        } => match unanswered.status {
            Unapplied::Refused => Outcome::Refused,
            Unapplied::Uncertain => Outcome::Uncertain,
        },
    };
    match outcome {
        Outcome::Applied => ExitCode::SUCCESS,
        Outcome::Refused => ExitCode::from(1),
        Outcome::Uncertain => ExitCode::from(2),
    }
}

#[cfg(unix)]
fn install() -> Result<voyager_app::install::Install, String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    voyager_app::install::Install::locate(&executable).ok_or_else(|| {
        format!(
            "{} is not an installed build; run the voyager in an install's builds folder",
            executable.display()
        )
    })
}

#[cfg(unix)]
fn staged(staged: voyager_app::install::Staged) -> String {
    match staged {
        voyager_app::install::Staged::Next(name) => {
            format!("Build {name} is staged. Restart VoyagerShell or run voyager start to use it.")
        }
        voyager_app::install::Staged::AlreadyCurrent(name) => {
            format!("Build {name} is already current; nothing is staged.")
        }
        voyager_app::install::Staged::AlreadyNext(name) => format!(
            "Build {name} is already staged. Restart VoyagerShell or run voyager start to use it."
        ),
        voyager_app::install::Staged::Older { latest, current } => format!(
            "The latest release, {latest}, is older than the current build {current}; nothing is staged."
        ),
        voyager_app::install::Staged::Skipped(name) => format!(
            "Build {name} was rolled back, so it is not staged again. Run voyager update to stage it."
        ),
    }
}

#[cfg(unix)]
fn uninstalled(done: voyager_app::install::Uninstalled) -> String {
    let list = |heading: &str, paths: &[std::path::PathBuf]| {
        let mut lines = vec![heading.to_owned()];
        lines.extend(paths.iter().map(|path| format!("  {}", path.display())));
        lines.join("\n")
    };
    let mut parts = vec![list("Removed:", &done.removed)];
    if !done.kept.is_empty() {
        parts.push(list(
            "Not removed, because VoyagerShell did not put it there or it has changed:",
            &done.kept,
        ));
    }
    let profile = done
        .profile
        .map(|path| format!(" at {}", path.display()))
        .unwrap_or_default();
    parts.push(format!(
        "Left alone: your profile{profile}, your Core sessions and Herdr Core itself."
    ));
    parts.join("\n")
}

#[cfg(unix)]
fn manage(arguments: &[String]) -> Option<Result<String, (ExitCode, String)>> {
    use voyager_app::app_start::{NotStarted, Started};
    let refused = |message: String| (ExitCode::from(1), message);
    let verb = match arguments {
        [verb]
            if verb == "start" || verb == "rollback" || verb == "update" || verb == "uninstall" =>
        {
            verb.as_str()
        }
        [verb, flag, _] if verb == "update" && flag == "--from" => "update --from",
        _ => return None,
    };
    Some(install().map_err(refused).and_then(|install| match verb {
        "start" => match voyager_app::app_start::start(&install) {
            Ok(Started::Raised) => Ok("VoyagerShell is already running; its window was raised.".into()),
            Ok(Started::Ready { build, log }) => {
                Ok(format!("VoyagerShell build {build} is running. Its log is {}.", log.display()))
            }
            Ok(Started::ReturnedToPrevious { failed, failed_log, build, log }) => Ok(format!(
                "Build {failed} exited before it was ready; its log is {}. Returned to build {build}, which is running. Its log is {}.",
                failed_log.display(),
                log.display()
            )),
            Err(NotStarted::Refused(message)) => Err(refused(message)),
            Err(NotStarted::Held { profile }) => Err((
                ExitCode::from(2),
                format!(
                    "Another VoyagerShell holds the profile {} but did not answer within the wait; no build was switched.",
                    profile.display()
                ),
            )),
            Err(NotStarted::Failed { build, log, status }) => Err(refused(format!(
                "Build {build} exited before it was ready ({status}). Its log is {}.",
                log.display()
            ))),
            Err(NotStarted::Uncertain { build, pid, log }) => Err((
                ExitCode::from(2),
                format!(
                    "Build {build} (pid {pid}) is neither ready nor ended. Its log is {}. Quit it, or run voyager rollback, before starting again.",
                    log.display()
                ),
            )),
        },
        "rollback" => install
            .rollback()
            .map(staged)
            .map_err(|error| refused(error.to_string())),
        "update" => voyager_app::release::update(&install, &voyager_app::app_start::core_program())
            .map(staged)
            .map_err(refused),
        "uninstall" => {
            let home = std::env::var_os("HOME").ok_or_else(|| refused("HOME is unset".into()))?;
            install
                .uninstall(
                    std::path::Path::new(&home),
                    &voyager_app::install::running_executables(),
                )
                .map(uninstalled)
                .map_err(refused)
        }
        _ => {
            let source = std::path::Path::new(&arguments[2]);
            let name = install.add_from(source).map_err(refused)?;
            let message = install
                .stage(&name)
                .map(staged)
                .map_err(|error| refused(error.to_string()))?;
            let _ = install.prune(&voyager_app::install::running_executables());
            Ok(message)
        }
    }))
}

#[cfg(not(unix))]
fn manage(_: &[String]) -> Option<Result<String, (ExitCode, String)>> {
    None
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match manage(&arguments) {
        Some(Ok(message)) => {
            println!("{message}");
            return ExitCode::SUCCESS;
        }
        Some(Err((code, message))) => {
            eprintln!("{message}");
            return code;
        }
        None => (),
    }
    if matches!(arguments.as_slice(), [flag] if flag == "--skill") {
        match voyager_app::launch::command_path() {
            Some(path) => print!(
                "This command is at {}. Run it by that full path when `voyager` is not on PATH, for example in a program started with `hc run`.\n\n",
                path.display()
            ),
            None => print!(""),
        }
        let voyager = std::env::var_os(voyager_app::voyager::agent::BACKGROUND).is_some();
        print!("{}", voyager_app::voyager::cli::guide(voyager));
        return ExitCode::SUCCESS;
    }
    if matches!(arguments.as_slice(), [verb, flag] if verb == "do" && (flag == "--help" || flag == "-h"))
    {
        print!("{}", voyager_app::voyager::cli::help());
        return ExitCode::SUCCESS;
    }
    if matches!(arguments.as_slice(), [flag] if flag == "--version") {
        println!("voyager {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if asks_for_usage(&arguments) {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let hook_input = || read_stdin().unwrap_or_default();
    match voyager_app::voyager::agent::hook(&arguments, hook_input, |request| ask(&request).ok()) {
        Some(Hooked::Printed(output)) => {
            print!("{output}");
            return ExitCode::SUCCESS;
        }
        Some(Hooked::Silent) => return ExitCode::SUCCESS,
        None => {}
    }
    let request = match parse(&arguments, read_stdin) {
        Ok(request) => request,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(1);
        }
    };
    match delivered(&request, ask) {
        Ok(reply) => {
            if let SocketRequest::Workspace { request } = &request
                && let Some(sentence) = voyager_app::change_sentence::sentence(request, &reply)
            {
                eprintln!("{sentence}");
            }
            let text = match (&request, &reply) {
                (_, SocketReply::Overview { overview }) => {
                    serde_json::to_string_pretty(&voyager_app::vessel_overview::printed(overview))
                }
                (SocketRequest::Agents { named }, SocketReply::Agents { plans, unread }) => {
                    let here = SessionName(std::env::var("HC_SESSION").unwrap_or_default());
                    serde_json::to_string_pretty(&voyager_app::bus::printed(
                        named.as_deref(),
                        plans,
                        *unread,
                        &here,
                    ))
                }
                (_, other) => serde_json::to_string_pretty(other),
            };
            match text {
                Ok(text) => println!("{text}"),
                Err(error) => eprintln!("{error}"),
            }
            code(&reply)
        }
        Err((code, message)) => {
            eprintln!("{message}");
            code
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::{EXAMPLES, asks_for_usage, code, delivered, parse, staged, uninstalled};
    use std::{io, process::ExitCode};
    use voyager_app::{
        client::CallError,
        install::{Staged, Uninstalled},
    };
    use voyager_contract::{
        bus::{EntryId, ProfileId},
        socket::{SocketReply, SocketRequest},
    };

    fn command(arguments: &[&str]) -> Result<SocketRequest, String> {
        parse(&words(arguments), || panic!("standard input was read"))
    }

    fn words(arguments: &[&str]) -> Vec<String> {
        arguments.iter().map(|word| (*word).to_owned()).collect()
    }

    fn exits(code: ExitCode, wanted: u8) -> bool {
        format!("{code:?}") == format!("{:?}", ExitCode::from(wanted))
    }

    fn finish() -> SocketRequest {
        command(&["send", r#"{"kind":"finish","plan":"git-graph"}"#]).unwrap()
    }

    fn lost() -> Result<SocketReply, CallError> {
        Err(CallError::Unconfirmed("the app closed".into()))
    }

    #[test]
    fn a_send_whose_reply_is_lost_is_repeated_once_with_the_same_request_id() {
        let request = finish();
        let sent = SocketReply::Sent {
            entry: EntryId {
                profile: ProfileId::new(1),
                number: 1,
            },
        };
        let mut asked = Vec::new();
        let reply = delivered(&request, |request| {
            asked.push(request.clone());
            if asked.len() == 1 {
                lost()
            } else {
                Ok(sent.clone())
            }
        });
        assert_eq!(reply.unwrap(), sent);
        assert_eq!(asked, [request.clone(), request]);
        assert_ne!(finish(), finish(), "each command makes its own request id");
    }

    #[test]
    fn a_send_that_stays_unanswered_exits_2_and_says_to_read_before_sending_again() {
        for second in [lost(), Err(CallError::Rejected("no Vessel socket".into()))] {
            let mut answers = vec![second, lost()];
            let (code, message) = delivered(&finish(), |_| answers.pop().unwrap()).unwrap_err();
            assert!(answers.is_empty(), "the send is tried twice and no more");
            assert!(exits(code, 2));
            assert!(
                message.contains("Run voyager agents git-graph before repeating it"),
                "{message}"
            );
        }
    }

    #[test]
    fn only_a_send_is_repeated_and_one_that_never_left_exits_1() {
        let request = command(&["status"]).unwrap();
        let mut asked = 0;
        let (code, message) = delivered(&request, |_| {
            asked += 1;
            lost()
        })
        .unwrap_err();
        assert_eq!(asked, 1);
        assert!(exits(code, 2));
        assert!(message.contains("Run voyager status"), "{message}");
        let (code, _) =
            delivered(&finish(), |_| Err(CallError::Rejected("unset".into()))).unwrap_err();
        assert!(exits(code, 1));
    }

    #[test]
    fn a_bad_entry_is_named_and_nothing_is_sent() {
        for (entry, reason) in [
            (r#"{"text":"still here"}"#, "missing field `kind`"),
            (
                r#"{"kind":"finish","plan":"p","from":"voyager"}"#,
                "unknown field `from`",
            ),
            (
                r#"{"kind":"finish","plan":"p","to":"person"}"#,
                "unknown field `to`",
            ),
            (
                r#"{"kind":"change","plan":"p","drop":[{"item":"a","why":"One"}],"drop":[{"item":"b","why":"Two"}]}"#,
                "duplicate field `drop`",
            ),
        ] {
            let message = command(&["send", entry]).unwrap_err();
            assert!(
                message.contains(reason)
                    && message.ends_with(&format!("Nothing was sent. {EXAMPLES}")),
                "{message}"
            );
        }
        assert_eq!(
            command(&["agents", "graph-design"]).unwrap(),
            SocketRequest::Agents {
                named: Some("graph-design".into())
            }
        );
    }

    #[test]
    fn a_dash_reads_the_entry_from_standard_input_and_says_when_it_cannot() {
        let dash = words(&["send", "-"]);
        let read = |text: io::Result<&str>| parse(&dash, || text.map(str::to_owned));
        let request = read(Ok("{\"kind\":\"finish\",\n\"plan\":\"isaac's\"}")).unwrap();
        let SocketRequest::Send { request } = request else {
            panic!("the entry was not sent: {request:?}");
        };
        assert_eq!(request.say.plan().as_str(), "isaac's");
        let bytes = io::read_to_string(&b"{\"kind\":\xff}"[..]);
        let message = parse(&dash, || bytes).unwrap_err();
        assert!(
            message.contains("Standard input could not be read")
                && message.contains("UTF-8")
                && message.ends_with("Nothing was sent"),
            "{message}"
        );
    }

    #[test]
    fn every_word_that_needs_a_vessel_answers_help_with_the_usage() {
        for word in ["send", "agents", "status", "focus"] {
            for flag in ["--help", "-h"] {
                assert!(asks_for_usage(&words(&[word, flag])), "{word} {flag}");
            }
        }
        for other in [&["agents", "graph"][..], &["send", "-"], &["graph", "-h"]] {
            assert!(!asks_for_usage(&words(other)), "{other:?}");
        }
    }

    #[test]
    fn a_save_that_may_have_landed_exits_2() {
        let uncertain = SocketReply::Uncertain {
            message: "The record could not be cut back".into(),
        };
        assert!(exits(code(&uncertain), 2));
    }

    #[test]
    fn uninstalling_names_what_went_and_what_stayed() {
        let done = Uninstalled {
            removed: vec![
                "/h/.local/bin/voyager".into(),
                "/h/.local/share/voyagershell".into(),
            ],
            kept: vec!["/h/.local/share/voyagershell/notes.txt".into()],
            profile: Some("/h/.local/share/voyagershell-profile".into()),
        };
        assert_eq!(
            uninstalled(done),
            "Removed:\n  /h/.local/bin/voyager\n  /h/.local/share/voyagershell\nNot removed, because VoyagerShell did not put it there or it has changed:\n  /h/.local/share/voyagershell/notes.txt\nLeft alone: your profile at /h/.local/share/voyagershell-profile, your Core sessions and Herdr Core itself."
        );
        assert_eq!(
            uninstalled(Uninstalled {
                removed: vec!["/h/.local/share/voyagershell".into()],
                ..Uninstalled::default()
            }),
            "Removed:\n  /h/.local/share/voyagershell\nLeft alone: your profile, your Core sessions and Herdr Core itself."
        );
    }

    #[test]
    fn each_update_outcome_prints_its_own_line() {
        assert_eq!(
            staged(Staged::Next("0.1.1".into())),
            "Build 0.1.1 is staged. Restart VoyagerShell or run voyager start to use it."
        );
        assert_eq!(
            staged(Staged::AlreadyCurrent("0.1.1".into())),
            "Build 0.1.1 is already current; nothing is staged."
        );
        assert_eq!(
            staged(Staged::AlreadyNext("0.1.1".into())),
            "Build 0.1.1 is already staged. Restart VoyagerShell or run voyager start to use it."
        );
        assert_eq!(
            staged(Staged::Older {
                latest: "0.1.0".into(),
                current: "0.1.1".into()
            }),
            "The latest release, 0.1.0, is older than the current build 0.1.1; nothing is staged."
        );
        assert_eq!(
            staged(Staged::Skipped("0.1.1".into())),
            "Build 0.1.1 was rolled back, so it is not staged again. Run voyager update to stage it."
        );
    }
}

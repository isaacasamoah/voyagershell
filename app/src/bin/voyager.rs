use std::{
    process::ExitCode,
    time::{SystemTime, UNIX_EPOCH},
};
use voyager_app::voyager::agent::Hooked;
use voyager_contract::{
    Context, Outcome, Reply, Request, Unapplied,
    bus::{Draft, SessionName},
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

fn parse(arguments: &[String]) -> Result<SocketRequest, String> {
    match arguments {
        [command] if command == "status" => Ok(SocketRequest::Overview),
        [command] if command == "focus" => Ok(SocketRequest::Focus {
            prompt: None,
            text: None,
        }),
        [command, named @ ..] if named.len() < 2 && reads_agents(command) => {
            Ok(SocketRequest::Agents {
                named: named.first().cloned(),
            })
        }
        [command, entry] if command == "send" => {
            let draft = if entry == "-" {
                read_stdin().parse::<Draft>()
            } else {
                entry.parse::<Draft>()
            };
            draft
                .map(|draft| SocketRequest::Send {
                    request: Box::new(SendRequest {
                        request_id: request_id(),
                        draft,
                    }),
                })
                .map_err(|error| format!("Invalid entry: {error}. Nothing was sent"))
        }
        [verb, family, request] if verb == "do" => match family.as_str() {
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
        },
        _ => Err(USAGE.into()),
    }
}

fn reads_agents(command: &str) -> bool {
    matches!(
        serde_json::from_value(serde_json::json!({ "command": command })),
        Ok(SocketRequest::Agents { .. })
    )
}

fn request_id() -> String {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("send-{since}-{}", std::process::id())
}

#[derive(Debug)]
enum Undelivered {
    NotSent(String),
    Unconfirmed(String),
}

#[cfg(unix)]
fn ask(request: &SocketRequest) -> Result<SocketReply, Undelivered> {
    use std::io::{BufRead, BufReader, Write};
    let refused = Undelivered::NotSent;
    let uncertain = |error: std::io::Error| Undelivered::Unconfirmed(error.to_string());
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
    serde_json::from_str(&line).map_err(|error| uncertain(std::io::Error::other(error)))
}

#[cfg(not(unix))]
fn ask(_: &SocketRequest) -> Result<SocketReply, Undelivered> {
    Err(Undelivered::NotSent(
        "The voyager command needs a Unix socket; this platform is not supported yet".into(),
    ))
}

fn delivered(
    request: &SocketRequest,
    mut ask: impl FnMut(&SocketRequest) -> Result<SocketReply, Undelivered>,
) -> Result<SocketReply, (ExitCode, String)> {
    let repeatable = matches!(request, SocketRequest::Send { .. });
    let unconfirmed = |error: String| {
        let check = if repeatable {
            "voyager agents"
        } else {
            "voyager status"
        };
        (
            ExitCode::from(2),
            format!(
                "The request was sent but its result is unconfirmed: {error}. Run {check} before repeating it"
            ),
        )
    };
    match ask(request) {
        Ok(reply) => Ok(reply),
        Err(Undelivered::NotSent(message)) => Err((ExitCode::from(1), message)),
        Err(Undelivered::Unconfirmed(error)) if !repeatable => Err(unconfirmed(error)),
        Err(Undelivered::Unconfirmed(_)) => ask(request).map_err(|again| {
            let (Undelivered::NotSent(error) | Undelivered::Unconfirmed(error)) = again;
            unconfirmed(error)
        }),
    }
}

fn read_stdin() -> String {
    std::io::read_to_string(std::io::stdin()).unwrap_or_default()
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
    if matches!(arguments.as_slice(), [flag] if flag == "--help" || flag == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match voyager_app::voyager::agent::hook(&arguments, read_stdin, |request| ask(&request).ok()) {
        Some(Hooked::Printed(output)) => {
            print!("{output}");
            return ExitCode::SUCCESS;
        }
        Some(Hooked::Silent) => return ExitCode::SUCCESS,
        None => {}
    }
    let request = match parse(&arguments) {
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
            let text = match &reply {
                SocketReply::Overview { overview } => {
                    serde_json::to_string_pretty(&voyager_app::vessel_overview::printed(overview))
                }
                SocketReply::Agents { plans, unread } => {
                    let named = match &request {
                        SocketRequest::Agents { named } => named.as_deref(),
                        _ => None,
                    };
                    let here = SessionName(std::env::var("HC_SESSION").unwrap_or_default());
                    serde_json::to_string_pretty(&voyager_app::bus::printed(
                        named, plans, *unread, &here,
                    ))
                }
                other => serde_json::to_string_pretty(other),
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
    use super::{Undelivered, delivered, parse, staged, uninstalled};
    use std::process::ExitCode;
    use voyager_app::install::{Staged, Uninstalled};
    use voyager_contract::{
        bus::{EntryId, ProfileId},
        socket::{SocketReply, SocketRequest},
    };

    fn command(arguments: &[&str]) -> Result<SocketRequest, String> {
        let arguments: Vec<String> = arguments.iter().map(|word| (*word).to_owned()).collect();
        parse(&arguments)
    }

    fn finish() -> SocketRequest {
        command(&["send", r#"{"kind":"finish","plan":"git-graph"}"#]).unwrap()
    }

    fn lost() -> Result<SocketReply, Undelivered> {
        Err(Undelivered::Unconfirmed("the app closed".into()))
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
        for second in [lost(), Err(Undelivered::NotSent("no Vessel socket".into()))] {
            let mut answers = vec![second, lost()];
            let (code, message) = delivered(&finish(), |_| answers.pop().unwrap()).unwrap_err();
            assert!(answers.is_empty(), "the send is tried twice and no more");
            assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::from(2)));
            assert!(
                message.contains("Run voyager agents before repeating it"),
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
        assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::from(2)));
        assert!(message.contains("Run voyager status"), "{message}");
        let (code, _) =
            delivered(&finish(), |_| Err(Undelivered::NotSent("unset".into()))).unwrap_err();
        assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::from(1)));
    }

    #[test]
    fn a_bad_entry_is_named_and_nothing_is_sent() {
        for (entry, reason) in [
            (r#"{"text":"still here"}"#, "missing field `kind`"),
            (
                r#"{"kind":"finish","plan":"p","from":"voyager"}"#,
                "unknown field `from`",
            ),
        ] {
            let message = command(&["send", entry]).unwrap_err();
            assert!(
                message.contains(reason) && message.ends_with("Nothing was sent"),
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

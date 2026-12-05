use std::io::{BufRead, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

const AGENT_NAME: &str = "claude";
pub const REPORTS: &str = "STAND_IN_REPORTS";
pub const REPLY_MARKER: &str = "[vy]";
pub const SPOKEN_REPLY: &str = "Docked on this fleet.\n\nThe Fleet was already open.";
pub const TYPED_REPLY: &str = "Typed reply must stay silent.";
pub const SLOW_REPLY: &str = "The build crew is running the tests.";
pub const QUEUED_REPLY: &str = "And the rest is done.";
pub const BLOCKED_REPLY: &str = "The second program is stopped.";
pub const AGENT_MESSAGE: &str = "The build crew finished the review and pushed the fix.";
const AGENT_REPLY: &str = "Noted, the review is done.";
pub const UNFINISHED: &str = "[unfinished]";
const SLOW_WORDS: [&str; 2] = ["crew", "working"];
const BLOCKED_WORDS: [&str; 2] = ["stop", "program"];
const ESCAPE_IGNORED_WORD: &str = "tests";
const BLOCKED_AT_THE_NEXT_TURN_END_WORD: &str = "fail";
const TRACE_VARIABLE: &str = "VOYAGER_VOICE_TRACE";
const TURN_END_MARK: &str = "\"event\":\"utterance-ended\"";
const TRACE_LOOK: Duration = Duration::from_millis(10);
const UNFINISHED_WORDS: [&str; 2] = ["rename", "fleet"];
const UNFINISHED_ENDS: [&str; 2] = ["to", "fleet"];
const CUT_NAME: &str = "harbor";
const ESCAPE: char = '\x1b';
const SLOW_TURN: Duration = Duration::from_secs(8);
pub const LONG_REPLY: &str = "Here's where things stand.\n\nThe canvas change is merged, and the build passed on the second try. The voice work is split into three pieces, and the first one is in review, the second is being tested right now, and the third is waiting for a build slot that should free up soon. The run changed 1,200 lines in 4 minutes, about 50% faster than yesterday, and memory peaked at 6.5 gigabytes. Two tests were slow on the last run but they passed in the end so I left them alone and nothing about them needs you to do anything at all today.\n\nWant me to walk through any of it?";

pub fn invoked_as_agent() -> bool {
    std::env::args_os()
        .next()
        .and_then(|name| Path::new(&name).file_name().map(|name| name == AGENT_NAME))
        .unwrap_or(false)
}

pub fn started(name: &str, args: &[String]) -> i32 {
    println!("Stand-in {name} started with: {}", serde_json::json!(args));
    if std::io::stdin().lock().lines().all(|line| line.is_ok()) {
        0
    } else {
        1
    }
}

fn first_report() -> Option<&'static str> {
    match std::env::var(REPORTS).as_deref() {
        Ok("none") => None,
        Ok("working") => Some("working"),
        _ => Some("idle"),
    }
}

fn report(state: &str) {
    print!("\x1b]7501;state={state}:app=stand-in\x1b\\");
    let _ = std::io::stdout().flush();
}

fn hook_commands(settings: &str) -> Vec<String> {
    commands_for(settings, "UserPromptSubmit")
}

fn commands_for(settings: &str, event: &str) -> Vec<String> {
    let parsed: serde_json::Value = serde_json::from_str(settings).unwrap_or_default();
    parsed["hooks"][event]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|entry| entry["hooks"].as_array().into_iter().flatten())
        .filter_map(|hook| hook["command"].as_str().map(str::to_owned))
        .collect()
}

fn feed(command: &str, input: &serde_json::Value) -> Option<std::process::Output> {
    let mut child = Command::new("sh")
        .args(["-c", command])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    child
        .stdin
        .take()?
        .write_all(input.to_string().as_bytes())
        .ok()?;
    child.wait_with_output().ok()
}

pub fn reply_inputs(prompt_id: &str, text: &str) -> [(&'static str, serde_json::Value); 3] {
    [
        (
            "UserPromptSubmit",
            serde_json::json!({"hook_event_name":"UserPromptSubmit","prompt_id":prompt_id}),
        ),
        (
            "MessageDisplay",
            serde_json::json!({"hook_event_name":"MessageDisplay","prompt_id":prompt_id,"message_id":format!("message-{prompt_id}"),"index":0,"final":true,"delta":text}),
        ),
        (
            "Stop",
            serde_json::json!({"hook_event_name":"Stop","prompt_id":prompt_id,"last_assistant_message":text}),
        ),
    ]
}

fn hooks_for(settings: &str, prompt_id: &str, prompt: &str, words: &str, events: &[&str]) {
    let text = format!("{REPLY_MARKER} {words}");
    for (event, mut input) in reply_inputs(prompt_id, &text) {
        if !events.contains(&event) {
            continue;
        }
        if event == "UserPromptSubmit" {
            input["prompt"] = serde_json::json!(prompt);
        }
        for command in commands_for(settings, event) {
            let status = feed(&command, &input).map_or_else(
                || "did not run".to_owned(),
                |output| {
                    format!(
                        "exit {:?} {}",
                        output.status.code(),
                        String::from_utf8_lossy(&output.stderr).trim()
                    )
                },
            );
            println!("Stand-in {AGENT_NAME} ran the {event} hook for {prompt_id}: {status}");
        }
    }
}

const SUBMIT: [&str; 1] = ["UserPromptSubmit"];
const ANSWER: [&str; 2] = ["MessageDisplay", "Stop"];
const DISPLAY: [&str; 1] = ["MessageDisplay"];
const STOP: [&str; 1] = ["Stop"];

fn turn(settings: &str, prompt_id: &str, prompt: &str, words: &str) {
    hooks_for(settings, prompt_id, prompt, words, &SUBMIT);
    hooks_for(settings, prompt_id, prompt, words, &ANSWER);
}

fn agent_turn(
    settings: &str,
    lines: &mpsc::Receiver<std::io::Result<String>>,
    prompt_id: &str,
) -> bool {
    hooks_for(settings, prompt_id, AGENT_MESSAGE, AGENT_REPLY, &DISPLAY);
    println!("Stand-in {AGENT_NAME} is answering: {AGENT_MESSAGE}");
    let until = Instant::now() + SLOW_TURN;
    let mut queued = Vec::new();
    loop {
        match next_line(lines, until, &mut || None) {
            Waited::Line(next) => {
                let next = next.replace(ESCAPE, "");
                hooks_for(settings, prompt_id, &next, spoken_reply(&next), &SUBMIT);
                println!("Stand-in {AGENT_NAME} queued: {next}");
                queued.push(next);
            }
            Waited::Failed => return false,
            Waited::Deadline | Waited::Closed => break,
        }
    }
    hooks_for(settings, prompt_id, AGENT_MESSAGE, AGENT_REPLY, &STOP);
    println!("Stand-in {AGENT_NAME} heard: {AGENT_MESSAGE}");
    println!(
        "Stand-in {AGENT_NAME} ended the agent turn at {}",
        crate::native::now_millis()
    );
    for (at, next) in queued.iter().enumerate() {
        let id = format!("{prompt_id}-queued-{at}");
        hooks_for(settings, &id, next, spoken_reply(next), &ANSWER);
        println!("Stand-in {AGENT_NAME} heard: {next}");
    }
    true
}

#[derive(Debug, PartialEq)]
enum Waited {
    Line(String),
    Deadline,
    Closed,
    Failed,
}

fn next_line(
    lines: &mpsc::Receiver<std::io::Result<String>>,
    until: Instant,
    look: &mut impl FnMut() -> Option<Duration>,
) -> Waited {
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        let wait = look().map_or(left, |poll| left.min(poll));
        match lines.recv_timeout(wait) {
            Ok(Ok(line)) => return Waited::Line(line),
            Ok(Err(_)) => return Waited::Failed,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Waited::Closed,
        }
    }
    Waited::Deadline
}

struct TurnEnds {
    trace: Option<std::path::PathBuf>,
    seen: usize,
}

impl TurnEnds {
    fn from_now() -> Self {
        Self::after(trace_path())
    }

    fn after(trace: Option<std::path::PathBuf>) -> Self {
        let seen = trace.as_deref().map_or(0, turn_ends_in);
        Self { trace, seen }
    }

    fn ended(&mut self) -> bool {
        self.trace
            .as_deref()
            .is_some_and(|trace| turn_ends_in(trace) > self.seen)
    }
}

fn turn_ends_in(trace: &Path) -> usize {
    std::fs::read_to_string(trace).map_or(0, |text| text.matches(TURN_END_MARK).count())
}

fn trace_path() -> Option<std::path::PathBuf> {
    if let Some(path) = std::env::var_os(TRACE_VARIABLE) {
        return Some(path.into());
    }
    let wanted = format!("{TRACE_VARIABLE}=");
    std::fs::read_dir("/proc")
        .ok()?
        .flatten()
        .find_map(|entry| {
            let environ = std::fs::read(entry.path().join("environ")).ok()?;
            environ
                .split(|byte| *byte == 0)
                .filter_map(|pair| std::str::from_utf8(pair).ok())
                .find_map(|pair| pair.strip_prefix(&wanted).map(std::path::PathBuf::from))
        })
}

fn has_all(line: &str, wanted: &[&str]) -> bool {
    let words = plain_words(line);
    wanted
        .iter()
        .all(|wanted| words.iter().any(|word| word == wanted))
}

fn slow(line: &str) -> bool {
    has_all(line, &SLOW_WORDS)
}

fn unfinished(line: &str) -> bool {
    let words = plain_words(line);
    let last = words.last().map(String::as_str).unwrap_or_default();
    let cut = last.len() < CUT_NAME.len() && CUT_NAME.starts_with(last);
    has_all(line, &UNFINISHED_WORDS) && (UNFINISHED_ENDS.contains(&last) || cut)
}

fn plain_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

fn spoken_reply(line: &str) -> &'static str {
    if unfinished(line) {
        return UNFINISHED;
    }
    let asked = plain_words(line);
    let has = |wanted: &str| asked.iter().any(|word| word == wanted);
    let roadmap = has("roadmap") || (has("road") && has("map"));
    if roadmap && !has("dock") {
        LONG_REPLY
    } else {
        SPOKEN_REPLY
    }
}

fn context_of(command: &str, prompt: &str) -> Option<String> {
    let input = serde_json::json!({"hook_event_name":"UserPromptSubmit","prompt":prompt});
    let output = feed(command, &input)?;
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    parsed["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .map(str::to_owned)
}

pub fn run() -> i32 {
    let mut task: Vec<String> = std::env::args().skip(1).collect();
    let mut hooks = Vec::new();
    let mut settings = String::new();
    if let Some(at) = task.iter().position(|argument| argument == "--settings")
        && at + 1 < task.len()
    {
        settings = task[at + 1].clone();
        hooks = hook_commands(&settings);
        task.drain(at..=at + 1);
    }
    println!("Stand-in {AGENT_NAME} took the task: {}", task.join(" "));
    if let Some(state) = first_report() {
        report(state);
    }
    let (send, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            if send.send(line).is_err() {
                return;
            }
        }
    });
    let mut turns = 0u32;
    while let Ok(line) = lines.recv() {
        match line {
            Ok(line) => {
                let line = line.trim_start_matches(ESCAPE).to_owned();
                let number = turns + 1;
                turns = number;
                report("working");
                if line.trim() == AGENT_MESSAGE {
                    let id = format!("agent-{number}");
                    hooks_for(&settings, &id, AGENT_MESSAGE, AGENT_REPLY, &SUBMIT);
                    if !agent_turn(&settings, &lines, &id) {
                        return 1;
                    }
                    report("idle");
                    continue;
                }
                if line.trim_start().starts_with("[spoken]") && slow(&line) {
                    turn(
                        &settings,
                        &format!("typed-{number}"),
                        "A typed question",
                        TYPED_REPLY,
                    );
                    let running = format!("spoken-{number}");
                    hooks_for(&settings, &running, &line, SLOW_REPLY, &SUBMIT);
                    let blocked = has_all(&line, &BLOCKED_WORDS);
                    let stops = !has_all(&line, &[ESCAPE_IGNORED_WORD]);
                    let mut turn_ends = (blocked
                        && has_all(&line, &[BLOCKED_AT_THE_NEXT_TURN_END_WORD]))
                    .then(TurnEnds::from_now);
                    if blocked && turn_ends.is_none() {
                        report("blocked");
                    }
                    let until = Instant::now() + SLOW_TURN;
                    let mut queued = Vec::new();
                    let mut interrupted = None;
                    let mut look = || {
                        if turn_ends.as_mut().is_some_and(TurnEnds::ended) {
                            report("blocked");
                            println!("Stand-in {AGENT_NAME} turned blocked at the next turn end");
                            turn_ends = None;
                        }
                        turn_ends.is_some().then_some(TRACE_LOOK)
                    };
                    loop {
                        match next_line(&lines, until, &mut look) {
                            Waited::Line(next) if stops && next.contains(ESCAPE) => {
                                println!("Stand-in {AGENT_NAME} was interrupted");
                                interrupted = Some(next.replace(ESCAPE, ""));
                                break;
                            }
                            Waited::Line(next) => {
                                let next = next.replace(ESCAPE, "");
                                hooks_for(&settings, &running, &next, QUEUED_REPLY, &SUBMIT);
                                println!("Stand-in {AGENT_NAME} queued: {next}");
                                queued.push(next);
                            }
                            Waited::Failed => return 1,
                            Waited::Deadline | Waited::Closed => break,
                        }
                    }
                    if let Some(whole) = interrupted {
                        let id = format!("whole-{number}");
                        turn(&settings, &id, &whole, spoken_reply(&whole));
                        println!("Stand-in {AGENT_NAME} heard: {whole}");
                        report("idle");
                        continue;
                    }
                    if blocked {
                        report("working");
                    }
                    let reply = if blocked { BLOCKED_REPLY } else { SLOW_REPLY };
                    hooks_for(&settings, &running, &line, reply, &ANSWER);
                    println!("Stand-in {AGENT_NAME} heard: {line}");
                    for (at, next) in queued.iter().enumerate() {
                        let id = format!("queued-{number}-{at}");
                        if next.trim() == AGENT_MESSAGE {
                            if !agent_turn(&settings, &lines, &id) {
                                return 1;
                            }
                            continue;
                        }
                        hooks_for(&settings, &id, next, QUEUED_REPLY, &ANSWER);
                        println!("Stand-in {AGENT_NAME} heard: {next}");
                    }
                    report("idle");
                    continue;
                }
                if line.trim_start().starts_with("[spoken]") {
                    turn(
                        &settings,
                        &format!("typed-{number}"),
                        "A typed question",
                        TYPED_REPLY,
                    );
                    turn(
                        &settings,
                        &format!("spoken-{number}"),
                        &line,
                        spoken_reply(&line),
                    );
                    println!("Stand-in {AGENT_NAME} heard: {line}");
                    report("idle");
                    continue;
                }
                for hook in &hooks {
                    match context_of(hook, &line) {
                        Some(context) => println!(
                            "Stand-in {AGENT_NAME} was given: {}",
                            context
                                .replace(" is docked on ", " is docked on\nStand-in line: ")
                                .replace(". ", ".\nStand-in line: ")
                        ),
                        None => println!("Stand-in {AGENT_NAME} was given no context"),
                    }
                }
                println!("Stand-in {AGENT_NAME} heard: {line}");
                report("idle");
            }
            Err(_) => return 1,
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reply_inputs_carry_the_fields_the_reply_hook_reads() {
        let [(first, submit), (second, display), (third, stop)] = reply_inputs("spoken-1", "Done.");
        assert_eq!(
            (first, second, third),
            ("UserPromptSubmit", "MessageDisplay", "Stop")
        );
        assert_eq!(submit["prompt_id"], "spoken-1");
        assert_eq!(display["prompt_id"], "spoken-1");
        assert_eq!(display["index"], 0);
        assert_eq!(display["final"], true);
        assert_eq!(display["delta"], "Done.");
        assert_eq!(stop["last_assistant_message"], "Done.");
    }

    #[test]
    fn only_a_rename_of_the_fleet_cut_before_its_name_gets_the_unfinished_marker() {
        for heard in [
            "Rename this fleet to",
            "Rename this fleet to Har",
            "rename this fleet",
        ] {
            assert_eq!(
                spoken_reply(&format!("[spoken] {heard}")),
                UNFINISHED,
                "{heard}"
            );
        }
        for heard in [
            crate::audio::speech::RENAME_THE_FLEET.words,
            crate::audio::speech::RENAME_TO_HARBOR.words,
            "Rename this fleet to Harbour.",
            "Rename this fleet to harbor",
        ] {
            assert_ne!(
                spoken_reply(&format!("[spoken] {heard}")),
                UNFINISHED,
                "{heard}"
            );
        }
    }

    #[test]
    fn a_short_poll_waits_until_the_deadline_and_a_closed_input_ends_the_wait() {
        let (send, lines) = mpsc::channel::<std::io::Result<String>>();
        let started = Instant::now();
        let mut looks = 0;
        let mut look = || {
            looks += 1;
            Some(Duration::from_millis(10))
        };
        let waited = next_line(&lines, started + Duration::from_millis(120), &mut look);
        assert_eq!(waited, Waited::Deadline);
        assert!(
            started.elapsed() >= Duration::from_millis(120),
            "{:?}",
            started.elapsed()
        );
        assert!(looks > 5, "{looks}");
        send.send(Ok("[spoken] the rest".into())).unwrap();
        let waited = next_line(&lines, Instant::now() + Duration::from_secs(5), &mut || {
            Some(Duration::from_millis(10))
        });
        assert_eq!(waited, Waited::Line("[spoken] the rest".into()));
        drop(send);
        let closing = Instant::now();
        let waited = next_line(&lines, closing + Duration::from_secs(5), &mut || {
            Some(Duration::from_millis(10))
        });
        assert_eq!(waited, Waited::Closed);
        assert!(closing.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_turn_end_counts_only_when_the_trace_gains_one_after_the_turn_started() {
        let folder = crate::scratch::Scratch::new("turn-ends").unwrap();
        let trace = folder.path().join("voice-trace.jsonl");
        let line = |event: &str| format!("{{\"event\":\"{event}\",\"atMs\":1}}\n");
        std::fs::write(&trace, line("utterance-ended") + &line("sent")).unwrap();
        let mut ends = TurnEnds::after(Some(trace.clone()));
        assert!(!ends.ended());
        std::fs::write(
            &trace,
            line("utterance-ended") + &line("sent") + &line("listening"),
        )
        .unwrap();
        assert!(!ends.ended());
        let mut more = std::fs::read_to_string(&trace).unwrap();
        more.push_str(&line("utterance-ended"));
        std::fs::write(&trace, more).unwrap();
        assert!(ends.ended());
        assert!(!TurnEnds::after(None).ended());
    }

    #[test]
    fn only_a_stop_request_heard_with_the_crew_question_and_a_failure_blocks_at_the_next_turn_end()
    {
        let late = "[spoken] Stop the program in the second terminal. What is the build crew working on? Why did the last test fail?";
        assert!(
            slow(late)
                && has_all(late, &BLOCKED_WORDS)
                && has_all(late, &[BLOCKED_AT_THE_NEXT_TURN_END_WORD])
        );
        let now =
            "[spoken] Stop the program in the second terminal. What is the build crew working on?";
        assert!(!has_all(now, &[BLOCKED_AT_THE_NEXT_TURN_END_WORD]));
    }

    #[test]
    fn only_a_stop_request_heard_with_the_crew_question_blocks() {
        let both =
            "[spoken] Stop the program in the second terminal. What is the build crew working on?";
        assert!(slow(both) && has_all(both, &BLOCKED_WORDS));
        for alone in [
            "[spoken] Stop the program in the second terminal.",
            "[spoken] What is the build crew working on?",
        ] {
            assert!(!(slow(alone) && has_all(alone, &BLOCKED_WORDS)), "{alone}");
        }
    }

    #[test]
    fn a_request_heard_with_the_roadmap_and_no_dock_gets_the_long_reply() {
        let asked = format!("[spoken] {}", crate::audio::speech::OPEN_THE_ROADMAP.words);
        assert_eq!(spoken_reply(&asked), LONG_REPLY);
        for heard in ["Oh, and the roadmap.", "open the road map"] {
            assert_eq!(
                spoken_reply(&format!("[spoken] {heard}")),
                LONG_REPLY,
                "{heard}"
            );
        }
        let both = format!("[spoken] {}", crate::audio::speech::OPEN_THEN_DOCK.words);
        assert_eq!(spoken_reply(&both), SPOKEN_REPLY);
        assert_eq!(spoken_reply("[spoken] Dock on this fleet."), SPOKEN_REPLY);
    }

    #[test]
    fn commands_are_read_for_each_hook_event() {
        let settings = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"reply"}]}],"UserPromptSubmit":[{"hooks":[{"type":"command","command":"focus"}]}]}}"#;
        assert_eq!(commands_for(settings, "Stop"), vec!["reply"]);
        assert_eq!(hook_commands(settings), vec!["focus"]);
        assert!(commands_for(settings, "MessageDisplay").is_empty());
    }
}

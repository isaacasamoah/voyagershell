use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

const AGENT_NAME: &str = "claude";
const CODEX_NAME: &str = "codex";
pub const REPORTS: &str = "STAND_IN_REPORTS";
pub const REPLY_MARKER: &str = "[vy]";
pub const SPOKEN_REPLY: &str = "Docked on this fleet.\n\nThe Fleet was already open.";
pub const TYPED_REPLY: &str = "Typed reply must stay silent.";
pub const LATER_RESULT: &str = "The core is running again.";
pub const SLOW_REPLY: &str = "The build crew is running the tests.";
pub const QUEUED_REPLY: &str = "And the rest is done.";
pub const BLOCKED_REPLY: &str = "The second program is stopped.";
pub const CHAT_MARKER: &str = "[chat]";
pub const CHAT_REPLY: &str = "Chat reply from the stand-in.";
pub const CHAT_PARTS: [&str; 2] = ["The first part of a held answer, ", "and the second part."];
pub const CHAT_FAILURE: &str =
    "stand-in failure, the model was overloaded and stopped before it could answer this message";
pub const CHAT_FOLDED_REPLY: &str = "Both of your messages, answered in one reply.";
pub const TYPED_LINE: &str = "Typed:";
const CHAT_HOLD_WORD: &str = "hold";
const CHAT_FOLD_WORD: &str = "fold";
const CHAT_LONG_WORD: &str = "long";
const CHAT_FAIL_WORD: &str = "fail";
pub const CHAT_LONG_LINES: usize = 30;
const SLOW_WORDS: [&str; 2] = ["crew", "working"];
const BLOCKED_WORDS: [&str; 2] = ["stop", "program"];
const ESCAPE_IGNORED_WORD: &str = "tests";
const BLOCKED_AT_THE_NEXT_TURN_END_WORD: &str = "fail";
const LONG_TURN_WORD: &str = "captain";
const LATER_RESULT_WORD: &str = "restart";
const JOINED: &str = "[joined]";
const TRACE_VARIABLE: &str = "VOYAGER_VOICE_TRACE";
const TURN_END_MARK: &str = "\"event\":\"utterance-ended\"";
const TRACE_LOOK: Duration = Duration::from_millis(10);
const ESCAPE: char = '\x1b';
pub const SLOW_TURN: Duration = Duration::from_secs(16);
const CHAT_HOLD: Duration = Duration::from_secs(8);
const ESCAPE_LOOK: Duration = Duration::from_millis(50);
static ESCAPED: AtomicBool = AtomicBool::new(false);
const LONG_TURN: Duration = Duration::from_secs(60);
pub const LONG_REPLY: &str = "Here's where things stand.\n\nThe canvas change is merged, and the build passed on the second try. The voice work is split into three pieces, and the first one is in review, the second is being tested right now, and the third is waiting for a build slot that should free up soon. The run changed 1,200 lines in 4 minutes, about 50% faster than yesterday, and memory peaked at 6.5 gigabytes. Two tests were slow on the last run but they passed in the end so I left them alone and nothing about them needs you to do anything at all today.\n\nWant me to walk through any of it?";

pub fn invoked_as_agent() -> bool {
    std::env::args_os()
        .next()
        .and_then(|name| Path::new(&name).file_name().map(|name| name == AGENT_NAME))
        .unwrap_or(false)
}

pub fn invoked_as_codex() -> bool {
    std::env::args_os()
        .next()
        .and_then(|name| Path::new(&name).file_name().map(|name| name == CODEX_NAME))
        .unwrap_or(false)
}

pub fn codex() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    started(CODEX_NAME, &args)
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

pub fn chat_long_reply() -> String {
    (1..=CHAT_LONG_LINES)
        .map(|line| format!("{line}. The ocean is quiet at line {line}."))
        .collect::<Vec<_>>()
        .join("\n")
}

fn run_hooks(settings: &str, event: &str, prompt_id: &str, input: &serde_json::Value) {
    for command in commands_for(settings, event) {
        let status = feed(&command, input).map_or_else(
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

fn pasted(prompt: &str) -> String {
    format!("\n\n<pasted_content id=\"5db2\">\n{prompt}\n</pasted_content id=\"5db2\">\n")
}

fn chat_submit(settings: &str, prompt_id: &str, prompt: &str) {
    run_hooks(
        settings,
        "UserPromptSubmit",
        prompt_id,
        &serde_json::json!({"hook_event_name":"UserPromptSubmit","prompt_id":prompt_id,"prompt":pasted(prompt)}),
    );
}

fn chat_parts(settings: &str, prompt_id: &str, prompt: &str, parts: &[&str], submit: bool) {
    if submit {
        chat_submit(settings, prompt_id, prompt);
    }
    for (index, part) in parts.iter().enumerate() {
        let delta = if index == 0 {
            format!("{REPLY_MARKER} {part}")
        } else {
            (*part).to_owned()
        };
        run_hooks(
            settings,
            "MessageDisplay",
            prompt_id,
            &serde_json::json!({"hook_event_name":"MessageDisplay","prompt_id":prompt_id,"message_id":format!("message-{prompt_id}"),"index":index,"final":index + 1 == parts.len(),"delta":delta}),
        );
    }
}

fn chat_stop(settings: &str, prompt_id: &str, words: &str) {
    run_hooks(
        settings,
        "Stop",
        prompt_id,
        &serde_json::json!({"hook_event_name":"Stop","prompt_id":prompt_id,"last_assistant_message":format!("{REPLY_MARKER} {words}")}),
    );
}

fn held_line(lines: &mpsc::Receiver<std::io::Result<String>>, until: Instant) -> Option<Waited> {
    loop {
        if ESCAPED.swap(false, Ordering::SeqCst) {
            return None;
        }
        let Some(left) = until.checked_duration_since(Instant::now()) else {
            return Some(Waited::Deadline);
        };
        match lines.recv_timeout(left.min(ESCAPE_LOOK)) {
            Ok(Ok(line)) => return Some(Waited::Line(line)),
            Ok(Err(_)) => return Some(Waited::Failed),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Some(Waited::Closed),
        }
    }
}

struct Queued {
    line: String,
    submitted: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChatAnswer {
    Fail,
    Long,
    Plain,
    Held { folds: bool },
}

pub fn chat_answer(line: &str) -> ChatAnswer {
    let asked = plain_words(line);
    let has = |wanted: &str| asked.iter().any(|word| word == wanted);
    if has(CHAT_FAIL_WORD) {
        ChatAnswer::Fail
    } else if has(CHAT_LONG_WORD) {
        ChatAnswer::Long
    } else if has(CHAT_HOLD_WORD) {
        ChatAnswer::Held {
            folds: has(CHAT_FOLD_WORD),
        }
    } else {
        ChatAnswer::Plain
    }
}

fn chat_turn(
    settings: &str,
    number: u32,
    line: &str,
    submit: bool,
    lines: &mpsc::Receiver<std::io::Result<String>>,
) -> Option<Queued> {
    let id = format!("chat-{number}");
    let answer = chat_answer(line);
    if answer == ChatAnswer::Fail {
        if submit {
            chat_submit(settings, &id, line);
        }
        run_hooks(
            settings,
            "StopFailure",
            &id,
            &serde_json::json!({"hook_event_name":"StopFailure","prompt_id":id,"error":CHAT_FAILURE}),
        );
        println!("Stand-in {AGENT_NAME} heard: {line}");
        return None;
    }
    if answer == ChatAnswer::Long {
        let whole = chat_long_reply();
        chat_parts(settings, &id, line, &[&whole], submit);
        chat_stop(settings, &id, &whole);
        println!("Stand-in {AGENT_NAME} heard: {line}");
        return None;
    }
    if answer == ChatAnswer::Plain {
        chat_parts(settings, &id, line, &[CHAT_REPLY], submit);
        chat_stop(settings, &id, CHAT_REPLY);
        println!("Stand-in {AGENT_NAME} heard: {line}");
        return None;
    }
    ESCAPED.store(false, Ordering::SeqCst);
    chat_parts(settings, &id, line, &CHAT_PARTS, submit);
    println!("Stand-in {AGENT_NAME} streamed: {line}");
    let whole = CHAT_PARTS.concat();
    let Some(waited) = held_line(lines, Instant::now() + CHAT_HOLD) else {
        println!("Stand-in {AGENT_NAME} was interrupted");
        return None;
    };
    match waited {
        Waited::Line(next) if next.contains(ESCAPE) => {
            println!("Stand-in {AGENT_NAME} was interrupted");
            None
        }
        Waited::Line(next) if next.trim_start().starts_with(CHAT_MARKER) => {
            chat_submit(settings, &id, &next);
            println!("Stand-in {AGENT_NAME} heard mid-turn: {next}");
            if answer == (ChatAnswer::Held { folds: true }) {
                chat_stop(settings, &id, CHAT_FOLDED_REPLY);
                println!("Stand-in {AGENT_NAME} heard: {line}");
                return None;
            }
            chat_stop(settings, &id, &whole);
            println!("Stand-in {AGENT_NAME} heard: {line}");
            Some(Queued {
                line: next,
                submitted: true,
            })
        }
        Waited::Line(next) => {
            chat_stop(settings, &id, &whole);
            println!("Stand-in {AGENT_NAME} heard: {line}");
            Some(Queued {
                line: next,
                submitted: false,
            })
        }
        Waited::Deadline | Waited::Closed | Waited::Failed => {
            chat_stop(settings, &id, &whole);
            println!("Stand-in {AGENT_NAME} heard: {line}");
            None
        }
    }
}

fn hooks_for(settings: &str, prompt_id: &str, prompt: &str, words: &str, events: &[&str]) {
    let text = format!("{REPLY_MARKER} {words}");
    for (event, mut input) in reply_inputs(prompt_id, &text) {
        if !events.contains(&event) {
            continue;
        }
        if event == "UserPromptSubmit" {
            input["prompt"] = serde_json::json!(pasted(prompt));
        }
        run_hooks(settings, event, prompt_id, &input);
    }
}

const SUBMIT: [&str; 1] = ["UserPromptSubmit"];
const ANSWER: [&str; 2] = ["MessageDisplay", "Stop"];

fn turn(settings: &str, prompt_id: &str, prompt: &str, words: &str) {
    hooks_for(settings, prompt_id, prompt, words, &SUBMIT);
    hooks_for(settings, prompt_id, prompt, words, &ANSWER);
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

fn turn_length(line: &str) -> Duration {
    match has_all(line, &[LONG_TURN_WORD]) {
        true => LONG_TURN,
        false => SLOW_TURN,
    }
}

fn joined(line: &str, reply: &str) -> String {
    match line.contains(JOINED) {
        true => format!("[aloud] {JOINED} {reply}"),
        false => reply.to_owned(),
    }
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

const END_OF_INPUT: u8 = 0x04;

struct Cooked(Option<String>);

impl Cooked {
    fn save() -> Self {
        let saved = Command::new("stty")
            .arg("-g")
            .stdin(Stdio::inherit())
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
        Self(saved)
    }
}

impl Drop for Cooked {
    fn drop(&mut self) {
        if let Some(saved) = &self.0 {
            let _ = Command::new("stty")
                .arg(saved)
                .stdin(Stdio::inherit())
                .status();
        }
    }
}

const VALUE_FLAGS: [&str; 9] = [
    "--session-id",
    "--resume",
    "-n",
    "--append-system-prompt",
    "--add-dir",
    "--disallowedTools",
    "--model",
    "--effort",
    "--settings",
];

fn flag_value<'a>(task: &'a [String], flags: &[&str]) -> Option<&'a str> {
    task.windows(2)
        .find(|pair| flags.contains(&pair[0].as_str()))
        .map(|pair| pair[1].as_str())
}

fn positional_prompt(task: &[String]) -> Option<String> {
    let mut words = task.iter();
    while let Some(word) = words.next() {
        if word == "--" {
            return words.next().cloned();
        }
        if VALUE_FLAGS.contains(&word.as_str()) {
            words.next();
        } else if !word.starts_with('-') {
            return Some(word.clone());
        }
    }
    None
}

fn transcript_path(config: &Path, cwd: &Path, session: &str) -> PathBuf {
    let folder = cwd.to_string_lossy().replace('/', "-");
    config
        .join("projects")
        .join(folder)
        .join(format!("{session}.jsonl"))
}

fn config_folder() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".claude")))
}

fn record(transcript: Option<&Path>, role: &str, text: &str) {
    let Some(path) = transcript else {
        return;
    };
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let line = serde_json::json!({"type": role, "message": {"role": role, "content": text}});
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{line}");
    }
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
    let transcript = flag_value(&task, &["--session-id", "--resume"]).and_then(|session| {
        let cwd = std::env::current_dir().ok()?;
        Some(transcript_path(&config_folder()?, &cwd, session))
    });
    if let Some(state) = first_report() {
        report(state);
    }
    let _cooked = Cooked::save();
    let _ = Command::new("stty")
        .args(["-icanon", "min", "1", "time", "0"])
        .stdin(Stdio::inherit())
        .status();
    if let Some(prompt) = positional_prompt(&task) {
        record(transcript.as_deref(), "user", &prompt);
        turn(&settings, "app-1", &prompt, "ready");
        record(
            transcript.as_deref(),
            "assistant",
            &format!("{REPLY_MARKER} ready"),
        );
        println!("Stand-in {AGENT_NAME} heard: {prompt}");
        report("idle");
    }
    let (send, lines) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = Vec::new();
        for byte in std::io::stdin().lock().bytes() {
            match byte {
                Ok(b'\n') => {
                    let text = String::from_utf8_lossy(&line).into_owned();
                    line.clear();
                    if send.send(Ok(text)).is_err() {
                        return;
                    }
                }
                Ok(END_OF_INPUT) if line.is_empty() => return,
                Ok(END_OF_INPUT) => {
                    let text = String::from_utf8_lossy(&line).into_owned();
                    line.clear();
                    if send.send(Ok(text)).is_err() {
                        return;
                    }
                }
                Ok(byte) => {
                    if byte == 0x1b {
                        ESCAPED.store(true, Ordering::SeqCst);
                    }
                    line.push(byte);
                }
                Err(error) => {
                    let _ = send.send(Err(error));
                    return;
                }
            }
        }
    });
    let mut turns = 0u32;
    let mut queued_line: Option<Queued> = None;
    loop {
        let (line, submitted) = match queued_line.take() {
            Some(queued) => (Ok(queued.line), queued.submitted),
            None => match lines.recv() {
                Ok(line) => (line, false),
                Err(_) => break,
            },
        };
        match line {
            Ok(line) => {
                let line = line.trim_start_matches(ESCAPE).to_owned();
                record(transcript.as_deref(), "user", &line);
                let number = turns + 1;
                turns = number;
                report("working");
                if line.trim_start().starts_with(CHAT_MARKER) {
                    queued_line = chat_turn(&settings, number, &line, !submitted, &lines);
                    report("idle");
                    continue;
                }
                if let Some(words) = line.trim_start().strip_prefix(TYPED_LINE) {
                    turn(&settings, &format!("typed-{number}"), &line, words.trim());
                    println!("Stand-in {AGENT_NAME} heard: {line}");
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
                    let until = Instant::now() + turn_length(&line);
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
                    if let Some(next) = interrupted {
                        let id = format!("after-escape-{number}");
                        turn(&settings, &id, &next, &joined(&next, spoken_reply(&next)));
                        println!("Stand-in {AGENT_NAME} heard: {next}");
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
                        &joined(&line, spoken_reply(&line)),
                    );
                    if has_all(&line, &[LATER_RESULT_WORD]) {
                        turn(
                            &settings,
                            &format!("later-{number}"),
                            "An agent's report",
                            &format!("[aloud] {LATER_RESULT}"),
                        );
                    }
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
    fn a_held_chat_turn_ends_inside_the_verifiers_wait_for_its_answer() {
        let first_look = crate::native::CHAT_FOLLOW_LOOK.within();
        assert!(
            CHAT_HOLD + first_look < crate::system::PATIENCE,
            "{CHAT_HOLD:?} + {first_look:?} is not under {:?}",
            crate::system::PATIENCE
        );
    }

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
    fn only_a_slow_request_heard_with_the_captain_question_works_long_enough_for_a_long_rest() {
        let long = "[spoken] What is the build crew working on? In three short sentences, tell me what this fleet has in it. How many terminals are open in this fleet? Tell me what this fleet has in it. Can you explain what a portal is? What did Voyager do while I was away? Who is the captain of this fleet? Do I have any cards waiting for me? Summarize this fleet in one sentence.";
        assert!(slow(long));
        assert_eq!(turn_length(long), LONG_TURN);
        for other in [
            "[spoken] What is the build crew working on?",
            "[spoken] Stop the program in the second terminal. What is the build crew working on?",
            "[spoken] Stop the program in the second terminal. What is the build crew working on? Why did the last test fail?",
            "[spoken] What is the build crew working on? Ask the build crew to run the tests.",
        ] {
            assert!(slow(other), "{other}");
            assert_eq!(turn_length(other), SLOW_TURN, "{other}");
        }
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
    fn the_prompt_is_the_one_word_that_is_neither_a_flag_nor_a_flags_value() {
        let words = |list: &[&str]| {
            list.iter()
                .map(|word| (*word).to_owned())
                .collect::<Vec<_>>()
        };
        let task = words(&[
            "--session-id",
            "s-1",
            "-n",
            "voyager",
            "--append-system-prompt",
            "rules",
            "--add-dir=/scratch/folder",
            "--disallowedTools",
            "TaskCreate",
            "--",
            "[app] take over",
        ]);
        assert_eq!(positional_prompt(&task).as_deref(), Some("[app] take over"));
        assert_eq!(
            flag_value(&task, &["--resume", "--session-id"]),
            Some("s-1")
        );
        let plain = words(&["--resume", "s-1", "-n", "voyager", "--disallowedTools", "x"]);
        assert_eq!(positional_prompt(&plain), None);
    }

    #[test]
    fn a_transcript_is_written_under_the_given_folder_in_the_folder_named_for_the_working_folder() {
        let folder = crate::scratch::Scratch::new("stand-in-transcript").unwrap();
        let path = transcript_path(folder.path(), Path::new("/voyager/home/project"), "s-1");
        assert_eq!(
            path,
            folder
                .path()
                .join("projects/-voyager-home-project/s-1.jsonl")
        );
        record(Some(&path), "user", "[app] take over");
        record(Some(&path), "assistant", "[vy] ready");
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.contains("[app] take over") && text.contains("[vy] ready"));
        record(None, "user", "nowhere");
    }

    #[test]
    fn commands_are_read_for_each_hook_event() {
        let settings = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"reply"}]}],"UserPromptSubmit":[{"hooks":[{"type":"command","command":"focus"}]}]}}"#;
        assert_eq!(commands_for(settings, "Stop"), vec!["reply"]);
        assert_eq!(hook_commands(settings), vec!["focus"]);
        assert!(commands_for(settings, "MessageDisplay").is_empty());
    }
}

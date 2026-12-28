use super::*;
use crate::voyager::agent::codex_standin::{Turns, read_frame, write_frame};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::sync::mpsc::{self, Sender};
use voyager_principles::serves;

fn delta(turn: &str, item: &str, text: &str) -> Event {
    Event::AgentDelta {
        turn: turn.into(),
        item: item.into(),
        text: text.into(),
    }
}

#[test]
fn deltas_become_numbered_chunks_and_the_turn_end_carries_the_last_message() {
    let mut replies = Replies::default();
    let mut out = Vec::new();
    for event in [
        delta("t", "m", "[vy] Do"),
        delta("t", "m", "ne."),
        Event::AgentMessage {
            turn: "t".into(),
            item: "m".into(),
            text: "[vy] Done.".into(),
        },
        Event::TurnCompleted {
            turn: "t".into(),
            failure: None,
        },
    ] {
        out.extend(replies.of(&event));
    }
    assert_eq!(
        out,
        vec![
            ReplyEvent::Text {
                turn: "t".into(),
                message: "m".into(),
                index: 0,
                last: false,
                text: "[vy] Do".into()
            },
            ReplyEvent::Text {
                turn: "t".into(),
                message: "m".into(),
                index: 1,
                last: false,
                text: "ne.".into()
            },
            ReplyEvent::Text {
                turn: "t".into(),
                message: "m".into(),
                index: 2,
                last: true,
                text: String::new()
            },
            ReplyEvent::TurnEnd {
                turn: "t".into(),
                text: "[vy] Done.".into()
            },
        ]
    );
}

#[test]
fn a_message_completed_with_no_deltas_keeps_its_words() {
    let mut replies = Replies::default();
    let out = replies.of(&Event::AgentMessage {
        turn: "t".into(),
        item: "m".into(),
        text: "[vy] Done.".into(),
    });
    assert_eq!(
        out,
        vec![ReplyEvent::Text {
            turn: "t".into(),
            message: "m".into(),
            index: 0,
            last: true,
            text: "[vy] Done.".into()
        }]
    );
}

#[test]
fn a_failed_turn_closes_with_its_error() {
    let mut replies = Replies::default();
    assert_eq!(
        replies.of(&Event::TurnCompleted {
            turn: "t".into(),
            failure: Some("quota".into())
        }),
        vec![ReplyEvent::TurnFailed {
            turn: Some("t".into()),
            error: "quota".into()
        }]
    );
}

fn feed(events: Vec<Event>) -> Receiver<Event> {
    let (sender, receiver) = std::sync::mpsc::channel();
    for event in events {
        sender.send(event).unwrap();
    }
    receiver
}

fn user(turn: &str, client: Option<&str>) -> Event {
    Event::UserMessage {
        turn: turn.into(),
        client: client.map(str::to_owned),
        text: "words".into(),
    }
}

fn ended(turn: &str) -> Event {
    Event::TurnCompleted {
        turn: turn.into(),
        failure: None,
    }
}

#[test]
fn a_send_counts_as_delivered_only_when_its_own_client_id_comes_back() {
    let wait = Duration::from_millis(200);
    let echoed = feed(vec![user("t", Some("other")), user("t", Some("mine"))]);
    assert_eq!(
        settle(&echoed, "mine", "t", wait, false),
        Sent::Delivered { turn: "t".into() }
    );
    let dropped = feed(vec![user("t", Some("other")), ended("t")]);
    assert_eq!(settle(&dropped, "mine", "t", wait, false), Sent::Dropped);
    let gone = feed(vec![Event::Closed]);
    assert!(matches!(
        settle(&gone, "mine", "t", wait, false),
        Sent::Uncertain(_)
    ));
    let silent = feed(Vec::new());
    assert!(matches!(
        settle(&silent, "mine", "t", wait, false),
        Sent::Uncertain(_)
    ));
}

#[test]
fn a_first_turn_waits_for_its_end_after_the_echo() {
    let wait = Duration::from_millis(200);
    let whole = feed(vec![user("t", Some("mine")), ended("t")]);
    assert_eq!(
        settle(&whole, "mine", "t", wait, true),
        Sent::Delivered { turn: "t".into() }
    );
    let unfinished = feed(vec![user("t", Some("mine"))]);
    assert!(matches!(
        settle(&unfinished, "mine", "t", wait, true),
        Sent::Uncertain(_)
    ));
}

fn holding_an_approval(listener: UnixListener, seen: Sender<String>) {
    let (mut stream, _) = listener.accept().unwrap();
    let mut request = BufReader::new(stream.try_clone().unwrap());
    loop {
        let mut line = String::new();
        if request.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
    }
    stream
        .write_all(b"HTTP/1.1 101 Switching Protocols\r\n\r\n")
        .unwrap();
    while let Some(message) = read_frame(&mut stream) {
        let Some(method) = message["method"].as_str() else {
            continue;
        };
        let _ = seen.send(method.to_owned());
        let Some(id) = message.get("id").cloned() else {
            continue;
        };
        let result = match method {
            "turn/start" | "turn/steer" => json!({"turn":{"id":"t"}}),
            _ => json!({}),
        };
        write_frame(&mut stream, &json!({"id":id,"result":result}));
        if method == "thread/resume" {
            write_frame(
                &mut stream,
                &json!({"id":0,"method":"item/commandExecution/requestApproval","params":{"threadId":"th"}}),
            );
        }
    }
}

#[test]
fn a_send_while_the_server_holds_an_approval_is_refused_and_never_reaches_the_server() {
    let folder = std::env::temp_dir().join(format!("codex-run-approval-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let socket = folder.join("server.sock");
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    let (seen, methods) = mpsc::channel();
    std::thread::spawn(move || holding_an_approval(listener, seen));
    let voyager = CodexVoyager::resume(&socket, "th", Arc::new(String::new)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !voyager.link.approval_pending() {
        assert!(
            Instant::now() < deadline,
            "the approval request never arrived"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        voyager.send("open it", Duration::from_millis(200), false),
        Sent::NeedsYou
    );
    voyager.dock("after the refusal");
    assert_eq!(settled(&voyager, "after the refusal"), Docked::Added);
    let methods: Vec<String> = methods.try_iter().collect();
    let _ = std::fs::remove_dir_all(&folder);
    assert!(methods.iter().any(|method| method == "thread/inject_items"));
    assert!(
        methods
            .iter()
            .all(|method| method != "turn/start" && method != "turn/steer"),
        "the refused send reached the server: {methods:?}"
    );
}

fn carried(call: &crate::voyager::agent::codex_standin::Call) -> Vec<(String, String)> {
    call.params["additionalContext"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(key, entry)| {
            assert_eq!(entry["kind"], "application");
            (key.clone(), entry["value"].as_str().unwrap().to_owned())
        })
        .collect()
}

#[test]
fn the_message_that_sets_off_a_compaction_is_still_read_with_the_persons_text() {
    let (server, voyager) =
        Turns::begin_with("compaction", Arc::new(|| String::from("You are Ada.")));
    let wait = Duration::from_secs(5);
    voyager.send("one", wait, false);
    server.complete();
    server.compact_next();
    voyager.send("two", wait, false);
    assert!(server.model_reads().contains("You are Ada."));
}

#[test]
fn every_message_carries_the_instructions_as_they_read_when_it_was_sent() {
    let text = Arc::new(Mutex::new(String::from("You are Ada.")));
    let reading = Arc::clone(&text);
    let (mut server, voyager) = Turns::begin_with(
        "instructions",
        Arc::new(move || reading.lock().unwrap().clone()),
    );
    let wait = Duration::from_secs(5);
    voyager.send("one", wait, false);
    voyager.say("two");
    *text.lock().unwrap() = "é".repeat(CONTEXT_VALUE_LIMIT * 6);
    voyager.say("three");
    let calls: Vec<_> = server
        .calls()
        .into_iter()
        .filter(|call| call.params.get("input").is_some())
        .collect();
    let first = carried(&calls[0]);
    let second = carried(&calls[1]);
    assert_eq!(first[0].1, "You are Ada.");
    assert_eq!(second[0].1, "You are Ada.");
    assert_ne!(first[0].0, second[0].0, "a kept key is dropped as a repeat");
    let long = carried(&calls[2]);
    assert!(long.len() > 9);
    assert!(
        long.iter()
            .all(|(_, piece)| piece.len() <= CONTEXT_VALUE_LIMIT)
    );
    let joined: String = long.iter().map(|(_, piece)| piece.as_str()).collect();
    assert_eq!(joined, *text.lock().unwrap());
}

#[derive(Clone, Copy)]
enum Inject {
    Silent,
    RefuseFirst,
}

fn docking_server(listener: UnixListener, seen: Sender<Value>, inject: Inject) {
    let (mut stream, _) = listener.accept().unwrap();
    let mut request = BufReader::new(stream.try_clone().unwrap());
    loop {
        let mut line = String::new();
        if request.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
    }
    stream
        .write_all(b"HTTP/1.1 101 Switching Protocols\r\n\r\n")
        .unwrap();
    let mut injects = 0;
    while let Some(message) = read_frame(&mut stream) {
        let _ = seen.send(message.clone());
        let Some(id) = message.get("id").cloned() else {
            continue;
        };
        let answer = match (message["method"].as_str(), inject) {
            (Some("thread/inject_items"), Inject::Silent) => continue,
            (Some("thread/inject_items"), Inject::RefuseFirst) => {
                injects += 1;
                if injects == 1 {
                    json!({"id":id,"error":{"code":-32600,"message":"not now"}})
                } else {
                    json!({"id":id,"result":{}})
                }
            }
            _ => json!({"id":id,"result":{}}),
        };
        write_frame(&mut stream, &answer);
    }
}

fn docking_voyager(name: &str, inject: Inject) -> (CodexVoyager, mpsc::Receiver<Value>) {
    let folder = std::env::temp_dir().join(format!("codex-run-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let socket = folder.join("server.sock");
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    let (seen, messages) = mpsc::channel();
    std::thread::spawn(move || docking_server(listener, seen, inject));
    let voyager = CodexVoyager::resume(&socket, "th", Arc::new(String::new)).unwrap();
    let _ = std::fs::remove_dir_all(&folder);
    (voyager, messages)
}

impl CodexVoyager {
    fn docked(&self) -> Option<(String, Docked)> {
        locked(&self.dock).settled.clone()
    }
}

fn settled(voyager: &CodexVoyager, note: &str) -> Docked {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some((settled, docked)) = voyager.docked()
            && settled == note
        {
            return docked;
        }
        assert!(
            Instant::now() < deadline,
            "the dock note {note} never settled"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn injected(messages: &mpsc::Receiver<Value>) -> Vec<String> {
    messages
        .try_iter()
        .filter(|message| message["method"] == "thread/inject_items")
        .map(|message| {
            message
                .pointer("/params/items/0/content/0/text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        })
        .collect()
}

#[test]
fn a_silent_server_holds_no_owner_step_while_the_dock_note_waits() {
    let (voyager, _messages) = docking_voyager("silent-step", Inject::Silent);
    let started = Instant::now();
    voyager.dock("docked on Home");
    voyager.dock("docked on Home");
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "two owner steps took {:?}",
        started.elapsed()
    );
}

#[test]
fn an_unanswered_dock_note_stays_uncertain_and_is_never_sent_again() {
    let (mut voyager, messages) = docking_voyager("silent-note", Inject::Silent);
    voyager.dock_wait = Duration::from_millis(200);
    voyager.dock("docked on Home");
    assert!(matches!(
        settled(&voyager, "docked on Home"),
        Docked::Uncertain(_)
    ));
    for _ in 0..3 {
        voyager.dock("docked on Home");
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(injected(&messages), ["docked on Home"]);
}

#[test]
fn a_refused_dock_note_is_retried_only_by_the_next_dock_change() {
    let (voyager, messages) = docking_voyager("refused-note", Inject::RefuseFirst);
    voyager.dock("docked on Home");
    assert_eq!(
        settled(&voyager, "docked on Home"),
        Docked::Refused("not now".into())
    );
    for _ in 0..3 {
        voyager.dock("docked on Home");
        std::thread::sleep(Duration::from_millis(50));
    }
    voyager.dock("docked on Work");
    assert_eq!(settled(&voyager, "docked on Work"), Docked::Added);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(injected(&messages), ["docked on Home", "docked on Work"]);
}

serves!(
    Principle::VoiceIsThePersons,
    a_message_completed_with_no_deltas_keeps_its_words
);

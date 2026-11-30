use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc::{self, Sender};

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
    assert_eq!(
        settle(&dropped, "mine", "t", wait, false),
        Sent::Refused("The request ended without reaching Codex".into())
    );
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

fn read_frame(stream: &mut UnixStream) -> Option<Value> {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).ok()?;
    let size = match head[1] & 0x7f {
        126 => {
            let mut size = [0u8; 2];
            stream.read_exact(&mut size).ok()?;
            usize::from(u16::from_be_bytes(size))
        }
        127 => {
            let mut size = [0u8; 8];
            stream.read_exact(&mut size).ok()?;
            usize::try_from(u64::from_be_bytes(size)).ok()?
        }
        size => usize::from(size),
    };
    let mut mask = [0u8; 4];
    stream.read_exact(&mut mask).ok()?;
    let mut payload = vec![0u8; size];
    stream.read_exact(&mut payload).ok()?;
    for (index, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask[index % 4];
    }
    serde_json::from_slice(&payload).ok()
}

fn write_frame(stream: &mut UnixStream, message: &Value) {
    let bytes = serde_json::to_vec(message).unwrap();
    let mut out = vec![0x81, 126];
    out.extend(u16::try_from(bytes.len()).unwrap().to_be_bytes());
    out.extend(bytes);
    stream.write_all(&out).unwrap();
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
    let mut voyager = CodexVoyager::resume(&socket, "th").unwrap();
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
    voyager.dock("after the refusal").unwrap();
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

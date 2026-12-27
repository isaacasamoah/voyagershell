use super::connection::Stream;
use super::*;
use crate::core_shapes::HelloResult;
use std::collections::VecDeque;

fn applied(activity: &Arc<Mutex<Activity>>) {
    let mut facts = activity.lock().unwrap();
    for event in facts.take() {
        facts.apply(event);
    }
}

#[test]
fn reported_activity_frames_credit_close_and_control_are_separate() {
    let activity = Arc::new(Mutex::new(Activity::default()));
    let (control, receive) = mpsc::sync_channel(4);
    {
        let mut facts = activity.lock().unwrap();
        facts.bind(["t1"]);
        facts.begin();
    }
    let mut payload = serde_json::to_vec(&json!({"jsonrpc":"2.0","method":"event","params":{"seq":1,"type":"status","terminal":"t1","data":{"status":{"state":"working"},"reported":true}}})).unwrap();
    payload.push(b'\n');
    let frame = Frame {
        channel: 7,
        kind: 0,
        payload,
    };
    let mut wire = Vec::new();
    frame.write_to(&mut wire).unwrap();
    let actual = Frame::read_from(&mut wire.as_slice()).unwrap();
    assert!(Core::activity_frame(&activity, &control, &actual));
    assert!(receive.try_recv().is_err());
    let credit = activity
        .lock()
        .unwrap()
        .install(json!({"seq":0,"channel":7,"terminals":[]}))
        .unwrap();
    Core::activity_flow(&activity, &control, credit);
    let returned = receive.try_recv().unwrap();
    assert_eq!((returned.channel, returned.kind), (7, 1));
    assert_eq!(
        returned.payload,
        (actual.payload.len() as u32).to_le_bytes()
    );
    assert_eq!(
        activity.lock().unwrap().get("t1").state,
        voyager_contract::activity::ActivityState::Unknown
    );
    applied(&activity);
    assert_eq!(
        activity.lock().unwrap().get("t1").state,
        voyager_contract::activity::ActivityState::Working
    );
    assert!(!Core::activity_frame(
        &activity,
        &control,
        &Frame {
            channel: 0,
            kind: 0,
            payload: Vec::new()
        }
    ));
    assert!(Core::activity_frame(
        &activity,
        &control,
        &Frame {
            channel: 7,
            kind: 2,
            payload: Vec::new()
        }
    ));
    assert_eq!(receive.try_recv().unwrap().kind, 2);
    applied(&activity);
    assert_eq!(
        activity.lock().unwrap().get("t1").state,
        voyager_contract::activity::ActivityState::Unknown
    );
}

#[test]
fn quit_fences_cloned_viewer_input_without_closing_output_or_control() {
    let (control, requests) = mpsc::sync_channel::<Frame>(2);
    let (input, queued) = mpsc::sync_channel(2);
    let replies = Replies::default();
    let responses = replies.clone();
    let attached: AttachResult = serde_json::from_value(json!({
        "channel": 7,
        "resize_notifications": false,
        "automatic_input": false,
        "terminal": {
            "address": "t1",
            "argv": [],
            "cwd": "/tmp",
            "cols": 80,
            "rows": 24,
            "state": "live",
            "created_ms": 0,
            "labels": {},
            "screen": "exact"
        }
    }))
    .unwrap();
    let mut wrong_terminal = serde_json::to_value(&attached.terminal).unwrap();
    wrong_terminal["address"] = "wrong".into();
    let mut invalid_attachment = serde_json::to_value(&attached).unwrap();
    invalid_attachment["terminal"]["rows"] = 0.into();
    let worker = thread::spawn(move || {
        for (method, result) in [
            ("terminal.get", wrong_terminal),
            ("terminal.attach", invalid_attachment),
        ] {
            let request = requests.recv().unwrap();
            let value: Value = serde_json::from_slice(&request.payload).unwrap();
            assert_eq!(value["method"], method);
            let id = value["id"].as_u64().unwrap();
            responses
                .lock()
                .unwrap()
                .remove(&id)
                .unwrap()
                .send(json!({"jsonrpc":"2.0","id":id,"result":result}))
                .unwrap();
        }
        let request = requests.recv().unwrap();
        let value: Value = serde_json::from_slice(&request.payload).unwrap();
        assert_eq!(value["method"], "server.status");
        let id = value["id"].as_u64().unwrap();
        responses.lock().unwrap().remove(&id).unwrap().send(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":"fixture refusal","data":{"kind":"blocked"}}})).unwrap();
        requests.recv().unwrap()
    });
    let child = Command::new(env::current_exe().unwrap())
        .arg("--list")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut streams = Streams::default();
    streams.buffers.insert(
        7,
        Stream {
            bytes: VecDeque::from([42]),
            ..Default::default()
        },
    );
    streams.total = 1;
    let mut core = Core {
        child,
        identity: "static-core".into(),
        control,
        input,
        replies,
        streams: Arc::new(Mutex::new(streams)),
        attaches: Default::default(),
        link: Arc::default(),
        input_open: Arc::new(Mutex::new(true)),
        sequence: 1,
        activity: Arc::default(),
        activity_supported: false,
        layout: Default::default(),
    };
    assert!(matches!(
        core.terminal_get("expected"),
        Err(Error::Uncertain(_))
    ));
    assert!(matches!(
        core.terminal_attach(&attached.terminal),
        Err(Error::Uncertain(_))
    ));
    let viewer = core.viewer(&attached).unwrap();
    let cloned = viewer.clone();
    viewer.input(b"before".to_vec()).unwrap();
    let activity = core.activity.clone();
    let paused_metadata = activity.lock().unwrap();
    let closing = thread::spawn(move || {
        let result = core.end(true);
        (core, result)
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    while *viewer.input_open.lock().unwrap() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(1));
    }
    let gate_closed = !*viewer.input_open.lock().unwrap();
    let refused = cloned.input(b"after".to_vec());
    drop(paused_metadata);
    let (core, quit) = closing.join().unwrap();
    let before = queued.recv().unwrap();
    let empty = queued.try_recv().is_err();
    viewer.protocol_reply(b"reply".to_vec()).unwrap();
    let protocol = queued.recv().unwrap();
    viewer.credit(1).unwrap();
    let output = cloned.take(1).unwrap();
    let close = core.close();
    let credit = worker.join().unwrap();
    assert!(close.is_ok());
    assert!(
        gate_closed,
        "Quit waited for metadata before closing input admission"
    );
    assert!(matches!(quit, Err(Error::Rejected {kind, ..}) if kind == "blocked"));
    assert!(matches!(refused, Err(Error::Rejected {kind, ..}) if kind == "quitting"));
    assert_eq!(before.payload, b"before");
    assert!(empty);
    assert_eq!(
        (protocol.channel, protocol.kind, protocol.payload),
        (7, 0, b"reply".to_vec())
    );
    assert_eq!((credit.channel, credit.kind), (7, 1));
    assert_eq!(output, [42]);
}

fn lifecycle_core(control: mpsc::SyncSender<Frame>, replies: Replies) -> Core {
    let (input, _) = mpsc::sync_channel(1);
    let child = Command::new(env::current_exe().unwrap())
        .arg("--list")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let activity = Arc::new(Mutex::new(Activity::default()));
    activity.lock().unwrap().bind(["t1"]);
    Core {
        child,
        identity: "bound-core".into(),
        control,
        input,
        replies,
        streams: Arc::default(),
        attaches: Default::default(),
        link: Arc::default(),
        input_open: Arc::new(Mutex::new(true)),
        sequence: 1,
        activity,
        activity_supported: false,
        layout: Default::default(),
    }
}

#[test]
fn quit_and_keep_fences_input_and_activity_and_sends_nothing_to_core() {
    let (control, requests) = mpsc::sync_channel::<Frame>(2);
    let mut core = lifecycle_core(control, Replies::default());
    let result = core.end(false);
    assert!(result.is_ok(), "{result:?}");
    assert!(requests.try_recv().is_err());
    assert!(!*core.input_open.lock().unwrap());
    applied(&core.activity);
    assert_eq!(
        core.activity.lock().unwrap().get("t1").reason.as_deref(),
        Some("Voyager is quitting")
    );
    assert!(core.child.try_wait().unwrap().is_some());
}

#[test]
fn stop_session_refuses_a_changed_core_without_sending_server_stop() {
    let (control, requests) = mpsc::sync_channel::<Frame>(2);
    let replies = Replies::default();
    let responses = replies.clone();
    let worker = thread::spawn(move || {
        let request = requests.recv().unwrap();
        let value: Value = serde_json::from_slice(&request.payload).unwrap();
        assert_eq!(value["method"], "server.status");
        let id = value["id"].as_u64().unwrap();
        let status = json!({"core":{"id":"another-core","name":"Core"},"version":"0","pid":1,
            "uptime_ms":0,"holders":[],"live":0,"finished":0});
        responses
            .lock()
            .unwrap()
            .remove(&id)
            .unwrap()
            .send(json!({"jsonrpc":"2.0","id":id,"result":status}))
            .unwrap();
        let later = requests.recv_timeout(Duration::from_millis(300)).ok()?;
        let value: Value = serde_json::from_slice(&later.payload).unwrap();
        responses
            .lock()
            .unwrap()
            .remove(&value["id"].as_u64().unwrap());
        Some(value["method"].clone())
    });
    let mut core = lifecycle_core(control, replies);
    let result = core.end(true);
    let later = worker.join().unwrap();
    assert!(
        matches!(&result, Err(Error::Rejected { kind, .. }) if kind == "changed_core"),
        "{result:?}"
    );
    assert_eq!(later, None, "a request followed the identity refusal");
    core.close().unwrap();
}

fn attachable(address: &str) -> Terminal {
    serde_json::from_value(json!({"address":address,"argv":[],"cwd":"/tmp","cols":80,"rows":24,"state":"live","created_ms":0,"labels":{},"screen":"exact"})).unwrap()
}

#[test]
fn attach_checks_the_occupied_slots_before_sending_anything_to_core() {
    let (control, requests) = mpsc::sync_channel::<Frame>(2);
    let replies = Replies::default();
    let responses = replies.clone();
    let worker = thread::spawn(move || {
        let request = requests.recv_timeout(Duration::from_millis(300)).ok()?;
        let value: Value = serde_json::from_slice(&request.payload).unwrap();
        let id = value["id"].as_u64().unwrap();
        responses.lock().unwrap().remove(&id).unwrap().send(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":"fixture refusal","data":{"kind":"blocked"}}})).unwrap();
        Some(value["method"].clone())
    });
    let mut core = lifecycle_core(control, replies);
    for channel in 1..=64 {
        core.streams
            .lock()
            .unwrap()
            .buffers
            .insert(channel, Stream::default());
    }
    let refused = core.terminal_attach(&attachable("t1"));
    assert!(
        matches!(&refused, Err(Error::Rejected { kind, .. }) if kind == "viewer_limit"),
        "{refused:?}"
    );
    assert_eq!(
        worker.join().unwrap(),
        None,
        "a request reached Core before the slot check"
    );
    core.close().unwrap();
}

#[test]
fn an_attach_reply_for_another_terminal_is_uncertain_and_is_not_repeated() {
    let (control, requests) = mpsc::sync_channel::<Frame>(4);
    let replies = Replies::default();
    let responses = replies.clone();
    let worker = thread::spawn(move || {
        let request = requests.recv().unwrap();
        let value: Value = serde_json::from_slice(&request.payload).unwrap();
        let id = value["id"].as_u64().unwrap();
        let terminal = serde_json::to_value(attachable("other")).unwrap();
        let result = json!({"channel":7,"resize_notifications":false,"automatic_input":false,"terminal":terminal});
        responses
            .lock()
            .unwrap()
            .remove(&id)
            .unwrap()
            .send(json!({"jsonrpc":"2.0","id":id,"result":result}))
            .unwrap();
        let later = requests.recv_timeout(Duration::from_millis(300)).ok();
        (value["method"].clone(), later.is_some())
    });
    let mut core = lifecycle_core(control, replies);
    let result = core.terminal_attach(&attachable("t1"));
    let (first, repeated) = worker.join().unwrap();
    assert_eq!(first, "terminal.attach");
    assert!(matches!(result, Err(Error::Uncertain(_))), "{result:?}");
    assert!(!repeated, "the attachment was sent again");
    core.close().unwrap();
}

fn answering_core(identity: &str, stopped: bool) -> (Core, thread::JoinHandle<Vec<String>>) {
    let (control, requests) = mpsc::sync_channel::<Frame>(2);
    let replies = Replies::default();
    let responses = replies.clone();
    let identity = identity.to_owned();
    let worker = thread::spawn(move || {
        let mut methods = Vec::new();
        while let Ok(request) = requests.recv() {
            let value: Value = serde_json::from_slice(&request.payload).unwrap();
            let id = value["id"].as_u64().unwrap();
            let method = value["method"].as_str().unwrap().to_owned();
            let result = match method.as_str() {
                "server.status" => json!({"core":{"id":identity,"name":"Core"},"version":"0",
                    "pid":1,"uptime_ms":0,"holders":[],"live":0,"finished":0}),
                _ => json!({"stopped":stopped}),
            };
            responses
                .lock()
                .unwrap()
                .remove(&id)
                .unwrap()
                .send(json!({"jsonrpc":"2.0","id":id,"result":result}))
                .unwrap();
            methods.push(method);
        }
        methods
    });
    (lifecycle_core(control, replies), worker)
}

fn outcome(result: &Result<(), Error>) -> String {
    match result {
        Ok(()) => "ok".into(),
        Err(Error::Rejected { kind, .. }) => kind.clone(),
        Err(Error::Uncertain(_)) => "uncertain".into(),
    }
}

#[test]
fn the_session_ends_once_and_every_later_operation_follows_the_first_result() {
    use crate::families::terminal::Lifecycle::{self, QuitAndKeep as Quit, StopSession as Stop};
    const STOPPED: &[&str] = &["server.status", "server.stop"];
    struct Scenario {
        name: &'static str,
        connected: bool,
        identity: &'static str,
        stopped: bool,
        operations: &'static [Lifecycle],
        outcomes: &'static [&'static str],
        sent: &'static [&'static str],
        released: bool,
    }
    fn scenario(
        name: &'static str,
        operations: &'static [Lifecycle],
        outcomes: &'static [&'static str],
        sent: &'static [&'static str],
        released: bool,
    ) -> Scenario {
        Scenario {
            name,
            connected: true,
            identity: "bound-core",
            stopped: true,
            operations,
            outcomes,
            sent,
            released,
        }
    }
    fn unconfirmed(
        name: &'static str,
        operations: &'static [Lifecycle],
        outcomes: &'static [&'static str],
        released: bool,
    ) -> Scenario {
        Scenario {
            stopped: false,
            ..scenario(name, operations, outcomes, STOPPED, released)
        }
    }
    fn unconnected(
        name: &'static str,
        operations: &'static [Lifecycle],
        outcomes: &'static [&'static str],
    ) -> Scenario {
        Scenario {
            connected: false,
            ..scenario(name, operations, outcomes, &[], false)
        }
    }
    let rows = [
        scenario("a completed stop", &[Stop], &["ok"], STOPPED, true),
        scenario(
            "a stop repeated",
            &[Stop, Stop],
            &["ok", "ok"],
            STOPPED,
            true,
        ),
        scenario(
            "a quit after a completed stop",
            &[Stop, Quit],
            &["ok", "ok"],
            STOPPED,
            true,
        ),
        unconfirmed(
            "a stop repeated after an uncertain result",
            &[Stop, Stop],
            &["uncertain", "uncertain"],
            false,
        ),
        unconfirmed(
            "a quit after a stop that was not confirmed",
            &[Stop, Quit],
            &["uncertain", "ok"],
            true,
        ),
        unconfirmed(
            "a stop after the quit that followed a stop that was not confirmed",
            &[Stop, Quit, Stop],
            &["uncertain", "ok", "quitting"],
            true,
        ),
        Scenario {
            identity: "another-core",
            ..scenario(
                "a quit after a stop refused for a changed core",
                &[Stop, Quit],
                &["changed_core", "ok"],
                &["server.status"],
                true,
            )
        },
        scenario("a quit", &[Quit], &["ok"], &[], true),
        scenario("a quit repeated", &[Quit, Quit], &["ok", "ok"], &[], true),
        scenario(
            "a stop after a quit",
            &[Quit, Stop],
            &["ok", "quitting"],
            &[],
            true,
        ),
        scenario(
            "a stop repeated after a quit",
            &[Quit, Stop, Stop, Quit],
            &["ok", "quitting", "quitting", "ok"],
            &[],
            true,
        ),
        unconnected("a quit with no connection", &[Quit], &["ok"]),
        unconnected(
            "a quit after a stop with no connection",
            &[Stop, Quit],
            &["uncertain", "ok"],
        ),
        unconnected(
            "a stop after a quit with no connection",
            &[Quit, Stop],
            &["ok", "quitting"],
        ),
    ];
    for row in rows {
        let (core, worker) = answering_core(row.identity, row.stopped);
        let mut core = if row.connected {
            Ok(core)
        } else {
            drop(core);
            Err(Error::Uncertain("Core never connected".into()))
        };
        let mut ended = None;
        let outcomes: Vec<_> = row
            .operations
            .iter()
            .map(|operation| outcome(&operation.end(&mut ended, &mut core)))
            .collect();
        assert_eq!(outcomes, row.outcomes, "{}", row.name);
        let released = core.as_ref().is_ok_and(|core| {
            core.link.get().map(String::as_str) == Some("Voyager ended its Core connection")
        });
        assert_eq!(released, row.released, "{}", row.name);
        drop(core);
        assert_eq!(worker.join().unwrap(), row.sent, "{}", row.name);
    }
}

#[test]
fn a_cancelled_or_internal_answer_leaves_the_effect_uncertain() {
    for kind in ["cancelled", "internal"] {
        let answer = json!({"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"stopped","data":{"kind":kind}}});
        assert!(
            matches!(Core::response(answer, 2), Err(Error::Uncertain(_))),
            "{kind}"
        );
    }
}

#[test]
fn a_send_never_forces_its_text_past_an_open_question() {
    let (control, requests) = mpsc::sync_channel::<Frame>(1);
    let mut core = lifecycle_core(control, Replies::default());
    let _pending = core.begin_terminal_send("t1", "open the roadmap").unwrap();
    let frame: Value = serde_json::from_slice(&requests.recv().unwrap().payload).unwrap();
    assert_eq!(frame["method"], "terminal.send");
    assert_eq!(frame["params"]["text"], "open the roadmap");
    assert_ne!(frame["params"]["force"], json!(true));
    core.child.wait().unwrap();
}

#[test]
fn protocol_envelopes_preserve_refusals_and_uncertainty() {
    let valid = json!({"jsonrpc":"2.0","id":2,"result":{"value":null},"extra":true});
    assert_eq!(Core::response(valid, 2).unwrap(), json!({"value":null}));
    let refused = json!({"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"stale","data":{"kind":"conflict","hint":"inspect"}}});
    assert!(
        matches!(Core::response(refused, 2), Err(Error::Rejected { kind, .. }) if kind == "conflict")
    );
    let unknown = json!({"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"unknown outcome","data":{"kind":"future_error"}}});
    assert!(
        matches!(Core::response(unknown, 2), Err(Error::Uncertain(message)) if message.contains("future_error"))
    );
    for value in [
        json!({"jsonrpc":"2.0","id":2,"error":null}),
        json!({"jsonrpc":"2.0","id":2,"error":{"code":-32000}}),
        json!({"jsonrpc":"2.0","id":2,"result":{},"error":{"code":-32000,"message":"bad","data":{"kind":"conflict"}}}),
        json!({"jsonrpc":"2.0","id":3,"result":{}}),
        json!({"jsonrpc":"1.0","id":2,"result":{}}),
        json!({"jsonrpc":"2.0","id":2}),
    ] {
        assert!(matches!(Core::response(value, 2), Err(Error::Uncertain(_))));
    }
}

#[test]
fn an_internal_core_error_stays_uncertain_even_when_it_names_a_known_refusal() {
    for kind in ["conflict", "blocked"] {
        let internal = json!({"jsonrpc":"2.0","id":2,"error":{"code":-32603,"message":"internal failure","data":{"kind":kind}}});
        assert!(
            matches!(Core::response(internal, 2), Err(Error::Uncertain(message)) if message.contains(kind)),
            "{kind}"
        );
    }
}

#[test]
fn dispatched_request_never_treats_malformed_or_lost_reply_as_refusal() {
    for reply in [
        Some(json!({"jsonrpc":"2.0","id":2,"error":null})),
        Some(
            json!({"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"stale","data":{"kind":"conflict"}}}),
        ),
        None,
    ] {
        let expected_refusal = reply
            .as_ref()
            .is_some_and(|value| value.pointer("/error/data/kind") == Some(&json!("conflict")));
        let (control, requests) = mpsc::sync_channel::<Frame>(1);
        let (input, _) = mpsc::sync_channel(1);
        let replies = Replies::default();
        let responses = replies.clone();
        let worker = thread::spawn(move || {
            let frame = requests.recv().unwrap();
            assert_eq!((frame.channel, frame.kind), (0, 0));
            let message: Value = serde_json::from_slice(&frame.payload).unwrap();
            assert_eq!(message["method"], "doc.set");
            let send = responses.lock().unwrap().remove(&2).unwrap();
            if let Some(reply) = reply {
                send.send(reply).unwrap();
            }
        });
        let child = Command::new(env::current_exe().unwrap())
            .arg("--list")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut core = Core {
            child,
            identity: "test-core".into(),
            control,
            input,
            replies,
            streams: Arc::default(),
            attaches: Default::default(),
            link: Arc::default(),
            input_open: Arc::new(Mutex::new(true)),
            sequence: 1,
            activity: Arc::default(),
            activity_supported: false,
            layout: Default::default(),
        };
        let result = core.rpc("doc.set", json!({}));
        worker.join().unwrap();
        assert!(if expected_refusal {
            matches!(result, Err(Error::Rejected { .. }))
        } else {
            matches!(result, Err(Error::Uncertain(_)))
        });
    }
}

#[test]
fn hello_requires_consumed_capabilities_not_exact_version_or_extra_fields() {
    let mut hello = json!({"jsonrpc":"2.0","id":1,"result":{"framed":true,"generation":1,"version":"0.2.0","core":{"id":"stable","name":"test"},"methods":Core::REQUIRED_METHODS,"features":["framed","attach","shell","future"],"extra":true}});
    hello["result"]["methods"]
        .as_array_mut()
        .unwrap()
        .push("future.method".into());
    assert_eq!(Core::validate_hello(hello.clone()).unwrap(), "stable");
    hello["result"]["generation"] = 2.into();
    assert!(Core::validate_hello(hello.clone()).is_err());
    hello["result"]["generation"] = 1.into();
    hello["result"]["features"] = json!(["framed"]);
    assert!(Core::validate_hello(hello.clone()).is_err());
    hello["result"]["features"] = json!(["framed", "attach", "shell"]);
    hello["result"]["methods"] = json!(["hello"]);
    assert!(Core::validate_hello(hello).is_err());
}

fn hello_reply(framed: bool, core_id: &str) -> Value {
    json!({"jsonrpc":"2.0","id":1,"result":{"framed":framed,"generation":1,"version":"0.1.18","core":{"id":core_id,"name":"test"},"methods":Core::REQUIRED_METHODS,"features":["framed","attach","shell"]}})
}

#[test]
fn hello_refuses_a_core_that_is_not_framed() {
    assert_eq!(
        Core::validate_hello(hello_reply(true, "stable")).unwrap(),
        "stable"
    );
    let refused = Core::validate_hello(hello_reply(false, "stable"));
    assert!(
        matches!(&refused, Err(Error::Rejected { kind, message }) if kind == "unsupported_core" && message.contains("framed")),
        "{refused:?}"
    );
}

#[test]
fn hello_refuses_a_core_with_an_empty_identity() {
    let refused = Core::validate_hello(hello_reply(true, ""));
    assert!(
        matches!(&refused, Err(Error::Rejected { kind, message }) if kind == "unsupported_core" && message.contains("Core identity")),
        "{refused:?}"
    );
}

#[test]
fn every_method_the_adapter_requires_exists_in_the_minimum_core_schema() {
    let schema: Value =
        serde_json::from_str(include_str!("../../core-schema-0.1.18.json")).unwrap();
    let (major, minor, patch) = MINIMUM_CORE;
    assert_eq!(
        schema["info"]["version"],
        format!("{major}.{minor}.{patch}")
    );
    let released: Vec<&str> = schema["methods"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|method| method["name"].as_str())
        .collect();
    for required in Core::REQUIRED_METHODS {
        assert!(
            released.contains(required),
            "{required} is not in the {major}.{minor}.{patch} schema"
        );
    }
}

#[test]
fn hello_from_a_core_older_than_the_minimum_returns_the_typed_mismatch() {
    let reply = |version: &str| json!({"jsonrpc":"2.0","id":1,"result":{"framed":true,"generation":1,"version":version,"core":{"id":"old","name":"test"},"methods":Core::REQUIRED_METHODS,"features":["framed","attach","shell"]}});
    let hello = |version: &str| -> HelloResult {
        serde_json::from_value(reply(version)["result"].clone()).unwrap()
    };
    for (version, expected) in [
        ("0.1.17", Err(Incompatible::Release("0.1.17".into()))),
        ("0.1.9", Err(Incompatible::Release("0.1.9".into()))),
        ("unknown", Err(Incompatible::Release("unknown".into()))),
        (
            "0.1.18-rc.1",
            Err(Incompatible::Release("0.1.18-rc.1".into())),
        ),
        ("0.1.18+build.5", Ok(())),
        ("0.1.18", Ok(())),
        ("0.1.21", Ok(())),
        ("0.2.0-dev", Ok(())),
    ] {
        assert_eq!(Core::compatible(&hello(version)), expected, "{version}");
    }
    let refused = Core::validate_hello(reply("0.1.17"));
    assert!(
        matches!(&refused, Err(Error::Rejected { kind, message }) if kind == "unsupported_core" && message.contains("0.1.17") && message.contains("0.1.18")),
        "{refused:?}"
    );
}

#[test]
fn replies_with_fields_a_newer_core_adds_still_parse() {
    let terminal = json!({"address":"t1","labels":{},"argv":["sh"],"cwd":"/","state":"live","created_ms":1,"screen":"","cols":80,"rows":24,"added_by_a_later_core":{"nested":true}});
    let parsed: Terminal = Core::decode("terminal.get", terminal.clone()).unwrap();
    assert_eq!(parsed.address, "t1");
    let attached: AttachResult = Core::decode(
        "terminal.attach",
        json!({"channel":3,"terminal":terminal,"resize_notifications":true,"automatic_input":false,"future":1}),
    )
    .unwrap();
    assert_eq!(attached.channel, 3);
}

#[test]
fn generated_types_never_close_an_object_to_new_fields() {
    let schema = include_str!("../../core-schema.json");
    assert!(!schema.contains("\"additionalProperties\": false"));
}

#[test]
fn generated_types_name_the_minimum_core_release() {
    let schema: Value = serde_json::from_str(include_str!("../../core-schema.json")).unwrap();
    let (major, minor, patch) = MINIMUM_CORE;
    assert_eq!(
        schema["description"],
        format!("Herdr Core {major}.{minor}.{patch} messages")
    );
}

#[test]
fn an_older_core_is_refused_with_the_same_words_as_before() {
    assert_eq!(
        Incompatible::Release("0.1.17".into()).to_string(),
        "Herdr Core reports release 0.1.17; Voyager supports 0.1.18 and newer"
    );
}

#[test]
fn the_minimum_core_is_the_release_in_distribution_core_version() {
    let file = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../distribution/core-version"
    ))
    .unwrap();
    let (major, minor, patch) = MINIMUM_CORE;
    assert_eq!(file.trim(), format!("{major}.{minor}.{patch}"));
}

#[test]
fn a_release_file_parses_with_or_without_its_line_end() {
    assert_eq!(hello::parse_release("0.1.18\n"), (0, 1, 18));
    assert_eq!(hello::parse_release("10.20.300"), (10, 20, 300));
}

#[test]
fn a_release_file_that_is_not_one_release_is_refused() {
    for bad in [
        "",
        "\n",
        "0.1",
        "0.1.",
        ".1.2",
        "0.1.2.3",
        "0.1.x",
        "v0.1.2",
        "0.1.2\n\n",
        " 0.1.2",
    ] {
        assert!(
            std::panic::catch_unwind(|| hello::parse_release(bad)).is_err(),
            "{bad:?}"
        );
    }
}

#[test]
fn typed_hello_keeps_the_existing_handshake() {
    let params = Core::hello_params();
    assert_eq!(
        serde_json::to_value(params).unwrap(),
        json!({"framed":true,"generation":1})
    );
}

#[test]
fn terminal_list_accepts_observed_minimal_result() {
    let result: TerminalList = serde_json::from_value(json!({"terminals":[]})).unwrap();
    assert!(result.terminals.is_empty());
    assert!(serde_json::from_value::<TerminalList>(json!({})).is_err());
    assert!(matches!(
        Core::decode::<Terminal>("terminal.get", json!({})),
        Err(Error::Uncertain(_))
    ));
}

#[test]
fn typed_document_preserves_null_and_nested_values() {
    for value in [Value::Null, json!({"nested": [1, {"name": "Voyage"}]})] {
        let params = DocSetParams {
            name: "voyager-layout-v2".into(),
            on: None,
            value: value.clone(),
            version: 9,
        };
        let encoded = serde_json::to_value(params).unwrap();
        assert_eq!(encoded["value"], value);
        assert_eq!(encoded["version"], 9);
        let result: DocGetResult =
            serde_json::from_value(json!({"value":value,"version":9})).unwrap();
        assert_eq!(result.value, value);
        assert_eq!(result.version, 9);
    }
}

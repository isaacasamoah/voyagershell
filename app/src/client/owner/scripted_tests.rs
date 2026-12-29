use super::*;
use crate::core::scripted::{Answer, Script, plant, terminal};
use crate::core_state::RefusalKind;
use crate::workspace::Model;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use voyager_contract::{
    Action, ContentDestination, Outcome, PlacementInsertion, PlacementOwner, RenameTarget, Side,
    administrator::{ProcessAction, ProcessInput},
    layout_document::{DOCUMENT, LEGACY_DOCUMENT},
};

fn layout_of(backends: &[Option<&str>]) -> Layout {
    let mut model = Model::default();
    model
        .apply(Action::CreateVoyage {
            name: "Voyage".into(),
            cwd: "/tmp".into(),
        })
        .unwrap();
    for _ in 1..backends.len() {
        let fleet = &model.layout.voyages[0].fleets[0];
        let destination = ContentDestination::Placement {
            owner: PlacementOwner::Fleet {
                id: fleet.id.clone(),
            },
            insertion: PlacementInsertion::Beside {
                id: fleet.placements.last().unwrap().id.clone(),
                side: Side::Right,
            },
        };
        model
            .apply(Action::CreateVessel {
                type_id: "terminal".into(),
                launch: None,
                destination,
            })
            .unwrap();
    }
    for (vessel, backend) in model
        .layout
        .vessels
        .iter_mut()
        .filter(|item| voyager_contract::launch::is_terminal_backed(&item.type_id))
        .zip(backends)
    {
        vessel.backend = backend.map(|address| CoreTerminalId(address.into()));
    }
    model.layout
}

fn stored(script: &Script) -> Layout {
    serde_json::from_value(script.document(DOCUMENT)).unwrap()
}

fn terminals(layout: &Layout) -> Vec<VesselId> {
    layout
        .vessels
        .iter()
        .filter(|item| voyager_contract::launch::is_terminal_backed(&item.type_id))
        .map(|item| item.id.clone())
        .collect()
}

fn nudge(client: &Client) {
    let (reply, facts) = async_channel::bounded(1);
    client
        .sender
        .send_blocking(Message::ContextFacts { reply })
        .unwrap();
    facts.recv_blocking().unwrap().unwrap();
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn exits(client: &Client, sequence: u64, address: &str) {
    client
        .activity
        .lock()
        .unwrap()
        .notification(json!({"jsonrpc":"2.0","method":"event","params":{
            "seq":sequence,"type":"finished","terminal":address,"data":{"reason":"exited"}}}))
        .unwrap();
}

fn subscribed(client: &Client) {
    until("the activity subscription landed", || {
        client.activity.lock().unwrap().channel.is_some()
    });
    nudge(client);
    nudge(client);
}

fn quiet() {
    thread::sleep(Duration::from_millis(300));
}

#[test]
fn a_core_that_cannot_list_its_terminals_at_launch_keeps_every_saved_vessel_and_placement() {
    let session = "voyager-scripted-unlisted";
    let mut layout = layout_of(&[Some("t1"), Some("t2")]);
    layout.vessels[1].adopted = true;
    let saved = serde_json::to_value(&layout).unwrap();
    let script = plant(session, |method, _, _| {
        (method == "terminal.list").then_some(Answer::Refuse("unavailable"))
    });
    script.seed_document(DOCUMENT, saved.clone());
    let client = Client::open(session.into(), "/tmp".into());
    let inspected = client.inspect().unwrap();
    assert!(!script.requests("terminal.list").is_empty());
    assert!(script.requests("doc.set").is_empty());
    assert_eq!(script.document(DOCUMENT), saved);
    assert_ne!(inspected.status, Outcome::Applied, "{inspected:?}");
}

#[test]
fn a_binding_save_that_fails_after_a_started_terminal_keeps_the_marker_and_starts_nothing_again() {
    let session = "voyager-scripted-binding";
    let script = plant(session, |method, _, count| {
        (method == "doc.set" && count == 2).then_some(Answer::Refuse("conflict"))
    });
    script.seed_document(DOCUMENT, serde_json::to_value(layout_of(&[None])).unwrap());
    let client = Client::open(session.into(), "/tmp".into());
    let inspected = client.inspect().unwrap();
    let vessel = terminals(&inspected.layout)[0].clone();
    let first = client.terminal(vessel.clone(), "binding-fails".into(), inspected.version);
    assert!(
        matches!(&first, Err(Error::Uncertain(message)) if message.contains("started but workspace save failed")),
        "{:?}",
        first.err()
    );
    let kept = stored(&script);
    let record = kept.vessels.iter().find(|item| item.id == vessel).unwrap();
    assert_eq!(
        record.start_pending.as_deref(),
        Some("voyager-start-binding-fails")
    );
    assert_eq!(record.backend, None);
    let refreshed = client.inspect().unwrap();
    let again = client.terminal(vessel, "binding-again".into(), refreshed.version);
    assert!(
        matches!((&first, &again), (Err(Error::Uncertain(kept)), Err(Error::Uncertain(repeated))) if kept == repeated),
        "{:?}",
        again.err()
    );
    assert_eq!(script.requests("terminal.run").len(), 1);
}

#[test]
fn only_a_confirmed_intent_save_grants_the_new_shell() {
    let session = "voyager-scripted-intent";
    let script = plant(session, |method, _, count| {
        (method == "doc.set" && count == 1).then_some(Answer::Refuse("conflict"))
    });
    script.seed_document(
        DOCUMENT,
        serde_json::to_value(layout_of(&[Some("t1")])).unwrap(),
    );
    script.seed_terminal(terminal("t1", "live", None));
    let client = Client::open(session.into(), "/tmp".into());
    let launched = client.inspect().unwrap();
    let vessel = terminals(&launched.layout)[0].clone();
    script.end_terminal("t1");
    let start = |request_id: &str, version: u64| Request {
        request_id: request_id.into(),
        expected_version: version,
        action: Action::StartNewShell {
            vessel_id: vessel.clone(),
            expected_backend: CoreTerminalId("t1".into()),
        },
    };
    let refused = client
        .call(start("intent-refused", launched.version))
        .unwrap();
    assert_eq!(refused.status, Outcome::Refused, "{refused:?}");
    let ungranted = client.inspect().unwrap();
    let opened = client.terminal(vessel.clone(), "open-ungranted".into(), ungranted.version);
    assert!(
        matches!(
            &opened,
            Err(Error::Rejected {
                kind: RefusalKind::Finished,
                ..
            })
        ),
        "{:?}",
        opened.err()
    );
    assert!(script.requests("terminal.run").is_empty());
    let applied = client
        .call(start("intent-saved", ungranted.version))
        .unwrap();
    assert_eq!(applied.status, Outcome::Applied, "{applied:?}");
    let granted = client.inspect().unwrap();
    let started = client.terminal(vessel.clone(), "open-granted".into(), granted.version);
    assert!(started.is_err());
    assert_eq!(script.requests("terminal.run").len(), 1);
    let bound = stored(&script);
    let record = bound.vessels.iter().find(|item| item.id == vessel).unwrap();
    assert_eq!(record.backend, Some(CoreTerminalId("t2".into())));
    assert_eq!(record.shell_intent, None);
}

#[test]
fn an_exit_closure_waits_while_a_save_flies_and_runs_once_it_lands() {
    let session = "voyager-scripted-flying";
    let script = plant(session, |method, _, count| {
        (method == "doc.set" && count == 1).then_some(Answer::Hold)
    });
    let layout = layout_of(&[Some("t1")]);
    script.seed_document(DOCUMENT, serde_json::to_value(&layout).unwrap());
    script.seed_terminal(terminal("t1", "live", None));
    let client = Client::open(session.into(), "/tmp".into());
    let launched = client.inspect().unwrap();
    subscribed(&client);
    let rename = Request {
        request_id: "rename-in-flight".into(),
        expected_version: launched.version,
        action: Action::Rename {
            target: RenameTarget::Fleet {
                id: launched.layout.voyages[0].fleets[0].id.clone(),
            },
            name: "Renamed".into(),
        },
    };
    let flying = client.clone();
    let flight = thread::spawn(move || flying.call(rename));
    until("the rename save was dispatched", || {
        script.requests("doc.set").len() == 1
    });
    exits(&client, 1, "t1");
    nudge(&client);
    quiet();
    assert_eq!(script.requests("doc.set").len(), 1);
    script.release();
    assert_eq!(flight.join().unwrap().unwrap().status, Outcome::Applied);
    until("the exit closure saved once the flight landed", || {
        script.requests("doc.set").len() == 2
    });
    let closed = stored(&script);
    assert!(terminals(&closed).is_empty());
    assert_eq!(closed.voyages[0].fleets[0].name, "Renamed");
}

#[test]
fn an_exit_closure_waits_for_a_fresh_layout_and_saves_once() {
    let session = "voyager-scripted-fresh";
    let script = plant(session, |_, _, _| None);
    script.seed_document(
        DOCUMENT,
        serde_json::to_value(layout_of(&[Some("t1")])).unwrap(),
    );
    script.seed_terminal(terminal("t1", "live", None));
    let client = Client::open(session.into(), "/tmp".into());
    subscribed(&client);
    exits(&client, 1, "t1");
    nudge(&client);
    quiet();
    assert!(script.requests("doc.set").is_empty());
    client.inspect().unwrap();
    until("the exit closure saved", || {
        script.requests("doc.set").len() == 1
    });
    assert!(terminals(&stored(&script)).is_empty());
    client.inspect().unwrap();
    quiet();
    assert_eq!(script.requests("doc.set").len(), 1);
}

#[test]
fn a_failed_exit_closure_save_marks_the_layout_unfresh_and_is_not_tried_again() {
    let session = "voyager-scripted-failed";
    let script = plant(session, |method, _, count| {
        (method == "doc.set" && count == 1).then_some(Answer::Refuse("conflict"))
    });
    let layout = layout_of(&[Some("t1"), Some("t2")]);
    let vessels = terminals(&layout);
    script.seed_document(DOCUMENT, serde_json::to_value(&layout).unwrap());
    script.seed_terminal(terminal("t1", "live", None));
    script.seed_terminal(terminal("t2", "live", None));
    let client = Client::open(session.into(), "/tmp".into());
    client.inspect().unwrap();
    subscribed(&client);
    exits(&client, 1, "t1");
    nudge(&client);
    until("the closure save was refused", || {
        script.requests("doc.set").len() == 1
    });
    exits(&client, 2, "t2");
    nudge(&client);
    quiet();
    assert_eq!(script.requests("doc.set").len(), 1);
    client.inspect().unwrap();
    until("the second closure saved once the layout was fresh", || {
        script.requests("doc.set").len() == 2
    });
    assert_eq!(terminals(&stored(&script)), [vessels[0].clone()]);
    client.inspect().unwrap();
    quiet();
    assert_eq!(script.requests("doc.set").len(), 2);
}

#[test]
fn an_exit_closure_is_dropped_while_voyager_quits() {
    let session = "voyager-scripted-quitting";
    let script = plant(session, |_, _, _| None);
    let layout = layout_of(&[Some("t1")]);
    script.seed_document(DOCUMENT, serde_json::to_value(&layout).unwrap());
    script.seed_terminal(terminal("t1", "live", None));
    let client = Client::open(session.into(), "/tmp".into());
    subscribed(&client);
    exits(&client, 1, "t1");
    nudge(&client);
    let (reply, ended) = async_channel::bounded(1);
    client
        .sender
        .send_blocking(Message::Quit {
            operation: Lifecycle::StopSession,
            reply,
        })
        .unwrap();
    assert!(ended.recv_blocking().unwrap().is_err());
    let (reply, bound) = async_channel::bounded(1);
    client
        .sender
        .send_blocking(Message::BindContent {
            id: terminals(&layout)[0].clone(),
            reply,
        })
        .unwrap();
    drop(bound.recv_blocking());
    nudge(&client);
    quiet();
    assert!(script.requests("doc.set").is_empty());
}

fn first_vessel_number(name: &str, saved: Option<Value>, recorded: bool) -> u64 {
    let profile = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
    std::fs::create_dir_all(&profile).unwrap();
    if recorded {
        std::fs::create_dir_all(profile.join("record")).unwrap();
    }
    let script = plant(name, |_, _, _| None);
    if let Some(saved) = saved {
        script.seed_document(DOCUMENT, saved);
    }
    let client = Client::open_with_profile(name.into(), "/tmp".into(), profile.clone());
    let inspected = client.inspect().unwrap();
    assert_eq!(inspected.status, Outcome::Applied, "{inspected:?}");
    std::fs::remove_dir_all(profile).unwrap();
    let vessel = &terminals(&inspected.layout)[0].0;
    vessel.rsplit('-').next().unwrap().parse().unwrap()
}

#[test]
fn a_lost_or_unreadable_workspace_never_gives_a_vessel_an_id_the_record_may_hold() {
    let now = || {
        u64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let unreadable = Some(json!("not a workspace"));
    assert!(first_vessel_number("voyager-scripted-first", None, false) < 100);
    let before = now();
    let lost = first_vessel_number("voyager-scripted-lost", None, true);
    let fresh = first_vessel_number("voyager-scripted-unreadable", unreadable, true);
    assert!(lost > before && fresh > before, "{before}: {lost}, {fresh}");
}

#[test]
fn a_workspace_lost_while_the_app_runs_goes_on_from_the_ids_the_app_still_holds() {
    let older = serde_json::to_value(layout_of(&[Some("t1")])).unwrap();
    for (name, document, legacy) in [
        ("missing", Value::Null, Value::Null),
        ("unreadable", json!("not a workspace"), Value::Null),
        ("older", Value::Null, older),
    ] {
        let session = format!("voyager-scripted-lost-{name}");
        let script = plant(&session, |_, _, _| None);
        let held = layout_of(&[Some("t1"), Some("t2"), Some("t3")]);
        script.seed_document(DOCUMENT, serde_json::to_value(&held).unwrap());
        let client = Client::open(session, "/tmp".into());
        let version = client.inspect().unwrap().version;
        script.seed_document(DOCUMENT, document);
        script.seed_document(LEGACY_DOCUMENT, legacy);
        let input = ProcessInput {
            expected_version: version,
            action: ProcessAction::List,
        };
        let request_id = "list".into();
        let list = ProcessRequest { request_id, input };
        let seen = client.process(Context::Workspace, list).unwrap();
        let create = Request {
            request_id: "create".into(),
            expected_version: seen.version,
            action: Action::CreateVoyage {
                name: "Work".into(),
                cwd: "/tmp".into(),
            },
        };
        let made = client.scoped_call(Context::Workspace, create).unwrap();
        assert_eq!(made.status, Outcome::Applied, "{name}: {made:?}");
        let new = terminals(&made.layout).pop().unwrap().0;
        let number: u64 = new.rsplit('-').next().unwrap().parse().unwrap();
        assert!(number > held.next_id, "{name}: {new}, {}", held.next_id);
    }
}

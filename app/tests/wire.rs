use std::io::Cursor;
use voyager_app::wire::{Frame, MAX_FRAME};

fn ready<T>(future: impl std::future::Future<Output = T>) -> T {
    use std::{
        task::{Context, Poll, Waker},
        time::{Duration, Instant},
    };
    let mut future = std::pin::pin!(future);
    let mut context = Context::from_waker(Waker::noop());
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn workspace_changes_follow_owner_effects_without_chat_or_replays() {
    use voyager_app::{client::Client, core::Core};
    use voyager_contract::{Action, Outcome, RenameTarget, Request};
    let session = format!("voyager-workspace-changes-{}", std::process::id());
    let client = Client::open(session.clone(), "/tmp".into());
    let checked = std::panic::catch_unwind(|| {
        let initial = client
            .call(Request {
                request_id: client.request_id(),
                expected_version: 0,
                action: Action::Inspect,
            })
            .unwrap();
        let observed = ready(client.workspace_changes(None))
            .unwrap()
            .recv_blocking()
            .unwrap();
        let first = ready(client.workspace_changes(Some(observed))).unwrap();
        let request = Request {
            request_id: client.request_id(),
            expected_version: initial.version,
            action: Action::Rename {
                target: RenameTarget::Fleet {
                    id: initial.layout.selected_fleet.clone().unwrap(),
                },
                name: "Owner changed this".into(),
            },
        };
        let applied = client.call(request.clone()).unwrap();
        assert_eq!(applied.status, Outcome::Applied);
        let applied_notice = first.recv_blocking().unwrap();
        assert_eq!(applied_notice.revision, applied.version);
        assert_ne!(applied_notice, observed);
        let quiet = ready(client.workspace_changes(Some(applied_notice))).unwrap();
        assert!(first.is_closed());
        assert_eq!(client.call(request).unwrap().status, Outcome::Applied);
        assert!(matches!(
            quiet.try_recv(),
            Err(async_channel::TryRecvError::Empty)
        ));
        let refused = client
            .call(Request {
                request_id: client.request_id(),
                expected_version: 0,
                action: Action::CreateFleet {
                    voyage: initial.layout.selected_voyage.clone().unwrap(),
                    name: "Refused".into(),
                },
            })
            .unwrap();
        assert_eq!(refused.status, Outcome::Refused);
        assert!(matches!(
            quiet.try_recv(),
            Err(async_channel::TryRecvError::Empty)
        ));
        let latest = ready(client.workspace_changes(Some(observed))).unwrap();
        assert!(quiet.is_closed());
        assert_eq!(latest.recv_blocking().unwrap(), applied_notice);
    });
    let mut cleanup = Core::connect(&session).unwrap();
    let stopped = cleanup.server_stop();
    cleanup.close().unwrap();
    drop(client);
    stopped.unwrap();
    checked.unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn package_effects_keep_document_identity_and_publish_coalesced_notices() {
    use std::fs;
    use voyager_app::{client::Client, content::Owner, core::Core};
    use voyager_contract::{Action, Context, Outcome, Request};
    let session = format!("voyager-package-effects-{}", std::process::id());
    let profile = std::env::temp_dir().join(&session);
    let package = profile.join("vessels/tally");
    fs::create_dir_all(&package).unwrap();
    fs::write(
        package.join("manifest.json"),
        r#"{
  "contract": 1, "id": "tally", "name": "Tally", "version": 1,
  "state": {
    "schema": {"type": "object", "additionalProperties": false, "required": ["count"],
      "properties": {"count": {"type": "number"}}},
    "initial": {"count": 0}
  },
  "actions": {"copy": {"rebase": "always", "effect": [{"op": "set", "path": "count", "value": "count"}]}},
  "view": {"source": "view.vx"}
}"#,
    )
    .unwrap();
    fs::write(package.join("view.vx"), "personal source").unwrap();
    let client = Client::with_content(
        session.clone(),
        "/tmp".into(),
        Owner::open(&profile).unwrap(),
    );
    let checked = std::panic::catch_unwind(|| {
        let initial = client
            .call(Request {
                request_id: client.request_id(),
                expected_version: 0,
                action: Action::Inspect,
            })
            .unwrap();
        let before = ready(client.workspace_changes(None))
            .unwrap()
            .recv_blocking()
            .unwrap();
        let observed = ready(client.workspace_changes(Some(before))).unwrap();
        let request = |action| Request {
            request_id: client.request_id(),
            expected_version: initial.version,
            action,
        };
        let refused = client
            .scoped_call(
                Context::Fleet {
                    id: initial.layout.selected_fleet.clone().unwrap(),
                },
                request(Action::RemoveVesselPackage {
                    type_id: "tally".into(),
                }),
            )
            .unwrap();
        assert_eq!(refused.status, Outcome::Refused);
        assert!(package.exists());
        let remove = request(Action::RemoveVesselPackage {
            type_id: "tally".into(),
        });
        let removed = client
            .scoped_call(Context::Workspace, remove.clone())
            .unwrap();
        assert_eq!(removed.status, Outcome::Applied);
        assert_eq!(removed.version, initial.version);
        assert!(!package.exists());
        let unavailable = client
            .scoped_call(
                Context::Workspace,
                request(Action::CreateVessel {
                    type_id: "tally".into(),
                    launch: None,
                    destination: voyager_contract::ContentDestination::Placement {
                        owner: voyager_contract::PlacementOwner::Portals {
                            voyage: initial.layout.selected_voyage.clone().unwrap(),
                        },
                        insertion: voyager_contract::PlacementInsertion::Empty,
                    },
                }),
            )
            .unwrap();
        assert_eq!(unavailable.status, Outcome::Refused);
        assert_eq!(unavailable.layout, removed.layout);
        let restored = client
            .scoped_call(
                Context::Workspace,
                request(Action::RestoreVesselPackage {
                    type_id: "tally".into(),
                }),
            )
            .unwrap();
        assert_eq!(restored.status, Outcome::Applied);
        assert_eq!(restored.version, initial.version);
        assert_eq!(
            fs::read(package.join("view.vx")).unwrap(),
            b"personal source"
        );
        let first = observed.try_recv().unwrap();
        assert_eq!(first.revision, initial.version);
        let latest = ready(client.workspace_changes(Some(first)))
            .unwrap()
            .recv_blocking()
            .unwrap();
        assert!(latest.package_revision > first.package_revision);
        assert_eq!(client.package_revision(), latest.package_revision);
        assert_eq!(latest.revision, initial.version);
        let quiet = ready(client.workspace_changes(Some(latest))).unwrap();
        assert_eq!(
            client
                .scoped_call(Context::Workspace, remove)
                .unwrap()
                .status,
            Outcome::Applied
        );
        assert!(
            package.exists(),
            "Reused receipt must not remove the restored package"
        );
        assert!(matches!(
            quiet.try_recv(),
            Err(async_channel::TryRecvError::Empty)
        ));
        let mut external = Core::connect(&session).unwrap();
        let mut changed = (*initial.layout).clone();
        changed.next_id += 1;
        let bumped = external
            .document_set("voyager-layout-v2", &changed, initial.version)
            .unwrap();
        external.close().unwrap();
        let stale = client
            .scoped_call(
                Context::Workspace,
                request(Action::RemoveVesselPackage {
                    type_id: "tally".into(),
                }),
            )
            .unwrap();
        assert_eq!(stale.status, Outcome::Refused);
        assert_eq!(stale.version, bumped.version);
        assert!(package.exists());
    });
    let mut cleanup = Core::connect(&session).unwrap();
    let stopped = cleanup.server_stop();
    cleanup.close().unwrap();
    drop(client);
    fs::remove_dir_all(profile).unwrap();
    stopped.unwrap();
    checked.unwrap();
}

#[test]
fn terminal_request_has_explicit_identity_and_target() {
    let request: voyager_contract::TerminalRequest = serde_json::from_value(
        serde_json::json!({"requestId":"open-1", "vesselId":"content-1", "expectedVersion":"1"}),
    )
    .unwrap();
    assert_eq!(request.request_id, "open-1");
    assert_eq!(request.vessel_id.0, "content-1");
    assert!(serde_json::from_value::<voyager_contract::TerminalRequest>(
        serde_json::json!({"requestId":"open-1", "vesselId":"content-1", "expectedVersion":"1", "caller":"owner"})
    )
    .is_err());
}

#[test]
fn framed_transport_roundtrips_and_refuses_oversize() {
    let frame = Frame {
        channel: 7,
        kind: 0,
        payload: b"hello".to_vec(),
    };
    let mut bytes = Vec::new();
    frame.write_to(&mut bytes).unwrap();
    assert_eq!(&bytes[..9], &[7, 0, 0, 0, 0, 5, 0, 0, 0]);
    assert_eq!(Frame::read_from(&mut Cursor::new(bytes)).unwrap(), frame);
    let mut header = vec![0; 9];
    header[5..9].copy_from_slice(&((MAX_FRAME as u32) + 1).to_le_bytes());
    let mut reader = Cursor::new(header);
    let error = Frame::read_from(&mut reader).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert_eq!(reader.position(), 9);
}

fn split_home(
    terminals: Vec<voyager_app::core_shapes::Terminal>,
) -> (
    Vec<voyager_app::core_shapes::Terminal>,
    Vec<voyager_app::core_shapes::Terminal>,
) {
    terminals.into_iter().partition(|terminal| {
        terminal
            .labels
            .get("voyager-operation")
            .is_some_and(|operation| operation.starts_with("voyager-start-home-"))
    })
}

fn operations(terminals: &[voyager_app::core_shapes::Terminal]) -> Vec<String> {
    terminals
        .iter()
        .map(|terminal| {
            terminal
                .labels
                .get("voyager-operation")
                .cloned()
                .unwrap_or_default()
        })
        .collect()
}

#[test]
fn stale_marker_save_refuses_before_start() {
    use voyager_app::{
        client::Client,
        core::{Core, Error},
    };
    use voyager_contract::{Action, Request};
    let session = format!("voyager-terminal-marker-test-{}", std::process::id());
    let client = Client::open(session.clone(), "/tmp".into());
    let initial = client
        .call(Request {
            request_id: client.request_id(),
            expected_version: 0,
            action: Action::Inspect,
        })
        .unwrap();
    let mut observer = Core::connect(&session).unwrap();
    observer
        .document_set("voyager-layout-v2", &initial.layout, initial.version)
        .unwrap();
    let result = client.terminal(
        initial.layout.vessels[0].id.clone(),
        "stale-marker".into(),
        initial.version,
    );
    let (home, terminals) = split_home(observer.terminal_list().unwrap());
    let stopped = observer.server_stop();
    observer.close().unwrap();
    assert!(stopped.is_ok());
    assert!(
        matches!(result, Err(Error::Rejected { kind, message }) if kind == "conflict" && message.contains("no start was issued"))
    );
    assert_eq!(home.len(), 1, "only the fresh profile's Home terminal runs");
    assert!(
        terminals.is_empty(),
        "no other terminal was started, found {:?}",
        operations(&terminals)
    );
}

#[test]
fn finished_terminal_attachment_is_a_known_core_refusal() {
    use std::{
        thread,
        time::{Duration, Instant},
    };
    use voyager_app::core::{Core, Error};
    let session = format!("voyager-terminal-finished-test-{}", std::process::id());
    let mut core = Core::connect(&session).unwrap();
    let started = core
        .terminal_run_with(
            serde_json::from_value(serde_json::json!({"cwd":"/tmp", "line":"exit 0"})).unwrap(),
        )
        .unwrap();
    let address = started.address.as_str();
    let deadline = Instant::now() + Duration::from_secs(10);
    let finished = loop {
        let terminal = core.terminal_get(address).unwrap();
        if terminal.state == "finished" {
            break true;
        }
        if Instant::now() >= deadline {
            break false;
        }
        thread::sleep(Duration::from_millis(10));
    };
    let observed = core.terminal_get(address).unwrap();
    let attached = core.terminal_attach(&observed);
    let stopped = core.server_stop();
    core.close().unwrap();
    assert!(stopped.is_ok());
    assert!(finished);
    assert!(matches!(attached, Err(Error::Rejected { kind, .. }) if kind == "finished"));
}

#[test]
fn framed_core_attaches_and_detaches_without_stopping_terminal() {
    use std::{
        thread,
        time::{Duration, Instant},
    };
    use voyager_app::core::Core;
    let session = format!("voyager-terminal-wire-test-{}", std::process::id());
    let mut core = Core::connect(&session).unwrap();
    #[cfg(unix)]
    let intended_endpoint = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|value| !value.is_empty())
        .map(|runtime| {
            std::path::PathBuf::from(runtime)
                .join("herdr-core")
                .join(format!("{session}.sock"))
                .exists()
        });
    let result = {
        let terminal = core
            .terminal_run_with(serde_json::from_value(serde_json::json!({"cwd":"/tmp"})).unwrap())
            .unwrap();
        let address = terminal.address.as_str();
        let attach = core.terminal_attach(&terminal).unwrap();
        let viewer = core.viewer(&attach).unwrap();
        viewer
            .input(b"printf 'voyager_wire_%s\\n' 'result'\n".to_vec())
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut output = Vec::new();
        while Instant::now() < deadline
            && !output
                .windows(b"voyager_wire_result".len())
                .any(|part| part == b"voyager_wire_result")
        {
            let bytes = viewer.take(65536).unwrap();
            if !bytes.is_empty() {
                viewer.credit(bytes.len() as u32).unwrap();
                output.extend(bytes);
            }
            thread::sleep(Duration::from_millis(10));
        }
        viewer.resize(123, 37).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let observed = loop {
            let observed = core.terminal_get(address).unwrap();
            if (observed.cols, observed.rows) == (123, 37) || Instant::now() >= deadline {
                break observed;
            }
            thread::sleep(Duration::from_millis(10));
        };
        let mut invalid = observed.clone();
        invalid.cols = 0;
        let invalid_refused = matches!(core.terminal_attach(&invalid), Err(voyager_app::core::Error::Rejected { kind, .. }) if kind == "invalid_terminal_geometry");
        let reattached = core.terminal_attach(&observed).unwrap();
        let restored = core.viewer(&reattached).unwrap();
        let restored_size = restored.initial_size();
        let attached_state = core.terminal_get(address).unwrap();
        restored.close().unwrap();
        viewer.close().unwrap();
        let terminal = core.terminal_get(address).unwrap();
        (
            output,
            terminal,
            (observed.cols, observed.rows),
            (reattached.terminal.cols, reattached.terminal.rows),
            restored_size,
            invalid_refused,
            (attached_state.cols, attached_state.rows),
        )
    };
    let stopped = core.server_stop();
    core.close().unwrap();
    assert!(stopped.is_ok());
    #[cfg(unix)]
    assert_ne!(intended_endpoint, Some(false));
    assert!(
        result
            .0
            .windows(b"voyager_wire_result".len())
            .any(|part| part == b"voyager_wire_result")
    );
    assert!(result.1.pid.is_some());
    assert_eq!(result.1.state, "live");
    assert_eq!(result.2, (123, 37));
    assert_eq!(result.3, result.2);
    assert_eq!(result.4, result.2);
    assert!(result.5);
    assert_eq!(result.6, result.2);
}

#[test]
fn workspace_terminal_binding_is_persisted_before_attach() {
    use voyager_app::{
        client::Client,
        core::{Core, Error},
    };
    use voyager_contract::{Action, Outcome, Request};
    let session = format!("voyager-terminal-binding-test-{}", std::process::id());
    let client = Client::open(session.clone(), "/tmp".into());
    let inspect = || {
        client
            .call(Request {
                request_id: client.request_id(),
                expected_version: 0,
                action: Action::Inspect,
            })
            .unwrap()
    };
    let initial = inspect();
    let content = initial.layout.vessels[0].id.clone();
    let opened = client.terminal(content.clone(), "binding-test".into(), initial.version);
    let refreshed = inspect();
    let repeated = client.terminal(content.clone(), "binding-test".into(), initial.version);
    let altered = client.terminal(content.clone(), "binding-test".into(), refreshed.version);
    let stale = client.terminal(content.clone(), "stale-test".into(), initial.version);
    let mut cleanup = Core::connect(&session).unwrap();
    let actual = refreshed.layout.vessels[0]
        .backend
        .as_ref()
        .map(|address| cleanup.terminal_get(&address.0).unwrap());
    let stopped = cleanup.server_stop();
    cleanup.close().unwrap();
    assert!(opened.is_ok());
    assert!(
        opened
            .as_ref()
            .unwrap()
            .same_channel(repeated.as_ref().unwrap())
    );
    assert!(matches!(altered, Err(Error::Rejected { .. })));
    assert!(matches!(stale, Err(Error::Rejected { .. })));
    assert!(stopped.is_ok());
    assert_eq!(refreshed.status, Outcome::Applied);
    assert!(refreshed.version > initial.version);
    assert_eq!(refreshed.layout.vessels[0].id, content);
    assert!(refreshed.layout.vessels[0].backend.is_some());
    assert_eq!(refreshed.layout.vessels[0].start_pending, None);
    assert_eq!(
        actual.unwrap().labels["voyager-operation"],
        "voyager-start-binding-test"
    );
}

#[test]
fn a_stored_layout_that_parses_but_fails_the_workspace_checks_is_backed_up_and_refused() {
    use voyager_app::{client::Client, core::Core};
    use voyager_contract::{Action, Outcome, Request, layout_document::BACKUP};
    let session = format!("voyager-invalid-layout-test-{}", std::process::id());
    let client = Client::open(session.clone(), "/tmp".into());
    let inspect = || {
        client
            .call(Request {
                request_id: client.request_id(),
                expected_version: 0,
                action: Action::Inspect,
            })
            .unwrap()
    };
    let initial = inspect();
    let mut invalid = (*initial.layout).clone();
    let home = invalid.home.as_mut().unwrap();
    let mut second = home.fleets[0].clone();
    second.id = voyager_contract::FleetId("fleet-second-home".into());
    home.fleets.push(second);
    let mut observer = Core::connect(&session).unwrap();
    observer
        .document_set("voyager-layout-v2", &invalid, initial.version)
        .unwrap();
    let refused = inspect();
    let backup = observer.document_get(BACKUP).unwrap().value;
    let stored = observer.document_get("voyager-layout-v2").unwrap().value;
    let stopped = observer.server_stop();
    observer.close().unwrap();
    assert_eq!(refused.status, Outcome::Refused, "{:?}", refused.message);
    let message = refused.message.unwrap_or_default();
    assert!(message.contains("Stored workspace is invalid"), "{message}");
    assert!(message.contains(BACKUP), "{message}");
    assert_eq!(backup, serde_json::to_value(&invalid).unwrap());
    assert_eq!(stored, backup, "the refused document is left as it was");
    assert!(stopped.is_ok());
}

#[test]
fn an_uncertain_terminal_answer_is_kept_and_its_request_is_never_run_again() {
    use voyager_app::{
        client::Client,
        core::{Core, Error},
    };
    use voyager_contract::{Action, Request};
    let session = format!("voyager-uncertain-receipt-test-{}", std::process::id());
    let client = Client::open(session.clone(), "/tmp".into());
    let inspect = || {
        client
            .call(Request {
                request_id: client.request_id(),
                expected_version: 0,
                action: Action::Inspect,
            })
            .unwrap()
    };
    let initial = inspect();
    let content = initial.layout.vessels[0].id.clone();
    let mut marked = (*initial.layout).clone();
    marked.vessels[0].start_pending = Some("voyager-start-uncertain-proof".into());
    let mut observer = Core::connect(&session).unwrap();
    observer
        .document_set("voyager-layout-v2", &marked, initial.version)
        .unwrap();
    let seen = inspect();
    let first = client.terminal(content.clone(), "uncertain-once".into(), seen.version);
    observer
        .document_set("voyager-layout-v2", &*initial.layout, seen.version)
        .unwrap();
    let cleared = inspect();
    let repeated = client.terminal(content.clone(), "uncertain-once".into(), seen.version);
    let fresh = client.terminal(content, client.request_id(), cleared.version);
    let stopped = observer.server_stop();
    observer.close().unwrap();
    let Err(Error::Uncertain(message)) = &first else {
        panic!("the marked start is uncertain: {:?}", first.as_ref().err());
    };
    assert!(
        matches!(&repeated, Err(Error::Uncertain(again)) if again == message),
        "the repeat is answered from the kept answer: {:?}",
        repeated.as_ref().err()
    );
    assert!(
        fresh.is_ok(),
        "a new request runs: {:?}",
        fresh.as_ref().err()
    );
    assert!(stopped.is_ok());
}

#[test]
fn controlled_lost_start_reply_remains_pending_after_reopen() {
    use voyager_app::{client::Client, core::Core};
    use voyager_contract::{Action, Request};
    let session = format!("voyager-terminal-pending-test-{}", std::process::id());
    let client = Client::open(session.clone(), "/tmp".into());
    fn inspect(client: &Client) -> voyager_contract::Response {
        client
            .call(Request {
                request_id: client.request_id(),
                expected_version: 0,
                action: Action::Inspect,
            })
            .unwrap()
    }
    let initial = inspect(&client);
    let mut layout = (*initial.layout).clone();
    let content = layout.vessels[0].id.clone();
    layout.vessels[0].start_pending = Some("voyager-start-proof".into());
    let mut observer = Core::connect(&session).unwrap();
    observer
        .document_set("voyager-layout-v2", &layout, initial.version)
        .unwrap();
    let started = observer
        .terminal_run("/tmp", "voyager-start-proof")
        .unwrap();
    let address = started.address.clone();
    drop(client);
    let reopened = Client::open(session.clone(), "/tmp".into());
    let refreshed = inspect(&reopened);
    let refused = reopened.terminal(content, "reopen-test".into(), refreshed.version);
    let (home, terminals) = split_home(observer.terminal_list().unwrap());
    let stopped = observer.server_stop();
    observer.close().unwrap();
    assert_eq!(
        refreshed.layout.vessels[0].start_pending.as_deref(),
        Some("voyager-start-proof")
    );
    assert!(refused.is_err());
    assert_eq!(home.len(), 1, "only the fresh profile's Home terminal runs");
    assert_eq!(
        terminals.len(),
        1,
        "no other terminal was started, found {:?}",
        operations(&terminals)
    );
    assert_eq!(terminals[0].address, address);
    assert_eq!(
        terminals[0].labels["voyager-operation"],
        "voyager-start-proof"
    );
    assert!(stopped.is_ok());
}

#[cfg(target_os = "linux")]
#[test]
fn a_refused_or_failed_package_operation_does_not_advance_the_package_revision() {
    use std::fs;
    use voyager_app::{client::Client, content::Owner, core::Core};
    use voyager_contract::{Action, Context, Outcome, Request};
    let session = format!("voyager-package-refusals-{}", std::process::id());
    let profile = std::env::temp_dir().join(&session);
    let package = profile.join("vessels/tally");
    fs::create_dir_all(&package).unwrap();
    fs::write(
        package.join("manifest.json"),
        r#"{
  "contract": 1, "id": "tally", "name": "Tally", "version": 1,
  "state": {
    "schema": {"type": "object", "additionalProperties": false, "required": ["count"],
      "properties": {"count": {"type": "number"}}},
    "initial": {"count": 0}
  },
  "actions": {"copy": {"rebase": "always", "effect": [{"op": "set", "path": "count", "value": "count"}]}},
  "view": {"source": "view.vx"}
}"#,
    )
    .unwrap();
    fs::write(package.join("view.vx"), "<column/>").unwrap();
    let client = Client::with_content(
        session.clone(),
        "/tmp".into(),
        Owner::open(&profile).unwrap(),
    );
    let checked = std::panic::catch_unwind(|| {
        let initial = client
            .call(Request {
                request_id: client.request_id(),
                expected_version: 0,
                action: Action::Inspect,
            })
            .unwrap();
        let before = ready(client.workspace_changes(None))
            .unwrap()
            .recv_blocking()
            .unwrap();
        let quiet = ready(client.workspace_changes(Some(before))).unwrap();
        let call = |scope, action| {
            client
                .scoped_call(
                    scope,
                    Request {
                        request_id: client.request_id(),
                        expected_version: initial.version,
                        action,
                    },
                )
                .unwrap()
                .status
        };
        let remove = || Action::RemoveVesselPackage {
            type_id: "tally".into(),
        };
        let restore = || Action::RestoreVesselPackage {
            type_id: "tally".into(),
        };
        let fleet = Context::Fleet {
            id: initial.layout.selected_fleet.clone().unwrap(),
        };
        assert_eq!(call(fleet, remove()), Outcome::Refused);
        assert_eq!(call(Context::Workspace, restore()), Outcome::Refused);
        assert!(package.exists());
        assert_eq!(client.package_revision(), before.package_revision);
        assert!(matches!(
            quiet.try_recv(),
            Err(async_channel::TryRecvError::Empty)
        ));
        assert_eq!(call(Context::Workspace, remove()), Outcome::Applied);
        let removed = quiet.recv_blocking().unwrap();
        assert!(removed.package_revision > before.package_revision);
        assert_eq!(client.package_revision(), removed.package_revision);
        let after = ready(client.workspace_changes(Some(removed))).unwrap();
        assert_eq!(call(Context::Workspace, remove()), Outcome::Refused);
        assert_eq!(client.package_revision(), removed.package_revision);
        assert!(matches!(
            after.try_recv(),
            Err(async_channel::TryRecvError::Empty)
        ));
    });
    let mut cleanup = Core::connect(&session).unwrap();
    let stopped = cleanup.server_stop();
    cleanup.close().unwrap();
    drop(client);
    fs::remove_dir_all(profile).unwrap();
    stopped.unwrap();
    checked.unwrap();
}

#[cfg(target_os = "linux")]
fn tally_client(name: &str) -> (String, std::path::PathBuf, voyager_app::client::Client) {
    use std::fs;
    let session = format!("voyager-{name}-{}", std::process::id());
    let profile = std::env::temp_dir().join(&session);
    let _ = fs::remove_dir_all(&profile);
    let package = profile.join("vessels/tally");
    fs::create_dir_all(&package).unwrap();
    fs::write(
        package.join("manifest.json"),
        r#"{
  "contract": 1, "id": "tally", "name": "Tally", "version": 1,
  "state": {
    "schema": {"type": "object", "additionalProperties": false, "required": ["count"],
      "properties": {"count": {"type": "number"}}},
    "initial": {"count": 0}
  },
  "actions": {"copy": {"rebase": "always", "effect": [{"op": "set", "path": "count", "value": "count"}]}},
  "view": {"source": "view.vx"}
}"#,
    )
    .unwrap();
    fs::write(package.join("view.vx"), "<column/>").unwrap();
    let client = voyager_app::client::Client::with_content(
        session.clone(),
        "/tmp".into(),
        voyager_app::content::Owner::open(&profile).unwrap(),
    );
    (session, profile, client)
}

#[cfg(target_os = "linux")]
fn place_tally(
    client: &voyager_app::client::Client,
    initial: &voyager_contract::Response,
) -> (voyager_contract::Response, voyager_contract::VesselId) {
    use voyager_contract::{
        Action, ContentDestination, Context, Outcome, PlacementInsertion, PlacementOwner, Request,
    };
    let created = client
        .scoped_call(
            Context::Workspace,
            Request {
                request_id: client.request_id(),
                expected_version: initial.version,
                action: Action::CreateVessel {
                    type_id: "tally".into(),
                    launch: None,
                    destination: ContentDestination::Placement {
                        owner: PlacementOwner::Portals {
                            voyage: initial.layout.selected_voyage.clone().unwrap(),
                        },
                        insertion: PlacementInsertion::Empty,
                    },
                },
            },
        )
        .unwrap();
    assert_eq!(created.status, Outcome::Applied, "{:?}", created.message);
    let vessel = created
        .layout
        .vessels
        .iter()
        .find(|vessel| vessel.type_id == "tally")
        .unwrap()
        .id
        .clone();
    (created, vessel)
}

#[cfg(target_os = "linux")]
fn stop_tally_client(
    session: &str,
    profile: &std::path::Path,
    client: voyager_app::client::Client,
) {
    let mut cleanup = voyager_app::core::Core::connect(session).unwrap();
    let stopped = cleanup.server_stop();
    cleanup.close().unwrap();
    drop(client);
    std::fs::remove_dir_all(profile).unwrap();
    stopped.unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn removing_the_placement_of_a_manifest_vessel_leaves_its_data_file_with_the_same_bytes() {
    use std::fs;
    use voyager_app::content::Access;
    use voyager_contract::content::{Request as Content, Response as ContentResponse, Version};
    use voyager_contract::{Action, Context, Outcome, Request};
    let (session, profile, client) = tally_client("placement-data");
    let checked = std::panic::catch_unwind(|| {
        let initial = client
            .call(Request {
                request_id: client.request_id(),
                expected_version: 0,
                action: Action::Inspect,
            })
            .unwrap();
        let (created, vessel) = place_tally(&client, &initial);
        let invoked = client
            .content(
                Access::Agent {
                    scope: Context::Workspace,
                    expected_version: created.version,
                },
                Content::Invoke {
                    version: Version::V1,
                    request_id: client.request_id(),
                    vessel_id: vessel.clone(),
                    expected_revision: "0".into(),
                    action: "copy".into(),
                    args: serde_json::json!({}),
                },
            )
            .unwrap();
        assert!(
            matches!(&*invoked, ContentResponse::Invoked { .. }),
            "{invoked:?}"
        );
        let data = profile.join("data").join(format!("{}.json", vessel.0));
        let saved = fs::read(&data).unwrap();
        let placement = created
            .layout
            .containers()
            .flat_map(|voyage| &voyage.portals)
            .find(|placement| placement.vessel == vessel)
            .unwrap()
            .id
            .clone();
        let removed = client
            .scoped_call(
                Context::Workspace,
                Request {
                    request_id: client.request_id(),
                    expected_version: created.version,
                    action: Action::RemovePlacement {
                        id: placement.clone(),
                    },
                },
            )
            .unwrap();
        assert_eq!(removed.status, Outcome::Applied, "{:?}", removed.message);
        fn shown(layout: &voyager_contract::Layout, id: &voyager_contract::PlacementId) -> bool {
            fn leaf(split: &voyager_contract::Split, id: &voyager_contract::PlacementId) -> bool {
                match split {
                    voyager_contract::Split::Leaf { placement } => placement == id,
                    voyager_contract::Split::Branch { first, second, .. } => {
                        leaf(first, id) || leaf(second, id)
                    }
                }
            }
            layout
                .containers()
                .filter_map(|voyage| voyage.portal_layout.as_ref()?.root.as_ref())
                .any(|root| leaf(root, id))
        }
        assert!(shown(&created.layout, &placement));
        assert!(!shown(&removed.layout, &placement));
        assert_eq!(fs::read(&data).unwrap(), saved);
    });
    stop_tally_client(&session, &profile, client);
    checked.unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn opening_a_manifest_vessel_as_a_terminal_is_refused_and_starts_no_core_terminal() {
    use voyager_app::core::{Core, Error};
    use voyager_contract::{Action, Request};
    let (session, profile, client) = tally_client("manifest-terminal");
    let checked = std::panic::catch_unwind(|| {
        let initial = client
            .call(Request {
                request_id: client.request_id(),
                expected_version: 0,
                action: Action::Inspect,
            })
            .unwrap();
        let (created, vessel) = place_tally(&client, &initial);
        let opened = client.terminal(vessel, "manifest-terminal".into(), created.version);
        assert!(
            matches!(&opened, Err(Error::Rejected { message, .. }) if message == "Content is not a terminal"),
            "{:?}",
            opened.err()
        );
        let mut observer = Core::connect(&session).unwrap();
        let (_, terminals) = split_home(observer.terminal_list().unwrap());
        observer.close().unwrap();
        assert!(
            terminals.is_empty(),
            "no terminal was started, found {:?}",
            operations(&terminals)
        );
    });
    stop_tally_client(&session, &profile, client);
    checked.unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn removing_and_restoring_a_package_keeps_core_terminals_and_every_placement() {
    use voyager_app::core::Core;
    use voyager_contract::{Action, Context, Outcome, Request};
    let (session, profile, client) = tally_client("package-keeps-terminals");
    let checked = std::panic::catch_unwind(|| {
        let inspect = || {
            client
                .call(Request {
                    request_id: client.request_id(),
                    expected_version: 0,
                    action: Action::Inspect,
                })
                .unwrap()
        };
        let initial = inspect();
        let (created, _) = place_tally(&client, &initial);
        let terminal = created.layout.vessels[0].id.clone();
        let viewer = client
            .terminal(terminal.clone(), "package-keeps".into(), created.version)
            .unwrap();
        let before = inspect();
        let address = before
            .layout
            .vessels
            .iter()
            .find(|vessel| vessel.id == terminal)
            .unwrap()
            .backend
            .clone()
            .unwrap();
        let mut observer = Core::connect(&session).unwrap();
        let listed = |observer: &mut Core| {
            observer
                .terminal_list()
                .unwrap()
                .into_iter()
                .map(|terminal| (terminal.address, terminal.state))
                .collect::<Vec<_>>()
        };
        let running = listed(&mut observer);
        assert!(
            running.contains(&(address.0.clone(), "live".into())),
            "{running:?}"
        );
        for action in [
            Action::RemoveVesselPackage {
                type_id: "tally".into(),
            },
            Action::RestoreVesselPackage {
                type_id: "tally".into(),
            },
        ] {
            let moved = client
                .scoped_call(
                    Context::Workspace,
                    Request {
                        request_id: client.request_id(),
                        expected_version: before.version,
                        action,
                    },
                )
                .unwrap();
            assert_eq!(moved.status, Outcome::Applied, "{:?}", moved.message);
            assert_eq!(moved.layout, before.layout);
            let after = listed(&mut observer);
            for kept in &running {
                assert!(after.contains(kept), "{kept:?} missing from {after:?}");
            }
        }
        assert_eq!(inspect().layout, before.layout);
        viewer.ensure_open().unwrap();
        observer.close().unwrap();
    });
    stop_tally_client(&session, &profile, client);
    checked.unwrap();
}

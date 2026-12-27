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

#[cfg(target_os = "linux")]
#[test]
fn a_refused_or_failed_package_operation_does_not_advance_the_package_revision() {
    use std::fs;
    use voyager_app::{
        client::{Client, WorkspaceNotice},
        content::Owner,
        core::Core,
    };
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
        let next_package_notice = |seen: WorkspaceNotice| {
            let mut notice = seen;
            while notice.package_revision == seen.package_revision {
                notice = ready(client.workspace_changes(Some(notice)))
                    .unwrap()
                    .recv_blocking()
                    .unwrap();
            }
            notice
        };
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
        assert_eq!(call(Context::Workspace, remove()), Outcome::Applied);
        let removed = next_package_notice(before);
        assert!(removed.package_revision > before.package_revision);
        assert_eq!(client.package_revision(), removed.package_revision);
        assert_eq!(call(Context::Workspace, remove()), Outcome::Refused);
        assert_eq!(client.package_revision(), removed.package_revision);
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

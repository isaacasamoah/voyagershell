use super::*;
use crate::offered::offered;

#[test]
fn a_vessel_socket_sits_beside_its_core_session_and_names_one_local_terminal() {
    let socket = path("voyager-test", "t7").unwrap();
    assert_eq!(socket.file_name().unwrap(), "t7.sock");
    assert_eq!(
        socket.parent().unwrap(),
        crate::core_endpoint::endpoint("voyager-test").with_file_name("voyager-test.vessels")
    );
    assert!(path("voyager-test", "machine/t7").is_none());
    assert!(path("voyager-test", "../t7").is_none());
    assert!(path("voyager-test", "").is_none());
    assert!(path("default", "t7").is_none());
}

#[test]
fn the_command_offers_only_workspace_arrangement_removal_and_focus() {
    let fleet = voyager_contract::FleetId("fleet-2".into());
    assert!(offered(
        &Action::CreateFleet {
            voyage: voyager_contract::VoyageId("voyage-1".into()),
            name: "Crew".into(),
        },
        false
    ));
    assert!(offered(&Action::SelectFleet { id: fleet.clone() }, false));
    assert!(!offered(&Action::CloseFleet { id: fleet }, false));
    assert!(offered(
        &Action::RemovePlacement {
            id: voyager_contract::PlacementId("placement-3".into()),
        },
        false
    ));
    assert!(!offered(
        &Action::SetPlacementHidden {
            id: voyager_contract::PlacementId("placement-3".into()),
            hidden: true,
        },
        false
    ));
}

#[test]
fn a_rename_is_offered_to_every_vessel_whatever_it_renames() {
    let targets = [
        voyager_contract::RenameTarget::Voyage {
            id: voyager_contract::VoyageId("voyage-1".into()),
        },
        voyager_contract::RenameTarget::Fleet {
            id: voyager_contract::FleetId("fleet-2".into()),
        },
        voyager_contract::RenameTarget::Vessel {
            id: voyager_contract::PlacementId("placement-3".into()),
        },
        voyager_contract::RenameTarget::Portal {
            id: voyager_contract::PlacementId("placement-3".into()),
        },
    ];
    for target in targets {
        let rename = Action::Rename {
            target: target.clone(),
            name: "Review".into(),
        };
        assert!(offered(&rename, false), "{target:?}");
        assert!(offered(&rename, true), "{target:?}");
    }
}

pub(super) fn recorded() -> (Call, Arc<std::sync::Mutex<Vec<Action>>>) {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    let call: Call = Arc::new(move |_, _, request: Request| {
        log.lock().unwrap().push(request.action.clone());
        Ok(Response {
            request_id: request.request_id,
            status: voyager_contract::Outcome::Applied,
            version: 2,
            layout: Arc::new(Layout::default()),
            fresh: false,
            created_workspace: false,
            created_vessels: Vec::new(),
            message: None,
            close_plan: None,
        })
    });
    (call, seen)
}

pub(super) fn dock_line() -> String {
    serde_json::to_string(&SocketRequest::Workspace {
        request: Box::new(Request {
            request_id: "dock-1".into(),
            expected_version: 1,
            action: Action::Dock {
                context: voyager_contract::Context::Workspace,
            },
        }),
    })
    .unwrap()
}

pub(super) struct Refusing;

impl Tools for Refusing {
    fn vessel(&self, _: VesselRequest) -> Result<Arc<content::Response>, CallError> {
        Err(CallError::Rejected("stand-in".into()))
    }

    fn worktree(&self, _: worktree::Request) -> Result<Arc<worktree::Response>, CallError> {
        Err(CallError::Rejected("stand-in".into()))
    }
}

pub(super) fn services(call: &Call) -> Services {
    Services {
        call: call.clone(),
        activities: Arc::new(Default::default),
        tools: Arc::new(Refusing),
        profile: None,
        settings: crate::settings::Store::unbound(),
        bus: crate::bus::Bus::open(None, "voyager-test"),
    }
}

pub(super) fn terminal(id: &str) -> CoreTerminalId {
    CoreTerminalId(id.into())
}

#[test]
fn dock_is_refused_from_every_terminal_while_nothing_is_bound() {
    let (call, seen) = recorded();
    let binding = Binding::unbound();
    let vessel = VesselId("vessel-1".into());
    for id in ["t8", "t9"] {
        let reply = answer(
            &services(&call),
            &binding,
            &Mutex::default(),
            &Replies::default(),
            &vessel,
            &terminal(id),
            &dock_line(),
        );
        assert!(matches!(reply, SocketReply::Refused { .. }), "{id}");
    }
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn rebinding_withdraws_the_dock_from_the_previous_terminal() {
    let (call, seen) = recorded();
    let binding = Binding::unbound();
    binding.bind(terminal("t8")).unwrap();
    binding.bind(terminal("t12")).unwrap();
    let reply = answer(
        &services(&call),
        &binding,
        &Mutex::default(),
        &Replies::default(),
        &VesselId("vessel-1".into()),
        &terminal("t8"),
        &dock_line(),
    );
    assert!(matches!(reply, SocketReply::Refused { .. }));
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn a_fleet_with_a_first_vessel_is_offered_only_to_the_bound_terminal() {
    let (call, seen) = recorded();
    let binding = Binding::unbound();
    binding.bind(terminal("t8")).unwrap();
    let line = serde_json::to_string(&SocketRequest::Workspace {
        request: Box::new(Request {
            request_id: "fleet-1".into(),
            expected_version: 1,
            action: Action::CreateFleetWithVessel {
                voyage: voyager_contract::VoyageId("voyage-1".into()),
                name: "Review".into(),
                source: voyager_contract::DirectorySource::Voyage {
                    voyage_id: voyager_contract::VoyageId("voyage-1".into()),
                    cwd: "/tmp".into(),
                },
                type_id: "terminal".into(),
                launch: None,
            },
        }),
    })
    .unwrap();
    let vessel = VesselId("vessel-1".into());
    let refused = answer(
        &services(&call),
        &binding,
        &Mutex::default(),
        &Replies::default(),
        &vessel,
        &terminal("t9"),
        &line,
    );
    assert_eq!(
        refused,
        SocketReply::Refused {
            message: FLEET_WITH_VESSEL_NOT_OFFERED.into()
        }
    );
    assert!(seen.lock().unwrap().is_empty());
    let accepted = answer(
        &services(&call),
        &binding,
        &Mutex::default(),
        &Replies::default(),
        &vessel,
        &terminal("t8"),
        &line,
    );
    assert!(matches!(accepted, SocketReply::Workspace { .. }));
    assert!(matches!(
        seen.lock().unwrap().as_slice(),
        [Action::CreateFleetWithVessel { .. }]
    ));
}

#[test]
fn the_other_offered_operations_do_not_depend_on_the_binding() {
    let (call, seen) = recorded();
    let line = serde_json::to_string(&SocketRequest::Workspace {
        request: Box::new(Request {
            request_id: "inspect-1".into(),
            expected_version: 0,
            action: Action::Inspect,
        }),
    })
    .unwrap();
    let reply = answer(
        &services(&call),
        &Binding::unbound(),
        &Mutex::default(),
        &Replies::default(),
        &VesselId("vessel-1".into()),
        &terminal("t9"),
        &line,
    );
    assert!(matches!(reply, SocketReply::Workspace { .. }));
    assert_eq!(seen.lock().unwrap().len(), 1);
}

pub(super) fn answering(layout: Layout) -> Call {
    let layout = Arc::new(layout);
    Arc::new(move |_, _, request| {
        Ok(Response {
            request_id: request.request_id,
            status: voyager_contract::Outcome::Applied,
            version: 1,
            layout: layout.clone(),
            fresh: true,
            created_workspace: false,
            created_vessels: Vec::new(),
            message: None,
            close_plan: None,
        })
    })
}

pub(super) fn workspace() -> Layout {
    let mut model = crate::workspace::Model::default();
    model
        .apply(Action::CreateVoyage {
            name: "Alpha".into(),
            cwd: "/alpha".into(),
        })
        .unwrap();
    model.layout
}

fn ask(call: &Call, turns: &Mutex<TurnLedger>, vessel: &VesselId, line: &str) -> SocketReply {
    let binding = Binding::unbound();
    binding.bind(CoreTerminalId("t1".into())).unwrap();
    answer(
        &services(call),
        &binding,
        turns,
        &Replies::default(),
        vessel,
        &CoreTerminalId("t1".into()),
        line,
    )
}

#[test]
fn the_turn_after_a_spoken_focus_read_is_spoken_and_typed_ones_are_not() {
    use crate::spoken::Kind;
    let call = answering(workspace());
    let turns = Mutex::new(TurnLedger::default());
    let voyager = VesselId("voyager".into());

    ask(&call, &turns, &voyager, r#"{"command":"focus"}"#);
    assert_eq!(
        turns.lock().unwrap().observe(&voyager, "typed-1"),
        Kind::Typed
    );

    turns.lock().unwrap().sent(&voyager, "[spoken] spoken-1");
    let reply = ask(
        &call,
        &turns,
        &voyager,
        r#"{"command":"focus","prompt":"spoken-1","text":"[spoken] spoken-1"}"#,
    );
    assert!(matches!(reply, SocketReply::Focus { .. }));
    assert_eq!(
        turns.lock().unwrap().observe(&voyager, "spoken-1"),
        Kind::Spoken
    );

    ask(&call, &turns, &voyager, r#"{"command":"focus"}"#);
    assert_eq!(
        turns.lock().unwrap().observe(&voyager, "note-1"),
        Kind::Typed
    );
    assert_eq!(
        turns.lock().unwrap().observe(&voyager, "spoken-1"),
        Kind::Spoken
    );
}

#[test]
fn a_refused_spoken_focus_read_marks_nothing() {
    use crate::spoken::Kind;
    let refused: Call =
        Arc::new(|_, _, request| Err(Unanswered::refused(request.request_id, "no".into())));
    let turns = Mutex::new(TurnLedger::default());
    let voyager = VesselId("voyager".into());
    turns.lock().unwrap().sent(&voyager, "[spoken] turn-1");
    let reply = ask(
        &refused,
        &turns,
        &voyager,
        r#"{"command":"focus","prompt":"turn-1","text":"[spoken] turn-1"}"#,
    );
    assert!(matches!(reply, SocketReply::Workspace { .. }));
    assert_eq!(
        turns.lock().unwrap().observe(&voyager, "turn-1"),
        Kind::Typed
    );
}

#[test]
fn a_spoken_mark_from_one_vessel_never_marks_another_vessels_turn() {
    use crate::spoken::Kind;
    let call = answering(workspace());
    let turns = Mutex::new(TurnLedger::default());
    turns
        .lock()
        .unwrap()
        .sent(&VesselId("crew".into()), "[spoken] turn-1");
    ask(
        &call,
        &turns,
        &VesselId("crew".into()),
        r#"{"command":"focus","prompt":"turn-1","text":"[spoken] turn-1"}"#,
    );
    assert_eq!(
        turns
            .lock()
            .unwrap()
            .observe(&VesselId("voyager".into()), "turn-1"),
        Kind::Typed
    );
}

fn reply_line(event: serde_json::Value) -> String {
    serde_json::json!({"command":"reply","event":event}).to_string()
}

#[test]
fn a_typed_claude_prompt_with_an_id_is_recorded_as_typed_never_as_app() {
    use crate::spoken::Kind;
    let call = answering(workspace());
    let turns = Mutex::new(TurnLedger::default());
    let voyager = VesselId("voyager".into());
    ask(
        &call,
        &turns,
        &voyager,
        r#"{"command":"focus","prompt":"typed-1"}"#,
    );
    assert_eq!(
        turns.lock().unwrap().observe(&voyager, "typed-1"),
        Kind::Typed
    );
}

#[test]
fn a_spoken_claude_prompt_with_an_id_is_recorded_as_spoken_never_as_app() {
    use crate::spoken::Kind;
    let call = answering(workspace());
    let turns = Mutex::new(TurnLedger::default());
    let voyager = VesselId("voyager".into());
    turns.lock().unwrap().sent(&voyager, "[spoken] spoken-1");
    ask(
        &call,
        &turns,
        &voyager,
        r#"{"command":"focus","prompt":"spoken-1","text":"[spoken] spoken-1"}"#,
    );
    assert_eq!(
        turns.lock().unwrap().observe(&voyager, "spoken-1"),
        Kind::Spoken
    );
}

#[test]
fn a_claude_app_prompt_and_its_ready_reply_are_never_spoken_or_noted_in_the_chat() {
    use crate::spoken::Kind;
    use crate::voice::reply::{Line, Watcher};
    use crate::voice::speech::Standing;
    let call = answering(workspace());
    let turns = Mutex::new(TurnLedger::default());
    let replies = Replies::default();
    let voyager = VesselId("voyager".into());
    let binding = Binding::unbound();
    binding.bind(CoreTerminalId("t1".into())).unwrap();
    let send = |line: &str| {
        answer(
            &services(&call),
            &binding,
            &turns,
            &replies,
            &voyager,
            &CoreTerminalId("t1".into()),
            line,
        )
    };
    turns.lock().unwrap().sent(&voyager, "[app] app-1");
    let focus = send(r#"{"command":"focus","prompt":"app-1","text":"[app] app-1"}"#);
    assert!(matches!(focus, SocketReply::Focus { .. }));
    send(&reply_line(serde_json::json!(
        {"kind":"text","turn":"app-1","message":"m1","index":0,"last":true,"text":"[vy] ready"}
    )));
    send(&reply_line(
        serde_json::json!({"kind":"turn-end","turn":"app-1","text":"[vy] ready"}),
    ));
    assert_eq!(turns.lock().unwrap().observe(&voyager, "app-1"), Kind::App);
    let seen = replies.snapshot().turns;
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].kind, Kind::App);
    assert!(!seen[0].in_chat);
    let lines = Watcher::default().lines(&seen, || Some(Standing::Idle));
    assert!(lines.iter().all(|line| !matches!(line, Line::Reply { .. })));
    assert!(lines.is_empty());
}

#[test]
fn a_claude_app_prompt_leaves_the_queued_spoken_requests_alone() {
    use crate::spoken::Kind;
    let call = answering(workspace());
    let turns = Mutex::new(TurnLedger::default());
    let voyager = VesselId("voyager".into());
    for text in ["[spoken] s1", "[spoken] s1", "[app] app-1"] {
        turns.lock().unwrap().sent(&voyager, text);
    }
    for _ in 0..2 {
        ask(
            &call,
            &turns,
            &voyager,
            r#"{"command":"focus","prompt":"s1","text":"[spoken] s1"}"#,
        );
    }
    ask(
        &call,
        &turns,
        &voyager,
        r#"{"command":"focus","prompt":"app-1","text":"[app] app-1"}"#,
    );
    assert_eq!(
        turns.lock().unwrap().observe(&voyager, "later"),
        Kind::Spoken
    );
}

fn ask_with(call: &Call, replies: &Replies, line: &str) -> SocketReply {
    let binding = Binding::unbound();
    binding.bind(CoreTerminalId("t1".into())).unwrap();
    let turns = Mutex::new(TurnLedger::default());
    let request: serde_json::Value = serde_json::from_str(line).unwrap();
    if let Some(text) = request["text"].as_str() {
        turns
            .lock()
            .unwrap()
            .sent(&VesselId("voyager".into()), text);
    }
    answer(
        &services(call),
        &binding,
        &turns,
        replies,
        &VesselId("voyager".into()),
        &CoreTerminalId("t1".into()),
        line,
    )
}

#[test]
fn every_focus_read_from_voyager_records_its_prompt_as_arrived() {
    let call = answering(workspace());
    let replies = Replies::default();
    ask_with(&call, &replies, r#"{"command":"focus","prompt":"typed-1"}"#);
    assert_eq!(replies.arrivals(), 1);
    assert!(!replies.latest_ended());
    ask_with(
        &call,
        &replies,
        r#"{"command":"focus","prompt":"spoken-1","text":"[spoken] spoken-1"}"#,
    );
    assert_eq!(replies.arrivals(), 2);
    replies.accept(voyager_contract::reply::ReplyEvent::TurnEnd {
        turn: "spoken-1".into(),
        text: "[vy] Done.".into(),
    });
    assert!(replies.latest_ended());
}

#[test]
fn only_a_spoken_focus_read_starts_the_persons_spoken_turn() {
    let call = answering(workspace());
    let replies = Replies::default();
    ask_with(&call, &replies, r#"{"command":"focus","prompt":"typed-1"}"#);
    ask_with(&call, &replies, r#"{"command":"focus"}"#);
    assert!(!replies.spoken_turn_running());
    ask_with(
        &call,
        &replies,
        r#"{"command":"focus","prompt":"spoken-1","text":"[spoken] spoken-1"}"#,
    );
    assert!(replies.spoken_turn_running());
}

#[test]
fn voyagers_own_dock_read_is_not_an_arrival_and_never_holds_a_restart() {
    let call = answering(workspace());
    let replies = Replies::default();
    let restart = crate::client::Restart::new(replies.clone());
    ask_with(&call, &replies, r#"{"command":"focus"}"#);
    assert_eq!(replies.arrivals(), 0);
    assert!(restart.prompts_settled());
}

#[test]
fn a_prompt_whose_focus_read_fails_still_counts_as_arrived() {
    let refused: Call =
        Arc::new(|_, _, request| Err(Unanswered::refused(request.request_id, "no".into())));
    let replies = Replies::default();
    let reply = ask_with(
        &refused,
        &replies,
        r#"{"command":"focus","prompt":"turn-1","text":"[spoken] turn-1"}"#,
    );
    assert!(matches!(reply, SocketReply::Workspace { .. }));
    assert_eq!(replies.arrivals(), 1);
}

#[test]
fn voyagers_reply_text_arrives_through_its_socket_and_never_through_the_owner_queue() {
    let (call, seen) = recorded();
    let replies = Replies::default();
    let reply = ask_with(
        &call,
        &replies,
        &reply_line(serde_json::json!(
            {"kind":"text","turn":"turn-1","message":"m1","index":0,"last":true,"text":"Done."}
        )),
    );
    assert_eq!(reply, SocketReply::Noted);
    assert!(seen.lock().unwrap().is_empty());
    let turns = replies.snapshot().turns;
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].messages[0].text, "Done.");
}

fn recording(call: &Call) -> (PathBuf, Services) {
    let profile = std::env::temp_dir().join(format!(
        "voyager-send-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir_all(&profile).unwrap();
    let services = Services {
        bus: crate::bus::Bus::open(Some(&profile), "voyager-test"),
        ..services(call)
    };
    (profile, services)
}

fn sent(services: &Services, id: &str, draft: &str) -> SocketReply {
    let line = format!(r#"{{"command":"send","request":{{"requestId":"{id}","draft":{draft}}}}}"#);
    answer(
        services,
        &Binding::unbound(),
        &Mutex::default(),
        &Replies::default(),
        &VesselId("vessel-1".into()),
        &terminal("t9"),
        &line,
    )
}

const PLAN: &str =
    r#"{"say":{"kind":"plan","id":"p","title":"T","items":[{"id":"a","text":"A"}]}}"#;

#[test]
fn the_socket_refuses_an_entry_with_no_kind_its_own_sender_or_no_proof() {
    let (call, _) = recorded();
    let (profile, services) = recording(&call);
    let plan = sent(&services, "plan", PLAN);
    assert!(matches!(plan, SocketReply::Sent { .. }), "{plan:?}");
    for (draft, reason) in [
        (r#"{"say":{"plan":"p"}}"#, "missing field `kind`"),
        (
            r#"{"say":{"kind":"finish","plan":"p"},"from":"voyager"}"#,
            "unknown field `from`",
        ),
        (
            r#"{"say":{"kind":"step","plan":"p","item":"a","now":{"is":"done"}}}"#,
            "missing field `proof`",
        ),
    ] {
        let reply = sent(&services, "bad", draft);
        assert!(
            matches!(&reply, SocketReply::Refused { message } if message.contains(reason)),
            "{draft}: {reply:?}"
        );
    }
    let (plans, _) = services.bus.plans(None).unwrap();
    assert_eq!(plans[0].tally().open, 1);
    std::fs::remove_dir_all(profile).unwrap();
}

#[test]
fn a_save_that_may_have_landed_is_answered_as_uncertain() {
    let (call, _) = recorded();
    let (profile, services) = recording(&call);
    sent(&services, "plan", PLAN);
    let record = profile.join("record");
    let month = std::fs::read_dir(record).unwrap().next().unwrap();
    let month = month.unwrap().path();
    std::fs::remove_file(&month).unwrap();
    std::os::unix::fs::symlink("/dev/full", &month).unwrap();
    let reply = sent(
        &services,
        "finish",
        r#"{"say":{"kind":"finish","plan":"p"}}"#,
    );
    assert!(
        matches!(&reply, SocketReply::Uncertain { message } if message.contains("Run voyager agents p before")),
        "{reply:?}"
    );
    std::fs::remove_dir_all(profile).unwrap();
}

#[test]
fn a_send_is_signed_by_the_terminal_it_came_from_and_never_reaches_core() {
    let (call, seen) = recorded();
    let (profile, services) = recording(&call);
    let mut model = crate::workspace::Model::default();
    model
        .apply(Action::CreateVoyage {
            name: "Work".into(),
            cwd: "/work".into(),
        })
        .unwrap();
    let shell = model.layout.voyages[0].fleets[0].placements[0].clone();
    services.bus.follow(&Arc::new(model.layout));
    let binding = Binding::unbound();
    binding.bind(terminal("t8")).unwrap();
    let ask = |from: &str, line: &str| {
        answer(
            &services,
            &binding,
            &Mutex::default(),
            &Replies::default(),
            &shell.vessel,
            &terminal(from),
            line,
        )
    };
    for (from, plan) in [("t9", "mine"), ("t8", "voyagers")] {
        let line = format!(
            r#"{{"command":"send","request":{{"requestId":"{plan}","draft":{{"say":{{"kind":"plan","id":"{plan}","title":"T","items":[]}}}}}}}}"#
        );
        assert!(
            matches!(ask(from, &line), SocketReply::Sent { .. }),
            "{plan}"
        );
    }
    let SocketReply::Agents { plans, unread } = ask("t9", r#"{"command":"agents"}"#) else {
        panic!("agents was not answered with plans");
    };
    let owners: Vec<(&str, Sender)> = plans
        .iter()
        .map(|plan| (plan.id.as_str(), plan.owner.clone()))
        .collect();
    assert_eq!(unread, 0);
    assert_eq!(
        owners,
        [
            ("voyagers", Sender::Voyager),
            (
                "mine",
                Sender::Vessel(voyager_contract::bus::VesselSender {
                    vessel: shell.vessel.clone(),
                    session: voyager_contract::bus::SessionName("voyager-test".into()),
                    name: Some(shell.name.clone().try_into().unwrap()),
                })
            ),
        ]
    );
    assert!(matches!(
        ask("t9", r#"{"command":"agents","named":"nobody"}"#),
        SocketReply::Refused { .. }
    ));
    assert!(seen.lock().unwrap().is_empty());
    std::fs::remove_dir_all(profile).unwrap();
}

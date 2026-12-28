use super::tests::{answering, recorded, services, terminal, workspace};
use super::*;
use voyager_contract::ContentDestination;
use voyager_principles::serves;

fn workspace_line(id: &str, action: Action) -> String {
    serde_json::to_string(&SocketRequest::Workspace {
        request: Box::new(Request {
            request_id: id.into(),
            expected_version: 1,
            action,
        }),
    })
    .unwrap()
}

fn create_vessel(owner: PlacementOwner) -> Action {
    Action::CreateVessel {
        type_id: "terminal".into(),
        destination: ContentDestination::Placement {
            owner,
            insertion: voyager_contract::PlacementInsertion::Empty,
        },
        launch: None,
    }
}

fn in_current_fleet() -> Action {
    create_vessel(PlacementOwner::Fleet {
        id: voyager_contract::FleetId("fleet-2".into()),
    })
}

fn beside(owner: PlacementOwner) -> Action {
    Action::CreateVessel {
        type_id: "terminal".into(),
        destination: ContentDestination::Placement {
            owner,
            insertion: voyager_contract::PlacementInsertion::Beside {
                id: voyager_contract::PlacementId("placement-3".into()),
                side: voyager_contract::Side::Right,
            },
        },
        launch: None,
    }
}

fn beside_in_fleet() -> Action {
    beside(PlacementOwner::Fleet {
        id: voyager_contract::FleetId("fleet-2".into()),
    })
}

fn beside_in_portals() -> Action {
    beside(PlacementOwner::Portals {
        voyage: voyager_contract::VoyageId("voyage-1".into()),
    })
}

fn resize() -> Action {
    Action::ResizePlacementSplit {
        owner: PlacementOwner::Fleet {
            id: voyager_contract::FleetId("fleet-2".into()),
        },
        path: Vec::new(),
        share: voyager_contract::SplitShare::try_from(4000).unwrap(),
    }
}

fn maximize(maximized: bool) -> Action {
    Action::SetPlacementMaximized {
        id: voyager_contract::PlacementId("placement-3".into()),
        maximized,
    }
}

#[test]
fn creating_a_vessel_with_no_placement_to_sit_beside_and_maximizing_one_are_offered_only_to_the_bound_terminal()
 {
    let cases = [
        ("create-vessel", in_current_fleet(), VESSEL_NOT_OFFERED),
        ("maximize", maximize(true), MAXIMIZE_NOT_OFFERED),
        ("restore", maximize(false), MAXIMIZE_NOT_OFFERED),
        ("resize", resize(), RESIZE_NOT_OFFERED),
    ];
    for (name, action, refusal) in cases {
        let (call, seen) = recorded();
        let binding = Binding::unbound();
        binding.bind(terminal("t8")).unwrap();
        let line = workspace_line(name, action.clone());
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
                message: refusal.into()
            },
            "{name}"
        );
        assert!(seen.lock().unwrap().is_empty(), "{name}");
        let accepted = answer(
            &services(&call),
            &binding,
            &Mutex::default(),
            &Replies::default(),
            &vessel,
            &terminal("t8"),
            &line,
        );
        assert!(
            matches!(
                accepted,
                SocketReply::Workspace {
                    reply: Reply::Answered(_)
                }
            ),
            "{name}"
        );
        assert_eq!(seen.lock().unwrap().as_slice(), [action], "{name}");
    }
}

#[test]
fn creating_a_vessel_and_maximizing_are_refused_from_every_terminal_while_nothing_is_bound() {
    let (call, seen) = recorded();
    let binding = Binding::unbound();
    for action in [
        in_current_fleet(),
        maximize(true),
        maximize(false),
        resize(),
    ] {
        let line = workspace_line("unbound", action);
        for id in ["t8", "t9"] {
            let reply = answer(
                &services(&call),
                &binding,
                &Mutex::default(),
                &Replies::default(),
                &VesselId("vessel-1".into()),
                &terminal(id),
                &line,
            );
            assert!(matches!(reply, SocketReply::Refused { .. }), "{id}");
        }
    }
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn voyager_may_also_create_a_vessel_as_a_portal() {
    let (call, seen) = recorded();
    let binding = Binding::unbound();
    binding.bind(terminal("t8")).unwrap();
    let portal = create_vessel(PlacementOwner::Portals {
        voyage: voyager_contract::VoyageId("voyage-1".into()),
    });
    let reply = answer(
        &services(&call),
        &binding,
        &Mutex::default(),
        &Replies::default(),
        &VesselId("vessel-1".into()),
        &terminal("t8"),
        &workspace_line("portal-1", portal.clone()),
    );
    assert!(matches!(
        reply,
        SocketReply::Workspace {
            reply: Reply::Answered(_)
        }
    ));
    assert_eq!(seen.lock().unwrap().as_slice(), [portal]);
}

#[test]
fn any_vessel_may_create_a_vessel_beside_a_placement_of_a_fleet() {
    for (name, bound, caller) in [
        ("nothing bound", false, "t9"),
        ("another terminal", true, "t9"),
        ("the bound terminal", true, "t8"),
    ] {
        let (call, seen) = recorded();
        let binding = Binding::unbound();
        if bound {
            binding.bind(terminal("t8")).unwrap();
        }
        let reply = answer(
            &services(&call),
            &binding,
            &Mutex::default(),
            &Replies::default(),
            &VesselId("vessel-1".into()),
            &terminal(caller),
            &workspace_line(name, beside_in_fleet()),
        );
        assert!(
            matches!(
                reply,
                SocketReply::Workspace {
                    reply: Reply::Answered(_)
                }
            ),
            "{name}"
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [beside_in_fleet()],
            "{name}"
        );
    }
}

#[test]
fn a_vessel_other_than_voyager_is_offered_inspect_rename_the_moves_and_select_voyage() {
    use voyager_contract::{FleetId, PlacementId, RenameTarget, Side, VoyageId};
    let actions = [
        Action::Inspect,
        Action::Rename {
            target: RenameTarget::Voyage {
                id: VoyageId("voyage-1".into()),
            },
            name: "Crew".into(),
        },
        Action::MoveVoyage {
            id: VoyageId("voyage-1".into()),
            target: VoyageId("voyage-2".into()),
            before: true,
        },
        Action::MoveFleet {
            id: FleetId("fleet-2".into()),
            target: FleetId("fleet-3".into()),
            before: false,
        },
        Action::MovePlacement {
            id: PlacementId("placement-3".into()),
            target: PlacementId("placement-4".into()),
            side: Side::Left,
        },
        Action::SelectVoyage {
            id: VoyageId("voyage-2".into()),
        },
    ];
    for bound in [false, true] {
        for action in &actions {
            let (call, seen) = recorded();
            let binding = Binding::unbound();
            if bound {
                binding.bind(terminal("t8")).unwrap();
            }
            let reply = answer(
                &services(&call),
                &binding,
                &Mutex::default(),
                &Replies::default(),
                &VesselId("vessel-1".into()),
                &terminal("t9"),
                &workspace_line("offered", action.clone()),
            );
            assert!(
                matches!(
                    reply,
                    SocketReply::Workspace {
                        reply: Reply::Answered(_)
                    }
                ),
                "{action:?} with bound={bound}: {reply:?}"
            );
            assert_eq!(
                seen.lock().unwrap().as_slice(),
                std::slice::from_ref(action),
                "{action:?} with bound={bound}"
            );
        }
    }
}

#[test]
fn a_vessel_other_than_voyager_creating_with_no_placement_to_sit_beside_is_told_to_place_beside() {
    let (call, seen) = recorded();
    let binding = Binding::unbound();
    binding.bind(terminal("t8")).unwrap();
    let portal_beside = beside_in_portals();
    for (name, action) in [
        ("empty insertion", in_current_fleet()),
        ("portal beside", portal_beside.clone()),
    ] {
        let reply = answer(
            &services(&call),
            &binding,
            &Mutex::default(),
            &Replies::default(),
            &VesselId("vessel-1".into()),
            &terminal("t9"),
            &workspace_line(name, action),
        );
        assert_eq!(
            reply,
            SocketReply::Refused {
                message: VESSEL_NOT_OFFERED.into()
            },
            "{name}"
        );
    }
    assert!(VESSEL_NOT_OFFERED.contains("beside a placement of a Fleet"));
    let reply = answer(
        &services(&call),
        &binding,
        &Mutex::default(),
        &Replies::default(),
        &VesselId("vessel-1".into()),
        &terminal("t8"),
        &workspace_line("voyager-portal-beside", portal_beside.clone()),
    );
    assert!(matches!(
        reply,
        SocketReply::Workspace {
            reply: Reply::Answered(_)
        }
    ));
    assert_eq!(seen.lock().unwrap().as_slice(), [portal_beside]);
}

#[test]
fn overview_shows_the_whole_layout_to_voyager_and_to_any_other_caller_alike_and_status_is_unchanged()
 {
    use super::tests::{answering, workspace};
    use voyager_contract::socket::Overview;
    let layout = workspace();
    let own = layout.voyages[0].fleets[0].placements[0].vessel.clone();
    let call = answering(layout);
    let binding = Binding::unbound();
    binding.bind(terminal("t8")).unwrap();
    let ask = |vessel: &VesselId, address: &str, command: &str| {
        answer(
            &services(&call),
            &binding,
            &Mutex::default(),
            &Replies::default(),
            vessel,
            &terminal(address),
            command,
        )
    };
    let overview = |vessel: &VesselId, address: &str| -> Overview {
        match ask(vessel, address, r#"{"command":"overview"}"#) {
            SocketReply::Overview { overview } => overview,
            other => panic!("overview was not answered: {other:?}"),
        }
    };
    let voyager = overview(&own, "t8");
    let other = overview(&VesselId("another".into()), "t9");
    let pieces = |overview: &Overview| {
        overview
            .voyages
            .iter()
            .flat_map(|voyage| &voyage.fleets)
            .flat_map(|fleet| &fleet.pieces)
            .map(|piece| (piece.placement.clone(), piece.you))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        pieces(&voyager)
            .iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>(),
        pieces(&other).iter().map(|(id, _)| id).collect::<Vec<_>>()
    );
    assert!(pieces(&voyager).iter().any(|(_, you)| *you));
    assert!(pieces(&other).iter().all(|(_, you)| !*you));
    let SocketReply::Status { status } = ask(&own, "t8", r#"{"command":"status"}"#) else {
        panic!("status was not answered");
    };
    assert_eq!(voyager.status, status);
    assert!(
        status
            .placements
            .iter()
            .all(|placement| placement.name == "Terminal 1")
    );
}

type Scoped = Arc<Mutex<Vec<(Option<Context>, Action)>>>;

fn scoped() -> (Call, Scoped) {
    let seen: Scoped = Arc::default();
    let log = seen.clone();
    let call: Call = Arc::new(move |_, scope, request: Request| {
        log.lock().unwrap().push((scope, request.action.clone()));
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

fn ask_line(call: &Call, tools: Arc<dyn Tools>, caller: &str, line: &str) -> SocketReply {
    let binding = Binding::unbound();
    binding.bind(terminal("t8")).unwrap();
    answer(
        &Services {
            tools,
            ..services(call)
        },
        &binding,
        &Mutex::default(),
        &Replies::default(),
        &VesselId("vessel-1".into()),
        &terminal(caller),
        line,
    )
}

fn voyager_only_actions() -> Vec<Action> {
    vec![
        Action::Home,
        Action::SetSidebar { collapsed: true },
        Action::CreateVoyage {
            name: "Research".into(),
            cwd: "/work".into(),
        },
        Action::CloseVoyage {
            id: voyager_contract::VoyageId("voyage-1".into()),
        },
        Action::CloseFleet {
            id: voyager_contract::FleetId("fleet-2".into()),
        },
        Action::SetPlacementHidden {
            id: voyager_contract::PlacementId("placement-3".into()),
            hidden: true,
        },
    ]
}

#[test]
fn the_bound_voyager_is_offered_every_action_but_focus_and_the_persons_confirmations_at_whole_workspace_scope()
 {
    for action in voyager_only_actions() {
        let (call, seen) = scoped();
        let line = workspace_line("voyager-1", action.clone());
        let refused = ask_line(&call, Arc::new(super::tests::Refusing), "t9", &line);
        assert_eq!(
            refused,
            SocketReply::Refused {
                message: not_offered()
            },
            "{action:?}"
        );
        assert!(seen.lock().unwrap().is_empty(), "{action:?}");
        let accepted = ask_line(&call, Arc::new(super::tests::Refusing), "t8", &line);
        assert!(
            matches!(
                accepted,
                SocketReply::Workspace {
                    reply: Reply::Answered(_)
                }
            ),
            "{action:?}"
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [(Some(Context::Workspace), action.clone())],
            "{action:?}"
        );
    }
}

#[test]
fn another_vessels_workspace_calls_keep_no_scope() {
    let (call, seen) = scoped();
    let line = workspace_line("other-1", beside_in_fleet());
    ask_line(&call, Arc::new(super::tests::Refusing), "t9", &line);
    assert_eq!(seen.lock().unwrap().as_slice(), [(None, beside_in_fleet())]);
}

#[test]
fn focus_vessel_is_refused_even_to_voyager_and_points_to_peek() {
    let (call, seen) = scoped();
    let focus = Action::FocusVessel {
        id: voyager_contract::PlacementId("placement-3".into()),
    };
    for caller in ["t8", "t9"] {
        let reply = ask_line(
            &call,
            Arc::new(super::tests::Refusing),
            caller,
            &workspace_line("focus-1", focus.clone()),
        );
        assert_eq!(
            reply,
            SocketReply::Refused {
                message: FOCUS_NOT_OFFERED.into()
            },
            "{caller}"
        );
    }
    assert!(FOCUS_NOT_OFFERED.contains("voyager do peek"));
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn peek_is_an_inspect_of_its_target_offered_only_to_voyager() {
    let (call, seen) = scoped();
    let target = Context::Fleet {
        id: voyager_contract::FleetId("fleet-2".into()),
    };
    let line = serde_json::to_string(&SocketRequest::Peek {
        target: target.clone(),
    })
    .unwrap();
    assert_eq!(
        ask_line(&call, Arc::new(super::tests::Refusing), "t9", &line),
        SocketReply::Refused {
            message: PEEK_NOT_OFFERED.into()
        }
    );
    assert!(seen.lock().unwrap().is_empty());
    let reply = ask_line(&call, Arc::new(super::tests::Refusing), "t8", &line);
    assert!(matches!(
        reply,
        SocketReply::Workspace {
            reply: Reply::Answered(_)
        }
    ));
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [(Some(target), Action::Inspect)]
    );
}

#[derive(Default)]
struct Recording {
    vessels: Mutex<Vec<VesselRequest>>,
    worktrees: Mutex<Vec<worktree::Request>>,
    fail: Option<CallError>,
}

impl Tools for Recording {
    fn vessel(&self, request: VesselRequest) -> Result<Arc<content::Response>, CallError> {
        self.vessels.lock().unwrap().push(request.clone());
        if let Some(error) = &self.fail {
            return Err(error.clone());
        }
        Ok(Arc::new(content::Response::Rejected {
            version: content::Version::V1,
            request_id: request.request_id,
            vessel_id: VesselId("vessel-4".into()),
            expected_revision: None,
            message: "stand-in".into(),
        }))
    }

    fn worktree(&self, request: worktree::Request) -> Result<Arc<worktree::Response>, CallError> {
        self.worktrees.lock().unwrap().push(request.clone());
        if let Some(error) = &self.fail {
            return Err(error.clone());
        }
        Ok(Arc::new(worktree::Response {
            request_id: request.request_id,
            status: worktree::Status::Applied,
            message: None,
            checkouts: Vec::new(),
        }))
    }
}

fn vessel_line() -> String {
    serde_json::to_string(&SocketRequest::Vessel {
        request: Box::new(VesselRequest {
            request_id: "vessel-1".into(),
            expected_version: 3,
            action: content::Action::Describe {
                vessel_id: VesselId("vessel-4".into()),
            },
        }),
    })
    .unwrap()
}

fn worktree_line() -> String {
    serde_json::to_string(&SocketRequest::Worktree {
        request: Box::new(worktree::Request {
            request_id: "worktree-1".into(),
            expected_version: 3,
            voyage: voyager_contract::VoyageId("voyage-1".into()),
            action: worktree::Action::List,
        }),
    })
    .unwrap()
}

#[test]
fn vessel_and_worktree_reach_the_owner_only_from_voyager() {
    let (call, _) = scoped();
    let tools = Arc::new(Recording::default());
    for (line, refusal) in [
        (vessel_line(), VESSEL_TOOL_NOT_OFFERED),
        (worktree_line(), WORKTREE_NOT_OFFERED),
    ] {
        assert_eq!(
            ask_line(&call, tools.clone(), "t9", &line),
            SocketReply::Refused {
                message: refusal.into()
            }
        );
    }
    assert!(tools.vessels.lock().unwrap().is_empty());
    assert!(tools.worktrees.lock().unwrap().is_empty());
    assert!(matches!(
        ask_line(&call, tools.clone(), "t8", &vessel_line()),
        SocketReply::Vessel { .. }
    ));
    assert!(matches!(
        ask_line(&call, tools.clone(), "t8", &worktree_line()),
        SocketReply::Worktree { .. }
    ));
    assert_eq!(tools.vessels.lock().unwrap().len(), 1);
    assert_eq!(tools.worktrees.lock().unwrap().len(), 1);
}

#[test]
fn an_owner_refusal_or_lost_answer_keeps_its_kind() {
    let (call, _) = scoped();
    for (error, expected) in [
        (
            CallError::Rejected("Workspace busy".into()),
            SocketReply::Refused {
                message: "Workspace busy".into(),
            },
        ),
        (
            CallError::Unconfirmed("Content result unconfirmed".into()),
            SocketReply::Uncertain {
                message: "Content result unconfirmed".into(),
            },
        ),
    ] {
        let tools = Arc::new(Recording {
            fail: Some(error),
            ..Recording::default()
        });
        assert_eq!(ask_line(&call, tools, "t8", &vessel_line()), expected);
    }
}

#[test]
fn confirming_or_cancelling_a_voyage_close_is_refused_to_voyager_and_every_vessel_with_nothing_queued()
 {
    let (call, seen) = scoped();
    let voyage = voyager_contract::VoyageId("voyage-1".into());
    for action in [
        Action::ConfirmVoyageClose {
            id: voyage.clone(),
            plan: "plan-1".into(),
        },
        Action::CancelVoyageClose {
            id: voyage.clone(),
            plan: "plan-1".into(),
        },
    ] {
        for caller in ["t8", "t9"] {
            let reply = ask_line(
                &call,
                Arc::new(super::tests::Refusing),
                caller,
                &workspace_line("close-1", action.clone()),
            );
            assert_eq!(
                reply,
                SocketReply::Refused {
                    message: CLOSE_IS_THE_PERSONS.into()
                },
                "{caller} {action:?}"
            );
        }
    }
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn every_focus_hook_gets_the_dock_and_only_voyagers_gets_voyagers_rules() {
    let call = answering(workspace());
    let binding = Binding::unbound();
    binding.bind(terminal("t1")).unwrap();
    let printed = |id: &str| {
        let reply = answer(
            &services(&call),
            &binding,
            &Mutex::default(),
            &Replies::default(),
            &VesselId("vessel-1".into()),
            &terminal(id),
            r#"{"command":"focus"}"#,
        );
        let words = ["focus", "--hook", "claude"].map(String::from);
        let Some(crate::voyager::agent::Hooked::Printed(output)) =
            crate::voyager::agent::hook(&words, String::new, move |_| Some(reply))
        else {
            panic!("the focus hook printed nothing for {id}");
        };
        let output: serde_json::Value = serde_json::from_str(&output).unwrap();
        output["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let session = "This is the app's background Voyager session";
    let voyager = printed("t1");
    assert!(voyager.starts_with("VoyagerShell focus at this prompt"));
    assert!(voyager.contains(session));
    assert!(voyager.contains(&crate::spoken::reply_rule()));
    assert!(voyager.contains("You are Voyager."));
    assert!(voyager.contains("## By voice"));
    for other in ["t2", "t9"] {
        let text = printed(other);
        assert!(
            text.starts_with("VoyagerShell focus at this prompt"),
            "{other}"
        );
        assert!(text.contains("\"revision\""), "{other}");
        assert!(!text.contains(session), "{other}");
        assert!(!text.contains(&crate::spoken::reply_rule()), "{other}");
        assert!(!text.contains(crate::spoken::REPLY_MARKER), "{other}");
        assert!(!text.contains("You are Voyager."), "{other}");
    }
}

serves!(
    Principle::ArrangementIsThePersons,
    focus_vessel_is_refused_even_to_voyager_and_points_to_peek,
    peek_is_an_inspect_of_its_target_offered_only_to_voyager,
    the_bound_voyager_is_offered_every_action_but_focus_and_the_persons_confirmations_at_whole_workspace_scope
);
serves!(
    Principle::AuthorityIsThePersons,
    another_vessels_workspace_calls_keep_no_scope,
    every_focus_hook_gets_the_dock_and_only_voyagers_gets_voyagers_rules,
    confirming_or_cancelling_a_voyage_close_is_refused_to_voyager_and_every_vessel_with_nothing_queued,
    creating_a_vessel_with_no_placement_to_sit_beside_and_maximizing_one_are_offered_only_to_the_bound_terminal,
    focus_vessel_is_refused_even_to_voyager_and_points_to_peek,
    peek_is_an_inspect_of_its_target_offered_only_to_voyager,
    the_bound_voyager_is_offered_every_action_but_focus_and_the_persons_confirmations_at_whole_workspace_scope,
    vessel_and_worktree_reach_the_owner_only_from_voyager
);

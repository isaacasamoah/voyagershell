use super::*;
use crate::core::{PROCESS_EFFECTS, PROCESS_READS};
use crate::workspace::Model;
use voyager_contract::{
    Action, Axis, ContentDestination, Context as Scope, CoreTerminalId, FleetId, Layout,
    PlacementId, PlacementInsertion, PlacementOwner, Side, Split, Status,
    administrator::{ProcessAction, ProcessInput, ProcessRequest},
    layout_document::DOCUMENT,
};

struct Canvas {
    script: Script,
    client: Client,
    vessel: VesselId,
    placement: PlacementId,
}

fn canvas(session: &str) -> Canvas {
    arranged(session, |_| ())
}

fn arranged(session: &str, arrange: impl FnOnce(&mut Model)) -> Canvas {
    answering(session, |_, _, _| None, arrange)
}

fn answering(
    session: &str,
    behave: impl FnMut(&str, &Value, usize) -> Option<Answer> + Send + 'static,
    arrange: impl FnOnce(&mut Model),
) -> Canvas {
    let mut model = Model::default();
    let voyage = Action::CreateVoyage {
        name: "Voyage".into(),
        cwd: "/tmp".into(),
    };
    model.apply(voyage).unwrap();
    let fleet = model.layout.voyages[0].fleets[0].id.clone();
    let placement = model.layout.voyages[0].fleets[0].placements[0].id.clone();
    let beside = Action::CreateVessel {
        type_id: "terminal".into(),
        launch: None,
        destination: ContentDestination::Placement {
            owner: PlacementOwner::Fleet { id: fleet },
            insertion: PlacementInsertion::Beside {
                id: placement.clone(),
                side: Side::Right,
            },
        },
    };
    model.apply(beside).unwrap();
    let placed: Vec<_> = model.layout.voyages[0].fleets[0]
        .placements
        .iter()
        .map(|panel| panel.vessel.clone())
        .collect();
    for (vessel, address) in placed.iter().zip(["s1", "s2"]) {
        let holds = model
            .layout
            .vessels
            .iter_mut()
            .find(|item| &item.id == vessel);
        holds.unwrap().backend = Some(CoreTerminalId(address.into()));
    }
    arrange(&mut model);
    let fleet = &mut model.layout.voyages[0].fleets[0];
    if fleet.placements.iter().all(|panel| !panel.hidden) {
        fleet.maximized_placement = Some(placement.clone());
    }
    let vessel = model.layout.voyages[0].fleets[0].placements[0]
        .vessel
        .clone();
    let script = plant(session, behave);
    let backends = model.layout.vessels.iter();
    for address in backends.filter_map(|item| item.backend.as_ref()) {
        let mut placed = terminal(&address.0, "live", None);
        placed["pid"] = json!(7);
        script.seed_terminal(placed);
    }
    let labels = json!({"voyager-operation": "p0", "voyager-vessel": vessel.0});
    script.label_terminal("s2", labels);
    script.seed_document(DOCUMENT, serde_json::to_value(&model.layout).unwrap());
    let client = Client::open(session.into(), "/tmp".into());
    client.inspect().unwrap();
    Canvas {
        script,
        client,
        vessel,
        placement,
    }
}

impl Canvas {
    fn seed_program(&self, state: &str) {
        let mut seeded = terminal("t9", state, (state != "live").then_some("killed"));
        seeded["labels"] = json!({"voyager-operation": "p1", "voyager-vessel": self.vessel.0});
        self.script.seed_terminal(seeded);
    }

    fn stored(&self) -> Layout {
        serde_json::from_value(self.script.document(DOCUMENT)).unwrap()
    }

    fn placement(&self, address: &str) -> Option<PlacementId> {
        let layout = self.stored();
        let backend = Some(CoreTerminalId(address.into()));
        let holds = layout.vessels.iter().find(|item| item.backend == backend)?;
        let mut panels = layout.voyages[0].fleets[0].placements.iter();
        let panel = panels.find(|panel| panel.vessel == holds.id)?;
        Some(panel.id.clone())
    }

    fn placed_right_of_the_vessel(&self, address: &str) -> bool {
        let root = self.stored().voyages[0].fleets[0].root.clone();
        self.placement(address)
            .zip(root)
            .is_some_and(|(new, root)| side_by_side(&root, &self.placement, &new))
    }

    fn at_the_end_of_the_fleet(&self, address: &str) -> bool {
        let root = self.stored().voyages[0].fleets[0].root.clone();
        let last = self.placement(address);
        matches!(root, Some(Split::Branch { second, .. })
            if matches!(*second, Split::Leaf { ref placement } if Some(placement) == last.as_ref()))
    }
}

fn the_person_goes_to_another_fleet(model: &mut Model) {
    let voyage = model.layout.voyages[0].id.clone();
    let name = "Other".into();
    model.apply(Action::CreateFleet { voyage, name }).unwrap();
}

fn the_person_closes_the_vessels_fleet(model: &mut Model) {
    the_person_goes_to_another_fleet(model);
    let id = model.layout.voyages[0].fleets[0].id.clone();
    model.apply(Action::CloseFleet { id }).unwrap();
}

fn the_person_minimises_the_vessel(model: &mut Model) {
    let id = model.layout.voyages[0].fleets[0].placements[0].id.clone();
    let minimise = Action::SetPlacementHidden { id, hidden: true };
    model.apply(minimise).unwrap();
}

fn the_person_moves_the_programs_terminal_to_another_fleet(model: &mut Model) {
    let id = model.layout.voyages[0].fleets[0].id.clone();
    add_terminal(model, PlacementOwner::Fleet { id }, "s3");
    let program = model.layout.voyages[0].fleets[0].placements[1].id.clone();
    let close = Action::RemovePlacement {
        id: program.clone(),
    };
    model.apply(close).unwrap();
    the_person_goes_to_another_fleet(model);
    let other = &model.layout.voyages[0].fleets[1];
    let destination = ContentDestination::Placement {
        owner: PlacementOwner::Fleet {
            id: other.id.clone(),
        },
        insertion: PlacementInsertion::Beside {
            id: other.placements[0].id.clone(),
            side: Side::Right,
        },
    };
    let reopen = Action::ReopenPlacement {
        id: program,
        destination,
    };
    model.apply(reopen).unwrap();
}

fn looked_at(canvas: &Canvas) -> Value {
    let layout = canvas.stored();
    json!([
        layout.view,
        layout.selected_voyage,
        layout.selected_fleet,
        layout.voyages[0].fleets[1]
    ])
}

fn add_terminal(model: &mut Model, owner: PlacementOwner, address: &str) -> VesselId {
    let members = crate::panels::group(&model.layout, &owner).unwrap().members;
    let below = |panel: &voyager_contract::Placement| PlacementInsertion::Beside {
        id: panel.id.clone(),
        side: Side::Bottom,
    };
    let insertion = members.last().map_or(PlacementInsertion::Empty, below);
    let create = Action::CreateVessel {
        type_id: "terminal".into(),
        launch: None,
        destination: ContentDestination::Placement { owner, insertion },
    };
    model.apply(create).unwrap();
    let made = model.layout.vessels.last_mut().unwrap();
    made.backend = Some(CoreTerminalId(address.into()));
    made.id.clone()
}

fn portal(session: &str) -> (Canvas, PlacementId) {
    let canvas = arranged(session, |model| {
        let voyage = model.layout.voyages[0].id.clone();
        for address in ["g1", "g2"] {
            let voyage = voyage.clone();
            add_terminal(model, PlacementOwner::Portals { voyage }, address);
        }
        let closed = model.layout.voyages[0].portals[1].id.clone();
        model.apply(Action::RemovePlacement { id: closed }).unwrap();
    });
    let portals = canvas.stored().voyages[0].portals.clone();
    let [holds, closed] = &portals[..] else {
        panic!("{portals:?}");
    };
    let labels = |id: &str| json!({"voyager-operation": id, "voyager-vessel": holds.vessel.0});
    canvas.script.label_terminal("g2", labels("p2"));
    let mut program = terminal("t9", "live", None);
    program["labels"] = labels("p1");
    canvas.script.seed_terminal(program);
    let canvas = Canvas {
        vessel: holds.vessel.clone(),
        placement: holds.id.clone(),
        ..canvas
    };
    (canvas, closed.id.clone())
}

fn side_by_side(split: &Split, left: &PlacementId, right: &PlacementId) -> bool {
    let leaf = |split: &Split, wanted: &PlacementId| matches!(split, Split::Leaf { placement } if placement == wanted);
    match split {
        Split::Leaf { .. } => false,
        Split::Branch {
            axis,
            first,
            second,
            ..
        } => {
            (*axis == Axis::Horizontal && leaf(first, left) && leaf(second, right))
                || side_by_side(first, left, right)
                || side_by_side(second, left, right)
        }
    }
}

#[test]
fn show_places_a_running_programs_terminal_beside_its_vessel_past_a_maximized_one() {
    let canvas = canvas("voyager-scripted-show");
    canvas.seed_program("live");
    let shown = block(canvas.client.show_program(&canvas.vessel, "p1"));
    assert_eq!(shown, Ok(Life::Running));
    until("the terminal placed", || {
        canvas.placed_right_of_the_vessel("t9")
    });
    assert_eq!(
        canvas.stored().voyages[0].fleets[0].maximized_placement,
        None
    );
}

#[test]
fn show_brings_up_a_placed_terminal_and_the_person_stays_in_the_fleet_they_went_to() {
    let canvas = arranged(
        "voyager-scripted-show-again",
        the_person_goes_to_another_fleet,
    );
    let before = looked_at(&canvas);
    let shown = block(canvas.client.show_program(&canvas.vessel, "p0"));
    assert_eq!(shown, Ok(Life::Running));
    until("the maximize cleared", || {
        canvas.stored().voyages[0].fleets[0]
            .maximized_placement
            .is_none()
    });
    assert_eq!(canvas.stored().voyages[0].fleets[0].placements.len(), 2);
    assert_eq!(looked_at(&canvas), before);
}

#[test]
fn show_brings_a_minimised_terminal_back_where_it_was() {
    let canvas = arranged("voyager-scripted-show-minimised", |model| {
        let id = model.layout.voyages[0].fleets[0].placements[1].id.clone();
        let minimise = Action::SetPlacementHidden { id, hidden: true };
        model.apply(minimise).unwrap();
        let fleet = &mut model.layout.voyages[0].fleets[0];
        let Some(Split::Branch { first, second, .. }) = &mut fleet.root else {
            panic!("{:?}", fleet.root);
        };
        std::mem::swap(first, second);
    });
    let before = canvas.stored().voyages[0].fleets[0].root.clone();
    let shown = block(canvas.client.show_program(&canvas.vessel, "p0"));
    assert_eq!(shown, Ok(Life::Running));
    until("the terminal back", || {
        !canvas.stored().voyages[0].fleets[0].placements[1].hidden
    });
    assert_eq!(canvas.stored().voyages[0].fleets[0].root, before);
}

#[test]
fn a_minimised_vessels_terminals_open_in_its_fleet_and_the_vessel_stays_minimised() {
    let canvas = arranged(
        "voyager-scripted-minimised",
        the_person_minimises_the_vessel,
    );
    canvas.seed_program("live");
    let shown = block(canvas.client.show_program(&canvas.vessel, "p1"));
    assert_eq!(shown, Ok(Life::Running));
    until("the program's terminal placed", || {
        canvas.at_the_end_of_the_fleet("t9")
    });
    let opened = canvas
        .client
        .open_terminal(&canvas.vessel, "/usr".into(), Vec::new());
    assert_eq!(block(opened), Ok(()));
    until("the new terminal placed", || {
        canvas.at_the_end_of_the_fleet("t4")
    });
    let fleet = canvas.stored().voyages[0].fleets[0].clone();
    let hidden: Vec<_> = fleet.placements.iter().map(|panel| panel.hidden).collect();
    assert_eq!(hidden, [true, false, false, false]);
}

#[test]
fn open_terminal_from_a_closed_fleet_says_so_and_runs_nothing() {
    let canvas = arranged(
        "voyager-scripted-open-closed",
        the_person_closes_the_vessels_fleet,
    );
    let opened = canvas
        .client
        .open_terminal(&canvas.vessel, "/usr".into(), Vec::new());
    let fleet = canvas.stored().voyages[0].fleets[0].id.clone();
    assert_eq!(block(opened), Err(format!("no open Fleet {}", fleet.0)));
    assert!(canvas.script.requests("terminal.run").is_empty());
}

#[test]
fn show_leaves_a_fleet_the_person_closed_closed() {
    let canvas = arranged(
        "voyager-scripted-show-in-closed",
        the_person_closes_the_vessels_fleet,
    );
    let before = looked_at(&canvas);
    let shown = block(canvas.client.show_program(&canvas.vessel, "p0"));
    assert_eq!(shown, Ok(Life::Running));
    until("the maximize cleared", || {
        canvas.stored().voyages[0].fleets[0]
            .maximized_placement
            .is_none()
    });
    assert!(canvas.stored().voyages[0].fleets[0].closed);
    assert_eq!(looked_at(&canvas), before);
}

type Hiding = fn(FleetId, PlacementId) -> Action;

const OUT_OF_SIGHT: [(&str, Hiding); 3] = [
    ("voyager-scripted-other-closed", |id, _| {
        Action::CloseFleet { id }
    }),
    ("voyager-scripted-other-minimised", |_, id| {
        Action::SetPlacementHidden { id, hidden: true }
    }),
    ("voyager-scripted-other-removed", |_, id| {
        Action::RemovePlacement { id }
    }),
];

fn the_programs_terminal_goes_out_of_sight_in_another_fleet(model: &mut Model, hiding: Hiding) {
    the_person_moves_the_programs_terminal_to_another_fleet(model);
    let other = &model.layout.voyages[0].fleets[1];
    let hide = hiding(other.id.clone(), other.placements[1].id.clone());
    model.apply(hide).unwrap();
}

#[test]
fn show_brings_a_terminal_out_of_sight_in_another_fleet_beside_its_vessel() {
    for (session, hiding) in OUT_OF_SIGHT {
        let canvas = arranged(session, |model| {
            the_programs_terminal_goes_out_of_sight_in_another_fleet(model, hiding);
        });
        let before = canvas.stored();
        let shown = block(canvas.client.show_program(&canvas.vessel, "p0"));
        assert_eq!(shown, Ok(Life::Running), "{session}");
        until(session, || canvas.placed_right_of_the_vessel("s2"));

        let after = canvas.stored();
        let mut beside = after.voyages[0].fleets[0].placements.iter();
        assert!(beside.all(|panel| !panel.hidden), "{session}");
        let there = |layout: &Layout| layout.voyages[0].fleets[1].clone();
        let mut left = there(&before);
        left.placements.truncate(1);
        left.root = Some(Split::Leaf {
            placement: left.placements[0].id.clone(),
        });
        assert_eq!(there(&after), left, "{session}");
        let person = |layout: &Layout| {
            let chosen = (&layout.selected_voyage, &layout.selected_fleet);
            json!([layout.view, chosen])
        };
        assert_eq!(person(&after), person(&before), "{session}");
        assert_eq!(canvas.client.take_placement_notice(), None, "{session}");
    }
}

#[test]
fn show_from_a_minimised_vessel_brings_a_terminal_from_another_fleet_to_its_own() {
    let canvas = arranged("voyager-scripted-other-both-minimised", |model| {
        the_programs_terminal_goes_out_of_sight_in_another_fleet(model, OUT_OF_SIGHT[1].1);
        the_person_minimises_the_vessel(model);
    });
    let shown = block(canvas.client.show_program(&canvas.vessel, "p0"));
    assert_eq!(shown, Ok(Life::Running));
    until("the terminal in the Vessel's Fleet", || {
        canvas.at_the_end_of_the_fleet("s2")
    });
    let fleet = canvas.stored().voyages[0].fleets[0].clone();
    let hidden: Vec<_> = fleet.placements.iter().map(|panel| panel.hidden).collect();
    assert_eq!(hidden, [true, false, false]);
}

#[test]
fn show_leaves_a_terminal_open_in_another_fleet_there_and_says_which_fleet() {
    let canvas = arranged(
        "voyager-scripted-other-open",
        the_person_moves_the_programs_terminal_to_another_fleet,
    );
    let before = canvas.stored();
    let shown = block(canvas.client.show_program(&canvas.vessel, "p0"));
    assert_eq!(shown, Ok(Life::Running));
    let mut notice = None;
    until("the app's notice", || {
        notice = canvas.client.take_placement_notice();
        notice.is_some()
    });
    let said = "Terminal s2 was not placed: it is already open in the Fleet Other";
    assert_eq!(notice.as_deref(), Some(said));
    assert_eq!(canvas.stored(), before);
}

#[test]
fn show_from_a_portal_adds_a_terminal_below_and_brings_back_one_the_person_closed() {
    let (canvas, closed) = portal("voyager-scripted-show-portal");
    let column = || {
        let layout = canvas.stored();
        let shown = layout.voyages[0].portal_layout.clone().unwrap().root;
        (shown, layout.voyages[0].portals.clone())
    };
    let below = |above: Split, id: &PlacementId| Split::Branch {
        axis: Axis::Vertical,
        share: Default::default(),
        first: Box::new(above),
        second: Box::new(Split::Leaf {
            placement: id.clone(),
        }),
    };
    let alone = Split::Leaf {
        placement: canvas.placement.clone(),
    };
    assert_eq!(column().0, Some(alone.clone()));

    let shown = block(canvas.client.show_program(&canvas.vessel, "p2"));
    assert_eq!(shown, Ok(Life::Running));
    let two = below(alone, &closed);
    until("the closed terminal back", || {
        column().0 == Some(two.clone())
    });

    let shown = block(canvas.client.show_program(&canvas.vessel, "p1"));
    assert_eq!(shown, Ok(Life::Running));
    until("a third Portal", || column().1.len() == 3);
    let (root, portals) = column();
    assert_eq!(root, Some(below(two, &portals[2].id)));
}

#[test]
fn show_puts_a_terminal_the_person_closed_beside_its_vessel_and_moves_nothing_else() {
    let canvas = arranged("voyager-scripted-show-closed", |model| {
        let fleet = &model.layout.voyages[0].fleets[0];
        let (id, vessel) = (fleet.id.clone(), fleet.placements[0].id.clone());
        let closed = fleet.placements[1].id.clone();
        let below = Action::CreateVessel {
            type_id: "terminal".into(),
            launch: None,
            destination: ContentDestination::Placement {
                owner: PlacementOwner::Fleet { id },
                insertion: PlacementInsertion::Beside {
                    id: vessel,
                    side: Side::Bottom,
                },
            },
        };
        model.apply(below).unwrap();
        model.apply(Action::RemovePlacement { id: closed }).unwrap();
    });
    let below = canvas.stored().voyages[0].fleets[0].placements[2]
        .id
        .clone();
    let shown = block(canvas.client.show_program(&canvas.vessel, "p0"));
    assert_eq!(shown, Ok(Life::Running));
    until("the closed terminal placed", || {
        canvas.placed_right_of_the_vessel("s2")
    });
    let root = canvas.stored().voyages[0].fleets[0].root.clone();
    let Some(Split::Branch { axis, second, .. }) = root else {
        panic!("{root:?}");
    };
    let below = Split::Leaf { placement: below };
    assert_eq!((axis, *second), (Axis::Vertical, below));
}

#[test]
fn show_of_an_ended_program_answers_its_life_and_places_nothing() {
    let canvas = canvas("voyager-scripted-show-ended");
    canvas.seed_program("finished");
    let before = canvas.script.document(DOCUMENT);
    let shown = block(canvas.client.show_program(&canvas.vessel, "p1"));
    assert_eq!(shown, Ok(stopped("It was killed")));
    canvas.client.inspect().unwrap();
    assert_eq!(canvas.script.document(DOCUMENT), before);
}

#[test]
fn open_terminal_runs_in_the_asked_folder_labelled_with_its_place_beside_the_vessel() {
    let canvas = canvas("voyager-scripted-open");
    let opened = block(
        canvas
            .client
            .open_terminal(&canvas.vessel, "/usr".into(), Vec::new()),
    );
    assert_eq!(opened, Ok(()));
    let [run] = &canvas.script.requests("terminal.run")[..] else {
        panic!("{:?}", canvas.script.requests("terminal.run"));
    };
    assert_eq!((&run["cwd"], &run["argv"]), (&json!("/usr"), &Value::Null));
    let fleet = canvas.stored().voyages[0].fleets[0].id.clone();
    let place = format!("fleet:{}:right:{}", fleet.0, canvas.placement.0);
    assert_eq!(run["labels"], json!({"voyager.place": place}));
    until("the terminal placed", || {
        canvas.placed_right_of_the_vessel("t3")
    });
    assert_eq!(
        canvas.stored().voyages[0].fleets[0].maximized_placement,
        None
    );
    let listed = block(canvas.client.started_programs(&canvas.vessel)).unwrap();
    assert_eq!(lives(&listed), [("p0", &Life::Running)]);
}

#[test]
fn open_terminal_leaves_the_person_in_the_fleet_they_went_to_whichever_core_sends_first() {
    for (event_first, session) in [
        (true, "voyager-scripted-open-event-first"),
        (false, "voyager-scripted-open-reply-first"),
    ] {
        let hold = |method: &str, _: &Value, _| (method == "terminal.run").then_some(Answer::Hold);
        let canvas = answering(session, hold, the_person_goes_to_another_fleet);
        let before = looked_at(&canvas);
        let (client, vessel) = (canvas.client.clone(), canvas.vessel.clone());
        let opening =
            thread::spawn(move || block(client.open_terminal(&vessel, "/usr".into(), Vec::new())));
        until("the start asked for", || {
            !canvas.script.requests("terminal.run").is_empty()
        });
        let created = || {
            let mut made = terminal("t3", "live", None);
            made["labels"] = canvas.script.requests("terminal.run")[0]["labels"].clone();
            let event = json!({"seq":1, "type":"created", "terminal":"t3", "data":made});
            told(&canvas.client, "event", event);
        };
        if event_first {
            created();
            until("the event placing it", || {
                canvas.placed_right_of_the_vessel("t3")
            });
        }
        canvas.script.release();
        assert_eq!(opening.join().unwrap(), Ok(()));
        until("the terminal in sight", || {
            canvas.placed_right_of_the_vessel("t3")
                && canvas.stored().voyages[0].fleets[0]
                    .maximized_placement
                    .is_none()
        });
        if !event_first {
            created();
        }
        canvas.client.inspect().unwrap();
        assert_eq!(looked_at(&canvas), before, "event first: {event_first}");
    }
}

#[test]
fn open_terminal_in_a_missing_folder_runs_nothing() {
    let canvas = canvas("voyager-scripted-open-missing");
    let opened = block(canvas.client.open_terminal(
        &canvas.vessel,
        "/no/such/folder".into(),
        Vec::new(),
    ));
    assert_eq!(
        opened,
        Err("The folder /no/such/folder does not exist".into())
    );
    assert!(canvas.script.requests("terminal.run").is_empty());
}

#[test]
fn a_person_stops_and_reads_programs_while_scripts_wait_on_every_call_they_have() {
    let hold = |method: &str, _: &Value, _| {
        let held = matches!(method, "terminal.run" | "terminal.kill" | "terminal.read");
        held.then_some(Answer::Hold)
    };
    let mut programs = Vec::new();
    let canvas = answering("voyager-scripted-busy", hold, |model| {
        let id = model.layout.voyages[0].fleets[0].id.clone();
        for number in 0..PROCESS_EFFECTS {
            let address = format!("e{number}");
            let owner = PlacementOwner::Fleet { id: id.clone() };
            programs.push((
                add_terminal(model, owner, &address),
                CoreTerminalId(address),
            ));
        }
    });
    let starts: Vec<_> = (0..SCRIPT_CALLS)
        .map(|_| {
            let (client, vessel) = (canvas.client.clone(), canvas.vessel.clone());
            thread::spawn(move || block(client.start_program(&vessel, invocation("sh", &[]))).life)
        })
        .collect();
    let sent = |method: &str| canvas.script.requests(method).len();
    until("the scripts waiting", || {
        sent("terminal.run") == SCRIPT_CALLS
    });

    let expected_version = canvas.client.inspect().unwrap().version;
    let stops = programs
        .iter()
        .cloned()
        .map(|(vessel_id, terminal_id)| ProcessAction::Stop {
            vessel_id,
            terminal_id,
            pid: 7,
        });
    let reads = programs[..PROCESS_READS].iter().cloned();
    let reads = reads.map(|(vessel_id, terminal_id)| ProcessAction::Read {
        vessel_id,
        terminal_id,
        lines: 1,
    });
    let mut asked = Vec::new();
    for (number, action) in stops.chain(reads).enumerate() {
        let client = canvas.client.clone();
        let request = ProcessRequest {
            request_id: format!("person-{number}"),
            input: ProcessInput {
                expected_version,
                action,
            },
        };
        let call = thread::spawn(move || client.process(Scope::Workspace, request));
        until("the person's next call reaching Core", || {
            call.is_finished() || sent("terminal.kill") + sent("terminal.read") > asked.len()
        });
        assert!(!call.is_finished(), "{:?}", call.join().unwrap());
        asked.push(call);
    }

    until("every call answering", || {
        canvas.script.release();
        asked.iter().all(JoinHandle::is_finished) && starts.iter().all(JoinHandle::is_finished)
    });
    for asked in asked {
        let answer = asked.join().unwrap().unwrap();
        assert_eq!(answer.status, Status::Applied, "{answer:?}");
    }
    for start in starts {
        assert_eq!(start.join().unwrap(), Life::Running);
    }
}

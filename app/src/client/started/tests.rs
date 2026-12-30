use super::*;
use crate::core::scripted::{Answer, Script, plant, terminal};
use crate::workspace::Model;
use serde_json::{Value, json};
use std::{
    future::Future,
    pin::pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use voyager_contract::{
    Action, Axis, ContentDestination, CoreTerminalId, Layout, PlacementId, PlacementInsertion,
    PlacementOwner, Side, Split, layout_document::DOCUMENT,
};

struct Unpark(thread::Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn block<T>(future: impl Future<Output = T>) -> T {
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn opened(
    session: &str,
    behave: impl FnMut(&str, &Value, usize) -> Option<Answer> + Send + 'static,
) -> (Script, Client) {
    let script = plant(session, behave);
    let client = Client::open(session.into(), "/tmp".into());
    until("the activity subscription landed", || {
        client.activity.lock().unwrap().channel.is_some()
    });
    (script, client)
}

fn vessel() -> VesselId {
    VesselId("content-9".into())
}

fn invocation(program: &str, args: &[&str]) -> Invocation {
    Invocation {
        program: program.into(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        folder: "/tmp".into(),
    }
}

fn program(address: &str, id: &str, state: &str, reason: Option<&str>) -> Value {
    let mut program = terminal(address, state, reason);
    program["labels"] = json!({"voyager-operation": id, "voyager-vessel": "content-9"});
    program
}

fn lives(listed: &[Started]) -> Vec<(&str, &Life)> {
    listed
        .iter()
        .map(|started| (started.id.as_str(), &started.life))
        .collect()
}

fn told(client: &Client, method: &str, params: Value) {
    client
        .activity
        .lock()
        .unwrap()
        .notification(json!({"jsonrpc":"2.0","method":method,"params":params}))
        .unwrap();
}

fn ours(params: &Value) -> bool {
    params["labels"]["voyager-vessel"] == "content-9"
}

fn asked(script: &Script, method: &str) -> Vec<Value> {
    let mut sent = script.requests(method);
    sent.retain(ours);
    sent
}

fn lists(script: &Script) -> usize {
    asked(script, "terminal.list").len()
}

fn runs(method: &str, params: &Value) -> bool {
    method == "terminal.run" && ours(params)
}

fn waiting(client: &Client, id: &'static str) -> JoinHandle<Life> {
    let ends = client.watch_ends();
    let client = client.clone();
    thread::spawn(move || block(client.program_end(&vessel(), id, ends)))
}

fn answer(waiting: JoinHandle<Life>) -> Life {
    until("the wait ending", || waiting.is_finished());
    waiting.join().unwrap()
}

fn stopped(why: &str) -> Life {
    Life::Stopped { why: why.into() }
}

fn unknown(why: &str) -> Life {
    Life::Unknown { why: why.into() }
}

#[test]
fn each_way_core_reports_a_program_has_its_own_life() {
    let rows = [
        ("live", None, None, None, Life::Running),
        (
            "finished",
            Some("exited"),
            Some(0),
            None,
            Life::Exited { code: 0 },
        ),
        (
            "finished",
            Some("exited"),
            Some(3),
            None,
            Life::Exited { code: 3 },
        ),
        (
            "finished",
            Some("exited"),
            None,
            Some(2),
            stopped("It was ended by signal 2"),
        ),
        (
            "finished",
            Some("exited"),
            None,
            Some(9),
            stopped("It was ended by signal 9"),
        ),
        (
            "finished",
            Some("killed"),
            None,
            Some(1),
            stopped("It was killed"),
        ),
        (
            "finished",
            Some("server_stop"),
            None,
            Some(1),
            stopped("Core ended it: server_stop"),
        ),
        (
            "finished",
            Some("holder_lost"),
            None,
            None,
            stopped("Core ended it: holder_lost"),
        ),
        (
            "finished",
            Some("a_new_word"),
            None,
            None,
            stopped("Core ended it: a_new_word"),
        ),
        (
            "finished",
            None,
            None,
            None,
            stopped("Core ended it: no reason given"),
        ),
        (
            "finished",
            Some("spawn_pending"),
            None,
            None,
            unknown("Core has not confirmed that it started"),
        ),
        (
            "live",
            Some("spawn_pending"),
            None,
            None,
            unknown("Core has not confirmed that it started"),
        ),
        (
            "resting",
            None,
            None,
            None,
            unknown("Core reports it as resting"),
        ),
    ];
    for (state, reason, code, signal, expected) in rows {
        let mut reported = program("t1", "p1", state, reason);
        reported["exit_code"] = json!(code);
        reported["signal"] = json!(signal);
        let reported: Terminal = serde_json::from_value(reported).unwrap();
        assert_eq!(
            life(&reported),
            expected,
            "{state} {reason:?} {code:?} {signal:?}"
        );
    }
}

#[test]
fn a_start_runs_the_program_once_with_both_labels_and_answers_what_programs_lists() {
    let (script, client) = opened("voyager-scripted-start", |_, _, _| None);
    let started = block(client.start_program(&vessel(), invocation("sh", &["-c", "a b", ""])));
    let [run] = &asked(&script, "terminal.run")[..] else {
        panic!("{:?}", script.requests("terminal.run"));
    };
    assert!(run["argv"][0].as_str().unwrap().ends_with("/sh"), "{run}");
    assert_eq!(
        run["argv"].as_array().unwrap()[1..],
        [json!("-c"), json!("a b"), json!("")]
    );
    assert_eq!(
        (&run["cwd"], &run["no_parent"]),
        (&json!("/tmp"), &json!(true))
    );
    assert_eq!(
        run["labels"],
        json!({"voyager-operation": started.id, "voyager-vessel": "content-9"})
    );
    assert_eq!(started.life, Life::Running);
    assert_eq!(started.args, ["-c", "a b", ""]);
    assert_eq!(block(client.started_programs(&vessel())), Ok(vec![started]));
}

#[test]
fn a_program_that_cannot_be_found_is_not_started_and_nothing_is_run() {
    let (script, client) = opened("voyager-scripted-start-missing", |_, _, _| None);
    let started = block(client.start_program(&vessel(), invocation("no-such-program", &["x"])));
    assert_eq!(
        started.life,
        Life::NotStarted {
            why: "No program named no-such-program is on your PATH".into()
        }
    );
    assert_eq!(
        (started.program.as_str(), started.folder.as_str()),
        ("no-such-program", "/tmp")
    );
    assert!(asked(&script, "terminal.run").is_empty());
    assert_eq!(block(client.started_programs(&vessel())), Ok(Vec::new()));
}

#[test]
fn a_start_core_refuses_is_not_started_and_is_not_listed() {
    let (_script, client) = opened("voyager-scripted-start-refused", |method, params, _| {
        runs(method, params).then_some(Answer::Refuse("spawn_failed"))
    });
    let started = block(client.start_program(&vessel(), invocation("sh", &[])));
    assert_eq!(
        started.life,
        Life::NotStarted {
            why: "spawn_failed".into()
        }
    );
    assert!(started.program.ends_with("/sh"), "{started:?}");
    assert_eq!(block(client.started_programs(&vessel())), Ok(Vec::new()));
}

#[test]
fn an_unclear_start_is_settled_by_listing_and_never_runs_twice() {
    let (script, client) = opened("voyager-scripted-start-unclear", |method, params, _| {
        runs(method, params).then_some(Answer::Lose)
    });
    let started = block(client.start_program(&vessel(), invocation("sh", &[])));
    assert_eq!(started.life, Life::Running);
    assert_eq!(asked(&script, "terminal.run").len(), 1);
}

#[test]
fn an_unclear_start_core_cannot_list_is_unknown_until_a_list_finds_it() {
    let mut unlisted = true;
    let behave = move |method: &str, params: &Value, _| {
        let lost = runs(method, params)
            || (method == "terminal.list" && ours(params) && std::mem::take(&mut unlisted));
        lost.then_some(Answer::Lose)
    };
    let (script, client) = opened("voyager-scripted-start-unlisted", behave);
    let started = block(client.start_program(&vessel(), invocation("sh", &[])));
    assert!(matches!(started.life, Life::Unknown { .. }), "{started:?}");
    let listed = block(client.started_programs(&vessel())).unwrap();
    let running = Started {
        life: Life::Running,
        ..started
    };
    assert_eq!(listed, [running]);
    assert_eq!(asked(&script, "terminal.run").len(), 1);
}

#[test]
fn programs_leaves_out_a_forgotten_program_only_after_its_end() {
    let (script, client) = opened("voyager-scripted-forget", |_, _, _| None);
    script.seed_terminal(program("t21", "p1", "live", None));
    script.seed_terminal(program("t22", "p2", "live", None));
    let mut elsewhere = program("t23", "p3", "live", None);
    elsewhere["labels"]["voyager-vessel"] = json!("content-10");
    script.seed_terminal(elsewhere);
    block(client.forget_program(&vessel(), "p1")).unwrap();
    let listed = block(client.started_programs(&vessel())).unwrap();
    assert_eq!(
        lives(&listed),
        [("p1", &Life::Running), ("p2", &Life::Running)]
    );
    script.end_terminal("t21");
    script.end_terminal("t22");
    let listed = block(client.started_programs(&vessel())).unwrap();
    assert_eq!(lives(&listed), [("p2", &stopped("It was killed"))]);
}

#[test]
fn a_program_of_another_vessel_is_not_read_forgotten_or_waited_for() {
    let (script, client) = opened("voyager-scripted-another", |_, _, _| None);
    let mut elsewhere = program("t21", "p1", "live", None);
    elsewhere["labels"]["voyager-vessel"] = json!("content-10");
    script.seed_terminal(elsewhere);
    assert_eq!(
        block(client.program_text(&vessel(), "p1")),
        Err("Core lists no program p1".into())
    );
    block(client.forget_program(&vessel(), "p1")).unwrap();
    assert!(script.requests("terminal.label").is_empty());
    assert_eq!(
        answer(waiting(&client, "p1")),
        unknown("Core lists no program p1")
    );
}

#[test]
fn the_end_of_a_program_is_read_from_a_list_when_core_reports_one() {
    let (script, client) = opened("voyager-scripted-finished", |_, _, _| None);
    script.seed_terminal(program("t21", "p1", "live", None));
    let waiting = waiting(&client, "p1");
    until("the first list", || lists(&script) > 0);
    thread::sleep(Duration::from_millis(200));
    assert!(!waiting.is_finished(), "it answered while the program ran");
    assert_eq!(lists(&script), 1, "it polled");
    script.end_terminal("t21");
    let ended = json!({"seq":1,"type":"finished","terminal":"t21","data":{"reason":"killed"}});
    told(&client, "event", ended);
    assert_eq!(answer(waiting), stopped("It was killed"));
}

#[test]
fn a_start_core_has_not_confirmed_is_not_an_end() {
    let (script, client) = opened("voyager-scripted-unconfirmed", |_, _, _| None);
    script.seed_terminal(program("t21", "p1", "finished", Some("spawn_pending")));
    let waiting = waiting(&client, "p1");
    until("the first list", || lists(&script) > 0);
    thread::sleep(Duration::from_millis(200));
    assert!(!waiting.is_finished(), "it answered before the start");
    script.end_terminal("t21");
    let ended = json!({"seq":1,"type":"finished","terminal":"t21","data":{"reason":"killed"}});
    told(&client, "event", ended);
    assert_eq!(answer(waiting), stopped("It was killed"));
}

#[test]
fn an_end_core_did_not_report_is_read_when_the_feed_has_a_gap() {
    let (script, client) = opened("voyager-scripted-missed", |_, _, _| None);
    script.seed_terminal(program("t21", "p1", "live", None));
    let waiting = waiting(&client, "p1");
    until("the first list", || lists(&script) > 0);
    script.end_terminal("t21");
    told(&client, "heartbeat", json!({"seq":5}));
    assert_eq!(answer(waiting), stopped("It was killed"));
}

#[test]
fn a_wait_nothing_listens_for_any_more_ends() {
    let (script, client) = opened("voyager-scripted-gone", |_, _, _| None);
    script.seed_terminal(program("t21", "p1", "live", None));
    let ends = client.watch_ends();
    let watched = ends.clone();
    let asked = client.clone();
    let waiting = thread::spawn(move || block(asked.program_end(&vessel(), "p1", ends)));
    until("the first list", || lists(&script) > 0);
    watched.close();
    assert_eq!(answer(waiting), unknown("Nothing waits for it any more"));
}

#[test]
fn text_reads_everything_core_keeps_of_a_program() {
    let (script, client) = opened("voyager-scripted-text", |_, _, _| None);
    let mut ended = program("t21", "p1", "finished", Some("exited"));
    ended["text"] = json!("first\nlast");
    script.seed_terminal(ended);
    assert_eq!(
        block(client.program_text(&vessel(), "p1")),
        Ok("first\nlast".into())
    );
    assert_eq!(script.requests("terminal.read")[0]["lines"], u32::MAX);
}

#[test]
fn many_programs_started_at_once_all_start() {
    let (script, client) = opened("voyager-scripted-many", |method, params, _| {
        runs(method, params).then_some(Answer::Hold)
    });
    let starts: Vec<_> = (0..30)
        .map(|_| {
            let client = client.clone();
            thread::spawn(move || {
                block(client.start_program(&vessel(), invocation("sh", &[]))).life
            })
        })
        .collect();
    thread::sleep(Duration::from_millis(500));
    assert_eq!(
        asked(&script, "terminal.run").len(),
        crate::core::SCRIPT_CALLS
    );
    until("every start answering", || {
        thread::sleep(Duration::from_millis(20));
        script.release();
        starts.iter().all(JoinHandle::is_finished)
    });
    for start in starts {
        assert_eq!(start.join().unwrap(), Life::Running);
    }
}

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

fn the_person_minimises_the_vessel(model: &mut Model) {
    let id = model.layout.voyages[0].fleets[0].placements[0].id.clone();
    let minimise = Action::SetPlacementHidden { id, hidden: true };
    model.apply(minimise).unwrap();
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
    let canvas = arranged("voyager-scripted-open-closed", |model| {
        the_person_goes_to_another_fleet(model);
        let id = model.layout.voyages[0].fleets[0].id.clone();
        model.apply(Action::CloseFleet { id }).unwrap();
    });
    let opened = canvas
        .client
        .open_terminal(&canvas.vessel, "/usr".into(), Vec::new());
    let fleet = canvas.stored().voyages[0].fleets[0].id.clone();
    assert_eq!(block(opened), Err(format!("no open Fleet {}", fleet.0)));
    assert!(canvas.script.requests("terminal.run").is_empty());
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

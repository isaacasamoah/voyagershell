use super::*;
use crate::core::SCRIPT_CALLS;
use crate::core::scripted::{Answer, Script, plant, terminal};
use serde_json::{Value, json};
use std::{
    future::Future,
    pin::pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

mod placed;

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
fn a_start_works_after_core_refused_as_many_as_scripts_may_have_waiting() {
    let mut left = SCRIPT_CALLS;
    let refuse = move |method: &str, params: &Value, _| {
        let refused = runs(method, params) && left > 0;
        left -= usize::from(refused);
        refused.then_some(Answer::Refuse("spawn_failed"))
    };
    let (_script, client) = opened("voyager-scripted-start-again", refuse);
    let starts = thread::spawn(move || {
        let start = |_| block(client.start_program(&vessel(), invocation("sh", &[]))).life;
        (0..=SCRIPT_CALLS).map(start).collect::<Vec<_>>()
    });
    until("every start answering", || starts.is_finished());
    let lives = starts.join().unwrap();
    let refused = |life: &Life| matches!(life, Life::NotStarted { .. });
    assert!(lives[..SCRIPT_CALLS].iter().all(refused), "{lives:?}");
    assert_eq!(lives[SCRIPT_CALLS], Life::Running);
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
fn an_end_reported_before_an_older_list_arrives_is_not_lost() {
    let (script, client) = opened("voyager-scripted-crossed", |method, params, _| {
        (method == "terminal.list" && ours(params)).then_some(Answer::Hold)
    });
    script.seed_terminal(program("t21", "p1", "live", None));
    let waiting = waiting(&client, "p1");
    until("the first list", || lists(&script) == 1);
    let ended = json!({"seq":1,"type":"finished","terminal":"t21","data":{"reason":"killed"}});
    told(&client, "event", ended);
    script.release();
    until("a second list", || lists(&script) == 2);
    script.end_terminal("t21");
    script.release();
    assert_eq!(answer(waiting), stopped("It was killed"));
}

#[test]
fn a_program_core_lost_or_removed_ends_its_wait() {
    let (script, client) = opened("voyager-scripted-lost-removed", |_, _, _| None);
    script.seed_terminal(program("t21", "p1", "live", None));
    let lost = waiting(&client, "p1");
    until("the first list", || lists(&script) == 1);
    script.end_terminal("t21");
    let event = json!({"seq":1,"type":"lost","terminal":"t21","data":{}});
    told(&client, "event", event);
    assert_eq!(answer(lost), stopped("It was killed"));

    script.seed_terminal(program("t22", "p2", "live", None));
    let before = lists(&script);
    let removed = waiting(&client, "p2");
    until("the next list", || lists(&script) > before);
    script.remove_terminal("t22");
    let event = json!({"seq":2,"type":"removed","terminal":"t22","data":{}});
    told(&client, "event", event);
    assert_eq!(answer(removed), unknown("Core lists no program p2"));
}

#[test]
fn an_end_among_events_the_app_missed_is_read_when_core_lists_everything_again() {
    let (script, client) = opened("voyager-scripted-resync", |_, _, _| None);
    script.seed_terminal(program("t21", "p1", "live", None));
    let waiting = waiting(&client, "p1");
    until("the first list", || lists(&script) > 0);
    script.end_terminal("t21");
    let everything = [program("t21", "p1", "finished", Some("killed"))];
    told(&client, "missed", json!({"seq":9,"terminals":everything}));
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
    assert_eq!(asked(&script, "terminal.run").len(), SCRIPT_CALLS);
    until("every start answering", || {
        thread::sleep(Duration::from_millis(20));
        script.release();
        starts.iter().all(JoinHandle::is_finished)
    });
    for start in starts {
        assert_eq!(start.join().unwrap(), Life::Running);
    }
}

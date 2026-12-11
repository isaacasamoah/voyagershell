use super::*;
use crate::voyager_agent;
use crate::workspace::{Model, is_voyager};
use serde_json::{Value, json};
use std::collections::VecDeque;

const SESSION: &str = "5c1f0a52-7a4e-4d0b-9a55-0c1d2e3f4a5b";
const SCREEN: &str = "t4";
const SERVER: &str = "t9";

fn turns(readings: &[Turn]) -> (TurnRead, Arc<Mutex<usize>>) {
    let left = Mutex::new(readings.iter().copied().collect::<VecDeque<Turn>>());
    let read = Arc::new(Mutex::new(0));
    let count = Arc::clone(&read);
    let turn: TurnRead = Arc::new(move || {
        *count.lock().unwrap() += 1;
        left.lock().unwrap().pop_front().unwrap_or(Turn::Running)
    });
    (turn, read)
}

fn stopping() -> Restart {
    let restart = Restart::default();
    let wait = restart.press().unwrap();
    assert!(restart.wait(wait, &turns(&[Turn::Over]).0, Duration::ZERO));
    restart
}

fn starting() -> Restart {
    let restart = stopping();
    restart.starting("TWO");
    restart
}

#[test]
fn a_turn_that_is_over_lets_the_restart_go_ahead_at_the_first_read() {
    let restart = Restart::default();
    let wait = restart.press().unwrap();
    assert_eq!(restart.view(), View::waiting());
    assert!(!restart.closed());
    let (turn, read) = turns(&[Turn::Over]);
    assert!(restart.wait(wait, &turn, Duration::ZERO));
    assert_eq!(*read.lock().unwrap(), 1);
    assert_eq!(restart.view(), View::stopping());
    assert!(restart.closed());
}

#[test]
fn a_running_turn_keeps_the_restart_waiting_until_it_ends() {
    let restart = Restart::default();
    let wait = restart.press().unwrap();
    let watched = restart.clone();
    let (turn, read) = turns(&[Turn::Running, Turn::Running, Turn::Over]);
    let checked: TurnRead = Arc::new(move || {
        assert_eq!(watched.view(), View::waiting());
        assert!(!watched.closed());
        turn()
    });
    assert!(restart.wait(wait, &checked, Duration::ZERO));
    assert_eq!(*read.lock().unwrap(), 3);
    assert_eq!(restart.view(), View::stopping());
}

#[test]
fn cancel_during_the_wait_ends_it_and_shows_no_line() {
    let restart = Restart::default();
    let wait = restart.press().unwrap();
    let cancelled = restart.clone();
    let (turn, read) = turns(&[Turn::Running]);
    let cancelling: TurnRead = Arc::new(move || {
        let seen = turn();
        cancelled.cancel();
        seen
    });
    assert!(!restart.wait(wait, &cancelling, Duration::ZERO));
    assert_eq!(*read.lock().unwrap(), 1);
    assert_eq!(restart.view(), View::default());
    assert!(!restart.closed());
}

#[test]
fn a_cancel_that_lands_with_the_last_read_stops_nothing() {
    let restart = Restart::default();
    let wait = restart.press().unwrap();
    let cancelled = restart.clone();
    let cancelling: TurnRead = Arc::new(move || {
        cancelled.cancel();
        Turn::Over
    });
    assert!(!restart.wait(wait, &cancelling, Duration::ZERO));
    assert_eq!(restart.view(), View::default());
}

#[test]
fn a_second_press_while_one_is_pending_changes_nothing() {
    for (pending, shown) in [
        (
            {
                let restart = Restart::default();
                restart.press().unwrap();
                restart
            },
            View::waiting(),
        ),
        (stopping(), View::stopping()),
        (starting(), View::starting("TWO")),
    ] {
        assert!(pending.take_moved());
        assert_eq!(pending.press(), None, "{shown:?}");
        assert_eq!(pending.view(), shown);
        assert!(!pending.take_moved(), "{shown:?}");
    }
}

#[test]
fn a_cancelled_wait_cannot_end_the_restart_pressed_after_it() {
    let restart = Restart::default();
    let first = restart.press().unwrap();
    restart.cancel();
    let second = restart.press().unwrap();
    assert_ne!(first, second);
    let (turn, read) = turns(&[Turn::Over]);
    assert!(!restart.wait(first, &turn, Duration::ZERO));
    assert_eq!(*read.lock().unwrap(), 0);
    assert_eq!(restart.view(), View::waiting());
}

#[test]
fn only_a_waiting_restart_can_be_cancelled() {
    for (pending, shown) in [
        (stopping(), View::stopping()),
        (starting(), View::starting("TWO")),
    ] {
        pending.cancel();
        assert_eq!(pending.view(), shown);
        assert!(pending.closed());
    }
}

#[test]
fn a_halted_stop_shows_its_line_and_a_new_press_clears_it() {
    let restart = stopping();
    restart.halt(Halt::Refused.line());
    assert_eq!(restart.view(), View::settled(Some(Halt::Refused.line())));
    assert!(!restart.closed());
    assert!(restart.press().is_some());
    assert_eq!(restart.view(), View::waiting());
}

fn owing(replies: &Replies) -> Restart {
    let restart = Restart::new(replies.clone());
    let wait = restart.press().unwrap();
    assert!(restart.admit());
    assert!(restart.admit());
    replies.prompt_arrived("turn-1");
    assert!(!restart.prompts_settled());
    assert!(restart.wait(wait, &turns(&[Turn::Over]).0, Duration::ZERO));
    restart
}

fn settled_or_cancelled(restart: &Restart) -> (TurnRead, Arc<Mutex<usize>>) {
    let watched = restart.clone();
    let read = Arc::new(Mutex::new(0));
    let count = Arc::clone(&read);
    let turn: TurnRead = Arc::new(move || {
        let mut reads = count.lock().unwrap();
        *reads += 1;
        if watched.prompts_settled() {
            return Turn::Over;
        }
        if *reads >= 3 {
            watched.cancel();
        }
        Turn::Running
    });
    (turn, read)
}

fn a_new_press_goes_ahead_at_the_first_read(restart: &Restart) {
    let wait = restart.press().unwrap();
    let (turn, read) = settled_or_cancelled(restart);
    assert!(
        restart.wait(wait, &turn, Duration::ZERO),
        "the new press waited on prompts owed before the restart ended"
    );
    assert_eq!(*read.lock().unwrap(), 1);
}

#[test]
fn a_halted_restart_clears_the_count_so_a_new_press_waits_only_for_newer_prompts() {
    let replies = Replies::default();
    let restart = owing(&replies);
    restart.halt(Halt::Refused.line());
    a_new_press_goes_ahead_at_the_first_read(&restart);
}

#[test]
fn a_started_restart_clears_the_count_so_a_new_press_waits_only_for_newer_prompts() {
    for bound in [true, false] {
        let replies = Replies::default();
        let restart = owing(&replies);
        restart.starting("TWO");
        restart.started(bound);
        a_new_press_goes_ahead_at_the_first_read(&restart);
    }
}

#[test]
fn a_bound_voyager_ends_the_restart_with_no_line() {
    let restart = starting();
    restart.said("A note the bring-up said on its way");
    restart.started(true);
    assert_eq!(restart.view(), View::default());
    assert!(!restart.closed());
}

#[test]
fn a_start_that_left_voyager_unbound_shows_what_the_bring_up_said() {
    let restart = starting();
    restart.said("Voyager was not started: the stand-in refused");
    restart.started(false);
    assert_eq!(
        restart.view(),
        View::settled(Some("Voyager was not started: the stand-in refused".into()))
    );
    assert!(!restart.closed());
}

#[test]
fn a_line_said_outside_a_start_is_not_the_restarts_line() {
    let restart = stopping();
    restart.said("Voyager's binding was not written: disk full");
    restart.starting("TWO");
    restart.started(false);
    assert_eq!(restart.view(), View::default());
    let idle = Restart::default();
    idle.started(false);
    assert!(!idle.take_moved());
}

#[test]
fn each_change_is_reported_once() {
    let restart = Restart::default();
    assert!(!restart.take_moved());
    let wait = restart.press().unwrap();
    assert!(restart.take_moved());
    assert!(!restart.take_moved());
    assert!(restart.wait(wait, &turns(&[Turn::Over]).0, Duration::ZERO));
    assert!(restart.take_moved());
    restart.cancel();
    assert!(!restart.take_moved());
}

#[test]
fn each_halt_has_its_own_line() {
    assert_eq!(Halt::Refused.line(), RESTART_REFUSED);
    assert_eq!(Halt::Unread.line(), RESTART_UNREAD);
    assert_eq!(
        Halt::Unstopped("a-program".into()).line(),
        restart_unstopped("a-program")
    );
}

fn terminal(address: &str, state: &str, argv: &[String], extra: Value) -> Terminal {
    let mut value = json!({
        "address": address, "labels": {}, "argv": argv, "cwd": "/tmp",
        "state": state, "created_ms": 0, "screen": "exact", "cols": 80, "rows": 24
    });
    for (key, field) in extra.as_object().unwrap() {
        value[key] = field.clone();
    }
    serde_json::from_value(value).unwrap()
}

fn plain() -> &'static dyn Agent {
    voyager_agent::running(false)
}

fn served() -> &'static dyn Agent {
    voyager_agent::running(true)
}

fn record(agent: &dyn Agent, backend: Option<&str>) -> Vessel {
    let mut model = Model::default();
    let fresh = agent.fresh(SESSION);
    let launch = voyager_agent::with_thread(&fresh, SESSION).unwrap_or(fresh);
    model.ensure_voyager("/tmp", launch).unwrap();
    let vessel = model
        .layout
        .vessels
        .iter_mut()
        .find(|item| is_voyager(item))
        .unwrap();
    vessel.backend = backend.map(|address| CoreTerminalId(address.into()));
    vessel.clone()
}

fn screen_of(agent: &dyn Agent, pid: u32) -> Terminal {
    let argv = agent.command(agent.default_entry(), SESSION, true, None, None);
    terminal(
        SCREEN,
        "live",
        &argv,
        json!({"pid": pid, "foreground": {"pid": pid, "name": "screen-program", "argv": [], "cwd": "/tmp"}}),
    )
}

fn server_of(agent: &dyn Agent, vessel: &Vessel, pid: u32) -> Terminal {
    let server = agent.server(vessel).unwrap();
    terminal(
        SERVER,
        "live",
        &server.argv,
        json!({"pid": pid, "labels": {server.label.0: server.label.1},
            "foreground": {"pid": pid, "name": "server-program", "argv": [], "cwd": "/tmp"}}),
    )
}

fn unanswered() -> Error {
    Error::Uncertain("Core did not answer".into())
}

fn refused(kind: &str) -> Error {
    Error::Rejected {
        kind: kind.into(),
        message: "refused".into(),
    }
}

#[derive(Default)]
struct StandIn {
    screen: Option<Result<Terminal, Error>>,
    server: Option<Result<Option<Terminal>, Error>>,
    stops: VecDeque<Result<Stopped, Error>>,
    calls: Vec<String>,
}

impl StandIn {
    fn stopped(&self) -> Vec<&str> {
        self.calls
            .iter()
            .filter(|call| call.starts_with("stop"))
            .map(String::as_str)
            .collect()
    }
}

impl Programs for StandIn {
    fn screen(&mut self, terminal: &CoreTerminalId) -> Result<Terminal, Error> {
        self.calls.push(format!("read {}", terminal.0));
        self.screen.take().expect("one read of Voyager's screen")
    }

    fn server(&mut self, _: &Server) -> Result<Option<Terminal>, Error> {
        self.calls.push("list".into());
        self.server.take().expect("one list of Voyager's server")
    }

    fn stop(&mut self, terminal: &CoreTerminalId, pid: u32) -> Result<Stopped, Error> {
        self.calls.push(format!("stop {} {pid}", terminal.0));
        self.stops.pop_front().expect("a result for each stop")
    }
}

#[test]
fn a_verified_screen_is_stopped_by_its_terminal_and_the_pid_of_that_read() {
    let vessel = record(plain(), Some(SCREEN));
    let mut programs = StandIn {
        screen: Some(Ok(screen_of(plain(), 41))),
        stops: [Ok(Stopped::Ended)].into(),
        ..Default::default()
    };
    assert_eq!(stop(&mut programs, plain(), &vessel), Ok(()));
    assert_eq!(programs.calls, ["read t4", "stop t4 41"]);
}

#[test]
fn another_program_on_voyagers_terminal_is_refused_and_nothing_is_stopped() {
    let vessel = record(plain(), Some(SCREEN));
    let foreign = terminal(SCREEN, "live", &["/bin/bash".into()], json!({"pid": 41}));
    let mut other_session = screen_of(plain(), 41);
    for word in &mut other_session.argv {
        if word == SESSION {
            *word = "another-session".into();
        }
    }
    for seen in [foreign, other_session] {
        let mut programs = StandIn {
            screen: Some(Ok(seen)),
            ..Default::default()
        };
        assert_eq!(stop(&mut programs, plain(), &vessel), Err(Halt::Refused));
        assert!(programs.stopped().is_empty());
    }
}

#[test]
fn a_pid_that_changed_before_the_stop_is_refused_and_nothing_is_stopped() {
    let vessel = record(served(), Some(SCREEN));
    let mut programs = StandIn {
        screen: Some(Ok(screen_of(served(), 41))),
        server: Some(Ok(Some(server_of(served(), &vessel, 77)))),
        stops: [Err(refused("invalid_process"))].into(),
        ..Default::default()
    };
    assert_eq!(stop(&mut programs, served(), &vessel), Err(Halt::Refused));
    assert_eq!(programs.stopped(), ["stop t4 41"]);
}

#[test]
fn a_read_with_no_answer_stops_nothing() {
    let vessel = record(plain(), Some(SCREEN));
    let strange = terminal(SCREEN, "mystery", &[], json!({"pid": 41}));
    let mut unconfirmed = screen_of(plain(), 41);
    unconfirmed.state = "finished".into();
    unconfirmed.reason = Some("spawn_pending".into());
    let mut no_pid = screen_of(plain(), 41);
    no_pid.pid = None;
    for read in [
        Err(unanswered()),
        Err(refused("unavailable")),
        Ok(strange),
        Ok(unconfirmed),
        Ok(no_pid),
    ] {
        let mut programs = StandIn {
            screen: Some(read),
            ..Default::default()
        };
        assert_eq!(stop(&mut programs, plain(), &vessel), Err(Halt::Unread));
        assert!(programs.stopped().is_empty());
    }
}

#[test]
fn a_finished_or_missing_program_counts_as_stopped() {
    let vessel = record(served(), Some(SCREEN));
    let mut finished = screen_of(served(), 41);
    finished.state = "finished".into();
    for read in [Ok(finished), Err(refused("not_found"))] {
        let mut programs = StandIn {
            screen: Some(read),
            server: Some(Ok(None)),
            ..Default::default()
        };
        assert_eq!(stop(&mut programs, served(), &vessel), Ok(()));
        assert_eq!(programs.calls, ["read t4", "list"]);
    }
    let never_started = record(plain(), None);
    let mut programs = StandIn::default();
    assert_eq!(stop(&mut programs, plain(), &never_started), Ok(()));
    assert!(programs.calls.is_empty());
}

#[test]
fn a_served_voyager_stops_its_screen_first_and_then_its_server() {
    let vessel = record(served(), Some(SCREEN));
    let mut programs = StandIn {
        screen: Some(Ok(screen_of(served(), 41))),
        server: Some(Ok(Some(server_of(served(), &vessel, 77)))),
        stops: [Ok(Stopped::Ended), Ok(Stopped::Ended)].into(),
        ..Default::default()
    };
    assert_eq!(stop(&mut programs, served(), &vessel), Ok(()));
    assert_eq!(
        programs.calls,
        ["read t4", "list", "stop t4 41", "stop t9 77"]
    );
}

#[test]
fn a_server_that_cannot_be_read_stops_nothing_not_even_the_verified_screen() {
    let vessel = record(served(), Some(SCREEN));
    let mut no_pid = server_of(served(), &vessel, 77);
    no_pid.pid = None;
    for listed in [Err(unanswered()), Ok(Some(no_pid))] {
        let mut programs = StandIn {
            screen: Some(Ok(screen_of(served(), 41))),
            server: Some(listed),
            ..Default::default()
        };
        assert_eq!(stop(&mut programs, served(), &vessel), Err(Halt::Unread));
        assert!(programs.stopped().is_empty());
    }
}

#[test]
fn a_stop_whose_read_shows_the_program_live_or_gets_no_answer_goes_no_further() {
    let vessel = record(served(), Some(SCREEN));
    for unsettled in [Ok(Stopped::StillLive), Err(unanswered())] {
        let mut programs = StandIn {
            screen: Some(Ok(screen_of(served(), 41))),
            server: Some(Ok(Some(server_of(served(), &vessel, 77)))),
            stops: [unsettled].into(),
            ..Default::default()
        };
        assert_eq!(
            stop(&mut programs, served(), &vessel),
            Err(Halt::Unstopped("screen-program".into()))
        );
        assert_eq!(programs.stopped(), ["stop t4 41"]);
    }
}

#[test]
fn a_stopped_screen_with_an_unconfirmed_server_names_the_server() {
    let vessel = record(served(), Some(SCREEN));
    for unsettled in [
        Ok(Stopped::StillLive),
        Err(unanswered()),
        Err(refused("invalid_process")),
    ] {
        let mut programs = StandIn {
            screen: Some(Ok(screen_of(served(), 41))),
            server: Some(Ok(Some(server_of(served(), &vessel, 77)))),
            stops: [Ok(Stopped::Ended), unsettled].into(),
            ..Default::default()
        };
        assert_eq!(
            stop(&mut programs, served(), &vessel),
            Err(Halt::Unstopped("server-program".into()))
        );
        assert_eq!(programs.stopped(), ["stop t4 41", "stop t9 77"]);
    }
}

#[test]
fn a_program_core_names_no_foreground_for_is_named_by_its_command() {
    let vessel = record(plain(), Some(SCREEN));
    let mut seen = screen_of(plain(), 41);
    seen.foreground = None;
    let command = Path::new(&seen.argv[0])
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let mut programs = StandIn {
        screen: Some(Ok(seen)),
        stops: [Ok(Stopped::StillLive)].into(),
        ..Default::default()
    };
    assert_eq!(
        stop(&mut programs, plain(), &vessel),
        Err(Halt::Unstopped(command))
    );
}

#[test]
fn a_restart_on_the_same_agent_keeps_voyagers_record() {
    for agent in [plain(), served()] {
        let mut model = Model::default();
        let fresh = agent.fresh(SESSION);
        let launch = voyager_agent::with_thread(&fresh, SESSION).unwrap_or(fresh);
        model.ensure_voyager("/tmp", launch.clone()).unwrap();
        let recorded = |model: &Model| {
            model
                .layout
                .vessels
                .iter()
                .find(|item| is_voyager(item))
                .unwrap()
                .clone()
        };
        let mut vessel = recorded(&model);
        vessel.backend = Some(CoreTerminalId(SCREEN.into()));
        let mut programs = StandIn {
            screen: Some(Ok(screen_of(agent, 41))),
            server: Some(Ok(None)),
            stops: [Ok(Stopped::Ended)].into(),
            ..Default::default()
        };
        assert_eq!(stop(&mut programs, agent, &vessel), Ok(()));
        let again = agent.fresh("a-session-a-fresh-start-would-use");
        assert_eq!(model.ensure_voyager("/tmp", again), Ok(false));
        let kept = recorded(&model);
        assert_eq!(kept.launch, Some(launch));
        assert_eq!(agent.session(&kept), Some(SESSION));
        assert_eq!(voyager_agent::of(kept.launch.as_ref()).name(), agent.name());
    }
}

#[test]
fn a_restart_to_an_agent_that_cannot_start_stops_nothing_and_says_why() {
    let missing = crate::voyager_start::Unstartable::Missing {
        agent: "Codex",
        program: "codex".into(),
    };
    let mut stopped = false;
    let said = unless_unstartable(Err(missing), || {
        stopped = true;
        Ok(())
    });
    assert!(!stopped);
    let line = "Restart refused: Codex isn't installed here, because no codex program is on your PATH. Install Codex, or choose another agent in Settings. Nothing was stopped.";
    assert_eq!(said, Err(line.into()));
    let restart = stopping();
    restart.halt(line.into());
    assert_eq!(restart.view(), View::settled(Some(line.into())));
    assert!(!restart.closed());
    assert!(restart.press().is_some());
}

#[test]
fn a_restart_to_an_agent_that_can_start_goes_on_to_the_stop() {
    let mut stopped = false;
    let said = unless_unstartable(Ok(()), || {
        stopped = true;
        Err(Halt::Unread.line())
    });
    assert!(stopped);
    assert_eq!(said, Err(Halt::Unread.line()));
}

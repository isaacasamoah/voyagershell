use super::codex::Codex;
use super::contract::Server;
use super::*;
use crate::voyager_agent::codex_standin::Turns;
use std::sync::Mutex;

#[derive(Clone)]
struct Fake {
    running: Option<bool>,
    served: Served,
    notes: Arc<Mutex<Vec<String>>>,
}

impl Server for Fake {
    fn running(&self) -> Option<bool> {
        self.running
    }

    fn served(&self) -> Option<Served> {
        Some(self.served.clone())
    }

    fn note(&self, line: &str) {
        self.notes.lock().unwrap().push(line.to_owned());
    }
}

fn voyager(name: &str) -> (Turns, Codex<Fake>) {
    let (turns, served) = Turns::begin(name);
    let fake = Fake {
        running: Some(true),
        served,
        notes: Arc::default(),
    };
    (turns, Codex(fake))
}

fn notes(voyager: &Codex<Fake>) -> Vec<String> {
    voyager.0.notes.lock().unwrap().clone()
}

fn texts(turns: &mut Turns, method: &str) -> Vec<String> {
    turns
        .sent(method)
        .iter()
        .map(|call| call.text().to_owned())
        .collect()
}

fn settles(turns: &mut Turns, voyager: &Codex<Fake>, standing: Standing) {
    turns.until(&format!("the standing {standing:?}"), |_| {
        voyager.standing() == standing
    });
}

#[test]
fn a_request_while_an_approval_is_open_gets_the_needs_you_line_and_nothing_reaches_the_server() {
    let (mut turns, voyager) = voyager("approval");
    turns.approval();
    settles(&mut turns, &voyager, Standing::Blocked);
    let failure = voyager.say("[spoken] open the roadmap").unwrap_err();
    assert_eq!(failure.phrase, Phrase::NeedsYou);
    assert_eq!(failure.reason, "Not sent. Voyager needs you on Home first.");
    assert!(failure.refused);
    assert_eq!(voyager.prepare_rest(FirstPart::Running), Err(Blocked));
    assert!(
        turns
            .calls()
            .iter()
            .all(|call| call.method != "turn/start" && call.method != "turn/steer"),
        "a request reached the server while it held an approval: {:?}",
        turns.calls()
    );
}

#[test]
fn a_request_while_a_turn_runs_waits_and_gets_its_own_turn_and_reply() {
    let (mut turns, voyager) = voyager("own-turn");
    let replies = voyager.0.served.link().subscribe();
    assert_eq!(voyager.say("[spoken] rename the fleet"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    assert_eq!(voyager.say("[spoken] open the roadmap"), Ok(()));
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(
        texts(&mut turns, "turn/start"),
        ["[spoken] rename the fleet"]
    );
    turns.complete();
    turns.until("the held request's own turn/start", |turns| {
        turns.sent("turn/start").len() == 2
    });
    turns.complete();
    settles(&mut turns, &voyager, Standing::Idle);
    let ended: Vec<String> = replies
        .try_iter()
        .filter_map(|event| match event {
            crate::voyager_agent::ServedEvent::AgentMessage { turn, text, .. } => {
                Some(format!("{turn}: {text}"))
            }
            _ => None,
        })
        .collect();
    assert_eq!(ended, ["t1: [vy] reply to t1", "t2: [vy] reply to t2"]);
    assert_eq!(
        texts(&mut turns, "turn/start"),
        ["[spoken] rename the fleet", "[spoken] open the roadmap"]
    );
    assert!(notes(&voyager).is_empty());
}

#[test]
fn two_held_requests_go_in_order_each_after_the_turn_before_it_ends() {
    let (mut turns, voyager) = voyager("order");
    assert_eq!(voyager.say("first"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    assert_eq!(voyager.say("second"), Ok(()));
    assert_eq!(voyager.say("third"), Ok(()));
    turns.complete();
    turns.until("the second request", |turns| {
        turns.sent("turn/start").len() == 2
    });
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(texts(&mut turns, "turn/start"), ["first", "second"]);
    turns.complete();
    turns.until("the third request", |turns| {
        turns.sent("turn/start").len() == 3
    });
    assert_eq!(
        texts(&mut turns, "turn/start"),
        ["first", "second", "third"]
    );
}

#[test]
fn a_held_request_is_never_sent_after_the_connection_closes_and_the_chat_says_so() {
    let (mut turns, voyager) = voyager("closed");
    assert_eq!(voyager.say("first"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    assert_eq!(voyager.say("held"), Ok(()));
    turns.close();
    turns.until("the not-sent line in the chat", |_| {
        !notes(&voyager).is_empty()
    });
    assert_eq!(
        notes(&voyager),
        ["Not sent. I lost the connection to Voyager."]
    );
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(texts(&mut turns, "turn/start"), ["first"]);
}

#[test]
fn a_held_request_is_dropped_when_an_approval_opens_and_the_chat_says_voyager_needs_you() {
    let (mut turns, voyager) = voyager("held-approval");
    assert_eq!(voyager.say("first"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    assert_eq!(voyager.say("held"), Ok(()));
    turns.approval();
    turns.until("the needs-you line in the chat", |_| {
        !notes(&voyager).is_empty()
    });
    assert_eq!(
        notes(&voyager),
        ["Not sent. Voyager needs you on Home first."]
    );
    turns.resolve();
    settles(&mut turns, &voyager, Standing::Working);
    turns.complete();
    settles(&mut turns, &voyager, Standing::Idle);
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(texts(&mut turns, "turn/start"), ["first"]);
}

#[test]
fn the_rest_while_the_first_turn_runs_joins_it_with_no_interrupt() {
    let (mut turns, voyager) = voyager("steer");
    assert_eq!(voyager.say("[spoken] open the"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    let prepared = voyager.prepare_rest(FirstPart::Running).unwrap();
    assert_eq!(
        voyager.say_rest("[spoken] [whole] open the roadmap", prepared),
        Ok(())
    );
    let steered = turns.sent("turn/steer");
    assert_eq!(steered.len(), 1);
    assert_eq!(steered[0].params["expectedTurnId"], "t1");
    assert_eq!(steered[0].text(), "[spoken] [whole] open the roadmap");
    assert!(turns.sent("turn/interrupt").is_empty());
    assert_eq!(texts(&mut turns, "turn/start"), ["[spoken] open the"]);
}

#[test]
fn a_steer_refused_because_the_turn_ended_sends_the_whole_request_as_a_new_turn() {
    let (mut turns, voyager) = voyager("late-steer");
    assert_eq!(voyager.say("[spoken] open the"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    let prepared = voyager.prepare_rest(FirstPart::Running).unwrap();
    turns.complete();
    settles(&mut turns, &voyager, Standing::Idle);
    assert_eq!(
        voyager.say_rest("[spoken] [whole] open the roadmap", prepared),
        Ok(())
    );
    assert_eq!(turns.sent("turn/steer").len(), 1);
    assert_eq!(
        texts(&mut turns, "turn/start"),
        ["[spoken] open the", "[spoken] [whole] open the roadmap"]
    );
}

#[test]
fn the_rest_of_a_held_request_replaces_it_and_only_the_whole_request_is_sent() {
    let (mut turns, voyager) = voyager("held-rest");
    assert_eq!(voyager.say("typed work"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    assert_eq!(voyager.say("[spoken] open the"), Ok(()));
    let prepared = voyager.prepare_rest(FirstPart::Running).unwrap();
    assert_eq!(
        voyager.say_rest("[spoken] [whole] open the roadmap", prepared),
        Ok(())
    );
    assert!(turns.sent("turn/steer").is_empty());
    turns.complete();
    turns.until("the whole request", |turns| {
        turns.sent("turn/start").len() == 2
    });
    assert_eq!(
        texts(&mut turns, "turn/start"),
        ["typed work", "[spoken] [whole] open the roadmap"]
    );
}

#[test]
fn a_request_whose_turn_ends_without_its_echo_reads_not_sent_and_is_never_replayed() {
    let (mut turns, voyager) = voyager("unechoed");
    assert_eq!(voyager.say("[spoken] open the"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    let prepared = voyager.prepare_rest(FirstPart::Running).unwrap();
    turns.swallow();
    turns.complete_after(std::time::Duration::from_millis(100));
    let rest = voyager.say_rest("[spoken] [whole] open the roadmap", prepared);
    let failure = rest.unwrap_err();
    assert_eq!(failure.reason, "Not sent. I couldn't pass that to Voyager.");
    assert!(failure.refused);
    assert_eq!(turns.sent("turn/steer").len(), 1);
    assert_eq!(texts(&mut turns, "turn/start"), ["[spoken] open the"]);
}

#[test]
fn a_chat_message_while_a_turn_runs_steers_that_turn_and_nothing_stops_it() {
    let (mut turns, voyager) = voyager("chat-steer");
    assert_eq!(voyager.say("[spoken] tidy the fleet"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    assert_eq!(voyager.say("[chat] and rename it Docs"), Ok(()));
    let steered = turns.sent("turn/steer");
    assert_eq!(steered.len(), 1);
    assert_eq!(steered[0].params["expectedTurnId"], "t1");
    assert_eq!(steered[0].text(), "[chat] and rename it Docs");
    assert!(turns.sent("turn/interrupt").is_empty());
    assert_eq!(texts(&mut turns, "turn/start"), ["[spoken] tidy the fleet"]);
    turns.complete();
    settles(&mut turns, &voyager, Standing::Idle);
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(texts(&mut turns, "turn/start"), ["[spoken] tidy the fleet"]);
    assert!(notes(&voyager).is_empty());
}

#[test]
fn a_chat_message_is_delivered_when_the_server_accepts_it_without_waiting_for_its_echo() {
    let (mut turns, voyager) = voyager("chat-unechoed");
    assert_eq!(voyager.say("first"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    turns.swallow();
    let started = std::time::Instant::now();
    assert_eq!(voyager.say("[chat] also check the logs"), Ok(()));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "the chat message waited {:?} for its echo",
        started.elapsed()
    );
    assert_eq!(turns.sent("turn/steer").len(), 1);
}

#[test]
fn a_chat_message_whose_steer_is_refused_goes_once_as_a_new_turn() {
    let (mut turns, voyager) = voyager("chat-late");
    assert_eq!(voyager.say("first"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    turns.forget();
    assert_eq!(voyager.say("[chat] open the roadmap"), Ok(()));
    assert_eq!(turns.sent("turn/steer").len(), 1);
    assert_eq!(
        texts(&mut turns, "turn/start"),
        ["first", "[chat] open the roadmap"]
    );
}

#[test]
fn a_spoken_request_while_a_turn_runs_still_waits_after_a_chat_message_steered_it() {
    let (mut turns, voyager) = voyager("chat-then-spoken");
    assert_eq!(voyager.say("first"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    assert_eq!(voyager.say("[chat] and the second"), Ok(()));
    assert_eq!(voyager.say("[spoken] open the roadmap"), Ok(()));
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(turns.sent("turn/steer").len(), 1);
    assert_eq!(texts(&mut turns, "turn/start"), ["first"]);
    turns.complete();
    turns.until("the held spoken request's own turn", |turns| {
        turns.sent("turn/start").len() == 2
    });
    assert_eq!(
        texts(&mut turns, "turn/start"),
        ["first", "[spoken] open the roadmap"]
    );
}

#[test]
fn a_chat_message_while_voyager_is_idle_starts_a_turn() {
    let (mut turns, voyager) = voyager("chat-idle");
    settles(&mut turns, &voyager, Standing::Idle);
    assert_eq!(voyager.say("[chat] hello"), Ok(()));
    assert!(turns.sent("turn/steer").is_empty());
    assert_eq!(texts(&mut turns, "turn/start"), ["[chat] hello"]);
}

#[test]
fn a_closed_connection_while_core_reports_the_program_running_is_unreachable_not_stopped() {
    let (mut turns, voyager) = voyager("unreachable");
    settles(&mut turns, &voyager, Standing::Idle);
    turns.close();
    settles(&mut turns, &voyager, Standing::Unknown);
    let failure = voyager.say("[spoken] open the roadmap").unwrap_err();
    assert_eq!(failure.phrase, Phrase::Disconnected);
    let ended = Codex(Fake {
        running: Some(false),
        ..voyager.0.clone()
    });
    assert_eq!(ended.standing(), Standing::NotRunning);
    assert_eq!(ended.say("[spoken] hi").unwrap_err().phrase, Phrase::Gone);
}

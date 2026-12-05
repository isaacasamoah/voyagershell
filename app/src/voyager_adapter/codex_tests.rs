use super::codex::Codex;
use super::contract::Server;
use super::*;
use crate::voyager_agent::codex_standin::Turns;

#[derive(Clone)]
struct Fake {
    running: Option<bool>,
    served: Served,
}

impl Server for Fake {
    fn running(&self) -> Option<bool> {
        self.running
    }

    fn served(&self) -> Option<Served> {
        Some(self.served.clone())
    }
}

fn voyager(name: &str) -> (Turns, Codex<Fake>) {
    let (turns, served) = Turns::begin(name);
    let fake = Fake {
        running: Some(true),
        served,
    };
    (turns, Codex(fake))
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
fn a_request_whose_turn_ends_without_its_echo_reads_not_sent_and_is_never_replayed() {
    let (mut turns, voyager) = voyager("unechoed");
    assert_eq!(voyager.say("agent work"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    turns.swallow();
    turns.complete_after(std::time::Duration::from_millis(100));
    let failure = voyager.say("[spoken] open the roadmap").unwrap_err();
    assert_eq!(failure.reason, "Not sent. I couldn't pass that to Voyager.");
    assert!(failure.refused);
    assert_eq!(turns.sent("turn/steer").len(), 1);
    assert_eq!(texts(&mut turns, "turn/start"), ["agent work"]);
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

#[test]
fn interrupt_stops_the_running_turn_through_the_server_and_sends_nothing_when_idle() {
    let (mut turns, voyager) = voyager("interrupt");
    assert_eq!(voyager.interrupt(), None);
    assert!(turns.sent("turn/interrupt").is_empty());
    assert_eq!(voyager.say("[spoken] open the roadmap"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    assert_eq!(voyager.interrupt(), Some("interrupted".into()));
    let sent = turns.sent("turn/interrupt");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].params["turnId"], "t1");
    settles(&mut turns, &voyager, Standing::Idle);
}

#[test]
fn a_request_while_another_turn_runs_is_steered_into_that_turn_at_once() {
    let (mut turns, voyager) = voyager("steer-busy");
    assert_eq!(voyager.say("agent work"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    assert_eq!(voyager.say("[spoken] open the roadmap"), Ok(()));
    let steered = turns.sent("turn/steer");
    assert_eq!(steered.len(), 1);
    assert_eq!(steered[0].params["expectedTurnId"], "t1");
    assert_eq!(steered[0].text(), "[spoken] open the roadmap");
    assert!(turns.sent("turn/interrupt").is_empty());
    assert_eq!(texts(&mut turns, "turn/start"), ["agent work"]);
}

#[test]
fn a_request_after_an_interrupt_starts_its_own_turn() {
    let (mut turns, voyager) = voyager("after-interrupt");
    assert_eq!(voyager.say("[spoken] open the roadmap"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    assert_eq!(voyager.interrupt(), Some("interrupted".into()));
    assert_eq!(voyager.standing(), Standing::Idle);
    assert_eq!(voyager.say("[spoken] in the build fleet"), Ok(()));
    assert!(turns.sent("turn/steer").is_empty());
    assert_eq!(
        texts(&mut turns, "turn/start"),
        ["[spoken] open the roadmap", "[spoken] in the build fleet"]
    );
}

#[test]
fn a_codex_screen_tracked_after_the_snapshot_was_taken_does_not_refuse_a_prompt_as_not_running() {
    let mut facts = crate::activity::Activity::default();
    facts.begin();
    facts
        .install(serde_json::json!({"seq":0,"channel":9,"terminals":[]}))
        .unwrap();
    facts
        .notification(
            serde_json::json!({"jsonrpc":"2.0","method":"event","params":{
            "seq":1,"type":"created","terminal":"t2","data":{"state":"live"}}}),
        )
        .unwrap();
    facts.bind(["t2"]);
    for event in facts.take() {
        facts.apply(event);
    }
    let (mut turns, voyager) = voyager("tracked-late");
    settles(&mut turns, &voyager, Standing::Idle);
    let screen = Codex(Fake {
        running: facts.running("t2"),
        ..voyager.0.clone()
    });
    assert_eq!(screen.say("[spoken] open the roadmap"), Ok(()));
    assert_ne!(screen.standing(), Standing::NotRunning);
}

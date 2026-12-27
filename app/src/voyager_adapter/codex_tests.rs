use super::codex::Codex;
use super::contract::Server;
use super::*;
use crate::voyager_agent::codex_standin::Turns;
use voyager_principles::serves;

#[derive(Clone)]
struct Fake {
    running: Option<bool>,
    served: Option<Served>,
}

impl Server for Fake {
    fn running(&self) -> Option<bool> {
        self.running
    }

    fn served(&self) -> Option<Served> {
        self.served.clone()
    }
}

fn voyager(name: &str) -> (Turns, Codex<Fake>) {
    let (turns, served) = Turns::begin(name);
    let fake = Fake {
        running: Some(true),
        served: Some(served),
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
    assert_eq!(failure, SendFailure::Refused(Refusal::NeedsYou));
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
fn a_steer_the_server_accepts_is_delivered_even_if_its_turn_ends_before_the_echo() {
    let (mut turns, voyager) = voyager("unechoed");
    assert_eq!(voyager.say("agent work"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    turns.swallow();
    turns.complete_after(std::time::Duration::from_millis(100));
    assert_eq!(voyager.say("[spoken] open the roadmap"), Ok(()));
    assert_eq!(turns.sent("turn/steer").len(), 1);
    assert_eq!(texts(&mut turns, "turn/start"), ["agent work"]);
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
    assert_eq!(
        voyager.say("[spoken] open the roadmap"),
        Err(SendFailure::Refused(Refusal::Disconnected))
    );
    let ended = Codex(Fake {
        running: Some(false),
        ..voyager.0.clone()
    });
    assert_eq!(ended.standing(), Standing::NotRunning);
    assert_eq!(
        ended.say("[spoken] hi"),
        Err(SendFailure::Refused(Refusal::Gone))
    );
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

#[test]
fn a_spoken_steer_the_server_accepts_is_delivered_without_waiting_for_its_echo() {
    let (mut turns, voyager) = voyager("spoken-unechoed");
    assert_eq!(voyager.say("agent work"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    turns.swallow();
    let started = std::time::Instant::now();
    assert_eq!(voyager.say("[spoken] also check the logs"), Ok(()));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "the steer waited {:?} for its echo",
        started.elapsed()
    );
    assert_eq!(turns.sent("turn/steer").len(), 1);
}

#[test]
fn a_restart_pressed_after_a_steer_is_accepted_waits_for_its_echo_and_its_turn_end() {
    let (mut turns, voyager) = voyager("restart-steer");
    assert_eq!(voyager.say("agent work"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    turns.swallow();
    let replies = crate::replies::Replies::default();
    let restart = crate::client::Restart::new(replies.clone());
    let gated = super::restarting(Codex(voyager.0.clone()), restart.clone());
    assert_eq!(gated.say("[spoken] also check the logs"), Ok(()));
    assert_eq!(turns.sent("turn/steer").len(), 1);
    assert!(restart.press().is_some());
    assert!(!restart.prompts_settled());
    let mut mapped = crate::voyager_agent::ServedReplies::default();
    let ledger = std::sync::Mutex::new(crate::spoken::TurnLedger::default());
    let vessel = voyager_contract::VesselId(crate::workspace::VOYAGER_VESSEL.into());
    let serve = |event: crate::voyager_agent::ServedEvent,
                 mapped: &mut crate::voyager_agent::ServedReplies| {
        crate::client::served_event(&event, mapped, &replies, &ledger, &vessel);
    };
    serve(
        crate::voyager_agent::ServedEvent::UserMessage {
            turn: "t1".into(),
            client: None,
            text: "[spoken] also check the logs".into(),
        },
        &mut mapped,
    );
    assert!(!restart.prompts_settled());
    serve(
        crate::voyager_agent::ServedEvent::TurnCompleted {
            turn: "t1".into(),
            failure: None,
        },
        &mut mapped,
    );
    assert!(restart.prompts_settled());
}

#[test]
fn a_turn_that_ends_without_the_words_is_refused_and_sent_only_once() {
    let (mut turns, voyager) = voyager("dropped");
    settles(&mut turns, &voyager, Standing::Idle);
    turns.swallow();
    turns.complete_after(std::time::Duration::from_millis(100));
    assert_eq!(
        voyager.say("[spoken] open the roadmap"),
        Err(SendFailure::Refused(Refusal::NotRunning))
    );
    assert_eq!(turns.sent("turn/start").len(), 1);
}

#[test]
fn a_start_the_server_refuses_is_refused_and_one_it_does_not_settle_is_uncertain() {
    let (mut turns, voyager) = voyager("start-answers");
    settles(&mut turns, &voyager, Standing::Idle);
    turns.answers_next(serde_json::json!({"error":{"code":-32600,"message":"no"}}));
    assert_eq!(
        voyager.say("[spoken] open the roadmap"),
        Err(SendFailure::Refused(Refusal::NotRunning))
    );
    turns.answers_next(serde_json::json!({}));
    assert_eq!(
        voyager.say("[spoken] open the roadmap"),
        Err(SendFailure::Uncertain)
    );
    assert_eq!(turns.sent("turn/start").len(), 2);
}

#[test]
fn a_steer_the_server_does_not_settle_is_uncertain_and_never_sent_as_a_new_turn() {
    let (mut turns, voyager) = voyager("steer-unsettled");
    assert_eq!(voyager.say("agent work"), Ok(()));
    settles(&mut turns, &voyager, Standing::Working);
    turns.answers_next(serde_json::json!({}));
    assert_eq!(
        voyager.say("[spoken] open the roadmap"),
        Err(SendFailure::Uncertain)
    );
    assert_eq!(turns.sent("turn/steer").len(), 1);
    assert_eq!(texts(&mut turns, "turn/start"), ["agent work"]);
}

#[test]
fn a_codex_voyager_with_no_server_is_gone_and_nothing_is_sent() {
    let absent = Codex(Fake {
        running: None,
        served: None,
    });
    assert_eq!(
        absent.say("[spoken] open the roadmap"),
        Err(SendFailure::Refused(Refusal::Gone))
    );
    assert_eq!(absent.interrupt(), None);
}

serves!(
    Principle::EveryEffectIsKnown,
    a_start_the_server_refuses_is_refused_and_one_it_does_not_settle_is_uncertain,
    a_steer_the_server_does_not_settle_is_uncertain_and_never_sent_as_a_new_turn,
    a_turn_that_ends_without_the_words_is_refused_and_sent_only_once
);
serves!(
    Principle::EveryEffectIsKnown,
    a_request_while_an_approval_is_open_gets_the_needs_you_line_and_nothing_reaches_the_server
);
serves!(
    Principle::VoiceIsThePersons,
    a_chat_message_is_delivered_when_the_server_accepts_it_without_waiting_for_its_echo,
    a_chat_message_while_a_turn_runs_steers_that_turn_and_nothing_stops_it,
    a_chat_message_whose_steer_is_refused_goes_once_as_a_new_turn,
    a_request_after_an_interrupt_starts_its_own_turn,
    a_request_while_another_turn_runs_is_steered_into_that_turn_at_once
);

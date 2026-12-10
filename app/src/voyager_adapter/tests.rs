use super::claude::Claude;
use super::*;
use crate::replies::Replies;
use std::sync::Mutex;

struct Recorded {
    readings: Mutex<Vec<Standing>>,
    written: Mutex<Vec<&'static str>>,
}

impl Recorded {
    fn reading(readings: &[Standing]) -> Claude<Self> {
        Claude(Self {
            readings: Mutex::new(readings.iter().rev().copied().collect()),
            written: Mutex::default(),
        })
    }
}

impl Terminal for Recorded {
    fn standing(&self) -> Standing {
        self.written.lock().unwrap().push("read");
        self.readings
            .lock()
            .unwrap()
            .pop()
            .unwrap_or(Standing::Idle)
    }
    fn say(&self, _: &str) -> Result<(), SendFailure> {
        self.written.lock().unwrap().push("say");
        Ok(())
    }
    fn interrupt(&self) -> Option<String> {
        self.written.lock().unwrap().push("escape");
        Some("stopped".into())
    }
}

const KINDS: [(&str, Phrase); 7] = [
    ("blocked", Phrase::NeedsYou),
    ("not_found", Phrase::Gone),
    ("finished", Phrase::Gone),
    ("busy", Phrase::Busy),
    ("disconnected", Phrase::Disconnected),
    ("conflict", Phrase::NotRunning),
    ("anything_else", Phrase::NotRunning),
];

fn rejected(kind: &str, message: &str) -> ProgramError {
    ProgramError::Rejected {
        kind: kind.into(),
        message: message.into(),
    }
}

fn names_a_terminal(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    chars.windows(2).enumerate().any(|(at, pair)| {
        pair[0].eq_ignore_ascii_case(&'t')
            && pair[1].is_ascii_digit()
            && (at == 0 || !chars[at - 1].is_alphanumeric())
    })
}

#[test]
fn a_live_program_that_reports_nothing_is_unknown_and_the_idle_words_are_idle() {
    assert_eq!(standing_of(true, None), Standing::Unknown);
    for state in ["idle", "done", "error"] {
        assert_eq!(standing_of(true, Some(state)), Standing::Idle, "{state}");
    }
}

#[test]
fn working_and_blocked_are_read_from_the_programs_own_report() {
    assert_eq!(standing_of(true, Some("working")), Standing::Working);
    assert_eq!(standing_of(true, Some("blocked")), Standing::Blocked);
}

#[test]
fn a_program_that_is_gone_is_not_running_whatever_it_last_said() {
    assert_eq!(standing_of(false, Some("working")), Standing::NotRunning);
    assert_eq!(standing_of(false, None), Standing::NotRunning);
}

#[test]
fn a_failed_read_of_core_is_unknown_and_never_not_running() {
    let lost = ProgramError::Uncertain("Core did not answer".into());
    assert_eq!(standing_from(Err(lost)), Standing::Unknown);
    let refused = ProgramError::Rejected {
        kind: "not_found".into(),
        message: "no such program".into(),
    };
    assert_eq!(standing_from(Err(refused)), Standing::Unknown);
}

#[test]
fn a_refusal_from_core_is_known_and_an_unconfirmed_send_is_not() {
    let known = failure_of(&rejected("not_found", "no such terminal"));
    assert!(known.refused);
    assert_eq!(known.reason, "Not sent. Voyager isn't running.");
    let lost = failure_of(&ProgramError::Uncertain("no answer".into()));
    assert!(!lost.refused);
    assert_eq!(
        lost.reason,
        "I can't tell whether that reached Voyager, so I didn't send it again."
    );
}

#[test]
fn a_program_core_reports_ended_or_gone_is_not_running() {
    for state in [None, Some("done"), Some("working")] {
        let ended = standing_from(Ok(ProgramReply::Status {
            live: false,
            state: state.map(str::to_owned),
        }));
        assert_eq!(ended, Standing::NotRunning);
    }
}

#[test]
fn an_unclear_answer_is_unknown() {
    assert_eq!(
        standing_from(Ok(ProgramReply::Status {
            live: true,
            state: Some("starting".into())
        })),
        Standing::Unknown
    );
    assert_eq!(standing_from(Ok(ProgramReply::Sent)), Standing::Unknown);
    assert_eq!(
        standing_from(Ok(ProgramReply::Live(true))),
        Standing::Unknown
    );
}

#[test]
fn only_an_answer_that_says_not_working_counts_as_idle() {
    let said = |live, state: Option<&str>| {
        standing_from(Ok(ProgramReply::Status {
            live,
            state: state.map(str::to_owned),
        }))
    };
    assert_eq!(said(true, Some("done")), Standing::Idle);
    assert_eq!(said(true, None), Standing::Unknown);
    assert_eq!(said(false, None), Standing::NotRunning);
    assert_eq!(said(true, Some("working")), Standing::Working);
}

#[test]
fn each_refusal_kind_gets_the_note_that_matches_its_spoken_line() {
    let notes = [
        (
            "blocked",
            "Not sent. Voyager is waiting for an answer I can't show you.",
        ),
        ("not_found", "Not sent. Voyager isn't running."),
        ("finished", "Not sent. Voyager isn't running."),
        (
            "busy",
            "Not sent. Voyager can't take that right now. Try again in a moment.",
        ),
        (
            "disconnected",
            "Not sent. I lost the connection to Voyager.",
        ),
        ("conflict", "Not sent. I couldn't pass that to Voyager."),
        (
            "anything_else",
            "Not sent. I couldn't pass that to Voyager.",
        ),
    ];
    for (kind, note) in notes {
        assert_eq!(refusal(&rejected(kind, "Core's own words")), note, "{kind}");
    }
    for (kind, phrase) in KINDS {
        assert_eq!(failure_of(&rejected(kind, "x")).phrase, phrase, "{kind}");
        assert!(
            refusal(&rejected(kind, "x")).ends_with(phrase.words()),
            "{kind}"
        );
    }
}

#[test]
fn a_lost_or_uncertain_send_never_says_not_sent() {
    let lost = [
        ProgramError::Uncertain("Core result unconfirmed".into()),
        ProgramError::Uncertain("Core cancelled: send cancelled before typing".into()),
        ProgramError::Uncertain("Core internal: cannot save terminals".into()),
        rejected("unavailable", "registry persistence timed out"),
        rejected("unavailable", "t1 is still starting"),
    ];
    for error in &lost {
        let failure = failure_of(error);
        assert!(!failure.refused, "{error:?}");
        assert!(!failure.reason.contains("Not sent"), "{error:?}");
        assert_eq!(failure.reason, Phrase::Unconfirmed.words(), "{error:?}");
        assert_eq!(failure.phrase, Phrase::Unconfirmed, "{error:?}");
    }
}

#[test]
fn no_chat_note_carries_a_terminal_address_or_core_text() {
    let raw = "Not sent. t1 is blocked (parked)";
    let mut errors: Vec<ProgramError> = KINDS.iter().map(|(kind, _)| rejected(kind, raw)).collect();
    errors.push(ProgramError::Uncertain(format!("Core blocked: {raw}")));
    for error in &errors {
        let note = refusal(error);
        assert!(!names_a_terminal(&note), "{note}");
        assert!(!note.contains("t1") && !note.contains("parked"), "{note}");
        assert!(!note.contains("Core"), "{note}");
        assert!(!failure_of(error).reason.contains("(parked)"), "{note}");
    }
    assert!(names_a_terminal("Not sent. t1 is blocked"));
    assert!(!names_a_terminal("Voyager can't take that right now."));
}

#[test]
fn interrupting_a_terminal_voyager_presses_escape_once_and_gives_its_outcome() {
    let voyager = Recorded::reading(&[]);
    assert_eq!(voyager.interrupt(), Some("stopped".into()));
    assert_eq!(*voyager.0.written.lock().unwrap(), ["escape"]);
}

struct Listener {
    standing: Standing,
    said: Mutex<Vec<String>>,
}

impl Voyager for Listener {
    fn standing(&self) -> Standing {
        self.standing
    }
    fn say(&self, prompt: &str) -> Result<(), SendFailure> {
        self.said.lock().unwrap().push(prompt.into());
        Ok(())
    }
    fn interrupt(&self) -> Option<String> {
        None
    }
}

fn handed(name: &str, standing: Standing) -> Handed<Listener> {
    let folder = format!("voyager-spoken-{name}-{}", std::process::id());
    let profile = std::env::temp_dir().join(folder);
    let _ = fs::remove_dir_all(&profile);
    Handed {
        voyager: Listener {
            standing,
            said: Mutex::default(),
        },
        spoken: profile.join(SPOKEN_FOLDER),
    }
}

fn spoken_files(handed: &Handed<Listener>) -> Vec<String> {
    let Ok(listed) = fs::read_dir(&handed.spoken) else {
        return Vec::new();
    };
    let mut names: Vec<String> = listed
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn said(handed: &Handed<Listener>) -> Vec<String> {
    handed.voyager.said.lock().unwrap().clone()
}

fn spoken_request(bytes: usize) -> String {
    let mut request = crate::spoken::prompt("open the roadmap");
    let mut word = 0;
    while request.len() < bytes {
        request.push_str(&format!(" word{word}"));
        word += 1;
    }
    request.truncate(bytes);
    request
}

#[test]
fn a_spoken_request_past_the_input_limit_arrives_whole_through_a_file_the_prompt_names() {
    let handed = handed("past", Standing::Idle);
    let first = spoken_request(MAX_INPUT_BYTES + 1);
    let rest = spoken_request(MAX_INPUT_BYTES * 3);
    handed.say(&first).unwrap();
    handed.say(&rest).unwrap();
    let files = spoken_files(&handed);
    assert_eq!(files.len(), 2, "{files:?}");
    let prompts = said(&handed);
    for ((prompt, file), request) in prompts.iter().zip(&files).zip([&first, &rest]) {
        let path = handed.spoken.join(file);
        assert!(prompt.len() <= MAX_INPUT_BYTES);
        assert!(crate::spoken::is_spoken(prompt), "{prompt}");
        assert!(prompt.contains(&path.display().to_string()), "{prompt}");
        assert_eq!(&fs::read_to_string(&path).unwrap(), request);
    }
    let _ = fs::remove_dir_all(handed.spoken.parent().unwrap());
}

#[test]
fn a_typed_message_past_the_input_limit_is_handed_over_as_a_chat_prompt_and_never_as_spoken() {
    let handed = handed("typed", Standing::Idle);
    let mut message = crate::spoken::chat_prompt("summarise the roadmap");
    while message.len() <= MAX_INPUT_BYTES {
        message.push_str(" and the rest");
    }
    handed.say(&message).unwrap();
    let files = spoken_files(&handed);
    assert_eq!(files.len(), 1, "{files:?}");
    let prompts = said(&handed);
    let path = handed.spoken.join(&files[0]);
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].len() <= MAX_INPUT_BYTES);
    assert_eq!(
        crate::spoken::kind_of(&prompts[0]),
        crate::spoken::Kind::Chat,
        "{}",
        prompts[0]
    );
    assert!(!crate::spoken::is_spoken(&prompts[0]), "{}", prompts[0]);
    assert!(prompts[0].contains(&path.display().to_string()));
    assert_eq!(fs::read_to_string(&path).unwrap(), message);
    let _ = fs::remove_dir_all(handed.spoken.parent().unwrap());
}

#[test]
fn a_spoken_request_at_the_input_limit_goes_straight_to_voyager_and_writes_no_file() {
    let handed = handed("at", Standing::Idle);
    let request = spoken_request(MAX_INPUT_BYTES);
    handed.say(&request).unwrap();
    assert_eq!(said(&handed), vec![request]);
    assert!(!handed.spoken.exists());
}

fn seven_older_files(handed: &Handed<Listener>) -> Vec<String> {
    fs::create_dir_all(&handed.spoken).unwrap();
    let names: Vec<String> = (1..=7).map(|at| format!("{at:020}.txt")).collect();
    for name in &names {
        fs::write(handed.spoken.join(name), "older").unwrap();
    }
    names
}

#[test]
fn a_handoff_while_voyager_is_idle_keeps_only_the_five_latest_spoken_files() {
    let handed = handed("idle", Standing::Idle);
    let older = seven_older_files(&handed);
    handed.say(&spoken_request(MAX_INPUT_BYTES + 1)).unwrap();
    let kept = spoken_files(&handed);
    assert_eq!(kept.len(), 5, "{kept:?}");
    assert_eq!(kept[..4], older[3..]);
    assert!(kept[4] > older[6]);
    let _ = fs::remove_dir_all(handed.spoken.parent().unwrap());
}

#[test]
fn a_handoff_while_voyager_works_deletes_no_spoken_file() {
    let handed = handed("working", Standing::Working);
    let older = seven_older_files(&handed);
    handed.say(&spoken_request(MAX_INPUT_BYTES + 1)).unwrap();
    let kept = spoken_files(&handed);
    assert_eq!(kept.len(), 8, "{kept:?}");
    assert_eq!(kept[..7], older[..]);
    let _ = fs::remove_dir_all(handed.spoken.parent().unwrap());
}

#[test]
fn a_restart_goes_ahead_on_idle_or_not_running_and_waits_on_every_other_standing() {
    for standing in [Standing::Idle, Standing::NotRunning] {
        assert_eq!(turn_of(standing), Turn::Over, "{standing:?}");
    }
    for standing in [Standing::Working, Standing::Blocked, Standing::Unknown] {
        assert_eq!(turn_of(standing), Turn::Running, "{standing:?}");
    }
}

#[test]
fn the_turn_read_is_the_adapters_own_standing() {
    let voyager: Arc<dyn Voyager> =
        Arc::new(Recorded::reading(&[Standing::Working, Standing::Idle]));
    let read = read_turn(voyager, Restart::default());
    assert_eq!(read(), Turn::Running);
    assert_eq!(read(), Turn::Over);
}

fn restarting(restart: &Restart) -> Restarting<Claude<Recorded>> {
    Restarting {
        voyager: Recorded::reading(&[Standing::Working]),
        restart: restart.clone(),
    }
}

fn written(voyager: &Restarting<Claude<Recorded>>) -> Vec<&'static str> {
    voyager.voyager.0.written.lock().unwrap().clone()
}

fn stopping() -> Restart {
    let restart = Restart::default();
    let wait = restart.press().unwrap();
    let over: TurnRead = Arc::new(|| Turn::Over);
    assert!(restart.wait(wait, &over, std::time::Duration::ZERO));
    restart
}

#[test]
fn a_waiting_restart_still_passes_prompts_and_the_standing_through() {
    let restart = Restart::default();
    restart.press().unwrap();
    let voyager = restarting(&restart);
    assert_eq!(voyager.standing(), Standing::Working);
    assert_eq!(voyager.say("hello"), Ok(()));
    assert_eq!(written(&voyager), ["read", "say"]);
}

#[test]
fn a_restart_that_is_stopping_or_starting_refuses_prompts_with_the_not_running_note() {
    let starting = stopping();
    starting.starting("TWO");
    for restart in [stopping(), starting] {
        let voyager = restarting(&restart);
        let refusal = SendFailure {
            reason: refusal_note(Phrase::Gone),
            refused: true,
            phrase: Phrase::Gone,
        };
        assert_eq!(voyager.say("hello"), Err(refusal));
        assert_eq!(voyager.standing(), Standing::NotRunning);
        assert!(written(&voyager).is_empty());
    }
}

#[test]
fn prompts_pass_again_once_the_restart_has_started_voyager() {
    let restart = stopping();
    restart.starting("TWO");
    let voyager = restarting(&restart);
    assert!(voyager.say("early").is_err());
    restart.started(true);
    assert_eq!(voyager.say("hello"), Ok(()));
    assert_eq!(written(&voyager), ["say"]);
}

struct Still {
    standing: Standing,
    said: Mutex<Vec<String>>,
    refusal: Option<Phrase>,
}

impl Voyager for Still {
    fn standing(&self) -> Standing {
        self.standing
    }
    fn say(&self, prompt: &str) -> Result<(), SendFailure> {
        if let Some(phrase) = self.refusal {
            return Err(SendFailure {
                reason: refusal_note(phrase),
                refused: true,
                phrase,
            });
        }
        self.said.lock().unwrap().push(prompt.into());
        Ok(())
    }
    fn interrupt(&self) -> Option<String> {
        None
    }
}

#[derive(Clone, Copy, Debug)]
enum Agent {
    Claude,
    Codex,
}

struct Signals {
    agent: Agent,
    replies: Replies,
    mapped: Mutex<crate::voyager_agent::ServedReplies>,
    turns: Mutex<crate::spoken::TurnLedger>,
    ended: Mutex<bool>,
}

impl Signals {
    fn of(agent: Agent, replies: &Replies) -> Arc<Self> {
        Arc::new(Self {
            agent,
            replies: replies.clone(),
            mapped: Mutex::default(),
            turns: Mutex::default(),
            ended: Mutex::new(false),
        })
    }

    fn served(&self, event: crate::voyager_agent::ServedEvent) {
        crate::client::served_event(
            &event,
            &mut self.mapped.lock().unwrap(),
            &self.replies,
            &self.turns,
            &voyager_contract::VesselId(crate::workspace::VOYAGER_VESSEL.into()),
        );
    }

    fn arrive(&self, turn: &str) {
        match self.agent {
            Agent::Claude => self.replies.prompt_arrived(turn),
            Agent::Codex => self.served(crate::voyager_agent::ServedEvent::UserMessage {
                turn: turn.into(),
                client: None,
                text: spoken::prompt("what is the build crew working on"),
            }),
        }
    }

    fn end(&self, turn: &str) {
        match self.agent {
            Agent::Claude => {
                self.replies
                    .accept(voyager_contract::reply::ReplyEvent::TurnEnd {
                        turn: turn.into(),
                        text: "[vy] The crew is running the tests.".into(),
                    });
            }
            Agent::Codex => self.served(crate::voyager_agent::ServedEvent::TurnCompleted {
                turn: turn.into(),
                failure: None,
            }),
        }
        *self.ended.lock().unwrap() = true;
    }

    fn ended(&self) -> bool {
        *self.ended.lock().unwrap()
    }
}

fn idle_voyager(restart: &Restart) -> Arc<Restarting<Still>> {
    Arc::new(Restarting {
        voyager: Still {
            standing: Standing::Idle,
            said: Mutex::default(),
            refusal: None,
        },
        restart: restart.clone(),
    })
}

fn scripted(
    read: TurnRead,
    steps: Vec<Box<dyn Fn() + Send + Sync>>,
) -> (TurnRead, Arc<Mutex<usize>>) {
    let reads = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&reads);
    let turn: TurnRead = Arc::new(move || {
        let seen = read();
        let mut count = counted.lock().unwrap();
        if let Some(step) = steps.get(*count) {
            step();
        }
        *count += 1;
        seen
    });
    (turn, reads)
}

fn a_prompt_sent_between_the_idle_read_and_stopping_is_never_stopped_mid_turn(agent: Agent) {
    let replies = Replies::default();
    let restart = Restart::new(replies.clone());
    let voyager = idle_voyager(&restart);
    let signals = Signals::of(agent, &replies);
    let wait = restart.press().unwrap();
    let read = read_turn(voyager.clone(), restart.clone());
    let (sender, arriving, ending) = (voyager.clone(), signals.clone(), signals.clone());
    let (turn, _) = scripted(
        read,
        vec![
            Box::new(move || assert_eq!(sender.say("[spoken] one"), Ok(()))),
            Box::new(|| {}),
            Box::new(move || arriving.arrive("turn-1")),
            Box::new(move || ending.end("turn-1")),
        ],
    );
    assert!(
        restart.wait(wait, &turn, std::time::Duration::ZERO),
        "{agent:?}"
    );
    assert!(
        signals.ended(),
        "{agent:?}: Voyager was stopped before the prompt's turn ended"
    );
}

#[test]
fn a_prompt_sent_between_the_idle_read_and_stopping_is_never_stopped_mid_turn_for_claude() {
    a_prompt_sent_between_the_idle_read_and_stopping_is_never_stopped_mid_turn(Agent::Claude);
}

#[test]
fn a_prompt_sent_between_the_idle_read_and_stopping_is_never_stopped_mid_turn_for_codex() {
    a_prompt_sent_between_the_idle_read_and_stopping_is_never_stopped_mid_turn(Agent::Codex);
}

fn a_prompt_accepted_before_core_reports_it_keeps_the_restart_waiting_until_its_turn_ends(
    agent: Agent,
) {
    let replies = Replies::default();
    let restart = Restart::new(replies.clone());
    let voyager = idle_voyager(&restart);
    let signals = Signals::of(agent, &replies);
    let wait = restart.press().unwrap();
    assert_eq!(voyager.say("[spoken] two"), Ok(()));
    let read = read_turn(voyager.clone(), restart.clone());
    let (arriving, ending) = (signals.clone(), signals.clone());
    let (turn, _) = scripted(
        read,
        vec![
            Box::new(|| {}),
            Box::new(move || arriving.arrive("turn-2")),
            Box::new(move || ending.end("turn-2")),
        ],
    );
    assert!(
        restart.wait(wait, &turn, std::time::Duration::ZERO),
        "{agent:?}"
    );
    assert!(
        signals.ended(),
        "{agent:?}: Voyager was stopped before the prompt's turn ended"
    );
}

#[test]
fn a_prompt_accepted_before_core_reports_it_keeps_the_restart_waiting_until_its_turn_ends_for_claude()
 {
    a_prompt_accepted_before_core_reports_it_keeps_the_restart_waiting_until_its_turn_ends(
        Agent::Claude,
    );
}

#[test]
fn a_prompt_accepted_before_core_reports_it_keeps_the_restart_waiting_until_its_turn_ends_for_codex()
 {
    a_prompt_accepted_before_core_reports_it_keeps_the_restart_waiting_until_its_turn_ends(
        Agent::Codex,
    );
}

fn a_turn_end_never_seen_keeps_the_restart_waiting_and_cancel_still_ends_it(agent: Agent) {
    let replies = Replies::default();
    let restart = Restart::new(replies.clone());
    let voyager = idle_voyager(&restart);
    let signals = Signals::of(agent, &replies);
    let wait = restart.press().unwrap();
    assert_eq!(voyager.say("[spoken] three"), Ok(()));
    signals.arrive("turn-3");
    let read = read_turn(voyager.clone(), restart.clone());
    let watched = restart.clone();
    let cancelling = restart.clone();
    let mut steps: Vec<Box<dyn Fn() + Send + Sync>> = Vec::new();
    for _ in 0..5 {
        let watched = watched.clone();
        steps.push(Box::new(move || {
            assert_eq!(
                watched.view(),
                voyager_contract::settings::Restart::waiting()
            );
        }));
    }
    steps.push(Box::new(move || cancelling.cancel()));
    let (turn, reads) = scripted(read, steps);
    assert!(
        !restart.wait(wait, &turn, std::time::Duration::ZERO),
        "{agent:?}"
    );
    assert_eq!(*reads.lock().unwrap(), 6, "{agent:?}");
    assert_eq!(
        restart.view(),
        voyager_contract::settings::Restart::default(),
        "{agent:?}"
    );
    assert!(!restart.closed(), "{agent:?}");
}

#[test]
fn a_turn_end_never_seen_keeps_the_restart_waiting_and_cancel_still_ends_it_for_claude() {
    a_turn_end_never_seen_keeps_the_restart_waiting_and_cancel_still_ends_it(Agent::Claude);
}

#[test]
fn a_turn_end_never_seen_keeps_the_restart_waiting_and_cancel_still_ends_it_for_codex() {
    a_turn_end_never_seen_keeps_the_restart_waiting_and_cancel_still_ends_it(Agent::Codex);
}

#[test]
fn a_prompt_core_refused_is_not_owed() {
    let replies = Replies::default();
    let restart = Restart::new(replies.clone());
    let refusing = Restarting {
        voyager: Still {
            standing: Standing::Idle,
            said: Mutex::default(),
            refusal: Some(Phrase::refused("not_found")),
        },
        restart: restart.clone(),
    };
    let wait = restart.press().unwrap();
    assert!(
        refusing
            .say("[spoken] four")
            .is_err_and(|failure| failure.refused)
    );
    let read = read_turn(idle_voyager(&restart), restart.clone());
    assert!(restart.wait(wait, &read, std::time::Duration::ZERO));
}

#[test]
fn a_voyager_that_is_not_running_restarts_with_a_prompt_still_owed() {
    let replies = Replies::default();
    let restart = Restart::new(replies.clone());
    let wait = restart.press().unwrap();
    assert!(restart.admit());
    let gone: Arc<dyn Voyager> = Arc::new(Still {
        standing: Standing::NotRunning,
        said: Mutex::default(),
        refusal: None,
    });
    let read = read_turn(gone, restart.clone());
    assert!(restart.wait(wait, &read, std::time::Duration::ZERO));
}

fn user_message(turn: &str, text: &str) -> crate::voyager_agent::ServedEvent {
    crate::voyager_agent::ServedEvent::UserMessage {
        turn: turn.into(),
        client: None,
        text: text.into(),
    }
}

#[test]
fn every_codex_user_message_records_its_turn_as_arrived_and_its_completion_as_ended() {
    let replies = Replies::default();
    let signals = Signals::of(Agent::Codex, &replies);
    signals.served(user_message("turn-1", "rename the build tab"));
    assert_eq!(replies.arrivals(), 1);
    assert!(!replies.latest_ended());
    signals.served(crate::voyager_agent::ServedEvent::TurnCompleted {
        turn: "turn-1".into(),
        failure: None,
    });
    assert!(replies.latest_ended());
}

#[test]
fn only_a_spoken_codex_message_starts_the_persons_spoken_turn() {
    let replies = Replies::default();
    let signals = Signals::of(Agent::Codex, &replies);
    signals.served(user_message("turn-1", "rename the build tab"));
    assert!(!replies.spoken_turn_running());
    signals.served(user_message(
        "turn-2",
        &spoken::prompt("rename the build tab"),
    ));
    assert!(replies.spoken_turn_running());
}

fn an_interrupt_and_its_follow_up_keep_the_restart_waiting_until_the_follow_up_turn_ends(
    agent: Agent,
) {
    let replies = Replies::default();
    let restart = Restart::new(replies.clone());
    let voyager = idle_voyager(&restart);
    let signals = Signals::of(agent, &replies);
    signals.arrive("turn-0");
    let wait = restart.press().unwrap();
    let read = read_turn(voyager.clone(), restart.clone());
    let (interrupting, arriving, ending) = (signals.clone(), signals.clone(), signals.clone());
    let (turn, _) = scripted(
        read,
        vec![
            Box::new(move || {
                voyager.interrupt();
                interrupting.end("turn-0");
                assert_eq!(voyager.say("[spoken] all of it"), Ok(()));
            }),
            Box::new(move || arriving.arrive("turn-1")),
            Box::new(move || ending.end("turn-1")),
        ],
    );
    assert!(restart.wait(wait, &turn, std::time::Duration::ZERO));
    assert_eq!(
        replies.arrivals(),
        2,
        "{agent:?}: stopped before the follow-up arrived"
    );
    assert!(
        replies.latest_ended(),
        "{agent:?}: stopped before the follow-up's turn ended"
    );
}

#[test]
fn an_interrupt_and_its_follow_up_keep_the_restart_waiting_for_claude() {
    an_interrupt_and_its_follow_up_keep_the_restart_waiting_until_the_follow_up_turn_ends(
        Agent::Claude,
    );
}

#[test]
fn an_interrupt_and_its_follow_up_keep_the_restart_waiting_for_codex() {
    an_interrupt_and_its_follow_up_keep_the_restart_waiting_until_the_follow_up_turn_ends(
        Agent::Codex,
    );
}

fn cancelled_after(restart: &Restart, reads: usize) -> (TurnRead, Arc<Mutex<usize>>) {
    let mut steps: Vec<Box<dyn Fn() + Send + Sync>> = (1..reads)
        .map(|_| Box::new(|| {}) as Box<dyn Fn() + Send + Sync>)
        .collect();
    let cancelling = restart.clone();
    steps.push(Box::new(move || cancelling.cancel()));
    let voyager: Arc<dyn Voyager> = idle_voyager(restart);
    scripted(read_turn(voyager, restart.clone()), steps)
}

#[test]
fn a_lost_arrival_holds_only_the_restart_it_was_sent_under_and_cancel_then_a_new_press_goes_ahead()
{
    let replies = Replies::default();
    let restart = Restart::new(replies.clone());
    let voyager = idle_voyager(&restart);
    let first = restart.press().unwrap();
    assert_eq!(voyager.say("[spoken] lost on the way"), Ok(()));
    let (turn, _) = cancelled_after(&restart, 3);
    assert!(!restart.wait(first, &turn, std::time::Duration::ZERO));
    let second = restart.press().unwrap();
    let (turn, reads) = cancelled_after(&restart, 3);
    assert!(restart.wait(second, &turn, std::time::Duration::ZERO));
    assert_eq!(*reads.lock().unwrap(), 1);
}

#[test]
fn a_lost_turn_end_holds_only_the_restart_it_was_seen_under_and_cancel_then_a_new_press_goes_ahead()
{
    for agent in [Agent::Claude, Agent::Codex] {
        let replies = Replies::default();
        let restart = Restart::new(replies.clone());
        let voyager = idle_voyager(&restart);
        let signals = Signals::of(agent, &replies);
        let first = restart.press().unwrap();
        assert_eq!(voyager.say("[spoken] its end is lost"), Ok(()));
        signals.arrive("turn-1");
        let (turn, _) = cancelled_after(&restart, 3);
        assert!(
            !restart.wait(first, &turn, std::time::Duration::ZERO),
            "{agent:?}"
        );
        let second = restart.press().unwrap();
        let (turn, reads) = cancelled_after(&restart, 3);
        assert!(
            restart.wait(second, &turn, std::time::Duration::ZERO),
            "{agent:?}"
        );
        assert_eq!(*reads.lock().unwrap(), 1, "{agent:?}");
    }
}

fn a_restart_goes_ahead_once_the_follow_up_said_after_an_escape_has_arrived_and_ended(
    agent: Agent,
) {
    let replies = Replies::default();
    let restart = Restart::new(replies.clone());
    let voyager = idle_voyager(&restart);
    let signals = Signals::of(agent, &replies);
    signals.arrive("turn-0");
    let wait = restart.press().unwrap();
    let read = read_turn(voyager.clone(), restart.clone());
    let (escaping, sending) = (voyager.clone(), voyager.clone());
    let (interrupted, arriving, ending) = (signals.clone(), signals.clone(), signals.clone());
    let cancelling = restart.clone();
    let (turn, reads) = scripted(
        read,
        vec![
            Box::new(move || {
                escaping.interrupt();
                interrupted.end("turn-0");
            }),
            Box::new(|| {}),
            Box::new(move || assert_eq!(sending.say("[spoken] all of it"), Ok(()))),
            Box::new(move || arriving.arrive("turn-1")),
            Box::new(move || ending.end("turn-1")),
            Box::new(|| {}),
            Box::new(move || cancelling.cancel()),
        ],
    );
    assert!(
        restart.wait(wait, &turn, std::time::Duration::ZERO),
        "{agent:?}: the restart never went ahead after the follow-up's turn ended"
    );
    assert_eq!(
        replies.arrivals(),
        2,
        "{agent:?}: stopped between the Escape and its follow-up"
    );
    assert!(
        replies.latest_ended(),
        "{agent:?}: stopped before the follow-up's turn ended"
    );
    assert_eq!(
        *reads.lock().unwrap(),
        6,
        "{agent:?}: did not go ahead on the first read after the follow-up's turn ended"
    );
}

#[test]
fn a_restart_goes_ahead_once_the_follow_up_said_after_an_escape_has_arrived_and_ended_for_claude() {
    a_restart_goes_ahead_once_the_follow_up_said_after_an_escape_has_arrived_and_ended(
        Agent::Claude,
    );
}

#[test]
fn a_restart_goes_ahead_once_the_follow_up_said_after_an_escape_has_arrived_and_ended_for_codex() {
    a_restart_goes_ahead_once_the_follow_up_said_after_an_escape_has_arrived_and_ended(
        Agent::Codex,
    );
}

fn a_restart_goes_ahead_once_the_escaped_turn_ends_when_the_follow_up_is_refused(agent: Agent) {
    let replies = Replies::default();
    let restart = Restart::new(replies.clone());
    let refusing = Arc::new(Restarting {
        voyager: Still {
            standing: Standing::Idle,
            said: Mutex::default(),
            refusal: Some(Phrase::NotRunning),
        },
        restart: restart.clone(),
    });
    let signals = Signals::of(agent, &replies);
    signals.arrive("turn-0");
    let wait = restart.press().unwrap();
    let read = read_turn(idle_voyager(&restart), restart.clone());
    let (escaping, sending) = (refusing.clone(), refusing);
    let interrupted = signals.clone();
    let cancelling = restart.clone();
    let (turn, reads) = scripted(
        read,
        vec![
            Box::new(move || {
                escaping.interrupt();
                interrupted.end("turn-0");
            }),
            Box::new(move || {
                assert!(
                    sending
                        .say("[spoken] all of it")
                        .is_err_and(|failure| failure.refused)
                );
            }),
            Box::new(|| {}),
            Box::new(move || cancelling.cancel()),
        ],
    );
    assert!(
        restart.wait(wait, &turn, std::time::Duration::ZERO),
        "{agent:?}: a refused follow-up kept the Escape's count owed"
    );
    assert_eq!(
        *reads.lock().unwrap(),
        3,
        "{agent:?}: did not go ahead on the first read after the follow-up was refused"
    );
}

#[test]
fn a_restart_goes_ahead_once_the_escaped_turn_ends_when_the_follow_up_is_refused_for_claude() {
    a_restart_goes_ahead_once_the_escaped_turn_ends_when_the_follow_up_is_refused(Agent::Claude);
}

#[test]
fn a_restart_goes_ahead_once_the_escaped_turn_ends_when_the_follow_up_is_refused_for_codex() {
    a_restart_goes_ahead_once_the_escaped_turn_ends_when_the_follow_up_is_refused(Agent::Codex);
}

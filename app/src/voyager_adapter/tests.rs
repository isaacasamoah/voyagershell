use super::claude::Claude;
use super::*;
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

#[test]
fn a_rest_after_the_first_turn_ended_is_sent_whole_with_no_read_and_no_escape() {
    let voyager = Recorded::reading(&[]);
    assert_eq!(voyager.prepare_rest(FirstPart::Ended), Ok(Prepared::Whole));
    assert!(voyager.0.written.lock().unwrap().is_empty());
}

#[test]
fn a_running_first_turn_is_interrupted_once_after_one_read() {
    for standing in [Standing::Working, Standing::Idle, Standing::NotRunning] {
        let voyager = Recorded::reading(&[standing]);
        assert_eq!(
            voyager.prepare_rest(FirstPart::Running),
            Ok(Prepared::Interrupted("stopped".into())),
            "{standing:?}"
        );
        assert_eq!(*voyager.0.written.lock().unwrap(), ["read", "escape"]);
    }
}

#[test]
fn a_voyager_waiting_for_a_permission_gets_no_escape() {
    let voyager = Recorded::reading(&[Standing::Blocked]);
    assert_eq!(voyager.prepare_rest(FirstPart::Running), Err(Blocked));
    assert_eq!(*voyager.0.written.lock().unwrap(), ["read"]);
}

#[test]
fn an_unknown_standing_is_read_once_more_before_the_escape() {
    let voyager = Recorded::reading(&[Standing::Unknown, Standing::Blocked]);
    assert_eq!(voyager.prepare_rest(FirstPart::Running), Err(Blocked));
    assert_eq!(*voyager.0.written.lock().unwrap(), ["read", "read"]);
    let voyager = Recorded::reading(&[Standing::Unknown, Standing::Unknown]);
    assert_eq!(
        voyager.prepare_rest(FirstPart::Running),
        Ok(Prepared::Interrupted("stopped".into()))
    );
    assert_eq!(
        *voyager.0.written.lock().unwrap(),
        ["read", "read", "escape"]
    );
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
        ("blocked", "Not sent. Voyager needs you on Home first."),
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
    let raw = "Not sent. t1 is blocked (waiting)";
    let mut errors: Vec<ProgramError> = KINDS.iter().map(|(kind, _)| rejected(kind, raw)).collect();
    errors.push(ProgramError::Uncertain(format!("Core blocked: {raw}")));
    for error in &errors {
        let note = refusal(error);
        assert!(!names_a_terminal(&note), "{note}");
        assert!(!note.contains("t1") && !note.contains("waiting"), "{note}");
        assert!(!note.contains("Core"), "{note}");
        assert!(!failure_of(error).reason.contains("(waiting)"), "{note}");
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

#[test]
fn the_rest_to_a_terminal_voyager_is_said_like_any_request() {
    let voyager = Recorded::reading(&[Standing::Working]);
    let prepared = voyager.prepare_rest(FirstPart::Running).unwrap();
    assert_eq!(voyager.say_rest("[spoken] [whole] rest", prepared), Ok(()));
    assert_eq!(
        *voyager.0.written.lock().unwrap(),
        ["read", "escape", "say"]
    );
}

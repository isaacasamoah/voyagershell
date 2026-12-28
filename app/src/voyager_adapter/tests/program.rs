use super::*;

fn rejected(kind: RefusalKind, message: &str) -> ProgramError {
    ProgramError::Rejected {
        kind,
        message: message.into(),
    }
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
        kind: RefusalKind::NotFound,
        message: "no such program".into(),
    };
    assert_eq!(standing_from(Err(refused)), Standing::Unknown);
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
fn each_refusal_kind_gets_its_note() {
    let notes = [
        (
            RefusalKind::Blocked,
            "Not sent. Voyager is waiting for an answer I can't show you.",
        ),
        (RefusalKind::NotFound, "Not sent. Voyager isn't running."),
        (RefusalKind::Finished, "Not sent. Voyager isn't running."),
        (
            RefusalKind::Busy,
            "Not sent. Voyager can't take that right now. Try again in a moment.",
        ),
        (
            RefusalKind::Disconnected,
            "Not sent. I lost the connection to Voyager.",
        ),
        (
            RefusalKind::Conflict,
            "Not sent. I couldn't pass that to Voyager.",
        ),
        (
            RefusalKind::Config,
            "Not sent. I couldn't pass that to Voyager.",
        ),
    ];
    for (kind, note) in notes {
        assert_eq!(
            failure_of(&rejected(kind, "Core's own words")).reason(),
            note,
            "{kind}"
        );
    }
}

#[test]
fn a_lost_or_unavailable_send_is_uncertain() {
    let lost = [
        ProgramError::Uncertain("Core result unconfirmed".into()),
        ProgramError::Uncertain("Core cancelled: send cancelled before typing".into()),
        ProgramError::Uncertain("Core internal: cannot save terminals".into()),
        rejected(RefusalKind::Unavailable, "registry persistence timed out"),
        rejected(RefusalKind::Unavailable, "t1 is still starting"),
    ];
    for error in &lost {
        assert_eq!(failure_of(error), SendFailure::Uncertain, "{error:?}");
    }
}

#[test]
fn interrupting_a_terminal_voyager_presses_escape_once_and_gives_its_outcome() {
    let voyager = Recorded::reading(&[]);
    assert_eq!(voyager.interrupt(), Some("stopped".into()));
    assert_eq!(*voyager.0.written.lock().unwrap(), ["escape"]);
}

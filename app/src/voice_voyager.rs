use crate::{
    client::{Client, ProgramError, ProgramReply, ProgramRequest},
    speech::{Phrase, Standing},
    voice_parts::{SendFailure, Voyager},
    voyager_binding::Binding,
};
use std::path::PathBuf;

pub type Notes = std::sync::Arc<dyn Fn(&str) + Send + Sync>;

pub struct Bound {
    client: Client,
    profile: PathBuf,
    notes: Option<Notes>,
}

impl Bound {
    pub fn new(client: Client, profile: PathBuf) -> Self {
        Self {
            client,
            profile,
            notes: None,
        }
    }

    pub fn with_notes(mut self, notes: Notes) -> Self {
        self.notes = Some(notes);
        self
    }

    fn terminal(&self) -> Option<String> {
        Binding::load(&self.profile)
            .terminal()
            .map(|terminal| terminal.0)
    }
}

pub fn standing_of(live: bool, state: Option<&str>) -> Standing {
    match (live, state) {
        (false, _) => Standing::NotRunning,
        (true, Some("working")) => Standing::Working,
        (true, Some("blocked")) => Standing::Blocked,
        (true, Some("idle" | "done" | "error")) => Standing::Idle,
        (true, _) => Standing::Unknown,
    }
}

pub fn standing_from(read: Result<ProgramReply, ProgramError>) -> Standing {
    match read {
        Ok(ProgramReply::Status { live, state }) => standing_of(live, state.as_deref()),
        _ => Standing::Unknown,
    }
}

pub fn refusal_note(phrase: Phrase) -> String {
    format!("Not sent. {}", phrase.words())
}

fn nothing_written(error: &ProgramError) -> Option<&str> {
    match error {
        ProgramError::Rejected { kind, .. } if kind != "unavailable" => Some(kind.as_str()),
        _ => None,
    }
}

pub fn refusal(error: &ProgramError) -> String {
    match nothing_written(error) {
        Some(kind) => refusal_note(Phrase::refused(kind)),
        None => Phrase::Unconfirmed.words().to_owned(),
    }
}

pub fn failure_of(error: &ProgramError) -> SendFailure {
    SendFailure {
        reason: refusal(error),
        refused: nothing_written(error).is_some(),
        phrase: nothing_written(error).map_or(Phrase::Unconfirmed, Phrase::refused),
    }
}

impl Voyager for Bound {
    fn standing(&self) -> Standing {
        let Some(terminal) = self.terminal() else {
            return Standing::NotRunning;
        };
        standing_from(self.client.service(ProgramRequest::Status { terminal }))
    }

    fn say(&self, text: &str) -> Result<(), SendFailure> {
        let terminal = self.terminal().ok_or_else(|| SendFailure {
            reason: refusal_note(Phrase::Gone),
            refused: true,
            phrase: Phrase::Gone,
        })?;
        self.client
            .service(ProgramRequest::Send {
                terminal,
                text: text.to_owned(),
            })
            .map(|_| ())
            .map_err(|error| failure_of(&error))
    }

    fn interrupt(&self) -> Option<String> {
        let terminal = self.terminal()?;
        match self.client.service(ProgramRequest::Interrupt { terminal }) {
            Ok(ProgramReply::Interrupted { outcome }) => Some(outcome),
            _ => None,
        }
    }

    fn note(&self, line: &str) {
        if let Some(notes) = &self.notes {
            notes(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let mut errors: Vec<ProgramError> =
            KINDS.iter().map(|(kind, _)| rejected(kind, raw)).collect();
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
}

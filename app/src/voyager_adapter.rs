use crate::{
    client::{Client, ProgramError, ProgramReply, ProgramRequest},
    speech::{Phrase, Standing},
    voice_parts::SendFailure,
    voyager_binding::Binding,
};
use std::path::PathBuf;
use std::sync::Arc;

#[path = "voyager_adapter/claude.rs"]
mod claude;
#[path = "voyager_adapter/contract.rs"]
mod contract;

#[cfg(test)]
pub(crate) use claude::Claude;
pub use contract::{Blocked, FirstPart, Prepared, Terminal, Voyager};

pub fn bound(client: Client, profile: PathBuf) -> Arc<dyn Voyager> {
    Arc::new(claude::Claude(Bound { client, profile }))
}

struct Bound {
    client: Client,
    profile: PathBuf,
}

impl Bound {
    fn terminal(&self) -> Option<String> {
        let binding = Binding::load(&self.profile);
        if binding.server().is_some() {
            return None;
        }
        binding.terminal().map(|terminal| terminal.0)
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

fn standing_from(read: Result<ProgramReply, ProgramError>) -> Standing {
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

fn refusal(error: &ProgramError) -> String {
    match nothing_written(error) {
        Some(kind) => refusal_note(Phrase::refused(kind)),
        None => Phrase::Unconfirmed.words().to_owned(),
    }
}

fn failure_of(error: &ProgramError) -> SendFailure {
    SendFailure {
        reason: refusal(error),
        refused: nothing_written(error).is_some(),
        phrase: nothing_written(error).map_or(Phrase::Unconfirmed, Phrase::refused),
    }
}

impl Terminal for Bound {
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
}

#[cfg(test)]
#[path = "voyager_adapter/tests.rs"]
mod tests;

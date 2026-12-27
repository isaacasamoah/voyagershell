use super::contract::{Server, Voyager};
use crate::voice::parts::SendFailure;
use crate::voice::speech::{Refusal, Standing};
use crate::voyager_agent::{Sent, Served};

pub(crate) struct Codex<S>(pub(crate) S);

fn failure_of(sent: Sent, closed: bool) -> Option<SendFailure> {
    match sent {
        Sent::Delivered { .. } => None,
        Sent::NeedsYou => Some(SendFailure::Refused(Refusal::NeedsYou)),
        Sent::Refused(_) if closed => Some(SendFailure::Refused(Refusal::Disconnected)),
        Sent::Refused(_) | Sent::Dropped => Some(SendFailure::Refused(Refusal::NotRunning)),
        Sent::Uncertain(_) => Some(SendFailure::Uncertain),
    }
}

impl<S: Server + Clone + 'static> Codex<S> {
    fn served(&self) -> Result<Served, SendFailure> {
        match (self.0.running(), self.0.served()) {
            (Some(false), _) | (_, None) => Err(SendFailure::Refused(Refusal::Gone)),
            (_, Some(served)) => Ok(served),
        }
    }
}

impl<S: Server + Clone + 'static> Voyager for Codex<S> {
    fn standing(&self) -> Standing {
        if self.0.running() == Some(false) {
            return Standing::NotRunning;
        }
        let Some(served) = self.0.served() else {
            return Standing::Unknown;
        };
        let link = served.link();
        if link.closed() {
            Standing::Unknown
        } else if link.approval_pending() {
            Standing::Blocked
        } else if link.running().is_some() {
            Standing::Working
        } else {
            Standing::Idle
        }
    }

    fn say(&self, prompt: &str) -> Result<(), SendFailure> {
        let served = self.served()?;
        let sent = served.say(prompt);
        failure_of(sent, served.link().closed()).map_or(Ok(()), Err)
    }

    fn interrupt(&self) -> Option<String> {
        self.0.served()?.interrupt()
    }
}

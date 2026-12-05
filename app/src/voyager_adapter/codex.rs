use super::contract::{Blocked, Continuation, FirstPart, Prepared, Server, Voyager, refusal_note};
use crate::speech::{Phrase, Standing};
use crate::spoken::{Kind, kind_of};
use crate::voice_parts::SendFailure;
use crate::voyager_agent::{Said, Sent, Served, Settled};

pub(crate) struct Codex<S>(pub(crate) S);

fn refused(phrase: Phrase) -> SendFailure {
    SendFailure {
        reason: refusal_note(phrase),
        refused: true,
        phrase,
    }
}

fn failure_of(sent: Sent, closed: bool) -> Option<SendFailure> {
    match sent {
        Sent::Delivered { .. } => None,
        Sent::NeedsYou => Some(refused(Phrase::NeedsYou)),
        Sent::Refused(_) if closed => Some(refused(Phrase::Disconnected)),
        Sent::Refused(_) | Sent::Dropped => Some(refused(Phrase::NotRunning)),
        Sent::Uncertain(_) => Some(SendFailure {
            reason: Phrase::Unconfirmed.words().to_owned(),
            refused: false,
            phrase: Phrase::Unconfirmed,
        }),
    }
}

impl<S: Server + Clone + 'static> Codex<S> {
    fn served(&self) -> Result<Served, SendFailure> {
        match (self.0.running(), self.0.served()) {
            (Some(false), _) | (_, None) => Err(refused(Phrase::Gone)),
            (_, Some(served)) => Ok(served),
        }
    }

    fn settled(&self, served: &Served) -> Settled {
        let server = self.0.clone();
        let link = served.link().clone();
        Box::new(move |sent| {
            if let Some(failure) = failure_of(sent, link.closed()) {
                server.note(&failure.reason);
            }
        })
    }

    fn outcome(served: &Served, said: Said) -> Result<(), SendFailure> {
        match said {
            Said::Held => Ok(()),
            Said::Now(sent) => failure_of(sent, served.link().closed()).map_or(Ok(()), Err),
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
        } else if link.running().is_some() || served.holds() {
            Standing::Working
        } else {
            Standing::Idle
        }
    }

    fn say(&self, prompt: &str) -> Result<(), SendFailure> {
        let served = self.served()?;
        if kind_of(prompt) == Kind::Chat {
            return Self::outcome(&served, Said::Now(served.say_now(prompt)));
        }
        let said = served.say(prompt, self.settled(&served));
        Self::outcome(&served, said)
    }

    fn prepare_rest(&self, first: FirstPart) -> Result<Prepared, Blocked> {
        let Some(served) = self.0.served().filter(|_| first == FirstPart::Running) else {
            return Ok(Prepared::Whole);
        };
        if served.link().approval_pending() {
            return Err(Blocked);
        }
        Ok(Prepared::Continues(Continuation(served.link().running())))
    }

    fn say_rest(&self, prompt: &str, prepared: Prepared) -> Result<(), SendFailure> {
        let Prepared::Continues(Continuation(turn)) = prepared else {
            return self.say(prompt);
        };
        let served = self.served()?;
        let said = served.say_rest(prompt, turn.as_deref(), self.settled(&served));
        Self::outcome(&served, said)
    }
}

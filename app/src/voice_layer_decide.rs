use super::*;
use crate::voice_pieces::Record;

impl Exchange<'_> {
    pub(super) fn decide(&self, record: Record) -> Decided {
        if let Some(fault) = record.unheard() {
            return Decided::Missed(fault);
        }
        let heard = record.text("");
        self.trace.mark_words("heard", &heard);
        self.choose(&heard)
    }

    pub(super) fn choose(&self, heard: &str) -> Decided {
        if heard_nothing(heard) {
            self.trace.mark("dropped");
            return Decided::Nothing;
        }
        let text = match voice_route::route_traced(self.routing, self.trace, heard) {
            Route::Chat(text) => text,
            Route::Voyager(ack) => return Decided::Voyager(spoken::prompt(heard), ack),
        };
        let clips: Result<Vec<Clip>, Fault> = text
            .pieces()
            .map(|piece| self.speaking.speak(piece))
            .collect();
        match clips {
            Ok(clips) => Decided::Chat(text, clips),
            Err(fault) => {
                self.trace.mark_words("chat-failed", &fault.to_string());
                Decided::Voyager(spoken::prompt(heard), Ack::None)
            }
        }
    }

    pub(super) fn deliver(&self, prompt: &str, interrupting: bool) -> Result<(), SendFailure> {
        if interrupting {
            self.interrupt()?;
        }
        let sent = self.voyager.say(prompt);
        if sent.is_ok() {
            self.trace.mark("sent");
        }
        sent
    }

    fn interrupt(&self) -> Result<(), SendFailure> {
        if self.voyager.standing() == Standing::Blocked {
            self.trace.mark("blocked-no-escape");
            return Err(SendFailure {
                reason: refusal_note(Phrase::NeedsYou),
                refused: true,
                phrase: Phrase::NeedsYou,
            });
        }
        if let Some(outcome) = self.voyager.interrupt() {
            self.trace.mark_words("interrupted", &outcome);
        }
        Ok(())
    }
}

use super::*;

impl Exchange<'_> {
    pub(super) fn decide(
        &self,
        utterance: &Utterance,
        prefix: Option<&HeldRequest>,
        (mode, holding): (Mode, bool),
    ) -> (Option<String>, Decided) {
        let names = (self.vocabulary)();
        let heard = match (self.hearing.hear(utterance, &names), prefix) {
            (Ok(heard), _) => Some(heard),
            (Err(_), Some(_)) => None,
            (Err(fault), None) => return (None, Decided::Missed(fault)),
        };
        if let Some(heard) = &heard {
            self.trace.mark_words("heard", heard);
        }
        let words = match (prefix, heard) {
            (None, heard) => heard.unwrap_or_default(),
            (Some(_), Some(heard)) if holding && cancels(&heard) => {
                self.trace.mark("join-cancelled");
                return (None, Decided::Nothing);
            }
            (Some(held), Some(heard))
                if heard_nothing(&heard) || interjection(&heard) == Interjection::Backchannel =>
            {
                self.trace.mark("backchannel");
                if !holding {
                    return (None, Decided::Nothing);
                }
                held.words.clone()
            }
            (Some(held), _) => {
                let whole = Utterance {
                    samples: [held.samples.as_slice(), utterance.samples.as_slice()].concat(),
                };
                match self.hearing.hear(&whole, &names) {
                    Ok(words) => {
                        self.trace.mark_words("joined", &words);
                        words
                    }
                    Err(fault) => return (None, Decided::Missed(fault)),
                }
            }
        };
        let decided = self.choose(&words, mode);
        (Some(words), decided)
    }

    pub(super) fn choose(&self, heard: &str, mode: Mode) -> Decided {
        if heard_nothing(heard) {
            self.trace.mark("dropped");
            return Decided::Nothing;
        }
        match mode {
            Mode::Request => {}
            Mode::Continued if interjection(heard) == Interjection::Backchannel => {
                self.trace.mark("backchannel");
                return Decided::Nothing;
            }
            Mode::Continued => {
                return Decided::Voyager(spoken::whole_prompt(heard), Ack::None);
            }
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

    pub(super) fn send(
        &self,
        prompt: &str,
        continues: Option<(Opened, Prepared)>,
    ) -> Result<(), SendFailure> {
        let sending = self.replies.joins().sending();
        let (sent, continues) = match continues {
            Some((opened, prepared)) => (self.voyager.say_rest(prompt, prepared), Some(opened)),
            None => (self.voyager.say(prompt), None),
        };
        if sent.as_ref().is_err_and(|failure| failure.refused) {
            self.replies.joins().unsent(sending);
        } else {
            if let Some(opened) = continues {
                opened.replaced(sending);
            }
            *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some(sending);
            let mut requests = self.requests();
            requests.sent = requests.deciding.take();
        }
        if sent.is_ok() {
            self.trace.mark("sent");
        }
        sent
    }

    pub(super) fn requests(&self) -> std::sync::MutexGuard<'_, Requests> {
        self.requests.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn deliver(
        &self,
        prompt: &str,
        continues: Option<Opened>,
    ) -> Result<(), SendFailure> {
        let continues = match continues {
            Some(opened) => {
                let prepared = self.prepare_rest(&opened)?;
                Some((opened, prepared))
            }
            None => None,
        };
        self.send(prompt, continues)
    }

    fn prepare_rest(&self, opened: &Opened) -> Result<Prepared, SendFailure> {
        let first = self.replies.joins().window_of(opened.first());
        let turns = self.replies.snapshot().turns;
        let ended = |id: &String| {
            turns
                .iter()
                .any(|turn| &turn.id == id && turn.ending.is_some())
        };
        let first = match !first.is_empty() && first.iter().all(ended) {
            true => FirstPart::Ended,
            false => FirstPart::Running,
        };
        match self.voyager.prepare_rest(first) {
            Ok(Prepared::Interrupted(outcome)) => {
                self.trace.mark_words("interrupted", &outcome);
                Ok(Prepared::Interrupted(outcome))
            }
            Ok(prepared) => Ok(prepared),
            Err(Blocked) => {
                self.trace.mark("blocked-no-escape");
                Err(SendFailure {
                    reason: refusal_note(Phrase::NeedsYou),
                    refused: true,
                    phrase: Phrase::NeedsYou,
                })
            }
        }
    }
}

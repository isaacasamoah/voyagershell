use super::contract::{Blocked, FirstPart, Prepared, Terminal, Voyager};
use crate::speech::Standing;
use crate::voice_parts::SendFailure;

pub(crate) struct Claude<T>(pub(crate) T);

impl<T: Terminal> Voyager for Claude<T> {
    fn standing(&self) -> Standing {
        self.0.standing()
    }

    fn say(&self, prompt: &str) -> Result<(), SendFailure> {
        self.0.say(prompt)
    }

    fn prepare_rest(&self, first: FirstPart) -> Result<Prepared, Blocked> {
        if first == FirstPart::Ended {
            return Ok(Prepared::Whole);
        }
        let standing = match self.0.standing() {
            Standing::Unknown => self.0.standing(),
            standing => standing,
        };
        if standing == Standing::Blocked {
            return Err(Blocked);
        }
        Ok(Prepared::Interrupted(
            self.0.interrupt().unwrap_or_default(),
        ))
    }

    fn say_rest(&self, prompt: &str, _: Prepared) -> Result<(), SendFailure> {
        self.0.say(prompt)
    }

    fn interrupt(&self) -> Option<String> {
        self.0.interrupt()
    }
}

use super::contract::{Terminal, Voyager};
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

    fn interrupt(&self) -> Option<String> {
        self.0.interrupt()
    }
}

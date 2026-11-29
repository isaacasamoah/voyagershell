use crate::speech::Standing;
use crate::voice_parts::SendFailure;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FirstPart {
    Ended,
    Running,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Prepared {
    Whole,
    Interrupted(String),
}

#[derive(Debug, Eq, PartialEq)]
pub struct Blocked;

pub trait Voyager: Send + Sync {
    fn standing(&self) -> Standing;
    fn say(&self, prompt: &str) -> Result<(), SendFailure>;
    fn prepare_rest(&self, first: FirstPart) -> Result<Prepared, Blocked>;
}

pub trait Terminal: Send + Sync {
    fn standing(&self) -> Standing;
    fn say(&self, text: &str) -> Result<(), SendFailure>;
    fn interrupt(&self) -> Option<String>;
}

impl<T: Terminal + ?Sized> Terminal for Arc<T> {
    fn standing(&self) -> Standing {
        (**self).standing()
    }
    fn say(&self, text: &str) -> Result<(), SendFailure> {
        (**self).say(text)
    }
    fn interrupt(&self) -> Option<String> {
        (**self).interrupt()
    }
}

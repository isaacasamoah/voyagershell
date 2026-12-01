use crate::speech::{Phrase, Standing};
use crate::voice_parts::SendFailure;
use crate::voyager_agent::Served;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FirstPart {
    Ended,
    Running,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Continuation(pub(crate) Option<String>);

#[derive(Debug, Eq, PartialEq)]
pub enum Prepared {
    Whole,
    Interrupted(String),
    Continues(Continuation),
}

#[derive(Debug, Eq, PartialEq)]
pub struct Blocked;

pub type Note = Arc<dyn Fn(&str) + Send + Sync>;

pub fn refusal_note(phrase: Phrase) -> String {
    format!("Not sent. {}", phrase.words())
}

pub trait Voyager: Send + Sync {
    fn standing(&self) -> Standing;
    fn say(&self, prompt: &str) -> Result<(), SendFailure>;
    fn prepare_rest(&self, first: FirstPart) -> Result<Prepared, Blocked>;
    fn say_rest(&self, prompt: &str, prepared: Prepared) -> Result<(), SendFailure>;
    fn interrupt(&self) -> Option<String>;
}

pub trait Terminal: Send + Sync {
    fn standing(&self) -> Standing;
    fn say(&self, text: &str) -> Result<(), SendFailure>;
    fn interrupt(&self) -> Option<String>;
}

pub(crate) trait Server: Send + Sync {
    fn running(&self) -> Option<bool>;
    fn served(&self) -> Option<Served>;
    fn note(&self, line: &str);
}

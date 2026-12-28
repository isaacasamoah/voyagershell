use crate::voyager::agent::Served;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Standing {
    Idle,
    Working,
    Blocked,
    NotRunning,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    NeedsYou,
    NotRunning,
    Gone,
    Busy,
    Disconnected,
}

impl Refusal {
    pub fn of(kind: &str) -> Refusal {
        match kind {
            "not_found" | "finished" => Refusal::Gone,
            "blocked" => Refusal::NeedsYou,
            "busy" => Refusal::Busy,
            "disconnected" => Refusal::Disconnected,
            _ => Refusal::NotRunning,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SendFailure {
    Refused(Refusal),
    Uncertain,
}

pub type Note = Arc<dyn Fn(&str) + Send + Sync>;

pub trait Voyager: Send + Sync {
    fn standing(&self) -> Standing;
    fn say(&self, prompt: &str) -> Result<(), SendFailure>;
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
}

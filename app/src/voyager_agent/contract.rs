use std::path::Path;
use voyager_contract::{
    Vessel,
    launch::Launch,
    socket::{SocketReply, SocketRequest},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Hook {
    Focus,
    Reply,
    Skills,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Hooked {
    Printed(String),
    Silent,
}

pub type Read = Box<dyn FnOnce() -> String + Send>;
pub type Ask = Box<dyn FnOnce(SocketRequest) -> Option<SocketReply> + Send>;

pub(crate) trait Agent: Sync {
    fn name(&self) -> &'static str;
    fn hook(&self, hook: Hook, read: Read, ask: Ask) -> Hooked;
    fn default_entry(&self) -> Vec<String>;
    fn fresh(&self, session: &str) -> Launch;
    fn session<'vessel>(&self, vessel: &'vessel Vessel) -> Option<&'vessel str>;
    fn arguments(&self, session: &str, resume: bool, command: Option<&Path>) -> Vec<String>;
    fn runs(&self, terminal: &crate::core_shapes::Terminal, session: &str) -> bool;
}

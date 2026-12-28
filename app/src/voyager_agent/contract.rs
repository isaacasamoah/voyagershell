use super::transcript::Lookup;
use std::path::{Path, PathBuf};
use voyager_contract::{
    Vessel,
    launch::Launch,
    socket::{SocketReply, SocketRequest},
};

pub const BACKGROUND: &str = "VOYAGER_BACKGROUND";

pub(crate) type Instructions = std::sync::Arc<dyn Fn() -> String + Send + Sync>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Opening {
    pub(crate) prompt: String,
    pub(crate) folder: Option<String>,
}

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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Server {
    pub argv: Vec<String>,
    pub label: (String, String),
    pub socket: PathBuf,
}

pub type Read = Box<dyn FnOnce() -> String + Send>;
pub type Ask = Box<dyn FnOnce(SocketRequest) -> Option<SocketReply> + Send>;

pub(crate) trait Agent: Sync {
    fn name(&self) -> &'static str;
    fn title(&self) -> &'static str;
    fn hook(&self, hook: Hook, read: Read, ask: Ask) -> Option<Hooked>;
    fn default_entry(&self) -> Vec<String>;
    fn owns(&self, launch: &Launch) -> bool;
    fn fresh(&self, session: &str) -> Launch;
    fn session<'vessel>(&self, vessel: &'vessel Vessel) -> Option<&'vessel str>;
    fn command(
        &self,
        entry: Vec<String>,
        session: &str,
        resume: bool,
        command: Option<&Path>,
        opening: Option<&Opening>,
        instructions: &str,
    ) -> Vec<String>;
    fn runs(&self, terminal: &crate::core_shapes::Terminal, session: &str) -> bool;
    fn server(&self, vessel: &Vessel) -> Option<Server>;
    fn config_folder(&self) -> Option<PathBuf>;
    fn transcript(&self, config: &Path, id: &str) -> Lookup;
    fn served(&self) -> bool {
        false
    }
    fn ready_to_serve(&self) -> Result<(), String> {
        Ok(())
    }
}

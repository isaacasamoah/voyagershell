use crate::voice::parts::SendFailure;
use crate::voice::speech::Standing;
use crate::voyager_agent::Served;
use std::sync::Arc;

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

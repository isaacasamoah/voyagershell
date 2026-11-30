use voyager_contract::socket::{SocketReply, SocketRequest};

#[path = "voyager_agent/claude.rs"]
mod claude;
#[path = "voyager_agent/claude_focus.rs"]
mod claude_focus;
#[path = "voyager_agent/claude_reply.rs"]
mod claude_reply;
#[path = "voyager_agent/contract.rs"]
mod contract;

#[cfg(test)]
pub(crate) use claude_focus::rules;
pub(crate) use contract::Agent;
use contract::Hook;
pub use contract::Hooked;

const AGENTS: [&dyn Agent; 1] = [&claude::ClaudeCode];

pub(crate) fn agent() -> &'static dyn Agent {
    AGENTS[0]
}

pub fn hook(
    arguments: &[String],
    read: impl FnOnce() -> String + Send + 'static,
    ask: impl FnOnce(SocketRequest) -> Option<SocketReply> + Send + 'static,
) -> Option<Hooked> {
    let [event, flag, name] = arguments else {
        return None;
    };
    let hook = match (event.as_str(), flag.as_str()) {
        ("focus", "--hook") => Hook::Focus,
        ("reply", "--hook") => Hook::Reply,
        ("skills", "--hook") => Hook::Skills,
        _ => return None,
    };
    let agent = AGENTS.into_iter().find(|agent| agent.name() == name)?;
    Some(agent.hook(hook, Box::new(read), Box::new(ask)))
}

#[cfg(test)]
#[path = "voyager_agent/tests.rs"]
mod tests;

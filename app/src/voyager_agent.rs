use voyager_contract::socket::{SocketReply, SocketRequest};

#[path = "voyager_agent/claude.rs"]
mod claude;
#[path = "voyager_agent/claude_focus.rs"]
mod claude_focus;
#[path = "voyager_agent/claude_reply.rs"]
mod claude_reply;
#[path = "voyager_agent/codex.rs"]
mod codex;
#[path = "voyager_agent/codex_link.rs"]
pub(crate) mod codex_link;
#[path = "voyager_agent/codex_run.rs"]
mod codex_run;
#[cfg(test)]
#[path = "voyager_agent/codex_standin.rs"]
pub(crate) mod codex_standin;
#[path = "voyager_agent/contract.rs"]
mod contract;
#[path = "voyager_agent/transcript.rs"]
mod transcript;

pub(crate) use claude_focus::{rules, skills_text};
use contract::Hook;
pub use contract::Hooked;
pub(crate) use contract::{Agent, Opening};

pub(crate) use codex::{Settings, serves, with_thread};
pub(crate) use codex_link::Event as ServedEvent;
pub(crate) use codex_run::{
    CodexVoyager as Served, Replies as ServedReplies, SOCKET_WAIT, Said, Sent, Settled,
    wait_for_socket,
};
pub(crate) use contract::Server;
pub(crate) use transcript::Lookup;

pub(crate) const PROGRAM_LAUNCH_REFUSED: &str =
    "A Codex Voyager is set with {\"kind\":\"codex\"} in launches.json, not a program launch";

const AGENTS: [&dyn Agent; 2] = [&claude::ClaudeCode, &codex::CodexCli];

pub(crate) fn agent() -> &'static dyn Agent {
    AGENTS[0]
}

pub(crate) fn named(name: &str) -> Option<&'static dyn Agent> {
    AGENTS.into_iter().find(|agent| agent.name() == name)
}

pub(crate) fn of(launch: Option<&voyager_contract::launch::Launch>) -> &'static dyn Agent {
    launch
        .and_then(|launch| AGENTS.into_iter().find(|agent| agent.owns(launch)))
        .unwrap_or(AGENTS[0])
}

pub(crate) fn chosen(spec: Option<&voyager_contract::launch::LaunchSpec>) -> &'static dyn Agent {
    match spec.and_then(Settings::of) {
        Some(_) => AGENTS[1],
        None => AGENTS[0],
    }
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
    agent.hook(hook, Box::new(read), Box::new(ask))
}

#[cfg(test)]
#[path = "voyager_agent/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "voyager_agent/transcript_tests.rs"]
mod transcript_tests;

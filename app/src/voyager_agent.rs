use voyager_contract::{
    settings::VoyagerAgent,
    socket::{SocketReply, SocketRequest},
};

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

pub(crate) use claude_focus::{rules, skills_text};
pub(crate) use contract::Agent;
use contract::Hook;
pub use contract::Hooked;

pub(crate) use codex::{Settings, serves, with_thread};
pub(crate) use codex_link::Event as ServedEvent;
pub(crate) use codex_run::{
    CodexVoyager as Served, Replies as ServedReplies, SOCKET_WAIT, Said, Sent, Settled,
    wait_for_socket,
};
pub(crate) use contract::Server;

pub(crate) const PROGRAM_LAUNCH_REFUSED: &str =
    "A Codex Voyager is set with {\"kind\":\"codex\"} in launches.json, not a program launch";

const AGENTS: [&dyn Agent; 2] = [&claude::ClaudeCode, &codex::CodexCli];

pub(crate) fn agent() -> &'static dyn Agent {
    AGENTS[0]
}

pub(crate) fn of(launch: Option<&voyager_contract::launch::Launch>) -> &'static dyn Agent {
    launch
        .and_then(|launch| AGENTS.into_iter().find(|agent| agent.owns(launch)))
        .unwrap_or(AGENTS[0])
}

pub(crate) fn entry_kind(
    spec: Option<&voyager_contract::launch::LaunchSpec>,
) -> Option<VoyagerAgent> {
    spec.and_then(Settings::of).map(|_| VoyagerAgent::Codex)
}

pub(crate) fn chosen(
    spec: Option<&voyager_contract::launch::LaunchSpec>,
    setting: Option<VoyagerAgent>,
) -> &'static dyn Agent {
    match crate::settings::precedence(setting, entry_kind(spec)) {
        VoyagerAgent::Claude => AGENTS[0],
        VoyagerAgent::Codex => AGENTS[1],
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

use crate::voyager_agent::{self, Lookup, Opening};
use std::path::Path;
use voyager_contract::{Handoff, Transcript, Vessel};

const HOME_UNSET: &str = "its configuration folder, which could not be located";
const RULES_SENTENCE: &str = "Voyager's rules and skills are in your developer instructions.";
const READY: &str = "Reply with only [vy] ready.";

pub(crate) fn capture(old: &Vessel, config: Option<&Path>) -> Option<Handoff> {
    if let Some(pending) = &old.handoff {
        return Some(pending.clone());
    }
    let agent = voyager_agent::of(old.launch.as_ref());
    let id = agent.session(old)?;
    let transcript = match config.map(|folder| agent.transcript(folder, id)) {
        Some(Lookup::Found(path)) => Transcript::Found {
            path: path.to_string_lossy().into_owned(),
        },
        Some(Lookup::NotFound { looked_in }) => Transcript::NotFound {
            looked_in: looked_in.to_string_lossy().into_owned(),
        },
        None => Transcript::NotFound {
            looked_in: HOME_UNSET.into(),
        },
    };
    Some(Handoff {
        from: agent.name().into(),
        id: id.into(),
        transcript,
    })
}

fn title(name: &str) -> &str {
    voyager_agent::named(name).map_or(name, |agent| agent.title())
}

pub(crate) fn words(handoff: &Handoff) -> String {
    let from = title(&handoff.from);
    match &handoff.transcript {
        Transcript::Found { path } => format!(
            "You are taking over as Voyager from {from}. Your conversation with the person so far is in {from}'s transcript at {path}. Read it, newest messages last, and carry on from where it ends. {READY}"
        ),
        Transcript::NotFound { looked_in } => format!(
            "You are taking over as Voyager from {from}. {from}'s transcript of your conversation with the person ({}) was not found under {looked_in}, so you start without it. In your first reply to the person, say in one sentence that you could not read the earlier conversation. {READY}",
            handoff.id
        ),
    }
}

pub(crate) fn opening(handoff: &Handoff) -> Opening {
    Opening {
        prompt: crate::spoken::app_prompt(&words(handoff)),
        folder: match &handoff.transcript {
            Transcript::Found { path } => Path::new(path)
                .parent()
                .map(|folder| folder.to_string_lossy().into_owned()),
            Transcript::NotFound { .. } => None,
        },
    }
}

pub(crate) fn status(handoff: &Handoff, to: &str) -> Option<String> {
    match &handoff.transcript {
        Transcript::Found { .. } => None,
        Transcript::NotFound { looked_in } => Some(format!(
            "Voyager is now on {to}, but {}'s transcript was not found under {looked_in}.",
            title(&handoff.from)
        )),
    }
}

pub(crate) fn first_message(handoff: Option<&Handoff>) -> String {
    let words = match handoff {
        Some(handoff) => words(handoff),
        None => READY.into(),
    };
    crate::spoken::app_prompt(&format!("{RULES_SENTENCE} {words}"))
}

#[cfg(test)]
#[path = "voyager_handoff_tests.rs"]
mod tests;

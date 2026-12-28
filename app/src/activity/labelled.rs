use serde::Deserialize;
use std::collections::HashMap;
use voyager_contract::{
    CoreTerminalId,
    launch::Launch,
    place::{LABEL, Place},
};

#[derive(Deserialize)]
pub(crate) struct Origin {
    #[serde(default)]
    labels: HashMap<String, String>,
    #[serde(default)]
    argv: Vec<String>,
    #[serde(default)]
    cwd: String,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Labelled {
    pub(crate) terminal: CoreTerminalId,
    pub(crate) place: Result<Place, String>,
    pub(crate) cwd: String,
    pub(crate) launch: Launch,
    pub(crate) name: Option<String>,
}

impl Labelled {
    pub(crate) fn of(address: &str, origin: Origin) -> Option<Self> {
        let value = origin.labels.get(LABEL)?;
        let program = origin.argv.first().and_then(|program| {
            std::path::Path::new(program)
                .file_name()
                .and_then(|name| name.to_str())
                .map(|name| name.trim_end_matches(".exe").to_owned())
        });
        Some(Self {
            terminal: CoreTerminalId(address.into()),
            place: value
                .parse()
                .map_err(|error| format!("Terminal {address} was not placed: {error}")),
            cwd: origin.cwd,
            name: origin.name,
            launch: match program {
                Some(program) if crate::agent_programs::is_agent_program(&program) => {
                    Launch::Program {
                        argv: vec![program],
                    }
                }
                _ => Launch::Terminal,
            },
        })
    }
}

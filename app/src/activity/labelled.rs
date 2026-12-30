use serde::Deserialize;
use std::collections::HashMap;
use voyager_contract::{
    CoreTerminalId,
    caller::Caller,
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
    pub(crate) caller: Caller,
}

fn launch(argv: &[String]) -> Launch {
    let program = argv.first().and_then(|program| {
        std::path::Path::new(program)
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.trim_end_matches(".exe").to_owned())
    });
    match program {
        Some(program) if crate::agent_programs::is_agent_program(&program) => Launch::Program {
            argv: vec![program],
        },
        _ => Launch::Terminal,
    }
}

impl Labelled {
    pub(crate) fn by_person(address: &str, argv: &[String], cwd: String, place: Place) -> Self {
        Self {
            terminal: CoreTerminalId(address.into()),
            place: Ok(place),
            cwd,
            launch: launch(argv),
            name: None,
            caller: Caller::Person,
        }
    }

    pub(crate) fn of(address: &str, origin: Origin) -> Option<Self> {
        let value = origin.labels.get(LABEL)?;
        Some(Self {
            terminal: CoreTerminalId(address.into()),
            place: value
                .parse()
                .map_err(|error| format!("Terminal {address} was not placed: {error}")),
            cwd: origin.cwd,
            name: origin.name,
            caller: Caller::Agent,
            launch: launch(&origin.argv),
        })
    }
}

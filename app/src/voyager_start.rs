use crate::core::Error;
use crate::core_shapes::Terminal;
use crate::voyager_agent;
use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use voyager_contract::launch::{Launch, LaunchSettings, LaunchSpec};

pub(crate) fn new_session() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut bytes = [0u8; 16];
    for (salt, half) in (0u8..).zip(bytes.chunks_mut(8)) {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u128(nanos);
        hasher.write_u32(std::process::id());
        hasher.write_u8(salt);
        half.copy_from_slice(&hasher.finish().to_be_bytes());
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

struct Entry {
    argv: Vec<String>,
    spec: Option<LaunchSpec>,
}

fn entry(launches: Option<&Path>) -> Result<Entry, String> {
    let settings: Option<LaunchSettings> = match launches {
        Some(path) if path.exists() => Some(crate::launch::load(path)?),
        _ => None,
    };
    let entry = settings.and_then(|settings| {
        settings
            .entries
            .into_iter()
            .find(|entry| entry.id == crate::launch::VOYAGER_ENTRY)
    });
    match entry {
        None => Ok(Entry {
            argv: voyager_agent::agent().default_entry(),
            spec: None,
        }),
        Some(entry) => match crate::launch::spec_argv(&entry.launch)? {
            argv if argv.is_empty() => {
                Err("The voyager entry in launches.json must be a program launch".into())
            }
            argv => Ok(Entry {
                argv,
                spec: Some(entry.launch),
            }),
        },
    }
}

pub(crate) fn entry_agent(launches: Option<&Path>) -> Option<String> {
    entry(launches)
        .ok()
        .and_then(|entry| voyager_agent::entry_kind(entry.spec.as_ref()))
}

#[cfg(test)]
fn entry_argv(launches: Option<&Path>) -> Result<Vec<String>, String> {
    entry(launches).map(|entry| entry.argv)
}

pub(crate) fn chosen(
    launches: Option<&Path>,
    setting: Option<&str>,
) -> Result<(&'static dyn voyager_agent::Agent, voyager_agent::Settings), String> {
    let entry = entry(launches)?;
    let agent = voyager_agent::chosen(entry.spec.as_ref(), setting);
    let kept = voyager_agent::chosen(entry.spec.as_ref(), None).name() == agent.name();
    if agent.name() != voyager_agent::agent().name() {
        let settings = entry
            .spec
            .as_ref()
            .filter(|_| kept)
            .and_then(voyager_agent::Settings::of)
            .unwrap_or_default();
        if let Some(refusal) = settings.refusal() {
            return Err(refusal.into());
        }
        return Ok((agent, settings));
    }
    if kept && voyager_agent::of(Some(&Launch::Program { argv: entry.argv })).name() != agent.name()
    {
        return Err(voyager_agent::PROGRAM_LAUNCH_REFUSED.into());
    }
    Ok((agent, voyager_agent::Settings::default()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Unstartable {
    Refused(String),
    Missing {
        agent: &'static str,
        program: String,
    },
}

impl Unstartable {
    pub(crate) fn reason(&self) -> String {
        match self {
            Self::Refused(reason) => reason.clone(),
            Self::Missing { agent, program } if program.contains('/') => format!(
                "{agent} can't start, because {program} can't be run. Fix Voyager's entry in launches.json, or choose another agent in Settings."
            ),
            Self::Missing { agent, program } => format!(
                "{agent} isn't installed here, because no {program} program is on your PATH. Install {agent}, or choose another agent in Settings."
            ),
        }
    }
}

pub(crate) fn startable(
    launches: Option<&Path>,
    setting: Option<&str>,
    found: impl FnOnce(&dyn voyager_agent::Agent, &str) -> Option<bool>,
) -> Result<(), Unstartable> {
    let (agent, _) = chosen(launches, setting).map_err(Unstartable::Refused)?;
    let argv = match agent.served() {
        true => agent.default_entry(),
        false => {
            let entry = entry(launches).map_err(Unstartable::Refused)?;
            match voyager_agent::chosen(entry.spec.as_ref(), None).name() == agent.name() {
                true => entry.argv,
                false => agent.default_entry(),
            }
        }
    };
    let program = argv.first().cloned().unwrap_or_default();
    match found(agent, &program) {
        Some(false) => Err(Unstartable::Missing {
            agent: agent.title(),
            program,
        }),
        Some(true) | None => Ok(()),
    }
}

pub(crate) fn found_where_started(
    agent: &dyn voyager_agent::Agent,
    program: &str,
    cwd: &str,
) -> Option<bool> {
    let path = crate::launch::start_path();
    match agent.served() {
        true => Some(which::which_in(program, path, cwd).is_ok()),
        false => crate::launch::found_by_shell(
            program,
            path.as_deref(),
            cwd,
            crate::launch::SHELL_LOOKUP,
        ),
    }
}

pub(crate) fn command(
    launches: Option<&Path>,
    record: Option<&Launch>,
    session: &str,
    resume: bool,
    cwd: &str,
    opening: Option<&voyager_agent::Opening>,
) -> Result<Vec<String>, String> {
    let agent = voyager_agent::of(record);
    let entry = entry(launches)?;
    let base = match voyager_agent::chosen(entry.spec.as_ref(), None).name() == agent.name() {
        true => entry.argv,
        false => agent.default_entry(),
    };
    let argv = agent.command(
        base,
        session,
        resume,
        crate::launch::command_path().as_deref(),
        opening,
    );
    crate::launch::command(&Launch::Program { argv }, cwd)
}

#[derive(Debug)]
pub(crate) enum Standing {
    Running,
    Absent,
    Unread(Error),
}

pub(crate) fn standing(
    agent: &dyn voyager_agent::Agent,
    read: Result<Terminal, Error>,
    session: &str,
) -> Standing {
    match read {
        Ok(terminal) if terminal.lifecycle().is_unknown() || terminal.start_unconfirmed() => {
            Standing::Unread(Error::Uncertain(format!(
                "Core reports terminal {} in a state Voyager cannot read",
                terminal.address
            )))
        }
        Ok(terminal) if agent.runs(&terminal, session) => Standing::Running,
        Ok(_) => Standing::Absent,
        Err(Error::Rejected { kind, .. }) if kind == "not_found" => Standing::Absent,
        Err(error) => Standing::Unread(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alone::alone;
    use serde_json::json;

    fn terminal(state: &str, argv: &[&str]) -> Terminal {
        serde_json::from_value(json!({
            "address":"t4", "labels":{}, "argv":argv, "cwd":"/tmp",
            "state":state, "created_ms":0, "screen":"exact", "cols":80, "rows":24
        }))
        .unwrap()
    }

    const SESSION: &str = "5c1f0a52-7a4e-4d0b-9a55-0c1d2e3f4a5b";

    fn voyager_argv(flag: &str) -> Vec<&str> {
        vec!["/bin/claude", flag, SESSION, "-n", "voyager"]
    }

    #[test]
    fn a_new_session_is_a_version_four_uuid_and_differs_each_time() {
        let first = new_session();
        assert_eq!(first.len(), 36);
        assert_eq!(first.as_bytes()[14], b'4');
        assert!(matches!(first.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
        assert_ne!(first, new_session());
    }

    #[test]
    fn only_a_live_claude_with_the_saved_session_and_voyagers_name_counts_as_running() {
        for flag in ["--session-id", "--resume"] {
            let running = terminal("live", &voyager_argv(flag));
            assert!(voyager_agent::agent().runs(&running, SESSION), "{flag}");
        }
        let live = |argv: &[&str]| voyager_agent::agent().runs(&terminal("live", argv), SESSION);
        assert!(!live(&[
            "/bin/claude",
            "--session-id",
            "other",
            "-n",
            "voyager"
        ]));
        assert!(!live(&["/bin/claude", "--session-id", SESSION]));
        assert!(!live(&[
            "/bin/bash",
            "--session-id",
            SESSION,
            "-n",
            "voyager"
        ]));
        let ended = terminal("finished", &voyager_argv("--session-id"));
        assert!(!voyager_agent::agent().runs(&ended, SESSION));
    }

    #[test]
    fn a_read_settles_as_running_absent_or_unread() {
        let running = terminal("live", &voyager_argv("--session-id"));
        assert!(matches!(
            standing(voyager_agent::agent(), Ok(running), SESSION),
            Standing::Running
        ));
        let ended = terminal("finished", &voyager_argv("--session-id"));
        assert!(matches!(
            standing(voyager_agent::agent(), Ok(ended), SESSION),
            Standing::Absent
        ));
        let foreign = terminal("live", &["/bin/bash"]);
        assert!(matches!(
            standing(voyager_agent::agent(), Ok(foreign), SESSION),
            Standing::Absent
        ));
        let gone = Error::Rejected {
            kind: "not_found".into(),
            message: "no such terminal".into(),
        };
        assert!(matches!(
            standing(voyager_agent::agent(), Err(gone), SESSION),
            Standing::Absent
        ));
        let unclear = Error::Uncertain("socket closed".into());
        assert!(matches!(
            standing(voyager_agent::agent(), Err(unclear), SESSION),
            Standing::Unread(_)
        ));
        let strange = terminal("mystery", &voyager_argv("--session-id"));
        assert!(matches!(
            standing(voyager_agent::agent(), Ok(strange), SESSION),
            Standing::Unread(_)
        ));
    }

    #[test]
    fn the_saved_launch_keeps_the_session_for_a_later_resume() {
        let vessel = voyager_contract::Vessel {
            id: voyager_contract::VesselId(crate::workspace::VOYAGER_VESSEL.into()),
            type_id: "terminal".into(),
            cwd: "/tmp".into(),
            backend: None,
            configuration: None,
            start_pending: None,
            launch: Some(voyager_agent::agent().fresh(SESSION)),
            shell_intent: None,
            adopted: false,
            handoff: None,
        };
        assert!(crate::workspace::is_voyager(&vessel));
        assert_eq!(voyager_agent::agent().session(&vessel), Some(SESSION));
    }

    #[test]
    fn the_command_follows_the_voyager_entry_and_resumes_by_session() {
        alone(|| {
            let directory = std::env::temp_dir().join(format!("voyager-start-{}", new_session()));
            std::fs::create_dir_all(&directory).unwrap();
            let launches = directory.join("launches.json");
            let executable = directory.join("claude");
            crate::alone::executable(&executable, "");
            let program = executable.to_string_lossy();
            std::fs::write(
            &launches,
            format!(
                r#"{{"default":"voyager","entries":[{{"id":"voyager","name":"Voyager","launch":{{"kind":"program","argv":["{program}","--model","sonnet"]}}}}]}}"#
            ),
        )
        .unwrap();
            let fresh = command(Some(&launches), None, SESSION, false, "/", None).unwrap();
            assert_eq!(&fresh[1..5], ["--model", "sonnet", "--session-id", SESSION]);
            let resumed = command(Some(&launches), None, SESSION, true, "/", None).unwrap();
            assert_eq!(&resumed[3..5], ["--resume", SESSION]);
            assert!(
                resumed
                    .iter()
                    .any(|word| *word == crate::voyager_agent::rules())
            );
            assert!(
                crate::voyager_agent::rules()
                    .starts_with("This is the app's background Voyager session")
            );
            std::fs::write(
            &launches,
            r#"{"default":"voyager","entries":[{"id":"voyager","name":"Voyager","launch":{"kind":"terminal"}}]}"#,
        )
        .unwrap();
            assert!(command(Some(&launches), None, SESSION, false, "/", None).is_err());
            std::fs::remove_dir_all(directory).unwrap();
        });
    }

    #[test]
    fn without_a_voyager_entry_sonnet_5_5_at_low_effort_is_the_default() {
        assert_eq!(
            entry_argv(None).unwrap(),
            ["claude", "--model", "claude-sonnet-5-5", "--effort", "low"]
        );
    }

    #[test]
    fn a_voyager_entry_of_an_agent_kind_resolves_through_the_table() {
        let directory =
            std::env::temp_dir().join(format!("voyager-entry-agent-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let launches = directory.join("launches.json");
        std::fs::write(
            &launches,
            r#"{"default":"voyager","entries":[{"id":"voyager","name":"Voyager","launch":{"kind":"claude"}}]}"#,
        )
        .unwrap();
        assert_eq!(entry_argv(Some(&launches)).unwrap(), ["claude"]);
        std::fs::remove_dir_all(directory).unwrap();
    }

    fn launches_with(name: &str, launch: &str) -> std::path::PathBuf {
        let directory =
            std::env::temp_dir().join(format!("voyager-precedence-{name}-{}", new_session()));
        std::fs::create_dir_all(&directory).unwrap();
        let launches = directory.join("launches.json");
        std::fs::write(
            &launches,
            format!(
                r#"{{"default":"voyager","entries":[{{"id":"voyager","name":"Voyager","launch":{launch}}}]}}"#
            ),
        )
        .unwrap();
        launches
    }

    #[test]
    fn the_settings_agent_beats_the_launches_entry_which_beats_claude() {
        let name = |launches: Option<&Path>, setting| {
            chosen(launches, setting).map(|(agent, _)| agent.name())
        };
        let (first, second) = (
            voyager_agent::agent().name(),
            voyager_agent::choices()[1].id.clone(),
        );
        let second = second.as_str();
        let kind = |id: &str| format!(r#"{{"kind":"{id}"}}"#);
        let other = launches_with("second", &kind(second));
        let default = launches_with("first", &kind(first));
        assert_eq!(name(None, None), Ok(first));
        assert_eq!(name(None, Some(second)), Ok(second));
        assert_eq!(name(Some(&other), None), Ok(second));
        assert_eq!(name(Some(&other), Some(first)), Ok(first));
        assert_eq!(name(Some(&default), Some(second)), Ok(second));
        assert_eq!(name(Some(&default), None), Ok(first));
    }

    #[test]
    fn an_entry_of_the_other_agent_supplies_no_launch_details() {
        let ids = voyager_agent::choices();
        let (claude_id, codex_id) = (ids[0].id.as_str(), ids[1].id.as_str());
        let codex = launches_with("details", r#"{"kind":"codex","permissions":"read-only"}"#);
        let (agent, settings) = chosen(Some(&codex), Some(claude_id)).unwrap();
        assert_eq!(agent.name(), "claude");
        assert!(settings.refusal().is_none());
        let claude = launches_with("other", r#"{"kind":"claude"}"#);
        let (agent, settings) = chosen(Some(&claude), Some(codex_id)).unwrap();
        assert_eq!(agent.name(), "codex");
        assert!(settings.refusal().is_none());
        assert_eq!(
            settings.thread("/work", "rules")["sandbox"],
            "danger-full-access"
        );
        let kept = chosen(Some(&codex), None);
        assert!(kept.is_err());
    }

    #[test]
    fn the_command_uses_the_entry_only_when_its_kind_matches_the_running_agent() {
        crate::alone::alone_with_program("claude", || {
            let executable =
                std::env::temp_dir().join(format!("voyager-entry-claude-{}", new_session()));
            crate::alone::executable(&executable, "");
            let program = executable.to_string_lossy();
            let entry = launches_with(
                "command",
                &format!(r#"{{"kind":"program","argv":["{program}","--model","sonnet"]}}"#),
            );
            let from_entry = command(Some(&entry), None, SESSION, false, "/", None).unwrap();
            assert!(from_entry.iter().any(|word| word == "sonnet"));
            let codex = launches_with("command-other", r#"{"kind":"codex"}"#);
            let default = command(Some(&codex), None, SESSION, false, "/", None).unwrap();
            assert!(default.iter().any(|word| word == "claude-sonnet-5-5"));
        });
    }

    #[test]
    fn a_chosen_agent_whose_program_is_not_found_is_named_as_missing() {
        let mut asked = Vec::new();
        let refused = startable(None, Some("codex"), |agent, program| {
            asked.push((agent.name(), program.to_owned()));
            Some(false)
        })
        .unwrap_err();
        assert_eq!(asked, [("codex", "codex".to_owned())]);
        assert_eq!(
            refused,
            Unstartable::Missing {
                agent: "Codex",
                program: "codex".into()
            }
        );
        assert_eq!(
            refused.reason(),
            "Codex isn't installed here, because no codex program is on your PATH. Install Codex, or choose another agent in Settings."
        );
    }

    #[test]
    fn a_claude_entry_is_looked_up_by_its_own_program() {
        let launches = launches_with(
            "claude-entry",
            r#"{"kind":"program","argv":["/opt/agents/claude","--model","m"]}"#,
        );
        let mut asked = Vec::new();
        let refused = startable(Some(&launches), None, |agent, program| {
            asked.push((agent.name(), program.to_owned()));
            Some(false)
        })
        .unwrap_err();
        assert_eq!(asked, [("claude", "/opt/agents/claude".to_owned())]);
        assert_eq!(
            refused,
            Unstartable::Missing {
                agent: "Claude",
                program: "/opt/agents/claude".into()
            }
        );
        assert_eq!(
            refused.reason(),
            "Claude can't start, because /opt/agents/claude can't be run. Fix Voyager's entry in launches.json, or choose another agent in Settings."
        );
        std::fs::remove_file(launches).unwrap();
    }

    #[test]
    fn a_program_that_is_found_or_cannot_be_looked_up_does_not_stop_the_start() {
        for answer in [Some(true), None] {
            assert_eq!(startable(None, None, |_, _| answer), Ok(()));
            assert_eq!(startable(None, Some("codex"), |_, _| answer), Ok(()));
        }
    }

    #[test]
    fn a_refused_choice_keeps_its_reason_and_looks_nothing_up() {
        let launches = launches_with("program-codex", r#"{"kind":"program","argv":["codex"]}"#);
        let refused = startable(Some(&launches), None, |_, _| {
            panic!("a refused choice looks nothing up")
        })
        .unwrap_err();
        assert_eq!(
            refused,
            Unstartable::Refused(voyager_agent::PROGRAM_LAUNCH_REFUSED.into())
        );
        std::fs::remove_file(launches).unwrap();
    }
}

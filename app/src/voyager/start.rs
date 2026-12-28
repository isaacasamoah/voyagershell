use crate::core::Error;
use crate::core_shapes::Terminal;
use crate::core_state::RefusalKind;
use crate::voyager;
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
            argv: voyager::agent::agent().default_entry(),
            spec: None,
        }),
        Some(entry) => match crate::agent_programs::spec_argv(&entry.launch)? {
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
        .and_then(|entry| voyager::agent::entry_kind(entry.spec.as_ref()))
}

#[cfg(test)]
fn entry_argv(launches: Option<&Path>) -> Result<Vec<String>, String> {
    entry(launches).map(|entry| entry.argv)
}

pub(crate) fn chosen(
    launches: Option<&Path>,
    setting: Option<&str>,
) -> Result<(&'static dyn voyager::agent::Agent, voyager::agent::Settings), String> {
    let entry = entry(launches)?;
    let agent = voyager::agent::chosen(entry.spec.as_ref(), setting);
    let kept = voyager::agent::chosen(entry.spec.as_ref(), None).name() == agent.name();
    if agent.name() != voyager::agent::agent().name() {
        let settings = entry
            .spec
            .as_ref()
            .filter(|_| kept)
            .and_then(voyager::agent::Settings::of)
            .unwrap_or_default();
        if let Some(refusal) = settings.refusal() {
            return Err(refusal.into());
        }
        return Ok((agent, settings));
    }
    if kept
        && voyager::agent::of(Some(&Launch::Program { argv: entry.argv })).name() != agent.name()
    {
        return Err(voyager::agent::PROGRAM_LAUNCH_REFUSED.into());
    }
    Ok((agent, voyager::agent::Settings::default()))
}

pub(crate) fn command(
    launches: Option<&Path>,
    record: Option<&Launch>,
    session: &str,
    resume: bool,
    cwd: &str,
    opening: Option<&voyager::agent::Opening>,
    instructions: &str,
) -> Result<Vec<String>, String> {
    let agent = voyager::agent::of(record);
    let entry = entry(launches)?;
    let base = match voyager::agent::chosen(entry.spec.as_ref(), None).name() == agent.name() {
        true => entry.argv,
        false => agent.default_entry(),
    };
    let argv = agent.command(
        base,
        session,
        resume,
        crate::launch::command_path().as_deref(),
        opening,
        instructions,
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
    agent: &dyn voyager::agent::Agent,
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
        Err(Error::Rejected {
            kind: RefusalKind::NotFound,
            ..
        }) => Standing::Absent,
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
            assert!(voyager::agent::agent().runs(&running, SESSION), "{flag}");
        }
        let live = |argv: &[&str]| voyager::agent::agent().runs(&terminal("live", argv), SESSION);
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
        assert!(!voyager::agent::agent().runs(&ended, SESSION));
    }

    #[test]
    fn a_read_settles_as_running_absent_or_unread() {
        let running = terminal("live", &voyager_argv("--session-id"));
        assert!(matches!(
            standing(voyager::agent::agent(), Ok(running), SESSION),
            Standing::Running
        ));
        let ended = terminal("finished", &voyager_argv("--session-id"));
        assert!(matches!(
            standing(voyager::agent::agent(), Ok(ended), SESSION),
            Standing::Absent
        ));
        let foreign = terminal("live", &["/bin/bash"]);
        assert!(matches!(
            standing(voyager::agent::agent(), Ok(foreign), SESSION),
            Standing::Absent
        ));
        let gone = Error::Rejected {
            kind: RefusalKind::NotFound,
            message: "no such terminal".into(),
        };
        assert!(matches!(
            standing(voyager::agent::agent(), Err(gone), SESSION),
            Standing::Absent
        ));
        let unclear = Error::Uncertain("socket closed".into());
        assert!(matches!(
            standing(voyager::agent::agent(), Err(unclear), SESSION),
            Standing::Unread(_)
        ));
        let strange = terminal("mystery", &voyager_argv("--session-id"));
        assert!(matches!(
            standing(voyager::agent::agent(), Ok(strange), SESSION),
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
            launch: Some(voyager::agent::agent().fresh(SESSION)),
            shell_intent: None,
            adopted: false,
            handoff: None,
        };
        assert!(crate::workspace::is_voyager(&vessel));
        assert_eq!(voyager::agent::agent().session(&vessel), Some(SESSION));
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
            let fresh = command(Some(&launches), None, SESSION, false, "/", None, "").unwrap();
            assert_eq!(&fresh[1..5], ["--model", "sonnet", "--session-id", SESSION]);
            let resumed =
                command(Some(&launches), None, SESSION, true, "/", None, "own words").unwrap();
            assert_eq!(&resumed[3..5], ["--resume", SESSION]);
            assert!(
                resumed
                    .iter()
                    .any(|word| word.starts_with(&crate::voyager::agent::rules())
                        && word.ends_with("own words"))
            );
            assert!(
                crate::voyager::agent::rules()
                    .starts_with("This is the app's background Voyager session")
            );
            std::fs::write(
            &launches,
            r#"{"default":"voyager","entries":[{"id":"voyager","name":"Voyager","launch":{"kind":"terminal"}}]}"#,
        )
        .unwrap();
            assert!(command(Some(&launches), None, SESSION, false, "/", None, "").is_err());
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
            voyager::agent::agent().name(),
            voyager::agent::choices()[1].id.clone(),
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
        let ids = voyager::agent::choices();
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
            let from_entry = command(Some(&entry), None, SESSION, false, "/", None, "").unwrap();
            assert!(from_entry.iter().any(|word| word == "sonnet"));
            let codex = launches_with("command-other", r#"{"kind":"codex"}"#);
            let default = command(Some(&codex), None, SESSION, false, "/", None, "").unwrap();
            assert!(default.iter().any(|word| word == "claude-sonnet-5-5"));
        });
    }
}

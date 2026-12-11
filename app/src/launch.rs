use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    io::Read as _,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use voyager_contract::launch::{Catalog, Defaults, Launch, LaunchSettings, LaunchSpec};

pub(crate) const VOYAGER_ENTRY: &str = "voyager";
pub(crate) const SHELL_LOOKUP: Duration = Duration::from_secs(3);
const AGENT_SHELL: &str = "voyager-agent";
const SHELL_POLL: Duration = Duration::from_millis(20);

pub fn load(path: &Path) -> Result<LaunchSettings, String> {
    let mut source = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(8193).read_to_end(&mut source))
        .map_err(|error| error.to_string())?;
    if source.len() > 8192 {
        return Err("Worker settings exceed the 8 KiB limit".into());
    }
    let settings: LaunchSettings =
        serde_json::from_slice(&source).map_err(|error| error.to_string())?;
    let mut identities = HashSet::new();
    for entry in &settings.entries {
        if entry.id.trim().is_empty()
            || entry.name.trim().is_empty()
            || !identities.insert(&entry.id)
        {
            return Err("Launch entries need unique identities and nonempty names".into());
        }
        spec_argv(&entry.launch)?;
    }
    if !identities.contains(&settings.default) {
        return Err("Default launch entry is missing".into());
    }
    Ok(settings)
}

fn program_argv(argv: &[String]) -> Result<Vec<String>, String> {
    if argv.first().is_none_or(|value| value.is_empty())
        || argv.iter().any(|value| value.contains('\0'))
    {
        return Err("A program launch needs an executable and valid arguments".into());
    }
    Ok(argv.to_vec())
}

pub fn argv(launch: &Launch) -> Result<Vec<String>, String> {
    match launch {
        Launch::Terminal => Ok(Vec::new()),
        Launch::Program { argv } => program_argv(argv),
    }
}

pub fn spec_argv(spec: &LaunchSpec) -> Result<Vec<String>, String> {
    match spec {
        LaunchSpec::Terminal => Ok(Vec::new()),
        LaunchSpec::Program { argv } => program_argv(argv),
        LaunchSpec::Agent {
            kind,
            model,
            effort,
            permissions,
            network,
        } => crate::agent_programs::argv(kind, model.as_deref(), *effort, *permissions, *network),
    }
}

pub(crate) fn requested(
    type_id: &str,
    spec: Option<LaunchSpec>,
    defaults: Defaults,
) -> Result<Option<Launch>, String> {
    use voyager_contract::launch::{AGENT_TYPE, TERMINAL_TYPE};
    match (type_id, spec) {
        (AGENT_TYPE, Some(spec @ LaunchSpec::Agent { .. })) => {
            crate::agent_programs::resolve(&spec, defaults).map(Some)
        }
        (AGENT_TYPE, _) => Err("An agent Vessel needs an agent launch".into()),
        (_, None) => Ok(None),
        (TERMINAL_TYPE, Some(LaunchSpec::Agent { .. })) => {
            Err("Only agent content accepts an agent launch".into())
        }
        (TERMINAL_TYPE, Some(spec)) => {
            spec_argv(&spec)?;
            crate::agent_programs::resolve(&spec, defaults).map(Some)
        }
        (_, Some(_)) => Err("Only terminal content accepts a program launch".into()),
    }
}

pub fn command(launch: &Launch, cwd: &str) -> Result<Vec<String>, String> {
    let mut args = argv(launch)?;
    if let Some(executable) = args.first_mut().filter(|value| !value.contains('/')) {
        let path = which::which_in(&*executable, std::env::var_os("PATH"), cwd)
            .map_err(|error| format!("Executable {executable} is unavailable: {error}"))?;
        *executable = path
            .canonicalize()
            .map_err(|error| error.to_string())?
            .into_os_string()
            .into_string()
            .map_err(|_| "Executable path is not UTF-8")?;
    }
    Ok(args)
}

const COMMAND_NAME: &str = if cfg!(windows) {
    "voyager.exe"
} else {
    "voyager"
};

pub fn command_path() -> Option<std::path::PathBuf> {
    command_path_for(&std::env::current_exe().ok()?)
}

fn command_path_for(executable: &Path) -> Option<std::path::PathBuf> {
    let path =
        installed_command(executable).unwrap_or_else(|| executable.with_file_name(COMMAND_NAME));
    path.is_file().then_some(path)
}

#[cfg(unix)]
fn installed_command(executable: &Path) -> Option<std::path::PathBuf> {
    crate::install::Install::locate(executable).map(|install| install.command())
}

#[cfg(not(unix))]
fn installed_command(_: &Path) -> Option<std::path::PathBuf> {
    None
}

pub fn path_with_command() -> Option<String> {
    path_with_command_for(
        &std::env::current_exe().ok()?,
        std::env::var_os("PATH").unwrap_or_default(),
    )
}

pub(crate) fn start_path() -> Option<OsString> {
    path_with_command()
        .map(OsString::from)
        .or_else(|| std::env::var_os("PATH"))
}

pub(crate) fn found_by_shell(
    program: &str,
    path: Option<&OsStr>,
    cwd: &str,
    within: Duration,
) -> Option<bool> {
    let shell = which::which("bash").ok()?;
    answered_within(&mut shell_lookup(&shell, program, path, cwd), within)
}

fn shell_lookup(shell: &Path, program: &str, path: Option<&OsStr>, cwd: &str) -> Command {
    let mut command = Command::new(shell);
    command
        .args(["-i", "-c", "command -v -- \"$1\"", AGENT_SHELL, program])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(path) = path {
        command.env("PATH", path);
    }
    command
}

fn answered_within(command: &mut Command, within: Duration) -> Option<bool> {
    let mut child = command.spawn().ok()?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().ok()? {
            return Some(status.success());
        }
        if started.elapsed() >= within {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(SHELL_POLL);
    }
}

fn path_with_command_for(executable: &Path, rest: std::ffi::OsString) -> Option<String> {
    let directory = command_path_for(executable)?.parent()?.to_path_buf();
    let joined = std::env::join_paths(
        std::iter::once(directory)
            .chain(std::env::split_paths(&rest).filter(|part| !part.as_os_str().is_empty())),
    )
    .ok()?;
    joined.into_string().ok()
}

pub(crate) fn terminal_command(launch: &Launch, cwd: &str) -> Result<Vec<String>, String> {
    shell_command(launch, command(launch, cwd)?)
}

fn shell_command(launch: &Launch, args: Vec<String>) -> Result<Vec<String>, String> {
    let agent = match launch {
        Launch::Program { argv } => argv.first().is_some_and(|program| {
            let name = Path::new(program)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            crate::agent_programs::is_agent_program(name.trim_end_matches(".exe"))
        }),
        Launch::Terminal => false,
    };
    if !agent {
        return Ok(args);
    }
    let shell = which::which("bash").map_err(|error| format!("Bash is unavailable: {error}"))?;
    let mut command = vec![
        shell
            .into_os_string()
            .into_string()
            .map_err(|_| "Shell path is not UTF-8")?,
        "-i".into(),
        "-c".into(),
        "\"$@\"; exec \"$BASH\" -i".into(),
        AGENT_SHELL.into(),
    ];
    command.extend(args);
    Ok(command)
}

pub fn catalog(path: Option<&Path>, cwd: &str) -> Result<Catalog, String> {
    let mut settings = path
        .map(load)
        .transpose()?
        .unwrap_or_else(crate::agent_programs::default_settings);
    settings.entries.retain(|entry| entry.id != VOYAGER_ENTRY);
    let mut available = Vec::new();
    let mut errors = Vec::new();
    for entry in &settings.entries {
        let args = spec_argv(&entry.launch)?;
        match args.first() {
            None => available.push(entry.id.clone()),
            Some(executable) => match which::which_in(executable, std::env::var_os("PATH"), cwd) {
                Ok(_) => available.push(entry.id.clone()),
                Err(error) => errors.push(format!("{} is unavailable: {error}", entry.name)),
            },
        }
    }
    Ok(Catalog {
        settings,
        available,
        errors,
        path: path.map(|path| path.to_string_lossy().into_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn an_installed_build_names_the_current_link_so_a_switch_keeps_every_path_alive() {
        use crate::install::Install;
        use std::fs;
        let root = std::env::temp_dir().join(format!("voyager-stale-paths-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let install = Install::at(root.clone());
        for build in ["a", "b"] {
            let folder = install.build(build);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("voyager-shell"), "").unwrap();
            fs::write(folder.join("voyager"), format!("build {build}")).unwrap();
        }
        install.stage("a").unwrap();
        install.apply_next().unwrap();
        let executable = install.build("a").join("voyager-shell");
        let link = root.join("current/voyager");
        let command = command_path_for(&executable).unwrap();
        assert_eq!(command, link);
        let path = path_with_command_for(&executable, "/usr/bin".into()).unwrap();
        assert_eq!(path, format!("{}:/usr/bin", root.join("current").display()));
        let hook = crate::voyager_agent::agent().command(
            Vec::new(),
            "voyager-test",
            false,
            Some(&command),
            None,
        );
        let settings = &hook[hook.iter().position(|arg| arg == "--settings").unwrap() + 1];
        assert!(settings.contains(&*link.to_string_lossy()), "{settings}");
        assert!(!settings.contains("builds/a"), "{settings}");
        install.stage("b").unwrap();
        install.apply_next().unwrap();
        fs::remove_dir_all(install.build("a")).unwrap();
        assert_eq!(fs::read_to_string(&command).unwrap(), "build b");
        let entry = path.split(':').next().unwrap();
        assert_eq!(
            fs::read_to_string(Path::new(entry).join("voyager")).unwrap(),
            "build b"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn agent_command_keeps_arguments_literal_and_returns_to_bash() {
        let args = shell_command(
            &Launch::Program {
                argv: vec!["claude".into(), "literal; $(never-run)".into()],
            },
            vec!["/vendor/cli.js".into(), "literal; $(never-run)".into()],
        )
        .unwrap();
        assert_eq!(
            &args[1..5],
            ["-i", "-c", "\"$@\"; exec \"$BASH\" -i", "voyager-agent"]
        );
        assert_eq!(&args[5..], ["/vendor/cli.js", "literal; $(never-run)"]);
    }

    #[test]
    fn every_listed_agent_program_launches_through_bash_and_names_its_conversation() {
        for program in crate::agent_programs::table()
            .agents
            .iter()
            .flat_map(|agent| agent.programs.iter())
        {
            let wrapped = shell_command(
                &Launch::Program {
                    argv: vec![program.clone()],
                },
                vec![program.clone()],
            )
            .unwrap();
            assert_ne!(
                wrapped,
                [program.as_str()],
                "{program} is launched through Bash"
            );
            let terminal: crate::core_shapes::Terminal =
                serde_json::from_value(serde_json::json!({
                    "address":"t1", "labels":{}, "argv":[program], "cwd":"/tmp",
                    "state":"live", "created_ms":0, "screen":"exact", "cols":80, "rows":24,
                    "title":"Review the canvas",
                    "foreground":{"name":program, "cwd":"/tmp", "pid":17, "argv":[program]}
                }))
                .unwrap();
            assert!(
                crate::observation::conversation_name(&terminal).is_some(),
                "{program} names its conversation"
            );
        }
    }

    #[test]
    fn the_launch_list_the_agents_view_and_adoption_read_one_table() {
        let agents_view = include_str!("../../desktop/canvas/agents.ts");
        let lookup = include_str!("../../desktop/canvas/process-icons.ts");
        assert!(
            agents_view.contains("recognisedAgent("),
            "the view asks the shared lookup"
        );
        assert!(
            lookup.contains("agent_programs()"),
            "the lookup reads the host table"
        );
        for source in [agents_view, lookup] {
            assert!(
                !source.contains("AGENT_NAMES"),
                "the view keeps no list of its own"
            );
        }
        let host = include_str!("../../desktop/src/host.rs");
        assert!(
            host.contains("agent_programs::source()"),
            "the call serves the app's table"
        );
        let table: voyager_contract::launch::AgentTable =
            serde_json::from_str(crate::agent_programs::source()).unwrap();
        assert_eq!(&table, crate::agent_programs::table());
        for agent in &table.agents {
            for program in &agent.programs {
                assert!(crate::agent_programs::is_agent_program(program));
            }
        }
        let seeded = crate::agent_programs::default_settings();
        for entry in &seeded.entries {
            assert!(spec_argv(&entry.launch).is_ok(), "{} resolves", entry.id);
        }
    }

    fn home_with_rc(name: &str, rc: &str) -> std::path::PathBuf {
        let home = std::env::temp_dir().join(format!(
            "voyager-shell-lookup-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::write(home.join(".bashrc"), rc).unwrap();
        home
    }

    fn looked_up(home: &Path, program: &str, within: Duration) -> Option<bool> {
        let shell = which::which("bash").unwrap();
        let mut command = shell_lookup(&shell, program, Some(OsStr::new("/usr/bin:/bin")), "/");
        command.env("HOME", home);
        answered_within(&mut command, within)
    }

    #[test]
    fn a_program_the_shells_startup_file_puts_on_the_path_is_found() {
        crate::alone::alone(|| {
            let home = home_with_rc("rc", "export PATH=\"$HOME/bin:$PATH\"\n");
            crate::alone::executable(&home.join("bin/voyager-test-agent"), "#!/bin/sh\n");
            assert!(which::which_in("voyager-test-agent", Some("/usr/bin:/bin"), "/").is_err());
            assert_eq!(
                looked_up(&home, "voyager-test-agent", SHELL_LOOKUP),
                Some(true)
            );
            assert_eq!(
                looked_up(&home, "voyager-test-missing-agent", SHELL_LOOKUP),
                Some(false)
            );
            std::fs::remove_dir_all(home).unwrap();
        });
    }

    #[test]
    fn a_lookup_that_does_not_answer_in_time_is_unknown() {
        let home = home_with_rc("slow", "exec sleep 10\n");
        let started = Instant::now();
        assert_eq!(looked_up(&home, "sh", Duration::from_millis(300)), None);
        assert!(started.elapsed() < Duration::from_secs(5));
        std::fs::remove_dir_all(home).unwrap();
    }
}

use crate::app_socket::{self, Raised};
use crate::install::{Install, Link, Start, running_executables};
use crate::profile_lock::ProfileLock;
use std::{
    ffi::OsString,
    fs,
    io::Read,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const VESSEL_VARIABLES: [&str; 4] = [
    "HC_SOCKET",
    "HC_TERMINAL_ID",
    "HC_SCOPE",
    "HC_TERMINAL_SOCKET",
];
const READY_LIMIT: Duration = Duration::from_secs(60);
const CORE: &str = "VOYAGER_HC";
const CORE_NAMES: [&str; 2] = ["herdr-core", "hc"];
const INSTALLED_CORE: &str = crate::install::BIN;
const CORE_ANSWER: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(50);

#[derive(Debug)]
pub enum Started {
    Raised,
    Ready {
        build: String,
        log: PathBuf,
    },
    ReturnedToPrevious {
        failed: String,
        failed_log: PathBuf,
        build: String,
        log: PathBuf,
    },
}

#[derive(Debug)]
pub enum NotStarted {
    Refused(String),
    Held {
        profile: PathBuf,
    },
    Failed {
        build: String,
        log: PathBuf,
        status: String,
    },
    Uncertain {
        build: String,
        pid: u32,
        log: PathBuf,
    },
}

enum Outcome {
    Ready,
    Exited(String),
    Uncertain(u32),
}

pub fn app_command(
    shell: &Path,
    start: &Start,
    environment: impl IntoIterator<Item = (OsString, OsString)>,
) -> Command {
    let mut command = Command::new(shell);
    command
        .arg("--profile")
        .arg(&start.profile)
        .arg("--session")
        .arg(&start.session)
        .env_clear()
        .envs(
            environment
                .into_iter()
                .filter(|(name, _)| !VESSEL_VARIABLES.iter().any(|vessel| name == vessel)),
        )
        .stdin(Stdio::null())
        .process_group(0);
    command
}

fn answers_as_core(program: &Path) -> bool {
    answers_within(program, CORE_ANSWER)
}

fn answers_within(program: &Path, limit: Duration) -> bool {
    let Ok(mut child) = Command::new(program)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let Some(mut output) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    };
    let (sender, read) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut text = Vec::new();
        let _ = output.read_to_end(&mut text);
        let _ = sender.send(text);
    });
    let began = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if began.elapsed() < limit => thread::sleep(POLL),
            _ => break None,
        }
    };
    let Some(status) = status else {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    };
    status.success()
        && read
            .recv_timeout(limit.saturating_sub(began.elapsed()))
            .is_ok_and(|text| text.starts_with(b"hc "))
}

fn variable<'a>(environment: &'a [(OsString, OsString)], name: &str) -> Option<&'a OsString> {
    environment
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}

fn on_path(path: Option<&OsString>, name: &str) -> Option<PathBuf> {
    std::env::split_paths(path?)
        .map(|folder| folder.join(name))
        .find(|candidate| candidate.is_file())
}

fn with_core(
    mut environment: Vec<(OsString, OsString)>,
    is_core: impl Fn(&Path) -> bool,
) -> Vec<(OsString, OsString)> {
    if variable(&environment, CORE).is_some() {
        return environment;
    }
    let mut asked: Vec<PathBuf> = Vec::new();
    let mut ask = |candidate: &Path| {
        let file = candidate
            .canonicalize()
            .unwrap_or_else(|_| candidate.to_path_buf());
        if asked.contains(&file) {
            return false;
        }
        asked.push(file);
        is_core(candidate)
    };
    let path = variable(&environment, "PATH").cloned();
    if on_path(path.as_ref(), "hc").is_some_and(|found| ask(&found)) {
        return environment;
    }
    let Some(home) = variable(&environment, "HOME") else {
        return environment;
    };
    let folder = Path::new(home).join(INSTALLED_CORE);
    let Some(found) = CORE_NAMES
        .iter()
        .map(|name| folder.join(name))
        .find(|candidate| candidate.is_file() && ask(candidate))
    else {
        return environment;
    };
    let joined = std::env::join_paths(
        std::iter::once(folder.clone()).chain(
            path.iter()
                .flat_map(std::env::split_paths)
                .filter(|part| part != &folder && !part.as_os_str().is_empty()),
        ),
    );
    if let Ok(joined) = joined {
        environment.retain(|(key, _)| key != "PATH");
        environment.push(("PATH".into(), joined));
    }
    environment.push((CORE.into(), found.into_os_string()));
    environment
}

pub fn core_program() -> OsString {
    variable(
        &with_core(std::env::vars_os().collect(), answers_as_core),
        CORE,
    )
    .cloned()
    .unwrap_or_else(|| "hc".into())
}

fn launch(
    install: &Install,
    start: &Start,
    environment: &[(OsString, OsString)],
) -> Result<(String, Child, PathBuf), NotStarted> {
    let build = install
        .linked(Link::Current)
        .map_err(|error| NotStarted::Refused(error.to_string()))?
        .ok_or_else(|| NotStarted::Refused("No build is installed as current".into()))?;
    let logs = install.root().join(crate::install::LOGS);
    fs::create_dir_all(&logs).map_err(|error| NotStarted::Refused(error.to_string()))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let log = logs.join(format!("{build}-{stamp}.log"));
    let file = fs::File::create(&log).map_err(|error| NotStarted::Refused(error.to_string()))?;
    let error_file = file
        .try_clone()
        .map_err(|error| NotStarted::Refused(error.to_string()))?;
    let child = app_command(&install.shell(Link::Current), start, environment.to_vec())
        .stdout(file)
        .stderr(error_file)
        .spawn()
        .map_err(|error| NotStarted::Failed {
            build: build.clone(),
            log: log.clone(),
            status: error.to_string(),
        })?;
    Ok((build, child, log))
}

fn wait_ready(session: &str, child: &mut Child) -> Outcome {
    let began = Instant::now();
    loop {
        if app_socket::listening(session) {
            return Outcome::Ready;
        }
        match child.try_wait() {
            Ok(Some(status)) => return Outcome::Exited(status.to_string()),
            Ok(None) => (),
            Err(error) => return Outcome::Exited(error.to_string()),
        }
        if began.elapsed() > READY_LIMIT {
            return Outcome::Uncertain(child.id());
        }
        thread::sleep(POLL);
    }
}

fn running_elsewhere(session: &str, limit: Duration) -> bool {
    let began = Instant::now();
    while began.elapsed() <= limit {
        if app_socket::listening(session) {
            return true;
        }
        thread::sleep(POLL);
    }
    false
}

pub fn start(install: &Install) -> Result<Started, NotStarted> {
    start_within(install, READY_LIMIT)
}

fn start_within(install: &Install, limit: Duration) -> Result<Started, NotStarted> {
    let start = install.start().map_err(NotStarted::Refused)?;
    match app_socket::raise(&start.session) {
        Ok(Raised::Raised) => return Ok(Started::Raised),
        Ok(Raised::NotRunning) => (),
        Err(error) => {
            return Err(NotStarted::Refused(format!(
                "An app answers on session {} but did not raise its window: {error}",
                start.session
            )));
        }
    }
    if ProfileLock::hold(&start.profile).is_err() {
        let raised = running_elsewhere(&start.session, limit)
            && matches!(app_socket::raise(&start.session), Ok(Raised::Raised));
        if raised {
            return Ok(Started::Raised);
        }
        return Err(NotStarted::Held {
            profile: start.profile,
        });
    }
    let switch = install
        .apply_next()
        .map_err(|error| NotStarted::Refused(error.to_string()))?;
    let environment = with_core(std::env::vars_os().collect(), answers_as_core);
    let (build, mut child, log) = launch(install, &start, &environment)?;
    let started = match wait_ready(&start.session, &mut child) {
        Outcome::Ready => Ok(Started::Ready { build, log }),
        Outcome::Uncertain(pid) => Err(NotStarted::Uncertain { build, pid, log }),
        Outcome::Exited(status) => {
            let Some(switch) = switch else {
                return Err(NotStarted::Failed { build, log, status });
            };
            let previous = install.fall_back(&switch).map_err(|_| NotStarted::Failed {
                build: build.clone(),
                log: log.clone(),
                status: status.clone(),
            })?;
            let (back, mut child, back_log) = launch(install, &start, &environment)?;
            debug_assert_eq!(back, previous);
            match wait_ready(&start.session, &mut child) {
                Outcome::Ready => Ok(Started::ReturnedToPrevious {
                    failed: build,
                    failed_log: log,
                    build: back,
                    log: back_log,
                }),
                Outcome::Exited(status) => Err(NotStarted::Failed {
                    build: back,
                    log: back_log,
                    status,
                }),
                Outcome::Uncertain(pid) => Err(NotStarted::Uncertain {
                    build: back,
                    pid,
                    log: back_log,
                }),
            }
        }
    };
    if started.is_ok() {
        let _ = install.prune(&running_executables());
    }
    started
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alone::{alone, executable};
    use crate::install::{SHELL, Staged};

    fn pairs(list: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        list.iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect()
    }

    fn get(environment: &[(OsString, OsString)], name: &str) -> Option<String> {
        variable(environment, name).map(|value| value.to_string_lossy().into_owned())
    }

    fn folders(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("voyager-core-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let home = root.join("home");
        fs::create_dir_all(home.join(INSTALLED_CORE)).unwrap();
        fs::create_dir_all(root.join("usr/bin")).unwrap();
        (root, home)
    }

    #[test]
    fn a_core_only_in_the_installers_folder_is_named_and_its_folder_goes_first() {
        let (root, home) = folders("installed");
        let core = home.join(INSTALLED_CORE).join("herdr-core");
        fs::write(&core, "").unwrap();
        let desktop = root.join("usr/bin").to_string_lossy().into_owned();
        let found = with_core(
            pairs(&[("HOME", &home.to_string_lossy()), ("PATH", &desktop)]),
            |program| program == core,
        );
        assert_eq!(get(&found, CORE), Some(core.to_string_lossy().into_owned()));
        assert_eq!(
            get(&found, "PATH"),
            Some(format!("{}:{desktop}", home.join(INSTALLED_CORE).display()))
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_working_hc_on_the_path_leaves_the_environment_as_it_was() {
        let (root, home) = folders("on-path");
        let hc = root.join("usr/bin/hc");
        fs::write(&hc, "").unwrap();
        fs::write(home.join(INSTALLED_CORE).join("herdr-core"), "").unwrap();
        let given = pairs(&[
            ("HOME", &home.to_string_lossy()),
            ("PATH", &root.join("usr/bin").to_string_lossy()),
        ]);
        assert_eq!(with_core(given.clone(), |program| program == hc), given);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn another_programs_hc_on_the_path_does_not_hide_the_installed_core() {
        let (root, home) = folders("other-hc");
        fs::write(root.join("usr/bin/hc"), "").unwrap();
        let core = home.join(INSTALLED_CORE).join("herdr-core");
        fs::write(&core, "").unwrap();
        let found = with_core(
            pairs(&[
                ("HOME", &home.to_string_lossy()),
                ("PATH", &root.join("usr/bin").to_string_lossy()),
            ]),
            |program| program == core,
        );
        assert_eq!(get(&found, CORE), Some(core.to_string_lossy().into_owned()));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_set_voyager_hc_is_kept_and_nothing_is_run() {
        let given = pairs(&[
            ("VOYAGER_HC", "/opt/hc"),
            ("PATH", "/usr/bin"),
            ("HOME", "/home/x"),
        ]);
        let asked = std::cell::Cell::new(0);
        let kept = with_core(given.clone(), |_| {
            asked.set(asked.get() + 1);
            true
        });
        assert_eq!(kept, given);
        assert_eq!(asked.get(), 0);
    }

    #[test]
    fn with_no_core_anywhere_the_environment_is_unchanged() {
        let (root, home) = folders("none");
        let given = pairs(&[
            ("HOME", &home.to_string_lossy()),
            ("PATH", &root.join("usr/bin").to_string_lossy()),
        ]);
        assert_eq!(with_core(given.clone(), |_| true), given);
        fs::remove_dir_all(root).unwrap();
    }

    fn asked_by(environment: Vec<(OsString, OsString)>) -> Vec<PathBuf> {
        let asked = std::cell::RefCell::new(Vec::new());
        with_core(environment, |program| {
            asked.borrow_mut().push(program.to_path_buf());
            false
        });
        asked.into_inner()
    }

    fn distinct(asked: &[PathBuf]) -> bool {
        let files: Vec<PathBuf> = asked
            .iter()
            .map(|path| path.canonicalize().unwrap())
            .collect();
        files
            .iter()
            .enumerate()
            .all(|(at, file)| !files[..at].contains(file))
    }

    #[test]
    fn each_candidate_is_asked_at_most_once() {
        let (root, home) = folders("once");
        let installed = home.join(INSTALLED_CORE);
        fs::write(root.join("usr/bin/hc"), "").unwrap();
        fs::write(installed.join("herdr-core"), "").unwrap();
        fs::write(installed.join("hc"), "").unwrap();
        let elsewhere = asked_by(pairs(&[
            ("HOME", &home.to_string_lossy()),
            ("PATH", &root.join("usr/bin").to_string_lossy()),
        ]));
        assert_eq!(elsewhere.len(), 3);
        assert!(distinct(&elsewhere), "{elsewhere:?}");
        let first_on_path = asked_by(pairs(&[
            ("HOME", &home.to_string_lossy()),
            (
                "PATH",
                &format!("{}:{}", installed.display(), root.join("usr/bin").display()),
            ),
        ]));
        assert_eq!(
            first_on_path,
            [installed.join("hc"), installed.join("herdr-core")],
            "the installer's hc, first on PATH, is asked once and not again from the folder"
        );
        fs::remove_file(installed.join("hc")).unwrap();
        std::os::unix::fs::symlink("herdr-core", installed.join("hc")).unwrap();
        let linked = asked_by(pairs(&[
            ("HOME", &home.to_string_lossy()),
            ("PATH", &root.join("usr/bin").to_string_lossy()),
        ]));
        assert_eq!(linked.len(), 2, "{linked:?}");
        assert!(distinct(&linked), "{linked:?}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_path_that_cannot_be_joined_is_left_as_it_was() {
        let (root, home) = folders("unjoinable");
        let folder = home.join("odd:home");
        let installed = folder.join(INSTALLED_CORE);
        fs::create_dir_all(&installed).unwrap();
        let core = installed.join("herdr-core");
        fs::write(&core, "").unwrap();
        let found = with_core(
            pairs(&[("HOME", &folder.to_string_lossy()), ("PATH", "/usr/bin")]),
            |program| program == core,
        );
        assert_eq!(get(&found, "PATH"), Some("/usr/bin".into()));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_a_program_that_answers_hc_in_time_counts_as_core() {
        alone(|| {
            let root =
                std::env::temp_dir().join(format!("voyager-core-answer-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            let core = root.join("core");
            executable(&core, "#!/bin/sh\necho 'hc 0.1.21'\n");
            let other = root.join("other");
            executable(
                &other,
                "#!/bin/sh\necho 'hc - a window manager client'\nexit 1\n",
            );
            let silent = root.join("silent");
            executable(&silent, "#!/bin/sh\necho 'herdr'\n");
            let hangs = root.join("hangs");
            executable(&hangs, "#!/bin/sh\nsleep 30\n");
            assert!(answers_within(&core, Duration::from_secs(5)));
            assert!(!answers_within(&other, Duration::from_secs(5)));
            assert!(!answers_within(&silent, Duration::from_secs(5)));
            let began = Instant::now();
            assert!(!answers_within(&hangs, Duration::from_millis(300)));
            assert!(
                began.elapsed() < Duration::from_secs(5),
                "a candidate that never answers is given up on at the limit"
            );
            fs::remove_dir_all(root).unwrap();
        });
    }

    #[test]
    fn the_app_gets_the_callers_environment_without_the_vessel_variables() {
        alone(|| {
            let root =
                std::env::temp_dir().join(format!("voyager-app-command-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            let shell = root.join("voyager-shell");
            executable(&shell, "#!/bin/sh\nexec /usr/bin/env\n");
            let start = Start {
                profile: root.join("profile"),
                session: "voyager-daily".into(),
            };
            let caller = [
                ("HC_SOCKET", "/run/vessel.sock"),
                ("HC_TERMINAL_ID", "t9"),
                ("HC_SCOPE", "fleet"),
                ("HC_TERMINAL_SOCKET", "/run/t9.sock"),
                ("HC_SESSION", "voyager-caller"),
                ("VOYAGER_OMNI_SERVER", "/opt/omni/llama-server"),
                ("VOYAGER_OMNI_GPU_LAYERS", "999"),
                ("PATH", "/usr/bin:/bin"),
            ]
            .map(|(name, value)| (OsString::from(name), OsString::from(value)));
            let output = app_command(&shell, &start, caller).output().unwrap();
            assert!(output.status.success());
            let printed = String::from_utf8(output.stdout).unwrap();
            let mut lines: Vec<&str> = printed
                .lines()
                .filter(|line| !line.starts_with("PWD=") && !line.starts_with("SHLVL="))
                .collect();
            lines.sort();
            assert_eq!(
                lines,
                [
                    "HC_SESSION=voyager-caller",
                    "PATH=/usr/bin:/bin",
                    "VOYAGER_OMNI_GPU_LAYERS=999",
                    "VOYAGER_OMNI_SERVER=/opt/omni/llama-server",
                ]
            );
            fs::remove_dir_all(root).unwrap();
        });
    }

    #[test]
    fn a_start_beside_an_app_that_holds_the_profile_switches_no_build() {
        alone(|| {
            let root =
                std::env::temp_dir().join(format!("voyager-held-start-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let install = Install::at(root.join("install"));
            for build in ["a", "b"] {
                fs::create_dir_all(install.build(build)).unwrap();
            }
            install.stage("a").unwrap();
            install.apply_next().unwrap();
            install.stage("b").unwrap();
            let profile = root.join("profile");
            fs::write(
                install.root().join("start.json"),
                serde_json::json!({
                    "profile": profile,
                    "session": format!("voyager-held-start-{}", std::process::id()),
                })
                .to_string(),
            )
            .unwrap();
            let links = || {
                [Link::Current, Link::Previous, Link::Next]
                    .map(|link| install.linked(link).unwrap())
            };
            let before = links();
            let held = ProfileLock::hold(&profile).unwrap();
            let outcome = start_within(&install, Duration::from_millis(200));
            assert!(
                matches!(&outcome, Err(NotStarted::Held { profile: named }) if *named == profile),
                "{outcome:?}"
            );
            assert_eq!(links(), before);
            assert!(
                !install.root().join("logs").exists(),
                "No build was launched"
            );
            drop(held);
            fs::remove_dir_all(root).unwrap();
        });
    }
    #[test]
    fn stand_in_app_answers_until_its_marker_goes() {
        let (Some(session), Some(marker)) = (
            std::env::var_os("VOYAGER_STAND_IN_APP"),
            std::env::var_os("VOYAGER_STAND_IN_MARKER"),
        ) else {
            return;
        };
        let session = session.into_string().unwrap();
        let _listener = app_socket::Listener::bind(&session, || ()).unwrap();
        let marker = PathBuf::from(marker);
        let began = Instant::now();
        while marker.exists() && began.elapsed() < Duration::from_secs(60) {
            thread::sleep(POLL);
        }
    }

    #[test]
    fn a_failed_start_keeps_the_build_before_on_disk_for_rollback() {
        alone(|| {
            let root =
                std::env::temp_dir().join(format!("voyager-fallback-prune-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let session = format!("voyager-fallback-prune-{}", std::process::id());
            let marker = root.join("running");
            let install = Install::at(root.join("install"));
            let app = format!(
                "#!/bin/sh\nVOYAGER_STAND_IN_APP='{session}' VOYAGER_STAND_IN_MARKER='{}' exec '{}' --exact --test-threads 1 app_start::tests::stand_in_app_answers_until_its_marker_goes\n",
                marker.display(),
                std::env::current_exe().unwrap().display()
            );
            for (build, script) in [
                ("a", app.as_str()),
                ("b", app.as_str()),
                ("c", "#!/bin/sh\nexit 1\n"),
            ] {
                fs::create_dir_all(install.build(build)).unwrap();
                let shell = install.build(build).join(SHELL);
                executable(&shell, script);
            }
            fs::write(&marker, "").unwrap();
            for build in ["a", "b"] {
                install.stage(build).unwrap();
                install.apply_next().unwrap();
            }
            install.stage("c").unwrap();
            fs::write(
                install.root().join("start.json"),
                serde_json::json!({"profile": root.join("profile"), "session": session})
                    .to_string(),
            )
            .unwrap();
            let outcome = start_within(&install, Duration::from_secs(1));
            fs::remove_file(&marker).unwrap();
            assert!(
                matches!(&outcome, Ok(Started::ReturnedToPrevious { failed, build, .. }) if failed == "c" && build == "b"),
                "{outcome:?}"
            );
            assert!(
                install.build("a").is_dir(),
                "The build before the switch was pruned during the fallback"
            );
            assert_eq!(install.rollback().unwrap(), Staged::Next("a".into()));
            let began = Instant::now();
            while app_socket::listening(&session) && began.elapsed() < Duration::from_secs(10) {
                thread::sleep(POLL);
            }
            fs::remove_dir_all(root).unwrap();
        });
    }
}

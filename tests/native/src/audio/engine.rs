use crate::sandbox;
use crate::system::Identity;
use anyhow::{Context, Result, ensure};
use rustix::process::{Pid, Signal, kill_process};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

const SANDBOX_INIT: u32 = 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Check {
    Sandbox,
    Namespace,
    Folder,
    Environment,
    Identity,
}

impl Check {
    const ADMISSION: [Check; 4] = [
        Check::Namespace,
        Check::Folder,
        Check::Environment,
        Check::Identity,
    ];

    fn name(self) -> &'static str {
        match self {
            Check::Sandbox => "sandbox",
            Check::Namespace => "pid namespace",
            Check::Folder => "engine folder",
            Check::Environment => "sandbox environment",
            Check::Identity => "process identity",
        }
    }
}

#[derive(Debug)]
pub struct Refused {
    pub check: Check,
    pub detail: String,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "The engine was refused by the {} check: {}",
            self.check.name(),
            self.detail
        )
    }
}

impl std::error::Error for Refused {}

#[derive(Clone, Debug, Serialize)]
pub struct Sandboxed {
    init: u32,
    folder: PathBuf,
}

#[derive(Debug)]
pub struct Frozen {
    identity: Identity,
}

impl Frozen {
    pub fn identity(&self) -> &Identity {
        &self.identity
    }
}

impl Drop for Frozen {
    fn drop(&mut self) {
        if let Some(pid) = process_id(&self.identity)
            && self.identity.verify().is_ok()
        {
            let _ = kill_process(pid, Signal::CONT);
        }
    }
}

fn process_id(identity: &Identity) -> Option<Pid> {
    i32::try_from(identity.pid).ok().and_then(Pid::from_raw)
}

impl Sandboxed {
    pub fn inside(folder: &Path) -> Result<Self> {
        ensure!(
            Path::new(sandbox::RUNTIME).is_dir(),
            "The engine is admitted only from inside the verification sandbox"
        );
        Self::under(SANDBOX_INIT, folder)
    }

    pub fn under(init: u32, folder: &Path) -> Result<Self> {
        Ok(Self {
            init,
            folder: fs::canonicalize(folder)
                .with_context(|| format!("The engine folder {} is unreadable", folder.display()))?,
        })
    }

    pub fn admit(&self, namespace_pid: u32) -> Result<Identity> {
        let identity = self.find(namespace_pid)?;
        for check in Check::ADMISSION {
            self.check(check, &identity)?;
        }
        Ok(identity)
    }

    pub fn freeze(&self, namespace_pid: u32) -> Result<Frozen> {
        let identity = self.admit(namespace_pid)?;
        let pid = process_id(&identity).context("The engine has no valid pid")?;
        kill_process(pid, Signal::STOP)?;
        Ok(Frozen { identity })
    }

    fn find(&self, namespace_pid: u32) -> Result<Identity, Refused> {
        let mut found = Vec::new();
        descendants(self.init, &mut found);
        found
            .into_iter()
            .find(|identity| innermost_pid(identity.pid) == Some(namespace_pid))
            .ok_or_else(|| Refused {
                check: Check::Sandbox,
                detail: format!(
                    "no process under the sandbox's init {} has the namespace pid {namespace_pid}",
                    self.init
                ),
            })
    }

    pub fn check(&self, check: Check, identity: &Identity) -> Result<(), Refused> {
        let pid = identity.pid;
        let (passed, detail) = match check {
            Check::Sandbox => {
                let found = self.find(innermost_pid(pid).unwrap_or(0)).ok();
                let detail = format!("process {pid} is not under the sandbox's init");
                (found.as_ref() == Some(identity), detail)
            }
            Check::Namespace => {
                let namespace = |of: u32| fs::read_link(format!("/proc/{of}/ns/pid")).ok();
                let (own, sandbox) = (namespace(pid), namespace(self.init));
                let detail = format!("process {pid} is in {own:?} and the sandbox in {sandbox:?}");
                (own.is_some() && own == sandbox, detail)
            }
            Check::Folder => {
                let cwd = fs::read_link(format!("/proc/{pid}/cwd")).ok();
                let folder = self.folder.display();
                let detail = format!("process {pid} runs in {cwd:?}, not {folder}");
                (cwd.as_deref() == Some(self.folder.as_path()), detail)
            }
            Check::Environment => {
                let path = format!("/proc/{pid}/environ");
                let environ = fs::read(path).unwrap_or_default();
                let pairs: Vec<&[u8]> = environ.split(|byte| *byte == 0).collect();
                let wanted = [
                    format!("HOME={}", sandbox::HOME),
                    format!("XDG_RUNTIME_DIR={}", sandbox::RUNTIME),
                ];
                let missing: Vec<&String> = wanted
                    .iter()
                    .filter(|pair| !pairs.contains(&pair.as_bytes()))
                    .collect();
                let detail = format!("process {pid} has no {missing:?} in its environment");
                (missing.is_empty(), detail)
            }
            Check::Identity => match identity.verify() {
                Ok(()) => (true, String::new()),
                Err(error) => (false, format!("{error:#}")),
            },
        };
        if passed {
            return Ok(());
        }
        Err(Refused { check, detail })
    }
}

fn innermost_pid(pid: u32) -> Option<u32> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    status
        .lines()
        .find_map(|line| line.strip_prefix("NSpid:"))?
        .split_whitespace()
        .last()?
        .parse()
        .ok()
}

fn descendants(pid: u32, found: &mut Vec<Identity>) {
    let Ok(tasks) = fs::read_dir(format!("/proc/{pid}/task")) else {
        return;
    };
    for task in tasks.flatten() {
        let listed = fs::read_to_string(task.path().join("children")).unwrap_or_default();
        let children: Vec<u32> = listed
            .split_whitespace()
            .filter_map(|pid| pid.parse().ok())
            .collect();
        for child in children {
            if let Ok(identity) = Identity::read(child) {
                found.push(identity);
            }
            descendants(child, found);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;
    use crate::system::until;
    use std::process::{Child, Command, Stdio};

    struct Sleeper(Child);

    impl Drop for Sleeper {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    struct Sandbox(Child);

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = sandbox::end(&mut self.0);
        }
    }

    fn host_sleeper() -> Result<(Sleeper, Identity)> {
        let child = Command::new("/bin/sleep")
            .arg("600")
            .stdin(Stdio::null())
            .spawn()?;
        let pid = child.id();
        let sleeper = Sleeper(child);
        let sleep = fs::canonicalize("/bin/sleep")?;
        let identity = until("the host sleeper's image", || {
            Ok(Identity::read(pid)
                .ok()
                .filter(|identity| identity.executable == sleep))
        })?;
        Ok((sleeper, identity))
    }

    fn sandboxed_sleeper(folder: &Path) -> Result<(Sandbox, Sandboxed, Identity)> {
        let verifier = std::env::current_exe()?;
        let command = sandbox::Sandbox {
            verifier: &verifier,
            candidate: None,
            core: None,
            second: None,
            assets: None,
            second_assets: None,
            voice: Some(folder),
            codex: None,
            claude: None,
            evidence: None,
            command: false,
        }
        .command(&["/bin/sleep", "600"])?;
        let child = sandbox::process(&command).spawn()?;
        let outer = child.id();
        let running = Sandbox(child);
        let sleep = fs::canonicalize("/bin/sleep")?;
        let (init, sleeper) = until("the sandboxed sleeper", || {
            let init = fs::read_to_string(format!("/proc/{outer}/task/{outer}/children"))?
                .split_whitespace()
                .next()
                .and_then(|pid| pid.parse::<u32>().ok());
            let Some(init) = init else {
                return Ok(None);
            };
            let mut found = Vec::new();
            descendants(init, &mut found);
            Ok(found
                .into_iter()
                .find(|identity| identity.executable == sleep)
                .map(|sleeper| (init, sleeper)))
        })?;
        Ok((running, Sandboxed::under(init, folder)?, sleeper))
    }

    fn refused_by(error: &anyhow::Error) -> Option<Check> {
        error.downcast_ref::<Refused>().map(|refused| refused.check)
    }

    #[test]
    fn a_host_process_is_never_admitted_and_the_refusal_names_the_check() -> Result<()> {
        let scratch = Scratch::new("engine-host")?;
        let (_sandbox, sandboxed, _) = sandboxed_sleeper(scratch.path())?;
        let (_sleeper, host) = host_sleeper()?;
        let refusal = sandboxed
            .admit(host.pid)
            .expect_err("a host sleeper was admitted");
        assert_eq!(refused_by(&refusal), Some(Check::Sandbox), "{refusal:#}");
        for check in [Check::Sandbox, Check::Namespace, Check::Environment] {
            let refused = sandboxed
                .check(check, &host)
                .expect_err("a host sleeper passed a sandbox check");
            assert_eq!(refused.check, check, "{refused}");
        }
        let frozen = sandboxed
            .freeze(host.pid)
            .expect_err("a host sleeper was frozen");
        assert_eq!(refused_by(&frozen), Some(Check::Sandbox), "{frozen:#}");
        assert!(
            !stopped(host.pid)?,
            "a refused freeze stopped the host sleeper"
        );
        Ok(())
    }

    fn stopped(pid: u32) -> Result<bool> {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
        let state = stat.rsplit_once(')').map(|(_, rest)| rest.trim_start());
        Ok(state.is_some_and(|rest| rest.starts_with('T')))
    }

    #[test]
    fn a_sandboxed_process_passes_the_namespace_and_environment_checks() -> Result<()> {
        let scratch = Scratch::new("engine-sandbox")?;
        let (_sandbox, sandboxed, sleeper) = sandboxed_sleeper(scratch.path())?;
        let inner = innermost_pid(sleeper.pid).context("no namespace pid")?;
        assert_ne!(inner, sleeper.pid);
        assert_eq!(sandboxed.find(inner)?, sleeper);
        for check in [
            Check::Sandbox,
            Check::Namespace,
            Check::Environment,
            Check::Identity,
        ] {
            sandboxed.check(check, &sleeper)?;
        }
        Ok(())
    }

    #[test]
    fn a_frozen_process_resumes_when_its_guard_drops_unless_its_pid_was_reused() -> Result<()> {
        let (_sleeper, host) = host_sleeper()?;
        let pid = process_id(&host).context("no pid")?;
        kill_process(pid, Signal::STOP)?;
        until("the sleeper to stop", || {
            Ok(stopped(host.pid)?.then_some(()))
        })?;
        drop(Frozen {
            identity: Identity {
                start: "0".into(),
                ..host.clone()
            },
        });
        assert!(
            stopped(host.pid)?,
            "a guard with another identity resumed it"
        );
        drop(Frozen {
            identity: host.clone(),
        });
        until("the sleeper to resume", || {
            Ok((!stopped(host.pid)?).then_some(()))
        })?;
        Ok(())
    }

    #[test]
    fn a_reused_pid_is_refused_by_the_identity_check() -> Result<()> {
        let (_sleeper, host) = host_sleeper()?;
        let reused = Identity {
            start: "0".into(),
            ..host
        };
        let sandboxed = Sandboxed::under(SANDBOX_INIT, Path::new("/"))?;
        let refused = sandboxed
            .check(Check::Identity, &reused)
            .expect_err("a changed start time passed");
        assert_eq!(refused.check, Check::Identity, "{refused}");
        Ok(())
    }
}

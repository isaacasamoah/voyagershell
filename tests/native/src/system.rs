use crate::core_relay::{self, Arm, CoreDelay, Fault};
use crate::sandbox;
use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub fn stamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

pub fn save(path: impl AsRef<Path>, value: &impl Serialize) -> Result<()> {
    let path = path.as_ref();
    let temporary = path.with_extension("pending");
    let mut file = File::create(&temporary)?;
    serde_json::to_writer_pretty(&mut file, value)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    fs::rename(temporary, path)?;
    Ok(())
}

pub fn digest(path: &Path) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(fs::read(path)?)))
}

#[derive(Debug)]
pub struct TimedOut(pub String);

impl std::fmt::Display for TimedOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Timed out observing {}", self.0)
    }
}

impl std::error::Error for TimedOut {}

pub const PATIENCE: Duration = Duration::from_secs(12);

pub fn until<T>(name: &str, observe: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    until_within(PATIENCE, name, observe)
}

pub fn until_within<T>(
    within: Duration,
    name: &str,
    observe: impl FnMut() -> Result<Option<T>>,
) -> Result<T> {
    poll(within, Duration::from_millis(80), true, observe)?
        .ok_or_else(|| TimedOut(name.into()).into())
}

pub fn until_cleanup<T>(name: &str, observe: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    poll(PATIENCE, Duration::from_millis(80), false, observe)?
        .ok_or_else(|| TimedOut(name.into()).into())
}

pub const QUIET: Duration = Duration::from_millis(150);

struct Held<T>(Option<(T, Instant)>);

impl<T: PartialEq> Held<T> {
    fn see(&mut self, value: Option<T>, now: Instant) -> bool {
        let since = match (self.0.take(), &value) {
            (Some((previous, since)), Some(value)) if previous == *value => since,
            _ => now,
        };
        self.0 = value.map(|value| (value, since));
        self.0.is_some() && now.duration_since(since) >= QUIET
    }
}

pub fn settle<T: PartialEq>(
    within: Duration,
    every: Duration,
    mut read: impl FnMut() -> Result<Option<T>>,
    wanted: impl Fn(&T) -> bool,
) -> Result<Option<T>> {
    let mut held = Held(None);
    let mut still = false;
    poll(within, every, true, || {
        still = held.see(read()?, Instant::now());
        let settled = still && held.0.as_ref().is_some_and(|(value, _)| wanted(value));
        Ok(settled.then_some(()))
    })?;
    Ok(held.0.filter(|_| still).map(|(value, _)| value))
}

static CANCELLED: OnceLock<Arc<AtomicBool>> = OnceLock::new();

pub fn listen_for_cancel() -> Result<()> {
    let flag = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
        signal_hook::flag::register(signal, flag.clone())?;
    }
    CANCELLED
        .set(flag)
        .map_err(|_| anyhow::anyhow!("Cancellation already prepared"))?;
    Ok(())
}

pub fn interrupted() -> bool {
    CANCELLED
        .get()
        .is_some_and(|flag| flag.load(Ordering::Relaxed))
}

pub fn poll<T>(
    within: Duration,
    every: Duration,
    cancellable: bool,
    mut observe: impl FnMut() -> Result<Option<T>>,
) -> Result<Option<T>> {
    let deadline = Instant::now() + within;
    loop {
        ensure!(!cancellable || !interrupted(), "Verification cancelled");
        if let Some(value) = observe()? {
            return Ok(Some(value));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        sleep(every);
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Identity {
    pub pid: u32,
    pub start: String,
    pub executable: PathBuf,
}

impl Identity {
    pub fn read(pid: u32) -> Result<Self> {
        let proc = PathBuf::from(format!("/proc/{pid}"));
        ensure!(
            fs::metadata(&proc)?.uid() == rustix::process::getuid().as_raw(),
            "Foreign process {pid}"
        );
        let stat = fs::read_to_string(proc.join("stat"))?;
        let (_, fields) = stat.rsplit_once(')').context("Malformed process stat")?;
        Ok(Self {
            pid,
            start: fields
                .split_whitespace()
                .nth(19)
                .context("Missing process start")?
                .into(),
            executable: fs::read_link(proc.join("exe"))?,
        })
    }

    pub fn verify(&self) -> Result<()> {
        ensure!(
            Self::read(self.pid)? == *self,
            "Process identity changed: {}",
            self.pid
        );
        Ok(())
    }
}

pub enum Process {
    Spawned(Child),
    Adopted {
        pid: rustix::process::Pid,
        status: Option<ExitStatus>,
    },
}

impl Process {
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        match self {
            Self::Spawned(child) => child.try_wait(),
            Self::Adopted { pid, status } => {
                if status.is_none() {
                    *status =
                        rustix::process::waitpid(Some(*pid), rustix::process::WaitOptions::NOHANG)?
                            .map(|(_, waited)| ExitStatus::from_raw(waited.as_raw()));
                }
                Ok(*status)
            }
        }
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        match self {
            Self::Spawned(child) => child.wait(),
            Self::Adopted { pid, status } => {
                if let Some(status) = status {
                    return Ok(*status);
                }
                let waited =
                    rustix::process::waitpid(Some(*pid), rustix::process::WaitOptions::empty())?
                        .map(|(_, waited)| ExitStatus::from_raw(waited.as_raw()))
                        .ok_or_else(|| io::Error::other("waitpid gave no status"))?;
                *status = Some(waited);
                Ok(waited)
            }
        }
    }

    pub fn kill(&mut self) -> io::Result<()> {
        match self {
            Self::Spawned(child) => child.kill(),
            Self::Adopted { pid, status: None } => Ok(rustix::process::kill_process(
                *pid,
                rustix::process::Signal::KILL,
            )?),
            Self::Adopted { .. } => Ok(()),
        }
    }
}

pub struct Owned {
    pub child: Process,
    pub identity: Identity,
}

pub fn parent(pid: u32) -> Result<u32> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let (_, fields) = stat.rsplit_once(')').context("Malformed process stat")?;
    Ok(fields
        .split_whitespace()
        .nth(1)
        .context("Missing parent process")?
        .parse()?)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Stopped {
    Exited { signals: u32 },
    Killed { signals: u32, stuck: String },
}

const RESIGNAL: Duration = Duration::from_secs(1);

impl Owned {
    pub fn stop(&mut self) -> Result<Stopped> {
        self.stop_within(PATIENCE)
    }

    pub fn stop_within(&mut self, patience: Duration) -> Result<Stopped> {
        let mut signals = 0;
        if self.child.try_wait()?.is_none() {
            self.identity.verify()?;
            let pid = rustix::process::Pid::from_raw(i32::try_from(self.identity.pid)?)
                .context("Invalid owned PID")?;
            let mut signalled: Option<Instant> = None;
            let exited = poll(patience, Duration::from_millis(80), false, || {
                if self.child.try_wait()?.is_some() {
                    return Ok(Some(()));
                }
                if signalled.is_none_or(|at| at.elapsed() >= RESIGNAL) {
                    rustix::process::kill_process(pid, rustix::process::Signal::TERM)?;
                    signalled = Some(Instant::now());
                    signals += 1;
                }
                Ok(None)
            })?;
            if exited.is_none() {
                self.identity.verify()?;
                let stuck = stuck(self.identity.pid);
                self.child.kill()?;
                self.child.wait()?;
                return Ok(Stopped::Killed { signals, stuck });
            }
        }
        self.child.wait()?;
        Ok(Stopped::Exited { signals })
    }
}

fn stuck(pid: u32) -> String {
    let read = |file: &str| {
        fs::read_to_string(format!("/proc/{pid}/{file}"))
            .unwrap_or_else(|error| format!("unreadable: {error}"))
    };
    let stat = read("stat");
    let state = stat
        .rsplit_once(')')
        .and_then(|(_, fields)| fields.split_whitespace().next())
        .unwrap_or("unknown");
    let syscall = read("syscall");
    format!(
        "state {state}, waiting in {}, system call {}",
        read("wchan").trim(),
        syscall.split_whitespace().next().unwrap_or("unknown")
    )
}

impl Owned {
    pub fn adopt(pid: u32) -> Result<Self> {
        let identity = Identity::read(pid)?;
        ensure!(
            parent(pid)? == std::process::id(),
            "Process {pid} was not handed to the verifier when its starter exited"
        );
        let pid = rustix::process::Pid::from_raw(i32::try_from(pid)?).context("Invalid PID")?;
        Ok(Self {
            child: Process::Adopted { pid, status: None },
            identity,
        })
    }

    pub fn abandon(&mut self) -> Result<()> {
        if self.child.try_wait()?.is_none() {
            self.identity.verify()?;
            self.child.kill()?;
        }
        self.child.wait()?;
        Ok(())
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

pub struct System {
    pub evidence: PathBuf,
    pub session: String,
    pub env: BTreeMap<String, String>,
    core_delay: CoreDelay,
    acknowledged: AtomicUsize,
    dispatch_mark: AtomicUsize,
    watched: Mutex<BTreeMap<String, Value>>,
}

impl System {
    pub fn new(evidence: PathBuf, session: String) -> Result<Self> {
        ensure!(
            Path::new(sandbox::RUNTIME).is_dir(),
            "The driver runs only inside the verification sandbox"
        );
        let mut system = Self::with_env(
            evidence,
            session,
            sandbox::ENVIRONMENT
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
        );
        let socket = sandbox::text(&system.socket())?;
        ensure!(
            socket.len() + 20 <= 107,
            "Private Core socket namespace is too long"
        );
        for (key, value) in [
            (
                "DBUS_SESSION_BUS_ADDRESS",
                std::env::var("DBUS_SESSION_BUS_ADDRESS")
                    .context("Missing private D-Bus session")?,
            ),
            ("HC_SESSION", system.session.clone()),
            ("HC_SOCKET", socket),
        ] {
            system.env.insert(key.into(), value);
        }
        Ok(system)
    }

    pub(crate) fn with_env(
        evidence: PathBuf,
        session: String,
        env: BTreeMap<String, String>,
    ) -> Self {
        Self {
            evidence,
            session,
            env,
            core_delay: CoreDelay::default(),
            acknowledged: AtomicUsize::new(0),
            dispatch_mark: AtomicUsize::new(0),
            watched: Mutex::new(BTreeMap::new()),
        }
    }

    pub fn held(&self, method: &str) -> Option<Duration> {
        self.core_delay.hold(method)
    }

    pub fn delay_core(&mut self, delay: &CoreDelay) {
        delay.install(self);
        self.core_delay = delay.clone();
    }

    pub fn arm_core(&self, method: &str, fault: Fault) -> Result<Arm> {
        ensure!(
            self.core_delay.armed(),
            "This journey did not declare an armed Core relay"
        );
        let arms = self.evidence.join(core_relay::ARMS);
        let id = std::fs::read_to_string(&arms)
            .map(|text| text.lines().count() as u64)
            .unwrap_or(0)
            + 1;
        let arm = Arm {
            id,
            method: method.into(),
            fault,
        };
        let text = serde_json::to_string(&arm)?;
        let mut file = OpenOptions::new().create(true).append(true).open(&arms)?;
        writeln!(file, "{text}")?;
        file.sync_data()?;
        let staged = self.evidence.join(format!("{}.staged", core_relay::ARM));
        std::fs::write(&staged, &text)?;
        std::fs::rename(&staged, self.evidence.join(core_relay::ARM))?;
        self.record(json!({"event":"Core-armed","arm":arm}))?;
        Ok(arm)
    }

    pub fn arm_spent(&self, arm: &Arm) -> Result<Option<Value>> {
        let ledger =
            std::fs::read_to_string(self.evidence.join(core_relay::LEDGER)).unwrap_or_default();
        Ok(ledger
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .find(|line| line["arm"].as_u64() == Some(arm.id)))
    }

    pub fn vet_core_delay(&self) -> Result<()> {
        if self.core_delay.is_empty() {
            return Ok(());
        }
        let hello = self.rpc("hello", json!({}))?;
        self.core_delay.vet(&hello["methods"])
    }

    pub fn mark_dispatch(&self) {
        self.dispatch_mark
            .store(self.acknowledged.load(Ordering::SeqCst), Ordering::SeqCst);
    }

    pub fn acted(&self) -> usize {
        self.acknowledged.load(Ordering::SeqCst)
    }

    pub fn acknowledged_since_dispatch(&self) -> bool {
        self.acknowledged.load(Ordering::SeqCst) > self.dispatch_mark.load(Ordering::SeqCst)
    }

    pub fn record(&self, value: Value) -> Result<()> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.evidence.join("actions.jsonl"))?;
        serde_json::to_writer(&mut file, &value)?;
        file.write_all(b"\n")?;
        file.sync_data()?;
        Ok(())
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        command.env_clear().envs(&self.env);
        command
    }

    pub fn act<T>(&self, intent: Value, perform: impl FnOnce() -> Result<T>) -> Result<T> {
        let id = stamp();
        self.record(json!({"id":id,"event":"intent","action":intent}))?;
        let outcome = perform();
        self.record(json!({"id":id,"event":"acknowledgement","error":outcome.as_ref().err().map(|error| format!("{error:#}"))}))?;
        if outcome.is_ok() {
            self.acknowledged.fetch_add(1, Ordering::SeqCst);
        }
        outcome
    }

    pub fn act_by<T>(
        &self,
        intent: Value,
        due: Instant,
        perform: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let id = stamp();
        self.record(json!({"id":id,"event":"intent","action":intent}))?;
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            sleep(wait);
        }
        let outcome = perform();
        self.record(json!({"id":id,"event":"acknowledgement","error":outcome.as_ref().err().map(|error| format!("{error:#}"))}))?;
        if outcome.is_ok() {
            self.acknowledged.fetch_add(1, Ordering::SeqCst);
        }
        outcome
    }

    pub fn execute(
        &self,
        program: &str,
        arguments: &[&str],
        input: Option<&str>,
    ) -> Result<String> {
        self.execute_timed(program, arguments, input)
            .map(|(output, _)| output)
    }

    pub fn execute_timed(
        &self,
        program: &str,
        arguments: &[&str],
        input: Option<&str>,
    ) -> Result<(String, crate::stall::Span)> {
        self.act(
            json!({"program":program,"arguments":arguments,"input":input}),
            || {
                let began = Instant::now();
                let mut child = self
                    .command("timeout")
                    .args(["--kill-after=2s", "8s", program])
                    .args(arguments)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()?;
                if let Some(input) = input {
                    child
                        .stdin
                        .take()
                        .context("Missing command input")?
                        .write_all(input.as_bytes())?;
                } else {
                    drop(child.stdin.take());
                }
                let output = child.wait_with_output()?;
                let span = crate::stall::Span::new(began, began.elapsed());
                ensure!(
                    !matches!(output.status.code(), Some(124 | 137)),
                    "The host tool {program} {} did not finish within 8 s",
                    arguments.join(" ")
                );
                ensure!(
                    output.status.success(),
                    "{program} failed with {}: {}",
                    output.status,
                    String::from_utf8_lossy(&output.stderr).trim()
                );
                Ok((String::from_utf8_lossy(&output.stdout).trim().into(), span))
            },
        )
    }

    pub fn spawn(
        &self,
        program: &Path,
        arguments: &[&str],
        extra_env: &[(&str, &str)],
        log: &str,
    ) -> Result<Owned> {
        let output = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.evidence.join(log))?;
        let mut child = self
            .command(program.to_str().context("Non-UTF8 program path")?)
            .args(arguments)
            .envs(extra_env.iter().copied())
            .stdout(output.try_clone()?)
            .stderr(output)
            .spawn()?;
        let own = std::env::current_exe()?;
        let executed = until_cleanup("spawned program image", || {
            let identity = Identity::read(child.id())?;
            Ok((identity.executable != own).then_some(identity))
        });
        let identity = match executed {
            Ok(identity) => identity,
            Err(error) => {
                child.kill()?;
                child.wait()?;
                return Err(error);
            }
        };
        let owned = Owned {
            child: Process::Spawned(child),
            identity,
        };
        self.record(json!({"event":"spawn","identity":owned.identity,"arguments":arguments}))?;
        Ok(owned)
    }

    pub fn socket(&self) -> PathBuf {
        Path::new(sandbox::RUNTIME)
            .join("herdr-core")
            .join(format!("{}.sock", self.session))
    }

    pub fn rpc(&self, method: &str, params: Value) -> Result<Value> {
        let request = self.request(method, params)?;
        self.record(json!({"event":"Core-intent","request":request}))?;
        let reply = self.exchange(&request)?;
        self.record(json!({"event":"Core-observation","reply":reply}))?;
        answer(&request, reply)
    }

    pub fn watch(&self, method: &str, params: Value) -> Result<Value> {
        let subject = format!("{method} {params}");
        let request = self.request(method, params)?;
        let reply = self.exchange(&request)?;
        let seen = json!([reply["result"], reply["error"]]);
        let changed = self
            .watched
            .lock()
            .expect("the watch record is never held across a panic")
            .insert(subject, seen.clone())
            != Some(seen);
        if changed {
            self.record(json!({"event":"Core-observation","request":request,"reply":reply}))?;
        }
        answer(&request, reply)
    }

    fn request(&self, method: &str, params: Value) -> Result<Value> {
        ensure!(
            fs::metadata(self.socket())?.file_type().is_socket(),
            "Dedicated Core is absent"
        );
        ensure!(
            matches!(
                method,
                "server.status"
                    | "hello"
                    | "doc.get"
                    | "doc.set"
                    | "terminal.get"
                    | "terminal.list"
                    | "terminal.read"
                    | "terminal.kill"
                    | "server.stop"
            ),
            "Unsupported verification Core operation"
        );
        Ok(json!({"jsonrpc":"2.0","id":stamp() as u64,"method":method,"params":params}))
    }

    fn exchange(&self, request: &Value) -> Result<Value> {
        exchange_over(&self.socket(), request, CORE_PATIENCE)
    }
}

const CORE_PATIENCE: Duration = Duration::from_secs(5);

fn exchange_over(socket: &Path, request: &Value, patience: Duration) -> Result<Value> {
    let method = request["method"].as_str().unwrap_or_default();
    let stalled = |error: io::Error, verb: &str| match error.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => anyhow!(
            "Core did not {verb} {method} within {} ms on the verifier's own connection ({error})",
            patience.as_millis()
        ),
        _ => anyhow::Error::from(error),
    };
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(patience))?;
    stream.set_write_timeout(Some(patience))?;
    writeln!(stream, "{request}").map_err(|error| stalled(error, "accept"))?;
    let mut bytes = Vec::new();
    BufReader::new(stream)
        .take(8 * 1024 * 1024)
        .read_until(b'\n', &mut bytes)
        .map_err(|error| stalled(error, "answer"))?;
    ensure!(bytes.ends_with(b"\n"), "Incomplete or oversized Core reply");
    Ok(serde_json::from_slice(&bytes)?)
}

fn answer(request: &Value, reply: Value) -> Result<Value> {
    ensure!(
        reply["id"] == request["id"] && reply["jsonrpc"] == "2.0",
        "Core reply identity disagrees"
    );
    reply.get("result").cloned().with_context(|| {
        format!(
            "Core refused {}: {reply}",
            request["method"].as_str().unwrap_or_default()
        )
    })
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Pinned {
    pub path: PathBuf,
    pub sha256: String,
}

impl Pinned {
    pub fn check(path: &Path, expected: &str) -> Result<Self> {
        ensure!(
            expected.len() == 64 && expected.bytes().all(|b| b.is_ascii_hexdigit()),
            "Expected SHA256 must contain 64 hexadecimal digits"
        );
        let pinned = Self {
            path: fs::canonicalize(path)?,
            sha256: expected.to_ascii_lowercase(),
        };
        ensure!(executable(&pinned.path), "Artifact is not executable");
        pinned.verify()?;
        Ok(pinned)
    }

    pub fn verify(&self) -> Result<()> {
        ensure!(
            digest(&self.path)? == self.sha256,
            "SHA256 disagrees with the expected artifact: {}",
            self.path.display()
        );
        Ok(())
    }
}

pub const SOURCE_MARKER: &str = "voyager-source:";

pub fn source_commit(binary: &Path) -> Result<Option<String>> {
    Ok(source_stamp(&fs::read(binary)?))
}

pub fn source_stamp(bytes: &[u8]) -> Option<String> {
    let marker = SOURCE_MARKER.as_bytes();
    let mut rest = bytes;
    while let Some(at) = rest
        .windows(marker.len())
        .position(|window| window == marker)
    {
        rest = &rest[at + marker.len()..];
        let end = rest.iter().position(|byte| *byte == 0)?;
        let Ok(stamp) = std::str::from_utf8(&rest[..end]) else {
            continue;
        };
        let commit = stamp.strip_suffix("-dirty").unwrap_or(stamp);
        let hex = commit.len() == 40
            && commit
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        if stamp == "unknown" || hex {
            return Some(stamp.to_owned());
        }
    }
    None
}

fn executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|found| found.is_file() && found.permissions().mode() & 0o111 != 0)
}

pub fn core_binary() -> Result<PathBuf> {
    core_from(
        std::env::var_os("VOYAGER_VERIFY_HC"),
        std::env::var_os("PATH"),
    )
}

fn core_from(named: Option<OsString>, path: Option<OsString>) -> Result<PathBuf> {
    match named.filter(|value| !value.is_empty()).map(PathBuf::from) {
        Some(named) => {
            ensure!(
                executable(&named),
                "VOYAGER_VERIFY_HC is not an executable file: {}",
                named.display()
            );
            Ok(named)
        }
        None => std::env::split_paths(&path.context("Missing PATH")?)
            .map(|folder| folder.join("hc"))
            .find(|path| executable(path))
            .context("Required tool is missing: hc"),
    }
}

pub const LIMITS: [&str; 1] =
    ["No physical touchpad, IME, real compositor latency or actual Codex proof"];

const ASSET_FILES: [&str; 4] = [
    "idle.png",
    "stretch-frames/frame-1-uncrossing.png",
    "stretch-frames/frame-2-stretched.png",
    "stretch-frames/frame-3-peak-stretch.png",
];

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

pub fn check_assets(candidate: &Path, assets: &Path) -> Result<()> {
    let binary = fs::read(candidate)?;
    let built_for = assets
        .parent()
        .and_then(Path::to_str)
        .context("Assets folder has no parent")?;
    ensure!(
        assets.file_name().is_some_and(|name| name == "assets")
            && contains(&binary, built_for.as_bytes()),
        "Candidate was not built to read assets from {}",
        assets.display()
    );
    for file in ASSET_FILES {
        let name = file.rsplit('/').next().unwrap_or(file);
        ensure!(
            !contains(&binary, name.as_bytes()) || assets.join(file).is_file(),
            "Candidate assets folder lacks {file}"
        );
    }
    Ok(())
}

const EMBEDDED: &str = "assets: embedded";

#[derive(Clone, Debug, PartialEq)]
pub enum Assets {
    Folder(PathBuf),
    Embedded {
        version: String,
        sha256: String,
        ignored_folder: Option<PathBuf>,
    },
}

impl Assets {
    pub fn folder(&self) -> Option<&Path> {
        match self {
            Assets::Folder(folder) => Some(folder),
            Assets::Embedded { .. } => None,
        }
    }

    pub fn evidence(&self) -> Value {
        match self {
            Assets::Folder(folder) => json!(folder),
            Assets::Embedded {
                version,
                sha256,
                ignored_folder,
            } => {
                let mut evidence = json!({"embedded": sha256, "version": version});
                if let Some(folder) = ignored_folder {
                    evidence["ignored_folder"] = json!(folder);
                }
                evidence
            }
        }
    }
}

fn embedded(version: &str) -> bool {
    version.lines().any(|line| line.trim_end() == EMBEDDED)
}

pub fn reported_version(candidate: &Path) -> Result<Option<String>> {
    let output = Command::new(candidate)
        .arg("--version")
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("Running {} --version", candidate.display()))?;
    Ok(output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned()))
}

pub fn candidate_assets(candidate: &Path, folder: Option<&Path>) -> Result<Assets> {
    match reported_version(candidate)?.filter(|version| embedded(version)) {
        Some(version) => Ok(Assets::Embedded {
            version,
            sha256: digest(candidate)?,
            ignored_folder: folder.map(Path::to_path_buf),
        }),
        None => {
            let folder = folder.context(
                "Candidate does not report 'assets: embedded' in --version; pass --assets",
            )?;
            check_assets(candidate, folder)?;
            Ok(Assets::Folder(folder.to_path_buf()))
        }
    }
}

pub fn doctor(candidate: &Pinned, core: &Pinned) -> Result<Value> {
    let mut tools = BTreeMap::new();
    for name in [
        "bwrap",
        "timeout",
        "dbus-run-session",
        "Xvfb",
        "xrdb",
        "bash",
        "parec",
        "paplay",
    ] {
        let path = Path::new("/usr/bin").join(name);
        ensure!(executable(&path), "Required tool is missing: {name}");
        tools.insert(name, fs::canonicalize(path)?);
    }
    Ok(
        json!({"schema":2,"surface":"owned Linux X11 in a private namespace","binary":candidate.path,"sha256":candidate.sha256,"hc":core.path,"hcSha256":core.sha256,"tools":tools,"limits":LIMITS}),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Load {
    pub one: f64,
    pub five: f64,
    pub fifteen: f64,
}

pub fn parse_load(text: &str) -> Option<Load> {
    let mut fields = text.split_whitespace().map(str::parse::<f64>);
    Some(Load {
        one: fields.next()?.ok()?,
        five: fields.next()?.ok()?,
        fifteen: fields.next()?.ok()?,
    })
}

pub fn host_load() -> Option<Load> {
    parse_load(&fs::read_to_string("/proc/loadavg").ok()?)
}

pub fn host_cpus() -> Option<usize> {
    std::thread::available_parallelism().ok().map(usize::from)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::alone::{alone, executable};
    use crate::scratch::Scratch;
    use std::cell::Cell;
    use std::collections::BTreeSet;

    #[test]
    fn the_host_load_reads_the_three_averages_and_refuses_a_short_line() {
        assert_eq!(
            parse_load("19.02 11.61 8.39 3/2210 3541169\n"),
            Some(Load {
                one: 19.02,
                five: 11.61,
                fifteen: 8.39
            })
        );
        assert_eq!(parse_load("0.41 0.35"), None);
        assert_eq!(parse_load("busy 0.35 0.28"), None);
    }

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    fn built(stamp: &str) -> Vec<u8> {
        [
            b"\x7fELF\0text".as_slice(),
            SOURCE_MARKER.as_bytes(),
            stamp.as_bytes(),
            b"\0more",
        ]
        .concat()
    }

    #[test]
    fn a_binary_names_the_commit_it_was_built_from() {
        assert_eq!(source_stamp(&built(COMMIT)).as_deref(), Some(COMMIT));
        let dirty = format!("{COMMIT}-dirty");
        assert_eq!(source_stamp(&built(&dirty)), Some(dirty));
        assert_eq!(source_stamp(&built("unknown")).as_deref(), Some("unknown"));
    }

    #[test]
    fn a_binary_without_a_well_formed_stamp_names_no_commit() {
        assert_eq!(source_stamp(b"\x7fELF\0voyager-shell\0"), None);
        assert_eq!(source_stamp(&built("0123abc")), None);
        assert_eq!(source_stamp(&built(&COMMIT.to_uppercase())), None);
        assert_eq!(source_stamp(&built(&format!("{COMMIT};"))), None);
        let unterminated = [SOURCE_MARKER.as_bytes(), COMMIT.as_bytes()].concat();
        assert_eq!(source_stamp(&unterminated), None);
    }

    #[test]
    fn a_stray_marker_before_the_stamp_is_skipped() {
        let bytes = [built("help text"), built(COMMIT)].concat();
        assert_eq!(source_stamp(&bytes).as_deref(), Some(COMMIT));
    }

    #[test]
    fn core_comes_from_the_named_file_else_the_first_hc_on_path() -> Result<()> {
        alone(|| {
            let folder = Scratch::new("core-choice")?;
            let make = |dir: &str, runnable: bool| -> Result<PathBuf> {
                let dir = folder.path().join(dir);
                fs::create_dir_all(&dir)?;
                let file = dir.join("hc");
                if runnable {
                    executable(&file, b"#!/bin/sh\n")?;
                } else {
                    fs::write(&file, b"#!/bin/sh\n")?;
                }
                Ok(file)
            };
            let stand_in = make("crew-path", true)?;
            let real = make("real", true)?;
            let path = std::env::join_paths([stand_in.parent().unwrap(), real.parent().unwrap()])?;
            assert_eq!(core_from(None, Some(path.clone()))?, stand_in);
            assert_eq!(
                core_from(Some(OsString::new()), Some(path.clone()))?,
                stand_in
            );
            assert_eq!(
                core_from(Some(real.clone().into()), Some(path.clone()))?,
                real
            );
            assert_eq!(core_from(Some(real.clone().into()), None)?, real);
            let plain = make("plain", false)?;
            assert!(core_from(Some(plain.into()), Some(path.clone())).is_err());
            assert!(core_from(Some(folder.path().join("none").into()), Some(path)).is_err());
            assert!(core_from(None, Some(OsString::new())).is_err());
            assert!(core_from(None, None).is_err());
            Ok(())
        })
    }

    #[test]
    fn a_core_that_stops_answering_is_named_in_the_error() {
        let folder = Scratch::new("core-timeout").expect("a scratch folder");
        let socket = folder.path().join("core.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).expect("a listener");
        let silent = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("a connection");
            std::thread::sleep(Duration::from_millis(600));
            drop(stream);
        });
        let error = exchange_over(
            &socket,
            &json!({"jsonrpc":"2.0","id":1,"method":"doc.get","params":{}}),
            Duration::from_millis(100),
        )
        .expect_err("a silent Core");
        let text = format!("{error:#}");
        assert!(
            text.starts_with("Core did not answer doc.get within 100 ms"),
            "{text}"
        );
        silent.join().expect("the listener thread");
    }

    #[test]
    fn a_core_that_stops_reading_is_named_in_the_error() {
        let folder = Scratch::new("core-timeout").expect("a scratch folder");
        let socket = folder.path().join("core.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).expect("a listener");
        let deaf = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("a connection");
            std::thread::sleep(Duration::from_millis(800));
            drop(stream);
        });
        let error = exchange_over(
            &socket,
            &json!({"jsonrpc":"2.0","id":1,"method":"doc.set","params":{"text":"x".repeat(16 * 1024 * 1024)}}),
            Duration::from_millis(100),
        )
        .expect_err("a Core that does not read");
        let text = format!("{error:#}");
        assert!(
            text.starts_with("Core did not accept doc.set within 100 ms"),
            "{text}"
        );
        deaf.join().expect("the listener thread");
    }

    #[test]
    fn a_value_holds_only_through_unbroken_glances_of_the_quiet_window() {
        let start = Instant::now();
        let at = |milliseconds: u64| start + Duration::from_millis(milliseconds);
        let mut held = Held(None);
        assert!(!held.see(Some(1), at(0)));
        assert!(!held.see(Some(1), at(80)));
        assert!(held.see(Some(1), at(160)));
        assert!(!held.see(Some(2), at(240)), "a changed value");
        assert!(!held.see(None, at(320)), "a glance without the value");
        assert!(
            !held.see(Some(2), at(400)),
            "a value kept its age across a glance without it"
        );
        assert!(held.see(Some(2), at(550)));
        assert!(
            !held.see(None, at(630)) && held.0.is_none(),
            "a value outlived the glance that lost it"
        );
    }

    fn settled(read: impl Fn(u32) -> Option<u32>, wanted: u32) -> Result<(Option<u32>, Duration)> {
        let (start, glances) = (Instant::now(), Cell::new(0));
        let value = settle(
            Duration::from_millis(400),
            Duration::from_millis(10),
            || {
                glances.set(glances.get() + 1);
                Ok(read(glances.get()))
            },
            |value| *value == wanted,
        )?;
        Ok((value, start.elapsed()))
    }

    #[test]
    fn settle_returns_a_value_only_after_it_held() -> Result<()> {
        let deadline = Duration::from_millis(400);
        let (value, took) = settled(|_| Some(7), 7)?;
        ensure!(
            value == Some(7) && took >= QUIET,
            "A wanted value was not returned once it held: {value:?} after {took:?}"
        );
        let (value, took) = settled(|_| Some(3), 7)?;
        ensure!(
            value == Some(3) && took >= deadline,
            "A value that held was not returned at the deadline: {value:?} after {took:?}"
        );
        let (value, took) = settled(Some, 7)?;
        ensure!(
            value.is_none() && took >= deadline,
            "A value that never stopped changing was returned: {value:?}"
        );
        let (value, took) = settled(|glance| (glance == 1).then_some(7), 7)?;
        ensure!(
            value.is_none() && took >= deadline,
            "A value that was gone at the deadline was returned: {value:?}"
        );
        Ok(())
    }

    pub(crate) fn deaf(scratch: &Scratch, trap: &str) -> Result<Owned> {
        let evidence = scratch.path().to_owned();
        let ready = evidence.join("ready");
        let script = format!("trap '{trap}' TERM; : > \"$0\"; while :; do sleep 0.02; done");
        let system = System::with_env(evidence, "voyager-verify-test".into(), BTreeMap::new());
        let child = system.spawn(
            Path::new("/usr/bin/bash"),
            &["-c", &script, ready.to_str().context("Non-UTF8 path")?],
            &[],
            "child.log",
        )?;
        until("the child's signal trap", || {
            Ok(ready.exists().then_some(()))
        })?;
        Ok(child)
    }

    #[test]
    fn a_child_that_lost_the_first_signal_exits_on_the_next_one() -> Result<()> {
        let scratch = Scratch::new("resignal")?;
        let mut child = deaf(&scratch, "trap - TERM")?;
        let start = Instant::now();
        let stopped = child.stop_within(Duration::from_secs(4))?;
        ensure!(
            stopped == Stopped::Exited { signals: 2 } && start.elapsed() >= RESIGNAL,
            "A child that needed a second SIGTERM ended as {stopped:?} after {:?}",
            start.elapsed()
        );
        Ok(())
    }

    #[test]
    fn a_child_that_ignores_every_signal_is_killed_at_the_deadline() -> Result<()> {
        let scratch = Scratch::new("ignore")?;
        let mut child = deaf(&scratch, "")?;
        let stopped = child.stop_within(Duration::from_millis(400))?;
        ensure!(
            matches!(&stopped, Stopped::Killed { signals: 1, stuck } if stuck.starts_with("state ")),
            "A child that ignores SIGTERM ended as {stopped:?}"
        );
        ensure!(
            child.child.try_wait()?.is_some(),
            "A killed child was left running"
        );
        Ok(())
    }

    #[test]
    fn assets_must_match_what_the_candidate_was_built_for() -> Result<()> {
        let scratch = Scratch::new("assets")?;
        let root = scratch.path();
        let (right, wrong) = (root.join("desktop/assets"), root.join("other/assets"));
        for folder in [&right, &wrong] {
            fs::create_dir_all(folder.join("stretch-frames"))?;
        }
        let candidate = root.join("candidate");
        fs::write(
            &candidate,
            format!(
                "{}\0idle.png\0frame-1-uncrossing.png",
                root.join("desktop").display()
            ),
        )?;
        ensure!(
            check_assets(&candidate, &wrong).is_err(),
            "Wrong folder accepted"
        );
        ensure!(
            check_assets(&candidate, &right).is_err(),
            "Missing files accepted"
        );
        for file in ["idle.png", "stretch-frames/frame-1-uncrossing.png"] {
            fs::write(right.join(file), b"")?;
        }
        check_assets(&candidate, &right)
    }

    #[test]
    fn only_the_exact_embedded_field_counts_as_carried_images() {
        assert!(embedded(
            "voyager-shell 0.1.0\ncore: 0.1.18\nassets: embedded\n"
        ));
        for refused in [
            "voyager-shell 0.1.0\ncore: 0.1.18\n",
            "voyager-shell 0.1.0\nasset: embedded\n",
            "voyager-shell 0.1.0\nassets: folder\n",
            "voyager-shell 0.1.0\nassets: embedded-later\n",
            "voyager-shell 0.1.0 assets: embedded\n",
        ] {
            assert!(!embedded(refused), "{refused:?}");
        }
    }

    #[test]
    fn a_candidate_without_an_assets_folder_must_report_embedded_images() -> Result<()> {
        alone(|| {
            let scratch = Scratch::new("embedded")?;
            let root = scratch.path();
            let script = |name: &str, body: &str| -> Result<PathBuf> {
                let path = root.join(name);
                executable(
                    &path,
                    format!("#!/bin/sh\n{body}\n# {}\n", root.join("desktop").display()),
                )?;
                Ok(path)
            };
            let older = script("older", "echo \"Unknown argument: $1\" >&2; exit 1")?;
            let refusal = candidate_assets(&older, None)
                .err()
                .context("A candidate with no --version ran without --assets")?;
            ensure!(
                format!("{refusal:#}").contains("pass --assets"),
                "Refusal names the fix: {refusal:#}"
            );
            let other = script("other", "printf 'voyager-shell 0.1.0\\nassets: folder\\n'")?;
            ensure!(
                candidate_assets(&other, None).is_err(),
                "A candidate reporting another mode ran without --assets"
            );
            let folder = root.join("desktop/assets");
            fs::create_dir_all(folder.join("stretch-frames"))?;
            for file in ASSET_FILES {
                fs::write(folder.join(file), b"")?;
            }
            ensure!(
                candidate_assets(&older, Some(&folder))? == Assets::Folder(folder.clone()),
                "A given folder is checked and kept"
            );
            let carries = script(
                "carries",
                "printf 'voyager-shell 0.1.0\\ncore: 0.1.18\\nassets: embedded\\n'",
            )?;
            let report = "voyager-shell 0.1.0\ncore: 0.1.18\nassets: embedded\n";
            let assets = candidate_assets(&carries, None)?;
            ensure!(
                assets.evidence() == json!({"embedded": digest(&carries)?, "version": report}),
                "Evidence names the binary and its report: {:?}",
                assets.evidence()
            );
            ensure!(assets.folder().is_none(), "No folder is exposed");
            let given = candidate_assets(&carries, Some(&folder))?;
            ensure!(
                given.folder().is_none()
                    && given.evidence()
                        == json!({
                            "embedded": digest(&carries)?,
                            "version": report,
                            "ignored_folder": folder
                        }),
                "A folder given to an embedded build is recorded as ignored: {:?}",
                given.evidence()
            );
            let bound = sandbox::Sandbox {
                verifier: &carries,
                candidate: Some(&carries),
                core: None,
                second: None,
                assets: given.folder(),
                second_assets: None,
                voice: None,
                codex: None,
                claude: None,
                evidence: None,
                command: false,
            }
            .command(&["true"])?;
            ensure!(
                !bound.iter().any(|arg| Path::new(arg).starts_with(&folder)),
                "The ignored folder is not bound into the run: {bound:?}"
            );
            Ok(())
        })
    }

    #[test]
    fn pinned_artifact_refuses_another_hash() -> Result<()> {
        let tool = fs::canonicalize("/bin/sleep")?;
        let hash = digest(&tool)?;
        Pinned::check(&tool, &hash)?;
        let other = hash.replace(|digit: char| digit != '0', "0");
        ensure!(
            Pinned::check(&tool, &other).is_err(),
            "A different artifact was accepted"
        );
        Ok(())
    }

    fn children() -> Result<BTreeSet<u32>> {
        let mut result = BTreeSet::new();
        for task in fs::read_dir("/proc/self/task")? {
            let path = task?.path().join("children");
            if let Ok(text) = fs::read_to_string(path) {
                for pid in text.split_whitespace() {
                    result.insert(pid.parse()?);
                }
            }
        }
        Ok(result)
    }

    #[test]
    fn failed_spawn_record_does_not_leave_a_child() -> Result<()> {
        let scratch = Scratch::new("log-failure")?;
        let system = System::with_env(
            scratch.path().to_owned(),
            "voyager-verify-test".into(),
            BTreeMap::new(),
        );
        fs::create_dir(system.evidence.join("actions.jsonl"))?;
        let before = children()?;
        let result = system.spawn(Path::new("/bin/sleep"), &["30"], &[], "spawn.log");
        let after = children()?;
        let sleep = fs::canonicalize("/bin/sleep")?;
        let leaked: Vec<_> = after
            .difference(&before)
            .copied()
            .filter(|pid| Identity::read(*pid).is_ok_and(|child| child.executable == sleep))
            .collect();
        for &pid in &leaked {
            let pid =
                rustix::process::Pid::from_raw(i32::try_from(pid)?).context("Invalid test PID")?;
            rustix::process::kill_process(pid, rustix::process::Signal::TERM)?;
            rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::empty())?;
        }
        ensure!(result.is_err(), "Recording failure was not reported");
        ensure!(leaked.is_empty(), "Failed logging leaked child: {leaked:?}");
        ensure!(
            system.evidence.join("spawn.log").exists(),
            "Failure evidence disappeared"
        );
        Ok(())
    }
}

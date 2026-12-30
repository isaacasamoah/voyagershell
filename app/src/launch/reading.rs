use super::program::{Invocation, Resolved};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid},
};
use std::{
    fs::File,
    io::{self, Read as _},
    os::{
        fd::OwnedFd,
        unix::process::{CommandExt as _, ExitStatusExt as _},
    },
    process::{Child, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};
use voyager_contract::program::Life;

const MOST_PRINTED: usize = 512 << 20;
const TICK: Duration = Duration::from_millis(10);
const HELD_OUTPUT_WAIT: Duration = Duration::from_millis(200);
const STOP_GRACE: Duration = Duration::from_secs(2);
const QUIT_GRACE: Duration = Duration::from_millis(100);
const CANCELLED: &str = "Cancelled";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Output {
    pub output: String,
    pub error: String,
    pub end: Life,
}

impl Output {
    fn silent(end: Life) -> Self {
        Self {
            output: String::new(),
            error: String::new(),
            end,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum State {
    Waiting,
    Running(Pid),
    Over,
}

#[derive(Clone, Debug, Default)]
pub struct Reads(Arc<Mutex<Groups>>);

#[derive(Debug, Default)]
struct Groups {
    unreaped: Vec<Pid>,
    quitting: bool,
}

#[derive(Debug)]
pub struct Reading {
    state: Arc<Mutex<State>>,
    answer: async_channel::Sender<Output>,
    answers: Option<async_channel::Receiver<Output>>,
}

impl Reads {
    pub fn begin(&self, run: Invocation) -> Reading {
        let (reading, job) = self.prepare(run, MOST_PRINTED);
        thread::spawn(job);
        reading
    }

    fn prepare(&self, run: Invocation, most: usize) -> (Reading, impl FnOnce() + Send + 'static) {
        let (answer, answers) = async_channel::bounded(1);
        let reading = Reading {
            state: Arc::new(Mutex::new(State::Waiting)),
            answer: answer.clone(),
            answers: Some(answers),
        };
        let (reads, state) = (self.clone(), reading.state.clone());
        let job = move || follow(run, &reads, &state, &answer, most);
        (reading, job)
    }

    pub fn end(&self) {
        let mut held = self.lock();
        held.quitting = true;
        let groups = &held.unreaped;
        for &group in groups {
            signal(group, Signal::TERM);
        }
        let asked = Instant::now();
        while asked.elapsed() < QUIT_GRACE && !groups.iter().copied().all(has_exited) {
            thread::sleep(TICK);
        }
        for &group in groups {
            signal(group, Signal::KILL);
        }
    }

    fn release(&self, group: Pid) {
        self.lock().unreaped.retain(|&held| held != group);
    }

    fn lock(&self) -> MutexGuard<'_, Groups> {
        self.0.lock().expect("the reads are never poisoned")
    }
}

impl Reading {
    pub fn take_answer(&mut self) -> Option<async_channel::Receiver<Output>> {
        self.answers.take()
    }

    pub fn is_over(&self) -> bool {
        matches!(*lock(&self.state), State::Over)
    }

    pub fn is_spent(&self) -> bool {
        self.answers.is_none() && self.is_over()
    }

    pub fn cancel(&self) {
        let mut state = lock(&self.state);
        match *state {
            State::Waiting => {
                let _ = self.answer.try_send(Output::silent(Life::Stopped {
                    why: CANCELLED.into(),
                }));
            }
            State::Running(group) => signal(group, Signal::TERM),
            State::Over => {}
        }
        *state = State::Over;
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().expect("a reading's state is never poisoned")
}

fn signal(group: Pid, signal: Signal) {
    let _ = kill_process_group(group, signal);
}

struct Stream {
    pipe: Option<File>,
    bytes: Vec<u8>,
}

impl Stream {
    fn new(pipe: Option<impl Into<OwnedFd>>) -> Self {
        Self {
            pipe: pipe.map(|pipe| File::from(pipe.into())),
            bytes: Vec::new(),
        }
    }

    fn read(&mut self) {
        let Some(pipe) = &mut self.pipe else { return };
        let mut chunk = [0; 1 << 16];
        match pipe.read(&mut chunk) {
            Ok(0) => self.pipe = None,
            Ok(read) => self.bytes.extend_from_slice(&chunk[..read]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => self.pipe = None,
        }
    }

    fn text(&mut self) -> String {
        String::from_utf8(std::mem::take(&mut self.bytes))
            .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
    }
}

fn read_ready(streams: &mut [Stream; 2], wait: Duration) {
    let mut watched: Vec<PollFd<'_>> = streams
        .iter()
        .filter_map(|stream| stream.pipe.as_ref())
        .map(|pipe| PollFd::new(pipe, PollFlags::IN))
        .collect();
    let wait = Timespec::try_from(wait).ok();
    if poll(&mut watched, wait.as_ref()).is_err() {
        return;
    }
    let ready: Vec<bool> = watched.iter().map(|fd| !fd.revents().is_empty()).collect();
    let open = streams.iter_mut().filter(|stream| stream.pipe.is_some());
    for (stream, ready) in open.zip(ready) {
        if ready {
            stream.read();
        }
    }
}

fn has_exited(program: Pid) -> bool {
    let without_reaping = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    !matches!(waitid(WaitId::Pid(program), without_reaping), Ok(None))
}

fn start(
    resolved: &Resolved,
    reads: &Reads,
    state: &Mutex<State>,
) -> io::Result<Option<(Child, Pid)>> {
    let mut state = lock(state);
    let mut groups = reads.lock();
    if matches!(*state, State::Over) || groups.quitting {
        return Ok(None);
    }
    let mut command = Command::new(&resolved.argv[0]);
    command
        .args(&resolved.argv[1..])
        .current_dir(&resolved.folder)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    if let Some(path) = &resolved.path {
        command.env("PATH", path);
    }
    let child = command.spawn()?;
    let group = Pid::from_child(&child);
    groups.unreaped.push(group);
    *state = State::Running(group);
    Ok(Some((child, group)))
}

enum Watched {
    Exited,
    Cancelled,
    PrintedTooMuch,
}

fn watch(streams: &mut [Stream; 2], program: Pid, state: &Mutex<State>, most: usize) -> Watched {
    let mut exited: Option<Instant> = None;
    loop {
        if matches!(*lock(state), State::Over) {
            return Watched::Cancelled;
        }
        read_ready(streams, TICK);
        if streams
            .iter()
            .map(|stream| stream.bytes.len())
            .sum::<usize>()
            > most
        {
            return Watched::PrintedTooMuch;
        }
        if exited.is_none() && has_exited(program) {
            exited = Some(Instant::now());
        }
        if let Some(at) = exited
            && (streams.iter().all(|stream| stream.pipe.is_none())
                || at.elapsed() >= HELD_OUTPUT_WAIT)
        {
            return Watched::Exited;
        }
    }
}

fn life(status: io::Result<ExitStatus>) -> Life {
    match status {
        Ok(status) => match status.code() {
            Some(code) => Life::Exited { code },
            None => Life::ended_by_signal(status.signal().unwrap_or_default()),
        },
        Err(error) => Life::Stopped {
            why: format!("How it ended is not known: {error}"),
        },
    }
}

fn follow(
    run: Invocation,
    reads: &Reads,
    state: &Mutex<State>,
    answer: &async_channel::Sender<Output>,
    most: usize,
) {
    let program = run.program.clone();
    let started = run.resolve().and_then(|resolved| {
        start(&resolved, reads, state).map_err(|error| format!("{program} did not start: {error}"))
    });
    let (mut child, group) = match started {
        Ok(Some(started)) => started,
        Ok(None) => return,
        Err(why) => {
            *lock(state) = State::Over;
            let _ = answer.try_send(Output::silent(Life::NotStarted { why }));
            return;
        }
    };
    let mut streams = [
        Stream::new(child.stdout.take()),
        Stream::new(child.stderr.take()),
    ];
    let watched = watch(&mut streams, group, state, most);
    let cancelled = matches!(
        std::mem::replace(&mut *lock(state), State::Over),
        State::Over
    );
    let why = match watched {
        Watched::Exited if !cancelled => {
            reads.release(group);
            let end = life(child.wait());
            let [output, error] = &mut streams;
            let _ = answer.try_send(Output {
                output: output.text(),
                error: error.text(),
                end,
            });
            return;
        }
        Watched::PrintedTooMuch if !cancelled => {
            signal(group, Signal::TERM);
            for stream in &mut streams {
                stream.bytes = Vec::new();
            }
            format!("It printed more than {} MiB", most >> 20)
        }
        _ => {
            read_ready(&mut streams, Duration::ZERO);
            CANCELLED.to_owned()
        }
    };
    let [output, error] = &mut streams;
    let _ = answer.try_send(Output {
        output: output.text(),
        error: error.text(),
        end: Life::Stopped { why },
    });
    stop(child, group, streams, reads);
}

fn stop(mut child: Child, group: Pid, mut streams: [Stream; 2], reads: &Reads) {
    let asked = Instant::now();
    while let Some(left) = STOP_GRACE.checked_sub(asked.elapsed()) {
        read_ready(&mut streams, left.min(TICK));
        for stream in &mut streams {
            stream.bytes.clear();
        }
    }
    signal(group, Signal::KILL);
    reads.release(group);
    let _ = child.wait();
}

#[cfg(all(test, target_os = "linux"))]
mod tests;

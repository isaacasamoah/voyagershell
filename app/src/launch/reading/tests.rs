use super::{Output, Reading, Reads, STOP_GRACE};
use crate::{
    alone::{alone, executable},
    launch::program::Invocation,
};
use std::{
    fs,
    os::unix::fs::symlink,
    path::PathBuf,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use voyager_contract::program::Life;

const PATIENCE: Duration = Duration::from_secs(10);

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("voyager-read-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }

    fn text(&self) -> String {
        self.0.to_str().unwrap().to_owned()
    }

    fn run(&self, program: &str, args: &[&str]) -> Invocation {
        Invocation {
            program: program.into(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            folder: self.text(),
        }
    }

    fn shell(&self, script: &str) -> Invocation {
        self.run("sh", &["-c", script])
    }

    fn program(&self, name: &str, script: &str) -> PathBuf {
        let path = self.0.join(name);
        executable(&path, format!("#!/bin/sh\n{script}\n"));
        path
    }

    fn pid(&self) -> String {
        until("a program writing its id", || {
            let written = fs::read_to_string(self.0.join("pid")).ok()?;
            written.ends_with('\n').then(|| written.trim().to_owned())
        })
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn until<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    let started = Instant::now();
    while started.elapsed() < PATIENCE {
        if let Some(found) = found() {
            return found;
        }
        thread::sleep(Duration::from_millis(5));
    }
    panic!("{what} never happened");
}

fn answered(answers: &async_channel::Receiver<Output>) -> Output {
    until("an answer", || answers.try_recv().ok())
}

fn asked(mut reading: Reading) -> (Reading, async_channel::Receiver<Output>) {
    let answers = reading.take_answer().unwrap();
    (reading, answers)
}

fn begin(run: Invocation) -> (Reading, async_channel::Receiver<Output>) {
    asked(Reads::default().begin(run))
}

fn read(run: Invocation) -> Output {
    let (_reading, answers) = begin(run);
    answered(&answers)
}

fn why_not_started(run: Invocation) -> String {
    let Output { output, error, end } = read(run);
    assert_eq!((output.as_str(), error.as_str()), ("", ""));
    match end {
        Life::NotStarted { why } => why,
        other => panic!("it started and ended as {other:?}"),
    }
}

fn alive(pid: &str) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        let state = stat.rsplit(')').next().unwrap().trim_start();
        !state.starts_with(['Z', 'X'])
    })
}

fn gone(pid: &str) {
    until("the program ending", || (!alive(pid)).then_some(()));
}

fn cancelled() -> Life {
    Life::Stopped {
        why: "Cancelled".into(),
    }
}

#[test]
fn arguments_arrive_unchanged() {
    let folder = Folder::new("arguments");
    let args = ["%s\\0", "a b", "\"q\"", "-x", "$HOME", "", "'s';|"];
    let read = read(folder.run("printf", &args));
    assert_eq!(read.output, "a b\0\"q\"\0-x\0$HOME\0\0's';|\0");
    assert_eq!(read.end, Life::Exited { code: 0 });
}

#[test]
fn a_relative_program_starts_at_the_folder_and_runs_in_it() {
    alone(|| {
        let folder = Folder::new("relative");
        folder.program("where", "pwd");
        assert_eq!(
            read(folder.run("./where", &[])).output,
            format!("{}\n", folder.text())
        );
    });
}

#[test]
fn a_missing_folder_and_a_missing_program_are_named_apart() {
    let folder = Folder::new("missing");
    let gone = format!("{}/gone", folder.text());
    let mut nowhere = folder.run("no-such-program", &[]);
    assert_eq!(
        why_not_started(nowhere.clone()),
        "No program named no-such-program is on your PATH"
    );
    nowhere.folder.clone_from(&gone);
    assert_eq!(
        why_not_started(nowhere),
        format!("The folder {gone} does not exist")
    );
    assert_eq!(
        why_not_started(folder.run("./absent", &[])),
        "./absent is not a program that can be run"
    );
}

#[test]
fn a_program_the_system_refuses_to_start_answers_why() {
    alone(|| {
        let folder = Folder::new("refused");
        executable(&folder.0.join("unrunnable"), "#!/no/such/interpreter\n");
        let why = why_not_started(folder.run("./unrunnable", &[]));
        assert!(why.starts_with("./unrunnable did not start: "), "{why}");
    });
}

#[test]
fn a_program_reached_through_a_link_keeps_its_name() {
    alone(|| {
        let folder = Folder::new("link");
        folder.program("behind", "basename \"$0\"");
        symlink(folder.0.join("behind"), folder.0.join("in-front")).unwrap();
        assert_eq!(read(folder.run("./in-front", &[])).output, "in-front\n");
    });
}

#[test]
fn a_nonzero_exit_keeps_both_outputs() {
    let folder = Folder::new("exit");
    let read = read(folder.shell("echo out; echo err >&2; exit 3"));
    assert_eq!(
        read,
        Output {
            output: "out\n".into(),
            error: "err\n".into(),
            end: Life::Exited { code: 3 },
        }
    );
}

#[test]
fn a_program_ended_by_a_signal_says_which() {
    let folder = Folder::new("signal");
    assert_eq!(
        read(folder.shell("kill -9 $$")).end,
        Life::Stopped {
            why: "It was ended by signal 9".into()
        }
    );
}

#[test]
fn text_that_is_not_utf8_is_replaced() {
    let folder = Folder::new("bytes");
    assert_eq!(
        read(folder.run("printf", &["a\\377b"])).output,
        "a\u{fffd}b"
    );
}

#[test]
fn a_cancel_before_the_start_never_starts_the_program() {
    let folder = Folder::new("before");
    let (reading, job) = Reads::default().prepare(folder.shell("echo ran > ran"), 1 << 20);
    let (reading, answers) = asked(reading);
    reading.cancel();
    assert_eq!(answered(&answers).end, cancelled());
    job();
    assert!(!folder.0.join("ran").exists());
}

#[test]
fn a_cancel_during_a_read_answers_at_once_with_what_was_printed() {
    let folder = Folder::new("during");
    let (reading, answers) = begin(folder.shell("echo printed; echo $$ > pid; exec sleep 100"));
    let pid = folder.pid();
    let asked = Instant::now();
    reading.cancel();
    let answer = answered(&answers);
    assert!(asked.elapsed() < Duration::from_secs(1));
    assert_eq!(
        (answer.output.as_str(), answer.end),
        ("printed\n", cancelled())
    );
    gone(&pid);
    assert!(asked.elapsed() < STOP_GRACE, "it was only killed");
}

#[test]
fn a_cancel_stops_a_grandchild() {
    let folder = Folder::new("grandchild");
    let (reading, _answers) = begin(folder.shell("sleep 100 & echo $! > pid; wait"));
    let grandchild = folder.pid();
    assert!(alive(&grandchild));
    let asked = Instant::now();
    reading.cancel();
    gone(&grandchild);
    assert!(asked.elapsed() < STOP_GRACE, "it was only killed");
}

#[test]
fn a_cancel_kills_a_grandchild_that_ignores_the_first_signal() {
    let folder = Folder::new("stubborn-grandchild");
    let (reading, _answers) =
        begin(folder.shell("(trap '' TERM; exec sleep 100 >/dev/null 2>&1) & echo $! > pid; wait"));
    let grandchild = folder.pid();
    thread::sleep(Duration::from_millis(50));
    reading.cancel();
    gone(&grandchild);
}

#[test]
fn a_program_that_ignores_the_first_signal_is_killed_two_seconds_later() {
    let folder = Folder::new("stubborn");
    let (reading, _answers) =
        begin(folder.shell("trap '' TERM; echo $$ > pid; while :; do sleep 0.05; done"));
    let pid = folder.pid();
    reading.cancel();
    thread::sleep(Duration::from_secs(1));
    assert!(alive(&pid), "it was given no time to end by itself");
    gone(&pid);
}

#[test]
fn a_cancel_after_the_end_changes_nothing() {
    let folder = Folder::new("after");
    let (reading, answers) = begin(folder.shell("echo whole"));
    let answer = answered(&answers);
    assert_eq!(
        (answer.output.as_str(), answer.end),
        ("whole\n", Life::Exited { code: 0 })
    );
    reading.cancel();
    assert!(reading.is_over());
    drop(reading);
    assert_eq!(
        until("the channel closing", || match answers.try_recv() {
            Err(async_channel::TryRecvError::Empty) => None,
            other => Some(other),
        }),
        Err(async_channel::TryRecvError::Closed)
    );
}

#[test]
fn dropping_a_reading_stops_its_program() {
    let folder = Folder::new("dropped");
    let (reading, _answers) = begin(folder.shell("echo $$ > pid; exec sleep 100"));
    let pid = folder.pid();
    drop(reading);
    gone(&pid);
}

#[test]
fn a_background_child_that_holds_the_pipe_does_not_hold_the_answer() {
    let folder = Folder::new("holding");
    let started = Instant::now();
    let answer = read(folder.shell("sleep 5 & echo done"));
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(
        (answer.output.as_str(), answer.end),
        ("done\n", Life::Exited { code: 0 })
    );
}

#[test]
fn a_program_that_prints_past_the_limit_is_stopped() {
    let folder = Folder::new("endless");
    let (reading, job) = Reads::default().prepare(
        folder.shell("echo $$ > pid; exec head -c 64M /dev/zero"),
        1 << 20,
    );
    let (_reading, answers) = asked(reading);
    let following = thread::spawn(job);
    let answer = answered(&answers);
    assert_eq!(
        answer.end,
        Life::Stopped {
            why: "It printed more than 1 MiB".into()
        }
    );
    assert_eq!((answer.output.len(), answer.error.len()), (0, 0));
    gone(&folder.pid());
    following.join().unwrap();
}

#[test]
fn a_quit_ends_a_read_that_ignores_the_first_signal_without_waiting_for_it() {
    let folder = Folder::new("quit-stubborn");
    let reads = Reads::default();
    let _reading =
        reads.begin(folder.shell("trap '' TERM; echo $$ > pid; while :; do sleep 0.05; done"));
    let pid = folder.pid();
    let asked = Instant::now();
    reads.end();
    gone(&pid);
    assert!(asked.elapsed() < STOP_GRACE / 2, "quitting waited");
}

#[test]
fn a_quit_gives_a_read_that_obeys_time_to_clean_up() {
    let folder = Folder::new("quit-tidy");
    let reads = Reads::default();
    let _reading = reads.begin(folder.shell(
        "trap 'sleep 0.03; echo > cleaned; exit' TERM; echo $$ > pid; while :; do sleep 0.05; done",
    ));
    folder.pid();
    reads.end();
    assert!(folder.0.join("cleaned").exists());
}

#[test]
fn a_quit_ends_a_grandchild_that_ignores_the_first_signal() {
    let folder = Folder::new("quit-grandchild");
    let reads = Reads::default();
    let _reading = reads.begin(
        folder.shell("(trap '' TERM; exec sleep 100 >/dev/null 2>&1) & echo $! > pid; wait"),
    );
    let grandchild = folder.pid();
    thread::sleep(Duration::from_millis(50));
    assert!(alive(&grandchild));
    reads.end();
    gone(&grandchild);
}

#[test]
fn a_quit_leaves_a_program_that_a_finished_read_left_in_the_background() {
    let folder = Folder::new("quit-background");
    let reads = Reads::default();
    let (_reading, answers) =
        asked(reads.begin(folder.shell("sleep 100 >/dev/null 2>&1 & echo $! > pid")));
    let left = folder.pid();
    assert_eq!(answered(&answers).end, Life::Exited { code: 0 });
    reads.end();
    thread::sleep(Duration::from_millis(100));
    let running = alive(&left);
    Command::new("kill").arg(&left).status().unwrap();
    assert!(running, "the quit ended it");
}

#[test]
fn a_quit_ends_the_read_that_a_cancel_is_still_stopping() {
    let folder = Folder::new("quit-cancelled");
    let reads = Reads::default();
    let (reading, answers) = asked(
        reads.begin(folder.shell("trap '' TERM; echo $$ > pid; while :; do sleep 0.05; done")),
    );
    let pid = folder.pid();
    drop(reading);
    answered(&answers);
    let asked = Instant::now();
    reads.end();
    gone(&pid);
    assert!(asked.elapsed() < STOP_GRACE / 2, "quitting waited");
}

#[test]
fn a_read_asked_for_while_the_app_quits_never_starts() {
    let folder = Folder::new("quit-late");
    let reads = Reads::default();
    let (_reading, job) = reads.prepare(folder.shell("echo ran > ran"), 1 << 20);
    reads.end();
    job();
    assert!(!folder.0.join("ran").exists());
}

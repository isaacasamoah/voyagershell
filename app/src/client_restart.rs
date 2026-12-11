use crate::core::Error;
use crate::core_shapes::Terminal;
use crate::families::terminal::Stopped;
use crate::replies::Replies;
use crate::voyager_agent::{Agent, Server};
use crate::voyager_start::{self, Standing};
use std::{
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};
use voyager_contract::{
    CoreTerminalId, Vessel,
    settings::{RESTART_REFUSED, RESTART_UNREAD, Restart as View, RestartPhase, restart_unstopped},
};

pub(crate) const PAUSE: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Turn {
    Over,
    Running,
}

pub type TurnRead = Arc<dyn Fn() -> Turn + Send + Sync>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Wait(u64);

#[derive(Default)]
struct State {
    view: View,
    waits: u64,
    said: Option<String>,
    moved: bool,
    admitted: u64,
    arrivals_needed: u64,
    ahead: u64,
    waived: Option<String>,
}

impl State {
    fn show(&mut self, view: View) {
        self.view = view;
        self.moved = true;
    }

    fn waits_on(&self, wait: Wait) -> bool {
        self.view.phase == Some(RestartPhase::Waiting) && self.waits == wait.0
    }

    fn closed(&self) -> bool {
        matches!(
            self.view.phase,
            Some(RestartPhase::Stopping | RestartPhase::Starting)
        )
    }
}

#[derive(Clone, Default)]
pub(crate) struct Restart {
    state: Arc<Mutex<State>>,
    replies: Replies,
}

impl Restart {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn view(&self) -> View {
        self.state().view.clone()
    }

    pub(crate) fn take_moved(&self) -> bool {
        std::mem::take(&mut self.state().moved)
    }

    pub(crate) fn closed(&self) -> bool {
        self.state().closed()
    }

    pub(crate) fn new(replies: Replies) -> Self {
        Self {
            state: Arc::default(),
            replies,
        }
    }

    fn owe(&self, state: &mut State) {
        state.admitted += 1;
        state.arrivals_needed = state.arrivals_needed.max(self.replies.arrivals()) + 1;
    }

    fn forget(&self, state: &mut State) {
        state.arrivals_needed = 0;
        state.ahead = 0;
        state.waived = self.replies.latest();
    }

    pub(crate) fn admit(&self) -> bool {
        let mut state = self.state();
        if state.closed() {
            return false;
        }
        if state.ahead > 0 {
            state.ahead -= 1;
            state.admitted += 1;
        } else {
            self.owe(&mut state);
        }
        true
    }

    pub(crate) fn admit_ahead(&self) -> bool {
        let mut state = self.state();
        if state.closed() {
            return false;
        }
        self.owe(&mut state);
        state.ahead += 1;
        true
    }

    pub(crate) fn release(&self) {
        let mut state = self.state();
        state.arrivals_needed = state.arrivals_needed.saturating_sub(1);
    }

    pub(crate) fn prompts_settled(&self) -> bool {
        let arrivals = self.replies.arrivals();
        let state = self.state();
        state.arrivals_needed <= arrivals
            && (self.replies.latest_ended() || state.waived == self.replies.latest())
    }

    pub(crate) fn press(&self) -> Option<Wait> {
        let mut state = self.state();
        if state.view.phase.is_some() {
            return None;
        }
        state.waits += 1;
        state.said = None;
        state.show(View::waiting());
        Some(Wait(state.waits))
    }

    pub(crate) fn cancel(&self) {
        let mut state = self.state();
        if state.view.phase == Some(RestartPhase::Waiting) {
            state.show(View::settled(None));
            self.forget(&mut state);
        }
    }

    fn turn_over(&self, wait: Wait, admitted: u64) -> Option<bool> {
        let mut state = self.state();
        if !state.waits_on(wait) {
            return Some(false);
        }
        if state.admitted != admitted {
            return None;
        }
        state.show(View::stopping());
        Some(true)
    }

    pub(crate) fn wait(&self, wait: Wait, turn: &TurnRead, pause: Duration) -> bool {
        while self.state().waits_on(wait) {
            let admitted = self.state().admitted;
            if turn() == Turn::Over
                && let Some(over) = self.turn_over(wait, admitted)
            {
                return over;
            }
            thread::sleep(pause);
        }
        false
    }

    pub(crate) fn halt(&self, line: String) {
        let mut state = self.state();
        if state.view.phase == Some(RestartPhase::Stopping) {
            state.show(View::settled(Some(line)));
            self.forget(&mut state);
        }
    }

    pub(crate) fn starting(&self, agent: &str) {
        let mut state = self.state();
        if state.view.phase == Some(RestartPhase::Stopping) {
            state.show(View::starting(agent));
        }
    }

    pub(crate) fn said(&self, line: &str) {
        let mut state = self.state();
        if state.view.phase == Some(RestartPhase::Starting) {
            state.said = Some(line.to_owned());
        }
    }

    pub(crate) fn started(&self, bound: bool) {
        let mut state = self.state();
        if state.view.phase == Some(RestartPhase::Starting) {
            let line = state.said.take().filter(|_| !bound);
            state.show(View::settled(line));
            self.forget(&mut state);
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Halt {
    Refused,
    Unread,
    Unstopped(String),
    Unstartable(String),
}

impl Halt {
    pub(crate) fn line(&self) -> String {
        match self {
            Self::Refused => RESTART_REFUSED.into(),
            Self::Unread => RESTART_UNREAD.into(),
            Self::Unstopped(program) => restart_unstopped(program),
            Self::Unstartable(reason) => format!("Restart refused: {reason} Nothing was stopped."),
        }
    }
}

pub(crate) trait Programs {
    fn screen(&mut self, terminal: &CoreTerminalId) -> Result<Terminal, Error>;
    fn server(&mut self, server: &Server) -> Result<Option<Terminal>, Error>;
    fn stop(&mut self, terminal: &CoreTerminalId, pid: u32) -> Result<Stopped, Error>;
}

struct Target {
    terminal: CoreTerminalId,
    pid: u32,
    program: String,
}

enum Seen {
    Gone,
    Ours(Target),
    Other,
    Unread,
}

fn program(terminal: &Terminal) -> String {
    let argv = || {
        let path = Path::new(terminal.argv.first()?);
        Some(path.file_name()?.to_string_lossy().into_owned())
    };
    terminal
        .foreground
        .as_ref()
        .map(|process| process.name.clone())
        .or_else(argv)
        .unwrap_or_default()
}

fn target(terminal: Terminal) -> Option<Target> {
    let pid = terminal.pid.filter(|pid| *pid != 0)?;
    Some(Target {
        program: program(&terminal),
        terminal: CoreTerminalId(terminal.address),
        pid,
    })
}

fn screen(agent: &dyn Agent, read: Result<Terminal, Error>, session: &str) -> Seen {
    let seen = read.as_ref().ok().cloned();
    match (voyager_start::standing(agent, read, session), seen) {
        (Standing::Running, Some(terminal)) => target(terminal).map_or(Seen::Unread, Seen::Ours),
        (Standing::Absent, Some(terminal)) if terminal.is_live() => Seen::Other,
        (Standing::Absent, _) => Seen::Gone,
        (Standing::Unread(_) | Standing::Running, _) => Seen::Unread,
    }
}

pub(crate) fn unless_unstartable(
    check: Result<(), voyager_start::Unstartable>,
    stop: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    check.map_err(|refused| Halt::Unstartable(refused.reason()).line())?;
    stop()
}

pub(crate) fn stop(
    programs: &mut impl Programs,
    agent: &dyn Agent,
    vessel: &Vessel,
) -> Result<(), Halt> {
    let mut targets = Vec::new();
    if let Some(backend) = &vessel.backend {
        let session = agent.session(vessel).unwrap_or_default();
        match screen(agent, programs.screen(backend), session) {
            Seen::Gone => {}
            Seen::Ours(target) => targets.push(target),
            Seen::Other => return Err(Halt::Refused),
            Seen::Unread => return Err(Halt::Unread),
        }
    }
    if let Some(server) = agent.server(vessel) {
        match programs.server(&server) {
            Ok(None) => {}
            Ok(Some(terminal)) => targets.push(target(terminal).ok_or(Halt::Unread)?),
            Err(_) => return Err(Halt::Unread),
        }
    }
    let mut stopped = false;
    for target in targets {
        match programs.stop(&target.terminal, target.pid) {
            Ok(Stopped::Ended) => stopped = true,
            Err(Error::Rejected { .. }) if !stopped => return Err(Halt::Refused),
            Ok(Stopped::StillLive) | Err(_) => return Err(Halt::Unstopped(target.program)),
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "client_restart_tests.rs"]
mod tests;

use super::super::Message;
use super::super::restart::{Halt, PAUSE, Programs, TurnRead, stop, unless_unstartable};
use super::{Owner, Start};
use crate::core::{Core, Error};
use crate::core_shapes::Terminal;
use crate::families::terminal::{Stopped, stop_verified};
use crate::layout_store::load;
use crate::voyager_agent::{self, Server};
use crate::voyager_start;
use std::{sync::Arc, thread};
use voyager_contract::{CoreTerminalId, Layout, VesselId};

struct Live<'owner> {
    core: &'owner mut Core,
    layout: &'owner Layout,
    vessel: &'owner VesselId,
}

impl Programs for Live<'_> {
    fn screen(&mut self, terminal: &CoreTerminalId) -> Result<Terminal, Error> {
        self.core.terminal_get(&terminal.0)
    }

    fn server(&mut self, server: &Server) -> Result<Option<Terminal>, Error> {
        Owner::serving(self.core, server)
    }

    fn stop(&mut self, terminal: &CoreTerminalId, pid: u32) -> Result<Stopped, Error> {
        stop_verified(self.core, self.vessel, terminal, self.layout, pid)
    }
}

fn unread<E>(_: E) -> String {
    Halt::Unread.line()
}

impl Owner {
    pub(super) fn restart_voyager(&mut self, turn: TurnRead) {
        if self.launches.is_none() || self.door.quitting() {
            return;
        }
        let restart = self.client.restart.clone();
        let Some(wait) = restart.press() else {
            return;
        };
        let wake = self.sender.clone();
        thread::spawn(move || {
            if restart.wait(wait, &turn, PAUSE) {
                let _ = wake.send_blocking(Message::RestartTurnOver);
            }
        });
    }

    pub(super) fn restart_turn_over(&mut self) {
        let launches = self.launches.clone();
        let setting = self.client.settings.agent();
        let cwd = self.cwd.clone();
        let wake = self.sender.clone();
        thread::spawn(move || {
            let check = voyager_start::startable(
                launches.as_deref(),
                setting.as_deref(),
                |agent, program| voyager_start::found_where_started(agent, program, &cwd),
            );
            let _ = wake.send_blocking(Message::RestartChecked { check });
        });
    }

    pub(super) fn restart_checked(&mut self, check: Result<(), voyager_start::Unstartable>) {
        match unless_unstartable(check, || self.stop_voyager()) {
            Ok(()) => self.start_voyager_again(),
            Err(line) => {
                self.say(line.clone());
                self.client.restart.halt(line);
            }
        }
    }

    fn stop_voyager(&mut self) -> Result<(), String> {
        if self.door.quitting() || !matches!(self.start, Start::Created | Start::Ready) {
            return Err(Halt::Unread.line());
        }
        if let Some(line) = self.client.replies.unbound() {
            return Err(line.to_owned());
        }
        let core = self.core.as_mut().map_err(unread)?;
        let (layout, revision, _) =
            load(core, &self.cwd, &self.layout, self.version).map_err(unread)?;
        self.layout = Arc::new(layout);
        self.version = revision;
        self.fresh = true;
        let Ok(vessel) = self.voyager_vessel() else {
            return Ok(());
        };
        let agent = voyager_agent::of(vessel.launch.as_ref());
        let mut programs = Live {
            core: self.core.as_mut().map_err(unread)?,
            layout: &self.layout,
            vessel: &vessel.id,
        };
        stop(&mut programs, agent, &vessel).map_err(|halt| halt.line())
    }

    fn start_voyager_again(&mut self) {
        let chosen = voyager_start::chosen(
            self.launches.as_deref(),
            self.client.settings.agent().as_deref(),
        )
        .map_or_else(|_| voyager_agent::agent(), |(agent, _)| agent);
        self.client
            .restart
            .starting(&voyager_agent::choice(chosen).name);
        self.client.unserve();
        let started = self.start_voyager();
        let serving = self
            .voyager_vessel()
            .is_ok_and(|vessel| voyager_agent::of(vessel.launch.as_ref()).served());
        if started.is_err() || !serving {
            self.restart_started();
        }
    }

    pub(super) fn restart_started(&self) {
        self.client
            .restart
            .started(self.sockets.binding().terminal().is_some());
    }
}

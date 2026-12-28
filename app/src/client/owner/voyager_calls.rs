use super::terminal_start::{CreatedTerminal, Owned, start_terminal};
use super::{Message, Owner, Start};
use crate::core::Error;
use crate::core_shapes::RunParams;
use crate::layout_store::{INVALID_WORKSPACE, rejected, save};
use crate::replies::Replies;
use crate::spoken::{Kind, TurnLedger};
use crate::vessel_socket::Sockets;
use crate::voyager;
use crate::voyager::agent::{Agent, Served, ServedEvent, ServedReplies, Server, Settings};
use crate::voyager::start::Standing;
use crate::workspace::Model;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use voyager_contract::{CoreTerminalId, TerminalRequest, Vessel, VesselId};

const SERVER_START: &str = "voyager_server";
const CONVERSATION_NOT_SAVED: &str = "Voyager didn't start, because its conversation couldn't be saved. Press Restart Voyager in Settings to try again.";
const LOST_CONNECTION: &str = "Voyager didn't start, because the app lost its connection to Herdr Core. Quit VoyagerShell and open it again.";
const DISCONNECTED: &str = "disconnected";

pub(super) fn served_error(message: String) -> Error {
    Error::Rejected {
        kind: SERVER_START.into(),
        message,
    }
}

pub(super) fn conversation_line(error: &Error) -> String {
    match error {
        Error::Rejected { kind, .. } if kind == DISCONNECTED => LOST_CONNECTION.into(),
        _ => CONVERSATION_NOT_SAVED.into(),
    }
}

pub(super) fn start_line(error: &Error, marked: bool) -> String {
    match error {
        Error::Rejected { kind, .. } if kind == SERVER_START => "Voyager didn't start, because its agent didn't start the conversation. Press Restart Voyager in Settings to try again.".into(),
        Error::Rejected { kind, message } if kind == INVALID_WORKSPACE => format!(
            "Voyager didn't start. {}. Press Restart Voyager in Settings to try again.",
            message.trim_end_matches('.')
        ),
        Error::Rejected { kind, .. } if kind == DISCONNECTED => LOST_CONNECTION.into(),
        Error::Rejected { .. } => "Voyager didn't start, because Herdr Core couldn't run it. Press Restart Voyager in Settings to try again.".into(),
        Error::Uncertain(_) if marked => "Voyager may have started, but the app couldn't confirm it, so it won't start it again.".into(),
        Error::Uncertain(_) => "Voyager may not have started, because Herdr Core didn't answer. Press Restart Voyager in Settings to try again.".into(),
    }
}

impl Owner {
    pub(super) fn bind_voyager(&self, terminal: &CoreTerminalId, server: Option<&CoreTerminalId>) {
        if let Err(error) = self
            .sockets
            .binding()
            .bind_with(terminal.clone(), server.cloned())
        {
            self.say(format!("Voyager's binding was not written: {error}"));
        }
    }

    pub(super) fn say(&self, message: String) {
        self.client.restart.said(&message);
        if let Ok(mut notice) = self.client.placement_notice.lock() {
            *notice = Some(message);
        }
    }

    pub(super) fn voyager(&mut self) {
        if self.voyager_started
            || self.launches.is_none()
            || !matches!(self.start, Start::Created | Start::Ready)
        {
            return;
        }
        self.voyager_started = true;
        let _ = self.start_voyager();
    }

    pub(super) fn start_voyager(&mut self) -> Result<(), Error> {
        self.sockets.binding().forget();
        if self.client.replies.unbound().is_some() {
            return Ok(());
        }
        let started = self.bring_up_voyager();
        if let Err(error) = &started {
            eprintln!("Voyager start failed: {error:?}");
            self.say(start_line(error, self.start_marked()));
        }
        started
    }

    fn start_marked(&self) -> bool {
        self.voyager_vessel()
            .is_ok_and(|vessel| vessel.start_pending.is_some())
    }

    pub(super) fn voyager_vessel(&self) -> Result<Vessel, Error> {
        self.layout
            .vessels
            .iter()
            .find(|item| crate::workspace::is_voyager(item))
            .cloned()
            .ok_or_else(|| rejected("Voyager's Vessel is missing".into()))
    }

    fn save_model(
        &mut self,
        change: impl FnOnce(&mut Model) -> Result<bool, String>,
    ) -> Result<(), Error> {
        let core = self.core.as_mut().map_err(|error| error.clone())?;
        let mut candidate = Model {
            layout: (*self.layout).clone(),
        };
        if change(&mut candidate).map_err(rejected)? {
            self.version = save(core, &candidate.layout, self.version)?;
            self.layout = Arc::new(candidate.layout);
        }
        Ok(())
    }

    fn running(&mut self, agent: &dyn Agent, vessel: &Vessel) -> Result<bool, Error> {
        let (Some(backend), Some(session)) = (&vessel.backend, agent.session(vessel)) else {
            return Ok(false);
        };
        let core = self.core.as_mut().map_err(|error| error.clone())?;
        let screen = match voyager::start::standing(agent, core.terminal_get(&backend.0), session) {
            Standing::Running => true,
            Standing::Absent => false,
            Standing::Unread(error) => return Err(error),
        };
        Ok(screen
            && match agent.server(vessel) {
                Some(server) => self.live_server(&server)?.is_some(),
                None => true,
            })
    }

    fn bring_up_voyager(&mut self) -> Result<(), Error> {
        if let Ok(vessel) = self.voyager_vessel() {
            if vessel.start_pending.is_some() {
                return self.start_voyager_screen(None);
            }
            let kept = voyager::agent::of(vessel.launch.as_ref());
            if self.running(kept, &vessel)? {
                return self.bring_up_agent(&vessel, kept, Settings::default());
            }
        }
        let chosen = voyager::start::chosen(
            self.launches.as_deref(),
            self.client.settings.agent().as_deref(),
        );
        let first = chosen
            .as_ref()
            .map_or(voyager::agent::agent(), |(agent, _)| *agent);
        let cwd = self.cwd.clone();
        self.save_model(|model| {
            model.ensure_voyager(&cwd, first.fresh(&voyager::start::new_session()))
        })?;
        let (chosen, settings) = chosen.map_err(rejected)?;
        let old = self.voyager_vessel()?;
        let old_agent = voyager::agent::of(old.launch.as_ref());
        if old_agent.name() != chosen.name() {
            let fresh = chosen.fresh(&voyager::start::new_session());
            let handoff = voyager::handoff::capture(&old, old_agent.config_folder().as_deref());
            self.save_model(|model| model.switch_voyager(fresh, handoff.clone()).map(|()| true))?;
            if let Some(note) = handoff
                .as_ref()
                .and_then(|handoff| voyager::handoff::status(handoff, chosen.title()))
            {
                self.say(note);
            }
        }
        let vessel = self.voyager_vessel()?;
        let agent = voyager::agent::of(vessel.launch.as_ref());
        self.bring_up_agent(&vessel, agent, settings)
    }

    fn bring_up_agent(
        &mut self,
        vessel: &Vessel,
        agent: &dyn Agent,
        settings: Settings,
    ) -> Result<(), Error> {
        match agent.server(vessel) {
            None => self.start_voyager_screen(None),
            Some(server) => self.bring_up_server(vessel, agent, &server, settings),
        }
    }

    fn live_server(&mut self, server: &Server) -> Result<Option<CoreTerminalId>, Error> {
        let core = self.core.as_mut().map_err(|error| error.clone())?;
        Ok(Self::serving(core, server)?.map(|terminal| CoreTerminalId(terminal.address)))
    }

    pub(super) fn serving(
        core: &mut crate::core::Core,
        server: &Server,
    ) -> Result<Option<crate::core_shapes::Terminal>, Error> {
        let listed = core
            .begin_labelled_list(HashMap::from([server.label.clone()]))?
            .wait()?;
        Ok(listed
            .terminals
            .into_iter()
            .find(|terminal| voyager::agent::serves(terminal, server)))
    }

    fn bring_up_server(
        &mut self,
        vessel: &Vessel,
        agent: &dyn Agent,
        server: &Server,
        settings: Settings,
    ) -> Result<(), Error> {
        let address = match self.live_server(server)? {
            Some(address) => address,
            None => self.start_server(server)?,
        };
        let socket = server.socket.clone();
        let thread = agent.session(vessel).map(str::to_owned);
        let opening = thread
            .is_none()
            .then(|| voyager::handoff::first_message(vessel.handoff.as_ref()));
        starting_voyager(&self.sockets, opening.as_deref());
        let cwd = vessel.cwd.clone();
        let wake = self.sender.clone();
        let settings_store = self.client.settings.clone();
        let prompts: voyager::agent::Instructions =
            std::sync::Arc::new(move || settings_store.instructions(true));
        std::thread::spawn(move || {
            let result = voyager::agent::wait_for_socket(&socket, voyager::agent::SOCKET_WAIT)
                .and_then(|()| match &thread {
                    Some(thread) => Served::resume(&socket, thread, prompts),
                    None => {
                        let opening = opening.unwrap_or_default();
                        let instructions = format!(
                            "{}\n\n{}",
                            voyager::agent::rules(),
                            voyager::agent::skills_text()
                        );
                        Served::start(&socket, &settings, &cwd, &instructions, prompts, &opening)
                    }
                });
            let _ = wake.send_blocking(Message::ServerReady {
                server: address,
                result,
            });
        });
        Ok(())
    }

    fn start_server(&mut self, server: &Server) -> Result<CoreTerminalId, Error> {
        voyager::agent::of(self.voyager_vessel()?.launch.as_ref())
            .ready_to_serve()
            .map_err(rejected)?;
        if server.socket.exists() {
            std::fs::remove_file(&server.socket)
                .map_err(|error| rejected(format!("A stale server socket stayed: {error}")))?;
        }
        let argv = server.argv.clone();
        let core = self.core.as_mut().map_err(|error| error.clone())?;
        let started = core.terminal_run_with(RunParams {
            argv,
            cwd: Some(self.cwd.clone()),
            name: Some(server.label.0.clone()),
            labels: HashMap::from([server.label.clone()]),
            env: crate::launch::path_with_command()
                .map(|path| HashMap::from([("PATH".into(), path)]))
                .unwrap_or_default(),
            no_parent: true,
            no_notify: true,
            ..Default::default()
        })?;
        Ok(CoreTerminalId(started.address))
    }

    pub(super) fn served_ready(&mut self, server: CoreTerminalId, result: Result<Served, String>) {
        let voyager = match result {
            Ok(voyager) => voyager,
            Err(error) => {
                eprintln!("Voyager start failed: {error}");
                self.say(start_line(&served_error(error), self.start_marked()));
                return;
            }
        };
        let thread = voyager.thread().to_owned();
        let recorded = self.voyager_vessel().ok().and_then(|vessel| {
            let agent = voyager::agent::of(vessel.launch.as_ref());
            if agent.session(&vessel) == Some(thread.as_str()) {
                return None;
            }
            vessel
                .launch
                .as_ref()
                .and_then(|launch| voyager::agent::with_thread(launch, &thread))
        });
        let handed = self
            .voyager_vessel()
            .is_ok_and(|vessel| vessel.handoff.is_some());
        if (recorded.is_some() || handed)
            && let Err(error) =
                self.save_model(|model| model.record_voyager_thread(recorded).map(|()| true))
        {
            eprintln!("Voyager's conversation id was not recorded: {error:?}");
            self.say(conversation_line(&error));
            return;
        }
        self.follow_served(&voyager);
        self.client.serve(voyager);
        if let Err(error) = self.start_voyager_screen(Some(server)) {
            eprintln!("Voyager start failed: {error:?}");
            self.say(start_line(&error, self.start_marked()));
        }
    }

    fn follow_served(&self, voyager: &Served) {
        let events = voyager.link().subscribe();
        let replies = self.sockets.replies();
        let turns = self.sockets.turns();
        let vessel = VesselId(crate::workspace::VOYAGER_VESSEL.into());
        std::thread::spawn(move || {
            let mut mapped = ServedReplies::default();
            for event in events {
                served_event(&event, &mut mapped, &replies, &turns, &vessel);
            }
        });
    }

    pub(super) fn dock_served(&mut self) {
        let Some(voyager) = self.client.served() else {
            return;
        };
        let Ok(focus) = crate::context::focus(&self.layout, self.version.structure) else {
            return;
        };
        let note = format!(
            "VoyagerShell focus: the user is docked on {}. This is the app's dock context now, so no tool call is needed to learn it.",
            focus.path.join(" > ")
        );
        voyager.dock(&note);
    }

    fn start_voyager_screen(&mut self, server: Option<CoreTerminalId>) -> Result<(), Error> {
        let core = self.core.as_mut().map_err(|error| error.clone())?;
        let vessel = self
            .layout
            .vessels
            .iter()
            .find(|item| crate::workspace::is_voyager(item))
            .cloned()
            .ok_or_else(|| rejected("Voyager's Vessel is missing".into()))?;
        if let Some(operation) = &vessel.start_pending {
            return Err(Error::Uncertain(format!(
                "Voyager start {operation} is unconfirmed; inspect Core terminals with voyager-operation={operation}. No start was repeated"
            )));
        }
        let agent = voyager::agent::of(vessel.launch.as_ref());
        let session = agent
            .session(&vessel)
            .ok_or_else(|| rejected("Voyager's saved launch lost its session".into()))?
            .to_owned();
        let request_id = format!("voyager-{}", self.client.request_id());
        let created = match &vessel.backend {
            None => CreatedTerminal {
                id: vessel.id.clone(),
                launch: vessel.launch.clone().unwrap_or_default(),
                backend: None,
                shell_intent: None,
            },
            Some(backend) => {
                match voyager::start::standing(agent, core.terminal_get(&backend.0), &session) {
                    Standing::Running => {
                        let backend = backend.clone();
                        self.bind_voyager(&backend, server.as_ref());
                        self.live_bindings.push(backend);
                        return Ok(());
                    }
                    Standing::Unread(error) => return Err(error),
                    Standing::Absent => {}
                }
                let mut pending = Model {
                    layout: (*self.layout).clone(),
                };
                pending
                    .start_new_shell(&vessel.id, backend, &request_id)
                    .map_err(rejected)?;
                self.version = save(core, &pending.layout, self.version)?;
                self.layout = Arc::new(pending.layout);
                CreatedTerminal {
                    id: vessel.id.clone(),
                    launch: vessel.launch.clone().unwrap_or_default(),
                    backend: Some(backend.clone()),
                    shell_intent: Some(request_id.clone()),
                }
            }
        };
        self.created_vessels.push(created);
        let request = TerminalRequest {
            request_id,
            vessel_id: vessel.id.clone(),
            expected_version: self.version.structure,
        };
        let opening = vessel
            .handoff
            .as_ref()
            .map(|handoff| voyager::handoff::opening(handoff).prompt);
        if server.is_none() {
            starting_voyager(&self.sockets, opening.as_deref());
        }
        let (terminal, _) = start_terminal(
            &mut Owned {
                core,
                layout: &mut self.layout,
                version: &mut self.version,
                fresh: &mut self.fresh,
                unconfirmed: &mut self.unconfirmed,
                created_vessels: &mut self.created_vessels,
                launches: self.launches.as_deref(),
                settings: &self.client.settings,
            },
            &request,
        )?;
        let started = CoreTerminalId(terminal.address);
        if let Ok(core) = self.core.as_mut() {
            let _ = core.terminal_get(&started.0);
        }
        self.bind_voyager(&started, server.as_ref());
        self.live_bindings.push(started);
        Ok(())
    }
}

fn starting_voyager(sockets: &Sockets, opening: Option<&str>) {
    let turns = sockets.turns();
    let mut ledger = turns.lock().unwrap_or_else(PoisonError::into_inner);
    let vessel = VesselId(crate::workspace::VOYAGER_VESSEL.into());
    ledger.started(&vessel);
    if let Some(opening) = opening {
        ledger.sent(&vessel, opening);
    }
}

pub(crate) fn served_event(
    event: &ServedEvent,
    mapped: &mut ServedReplies,
    replies: &Replies,
    turns: &Mutex<TurnLedger>,
    vessel: &VesselId,
) {
    if let ServedEvent::UserMessage { turn, text, .. } = event {
        replies.prompt_arrived(turn);
        let kind = turns
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .arrived(vessel, turn, text);
        match kind {
            Kind::Spoken => replies.spoken_arrived(turn),
            Kind::Chat => replies.chat_joined(turn),
            Kind::Typed | Kind::App => {}
        }
    }
    for reply in mapped.of(event) {
        replies.accept_with(reply, |turn| {
            turns
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .observe(vessel, turn)
        });
    }
}

#[cfg(test)]
mod tests;

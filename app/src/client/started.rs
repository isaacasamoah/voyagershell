use super::{Client, Message, terminal_start::run_params, turns::CoreCall};
use crate::activity::Labelled;
use crate::core::{Core, Error, OPERATION, Pending};
use crate::core_shapes::Terminal;
use crate::core_state::TerminalState;
use crate::launch::program::{Invocation, Resolved};
use crate::panels;
use serde::de::DeserializeOwned;
use std::{collections::HashMap, thread};
use voyager_contract::{
    Layout, VesselId, place,
    program::{Life, Started},
};

const VESSEL: &str = "voyager-vessel";
const FORGOTTEN: &str = "voyager-forgotten";

fn started(terminal: &Terminal) -> Option<Started> {
    let (program, args) = terminal.argv.split_first()?;
    Some(Started {
        id: terminal.labels.get(OPERATION)?.clone(),
        program: program.clone(),
        args: args.to_vec(),
        folder: terminal.cwd.clone(),
        life: life(terminal),
    })
}

fn life(terminal: &Terminal) -> Life {
    let unknown = |why: String| Life::Unknown { why };
    if terminal.start_unconfirmed() {
        return unknown("Core has not confirmed that it started".into());
    }
    match terminal.lifecycle() {
        TerminalState::Live => Life::Running,
        TerminalState::Unknown(state) => unknown(format!("Core reports it as {state}")),
        TerminalState::Finished => ended(terminal),
    }
}

fn ended(terminal: &Terminal) -> Life {
    if let Some(code) = terminal.exit_code {
        return Life::Exited { code };
    }
    if let Some(signal) = terminal.signal.filter(|_| terminal.has_exited()) {
        return Life::ended_by_signal(signal);
    }
    let why = match terminal.reason.as_deref() {
        Some("killed") => "It was killed".into(),
        reason => format!("Core ended it: {}", reason.unwrap_or("no reason given")),
    };
    Life::Stopped { why }
}

fn words(error: Error) -> String {
    match error {
        Error::Rejected { message, .. } | Error::Uncertain(message) => message,
    }
}

fn labelled<const N: usize>(labels: [(&str, &str); N]) -> HashMap<String, String> {
    labels
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

impl Client {
    async fn ask_core<R: DeserializeOwned + Send + 'static>(
        &self,
        begin: impl FnOnce(&mut Core) -> Result<Pending<R>, Error> + Send + 'static,
    ) -> Result<R, Error> {
        let _turn = self.turns.take().await;
        let (reply, receive) = async_channel::bounded(1);
        let call: CoreCall = Box::new(move |core| match core.and_then(begin) {
            Ok(pending) => {
                thread::spawn(move || {
                    let _ = reply.try_send(pending.wait());
                });
            }
            Err(error) => {
                let _ = reply.try_send(Err(error));
            }
        });
        let lost = || Error::Uncertain("The workspace owner did not answer".into());
        self.sender
            .send(Message::Core(call))
            .await
            .map_err(|_| lost())?;
        receive.recv().await.map_err(|_| lost())?
    }

    async fn listed(&self, labels: HashMap<String, String>) -> Result<Vec<Terminal>, String> {
        self.ask_core(move |core| core.begin_labelled_list(labels))
            .await
            .map(|listed| listed.terminals)
            .map_err(words)
    }

    async fn program(&self, vessel: &VesselId, id: &str) -> Result<Option<Terminal>, String> {
        let labels = labelled([(VESSEL, &vessel.0), (OPERATION, id)]);
        Ok(self.listed(labels).await?.into_iter().next())
    }

    pub async fn start_program(&self, vessel: &VesselId, run: Invocation) -> Started {
        let mut asked = Started {
            id: format!("voyager-program-{}", self.request_id()),
            program: run.program.clone(),
            args: run.args.clone(),
            folder: run.folder.clone(),
            life: Life::Running,
        };
        let not_started = |why, asked| Started {
            life: Life::NotStarted { why },
            ..asked
        };
        let found = match run.resolve() {
            Ok(found) => found,
            Err(why) => return not_started(why, asked),
        };
        asked.program.clone_from(&found.argv[0]);
        asked.folder.clone_from(&found.folder);
        let labels = labelled([(VESSEL, &vessel.0), (OPERATION, &asked.id)]);
        let params = run_params(found, labels);
        let (terminal, why) = match self
            .ask_core(move |core| core.begin_terminal_run(params))
            .await
        {
            Ok(terminal) => (Some(terminal), "Core did not describe it".into()),
            Err(Error::Rejected { message, .. }) => return not_started(message, asked),
            Err(Error::Uncertain(why)) => {
                let listed = self.program(vessel, &asked.id).await;
                (listed.ok().flatten(), why)
            }
        };
        terminal.as_ref().and_then(started).unwrap_or(Started {
            life: Life::Unknown { why },
            ..asked
        })
    }

    pub async fn started_programs(&self, vessel: &VesselId) -> Result<Vec<Started>, String> {
        let listed = self.listed(labelled([(VESSEL, &vessel.0)])).await?;
        Ok(listed
            .iter()
            .filter(|terminal| !(terminal.has_ended() && terminal.labels.contains_key(FORGOTTEN)))
            .filter_map(started)
            .collect())
    }

    pub fn watch_ends(&self) -> async_channel::Receiver<()> {
        self.activity
            .lock()
            .map(|mut activity| activity.ends.watch())
            .unwrap_or_else(|_| async_channel::bounded(1).1)
    }

    pub async fn program_end(
        &self,
        vessel: &VesselId,
        id: &str,
        ends: async_channel::Receiver<()>,
    ) -> Life {
        let unknown = |why| Life::Unknown { why };
        loop {
            match self.program(vessel, id).await {
                Ok(Some(terminal)) => match life(&terminal) {
                    Life::Running => {}
                    end => return end,
                },
                Ok(None) => return unknown(format!("Core lists no program {id}")),
                Err(why) => return unknown(why),
            }
            if ends.recv().await.is_err() {
                return unknown("Nothing waits for it any more".into());
            }
        }
    }

    pub async fn program_text(&self, vessel: &VesselId, id: &str) -> Result<String, String> {
        let terminal = self
            .program(vessel, id)
            .await?
            .ok_or_else(|| format!("Core lists no program {id}"))?;
        self.ask_core(move |core| core.begin_terminal_read(&terminal.address, u32::MAX))
            .await
            .map(|read| read.text)
            .map_err(words)
    }

    pub async fn show_program(&self, vessel: &VesselId, id: &str) -> Result<Life, String> {
        let terminal = match self.program(vessel, id).await {
            Ok(Some(terminal)) => terminal,
            Ok(None) => {
                let why = format!("Core lists no program {id}");
                return Ok(Life::Unknown { why });
            }
            Err(why) => return Ok(Life::Unknown { why }),
        };
        let life = life(&terminal);
        if life == Life::Running {
            let place = self.beside(vessel, panels::beside).await?;
            self.place(&terminal, place).await?;
        }
        Ok(life)
    }

    pub async fn open_terminal(
        &self,
        vessel: &VesselId,
        folder: String,
        command: Vec<String>,
    ) -> Result<(), String> {
        let place = self.beside(vessel, panels::open_beside).await?;
        let run = match command.split_first() {
            Some((program, args)) => Invocation {
                program: program.clone(),
                args: args.to_vec(),
                folder,
            }
            .resolve()?,
            None => Resolved::shell(&folder)?,
        };
        let labels = labelled([(place::LABEL, &String::from(place.clone()))]);
        let params = run_params(run, labels);
        let terminal = self
            .ask_core(move |core| core.begin_terminal_run(params))
            .await
            .map_err(words)?;
        self.place(&terminal, place).await
    }

    async fn beside(
        &self,
        vessel: &VesselId,
        find: fn(&Layout, &VesselId) -> Result<place::Place, String>,
    ) -> Result<place::Place, String> {
        let (reply, receive) = async_channel::bounded(1);
        let vessel = vessel.clone();
        self.sender
            .send(Message::Beside {
                vessel,
                find,
                reply,
            })
            .await
            .map_err(|_| "Workspace layout is unavailable".to_owned())?;
        receive
            .recv()
            .await
            .map_err(|_| "Workspace layout read was not confirmed".to_owned())?
    }

    async fn place(&self, terminal: &Terminal, place: place::Place) -> Result<(), String> {
        let cwd = terminal.cwd.clone();
        let labelled = Labelled::by_person(&terminal.address, &terminal.argv, cwd, place);
        self.sender
            .send(Message::Adopt(Box::new(labelled)))
            .await
            .map_err(|_| "The workspace owner did not answer".to_owned())
    }

    pub async fn forget_program(&self, vessel: &VesselId, id: &str) -> Result<(), String> {
        let Some(terminal) = self.program(vessel, id).await? else {
            return Ok(());
        };
        let labels = labelled([(FORGOTTEN, "1")]);
        self.ask_core(move |core| core.begin_terminal_label(&terminal.address, labels))
            .await
            .map(drop)
            .map_err(words)
    }
}

#[cfg(test)]
mod tests;

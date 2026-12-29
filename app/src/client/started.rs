use super::{Client, Message, turns::CoreCall};
use crate::activity::Labelled;
use crate::core::{Core, Error, Pending};
use crate::core_shapes::{RunParams, Terminal};
use crate::core_state::TerminalState;
use crate::launch::program::{Invocation, Life, Started, existing_folder};
use serde::de::DeserializeOwned;
use std::{collections::HashMap, path::PathBuf, thread};
use voyager_contract::{VesselId, place};

const PROGRAM: &str = "voyager-operation";
const VESSEL: &str = "voyager-vessel";
const FORGOTTEN: &str = "voyager-forgotten";

fn started(terminal: &Terminal) -> Option<Started> {
    let (program, args) = terminal.argv.split_first()?;
    Some(Started {
        id: terminal.labels.get(PROGRAM)?.clone(),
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
    let why = match (terminal.signal, terminal.reason.as_deref()) {
        (Some(signal), _) if terminal.has_exited() => format!("It was ended by signal {signal}"),
        (_, Some("killed")) => "It was killed".into(),
        (_, reason) => format!("Core ended it: {}", reason.unwrap_or("no reason given")),
    };
    Life::Stopped { why }
}

fn run_params(
    argv: Vec<String>,
    folder: PathBuf,
    path: Option<String>,
    labels: HashMap<String, String>,
) -> Result<RunParams, String> {
    let folder = folder.into_os_string().into_string();
    Ok(RunParams {
        argv,
        cwd: Some(folder.map_err(|_| "The folder path is not UTF-8")?),
        no_parent: true,
        labels,
        env: path
            .map(|path| HashMap::from([("PATH".into(), path)]))
            .unwrap_or_default(),
        ..Default::default()
    })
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
        let labels = labelled([(VESSEL, &vessel.0), (PROGRAM, id)]);
        Ok(self.listed(labels).await?.into_iter().next())
    }

    pub async fn start_program(&self, vessel: &VesselId, run: Invocation) -> Started {
        let id = format!("voyager-program-{}", self.request_id());
        let asked = run.clone();
        let without_terminal = |life| Started {
            id: id.clone(),
            program: asked.program.clone(),
            args: asked.args.clone(),
            folder: asked.folder.clone(),
            life,
        };
        let not_started = |why| without_terminal(Life::NotStarted { why });
        let resolved = match run.resolve() {
            Ok(resolved) => resolved,
            Err(why) => return not_started(why),
        };
        let labels = labelled([(VESSEL, &vessel.0), (PROGRAM, &id)]);
        let params = match run_params(resolved.argv, resolved.folder, resolved.path, labels) {
            Ok(params) => params,
            Err(why) => return not_started(why),
        };
        let (terminal, unsettled) = match self
            .ask_core(move |core| core.begin_terminal_run(params))
            .await
        {
            Ok(terminal) => (Some(terminal), None),
            Err(Error::Rejected { message, .. }) => return not_started(message),
            Err(Error::Uncertain(why)) => {
                (self.program(vessel, &id).await.ok().flatten(), Some(why))
            }
        };
        terminal.as_ref().and_then(started).unwrap_or_else(|| {
            without_terminal(Life::Unknown {
                why: unsettled.unwrap_or_else(|| "Core did not describe it".into()),
            })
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
            let place = self.beside(vessel).await?;
            let labels = labelled([(place::LABEL, &String::from(place.clone()))]);
            let address = terminal.address.clone();
            self.ask_core(move |core| core.begin_terminal_label(&address, labels))
                .await
                .map_err(words)?;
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
        let place = self.beside(vessel).await?;
        let (argv, folder, path) = match command.split_first() {
            Some((program, args)) => {
                let run = Invocation {
                    program: program.clone(),
                    args: args.to_vec(),
                    folder,
                };
                let resolved = run.resolve()?;
                (resolved.argv, resolved.folder, resolved.path)
            }
            None => (
                Vec::new(),
                existing_folder(&folder)?,
                crate::launch::path_with_command(),
            ),
        };
        let labels = labelled([(place::LABEL, &String::from(place.clone()))]);
        let params = run_params(argv, folder, path, labels)?;
        let terminal = self
            .ask_core(move |core| core.begin_terminal_run(params))
            .await
            .map_err(words)?;
        self.place(&terminal, place).await
    }

    async fn beside(&self, vessel: &VesselId) -> Result<place::Place, String> {
        let (reply, receive) = async_channel::bounded(1);
        let vessel = vessel.clone();
        self.sender
            .send(Message::Beside { vessel, reply })
            .await
            .map_err(|_| "Workspace layout is unavailable".to_owned())?;
        receive
            .recv()
            .await
            .map_err(|_| "Workspace layout read was not confirmed".to_owned())?
    }

    async fn place(&self, terminal: &Terminal, place: place::Place) -> Result<(), String> {
        let argv = terminal.argv.clone();
        let cwd = terminal.cwd.clone();
        let labelled = Labelled::by_person(&terminal.address, argv, cwd, place)
            .ok_or("The terminal carries no place")?;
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

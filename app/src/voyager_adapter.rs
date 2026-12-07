use crate::{
    client::{Client, ProgramError, ProgramReply, ProgramRequest, Restart, Turn, TurnRead},
    core::MAX_INPUT_BYTES,
    speech::{Phrase, Standing},
    spoken,
    voice_parts::SendFailure,
    voyager_agent::Served,
    voyager_binding::Binding,
};
use std::{
    borrow::Cow,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

#[path = "voyager_adapter/claude.rs"]
mod claude;
#[path = "voyager_adapter/codex.rs"]
mod codex;
#[path = "voyager_adapter/contract.rs"]
mod contract;

#[cfg(test)]
pub(crate) use claude::Claude;
pub use contract::{
    Blocked, Continuation, FirstPart, Note, Prepared, Terminal, Voyager, refusal_note,
};

const SPOKEN_FOLDER: &str = "voyager/spoken";
const SPOKEN_KEPT: usize = 5;

pub fn bound(client: Client, profile: PathBuf, note: Note) -> Arc<dyn Voyager> {
    let spoken = profile.join(SPOKEN_FOLDER);
    let restart = client.restart();
    let bound = Bound {
        client,
        profile,
        note,
    };
    Arc::new(Restarting {
        voyager: Handed {
            voyager: Chosen {
                claude: claude::Claude(bound.clone()),
                codex: codex::Codex(bound),
            },
            spoken,
        },
        restart,
    })
}

pub fn turn(voyager: Arc<dyn Voyager>, client: &Client) -> TurnRead {
    read_turn(voyager, client.restart())
}

fn read_turn(voyager: Arc<dyn Voyager>, restart: Restart) -> TurnRead {
    Arc::new(move || {
        let standing = voyager.standing();
        let settled = standing == Standing::NotRunning || restart.prompts_settled();
        if settled {
            turn_of(standing)
        } else {
            Turn::Running
        }
    })
}

fn turn_of(standing: Standing) -> Turn {
    match standing {
        Standing::Idle | Standing::NotRunning => Turn::Over,
        Standing::Working | Standing::Blocked | Standing::Unknown => Turn::Running,
    }
}

struct Restarting<V> {
    voyager: V,
    restart: Restart,
}

impl<V> Restarting<V> {
    fn open(&self) -> Result<(), SendFailure> {
        if !self.restart.admit() {
            return Err(SendFailure {
                reason: refusal_note(Phrase::Gone),
                refused: true,
                phrase: Phrase::Gone,
            });
        }
        Ok(())
    }

    fn sent(&self, said: Result<(), SendFailure>) -> Result<(), SendFailure> {
        if said.as_ref().is_err_and(|failure| failure.refused) {
            self.restart.release();
        }
        said
    }
}

impl<V: Voyager> Voyager for Restarting<V> {
    fn standing(&self) -> Standing {
        if self.restart.closed() {
            return Standing::NotRunning;
        }
        self.voyager.standing()
    }

    fn say(&self, prompt: &str) -> Result<(), SendFailure> {
        self.open()?;
        self.sent(self.voyager.say(prompt))
    }

    fn prepare_rest(&self, first: FirstPart) -> Result<Prepared, Blocked> {
        if !self.restart.admit_ahead() {
            return Ok(Prepared::Whole);
        }
        let prepared = self.voyager.prepare_rest(first);
        if prepared.is_err() {
            self.restart.release_ahead();
        }
        prepared
    }

    fn say_rest(&self, prompt: &str, prepared: Prepared) -> Result<(), SendFailure> {
        self.open()?;
        self.sent(self.voyager.say_rest(prompt, prepared))
    }

    fn interrupt(&self) -> Option<String> {
        if !self.restart.admit_ahead() {
            return None;
        }
        self.voyager.interrupt()
    }
}

struct Handed<V> {
    voyager: V,
    spoken: PathBuf,
}

impl<V: Voyager> Handed<V> {
    fn handed<'p>(&self, prompt: &'p str) -> Result<Cow<'p, str>, SendFailure> {
        if prompt.len() <= MAX_INPUT_BYTES {
            return Ok(Cow::Borrowed(prompt));
        }
        let Ok(file) = write_spoken(&self.spoken, prompt) else {
            return Err(SendFailure {
                reason: refusal_note(Phrase::NotRunning),
                refused: true,
                phrase: Phrase::NotRunning,
            });
        };
        if self.voyager.standing() == Standing::Idle {
            keep_latest_spoken(&self.spoken);
        }
        Ok(Cow::Owned(spoken::handoff_prompt(&file)))
    }
}

impl<V: Voyager> Voyager for Handed<V> {
    fn standing(&self) -> Standing {
        self.voyager.standing()
    }

    fn say(&self, prompt: &str) -> Result<(), SendFailure> {
        self.voyager.say(&self.handed(prompt)?)
    }

    fn prepare_rest(&self, first: FirstPart) -> Result<Prepared, Blocked> {
        self.voyager.prepare_rest(first)
    }

    fn say_rest(&self, prompt: &str, prepared: Prepared) -> Result<(), SendFailure> {
        self.voyager.say_rest(&self.handed(prompt)?, prepared)
    }

    fn interrupt(&self) -> Option<String> {
        self.voyager.interrupt()
    }
}

fn write_spoken(folder: &Path, prompt: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let mut at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    loop {
        let path = folder.join(format!("{at:020}.txt"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(prompt.as_bytes())?;
                return Ok(path);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => at += 1,
            Err(error) => return Err(error),
        }
    }
}

fn keep_latest_spoken(folder: &Path) {
    let Ok(listed) = fs::read_dir(folder) else {
        return;
    };
    let mut files: Vec<PathBuf> = listed
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|kind| kind == "txt"))
        .collect();
    files.sort();
    let older = files.len().saturating_sub(SPOKEN_KEPT);
    for file in &files[..older] {
        let _ = fs::remove_file(file);
    }
}

struct Chosen {
    claude: claude::Claude<Bound>,
    codex: codex::Codex<Bound>,
}

impl Chosen {
    fn arm(&self) -> &dyn Voyager {
        match Binding::load(&self.claude.0.profile).server() {
            Some(_) => &self.codex,
            None => &self.claude,
        }
    }
}

impl Voyager for Chosen {
    fn standing(&self) -> Standing {
        self.arm().standing()
    }

    fn say(&self, prompt: &str) -> Result<(), SendFailure> {
        self.arm().say(prompt)
    }

    fn prepare_rest(&self, first: FirstPart) -> Result<Prepared, Blocked> {
        self.arm().prepare_rest(first)
    }

    fn say_rest(&self, prompt: &str, prepared: Prepared) -> Result<(), SendFailure> {
        self.arm().say_rest(prompt, prepared)
    }

    fn interrupt(&self) -> Option<String> {
        self.arm().interrupt()
    }
}

#[derive(Clone)]
struct Bound {
    client: Client,
    profile: PathBuf,
    note: Note,
}

impl Bound {
    fn terminal(&self) -> Option<String> {
        let binding = Binding::load(&self.profile);
        if binding.server().is_some() {
            return None;
        }
        binding.terminal().map(|terminal| terminal.0)
    }
}

impl contract::Server for Bound {
    fn running(&self) -> Option<bool> {
        let terminal = Binding::load(&self.profile).terminal()?;
        self.client.program_running(&terminal.0)
    }

    fn served(&self) -> Option<Served> {
        self.client.served()
    }

    fn note(&self, line: &str) {
        (self.note)(line);
    }
}

pub fn standing_of(live: bool, state: Option<&str>) -> Standing {
    match (live, state) {
        (false, _) => Standing::NotRunning,
        (true, Some("working")) => Standing::Working,
        (true, Some("blocked")) => Standing::Blocked,
        (true, Some("idle" | "done" | "error")) => Standing::Idle,
        (true, _) => Standing::Unknown,
    }
}

fn standing_from(read: Result<ProgramReply, ProgramError>) -> Standing {
    match read {
        Ok(ProgramReply::Status { live, state }) => standing_of(live, state.as_deref()),
        _ => Standing::Unknown,
    }
}

fn nothing_written(error: &ProgramError) -> Option<&str> {
    match error {
        ProgramError::Rejected { kind, .. } if kind != "unavailable" => Some(kind.as_str()),
        _ => None,
    }
}

fn refusal(error: &ProgramError) -> String {
    match nothing_written(error) {
        Some(kind) => refusal_note(Phrase::refused(kind)),
        None => Phrase::Unconfirmed.words().to_owned(),
    }
}

fn failure_of(error: &ProgramError) -> SendFailure {
    SendFailure {
        reason: refusal(error),
        refused: nothing_written(error).is_some(),
        phrase: nothing_written(error).map_or(Phrase::Unconfirmed, Phrase::refused),
    }
}

impl Terminal for Bound {
    fn standing(&self) -> Standing {
        let Some(terminal) = self.terminal() else {
            return Standing::NotRunning;
        };
        standing_from(self.client.service(ProgramRequest::Status { terminal }))
    }

    fn say(&self, text: &str) -> Result<(), SendFailure> {
        let terminal = self.terminal().ok_or_else(|| SendFailure {
            reason: refusal_note(Phrase::Gone),
            refused: true,
            phrase: Phrase::Gone,
        })?;
        self.client
            .service(ProgramRequest::Send {
                terminal,
                text: text.to_owned(),
            })
            .map(|_| ())
            .map_err(|error| failure_of(&error))
    }

    fn interrupt(&self) -> Option<String> {
        let terminal = self.terminal()?;
        match self.client.service(ProgramRequest::Interrupt { terminal }) {
            Ok(ProgramReply::Interrupted { outcome }) => Some(outcome),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "voyager_adapter/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "voyager_adapter/codex_tests.rs"]
mod codex_tests;

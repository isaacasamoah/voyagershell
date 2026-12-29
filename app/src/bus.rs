mod plans;
mod printed;
mod store;

pub use printed::{Printed, printed, reading};

use crate::core::CallError;
use plans::{Author, Plans};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};
use store::{Opened, Store, Unread};
use voyager_contract::{
    Layout, VesselId,
    bus::{Entry, EntryId, Line, PlanView, Sender, SessionName, VesselSender},
    socket::SendRequest,
};

pub const EXAMPLES: &str = "Run voyager --skill for an example of each kind";

#[derive(Clone, Debug)]
pub struct Bus {
    session: SessionName,
    profile: Option<PathBuf>,
    record: Arc<Mutex<Record>>,
    layout: Arc<Mutex<Arc<Layout>>>,
}

#[derive(Debug, Default)]
struct Record {
    memory: Option<Memory>,
    told: bool,
}

#[derive(Debug)]
struct Memory {
    store: Store,
    plans: Plans,
    sent: HashMap<(Author, String), EntryId>,
    unread: Vec<Unread>,
}

impl Memory {
    fn load(profile: &Path) -> Result<Self, String> {
        let Opened {
            store,
            entries,
            mut unread,
        } = Store::open(profile)?;
        let mut plans = Plans::default();
        let mut sent = HashMap::new();
        for (place, entry) in entries {
            match plans.apply(&entry) {
                Ok(plan) => plans.keep(entry.id.number, plan),
                Err(reason) => unread.push(Unread { place, reason }),
            }
            sent.insert((Author::from(&entry.from), entry.request_id), entry.id);
        }
        unread.sort_by(|one, other| one.place.cmp(&other.place));
        Ok(Self {
            store,
            plans,
            sent,
            unread,
        })
    }

    fn unreadable(&self) -> Option<String> {
        let first = self.unread.first()?;
        let lines = match self.unread.len() {
            1 => "1 line".to_owned(),
            count => format!("{count} lines"),
        };
        Some(format!(
            "{lines} of the record can't be read. The first is {}: {}",
            first.place, first.reason
        ))
    }
}

impl Record {
    fn memory(&mut self, profile: Option<&Path>) -> Result<&mut Memory, String> {
        let Some(profile) = profile else {
            return Err("Plans are kept in a profile, and this app has none".into());
        };
        let memory = match self.memory.take() {
            Some(memory) => memory,
            None => {
                let memory = Memory::load(profile)?;
                if let Some(unreadable) = memory.unreadable()
                    && !self.told
                {
                    self.told = true;
                    eprintln!("{unreadable}");
                }
                memory
            }
        };
        Ok(self.memory.insert(memory))
    }
}

impl Bus {
    #[must_use]
    pub fn open(profile: Option<&Path>, session: &str) -> Self {
        let bus = Self::unloaded(profile, session);
        if bus.profile.is_some() {
            let early = bus.clone();
            std::thread::spawn(move || {
                if let Err(error) = early.record().memory(early.profile.as_deref()) {
                    eprintln!("{error}");
                }
            });
        }
        bus
    }

    fn unloaded(profile: Option<&Path>, session: &str) -> Self {
        Self {
            session: SessionName(session.into()),
            profile: profile.map(Path::to_owned),
            record: Arc::default(),
            layout: Arc::default(),
        }
    }

    #[must_use]
    pub fn first_id(&self) -> u64 {
        let recorded = self
            .profile
            .as_ref()
            .is_some_and(|profile| profile.join(store::FOLDER).try_exists().unwrap_or(true));
        if recorded { now_ms() } else { 0 }
    }

    pub fn follow(&self, layout: &Arc<Layout>) {
        *self.layout() = layout.clone();
    }

    #[must_use]
    pub fn sender(&self, vessel: &VesselId) -> Sender {
        let layout = self.layout().clone();
        Sender::Vessel(VesselSender {
            vessel: vessel.clone(),
            session: self.session.clone(),
            name: plans::seat(&layout, vessel)
                .and_then(|(seat, _)| Line::try_from(seat.name.clone()).ok()),
        })
    }

    pub fn send(&self, from: Sender, request: SendRequest) -> Result<EntryId, CallError> {
        let mut record = self.record();
        let memory = record
            .memory(self.profile.as_deref())
            .map_err(|error| CallError::Rejected(format!("{error}. Nothing was saved")))?;
        let SendRequest { request_id, draft } = request;
        let key = (Author::from(&from), request_id);
        if let Some(id) = memory.sent.get(&key) {
            return Ok(id.clone());
        }
        if draft.to.is_some() {
            return Err(refused(
                "`to` does nothing yet, so nobody would receive this; send it without `to`".into(),
            ));
        }
        let entry = Entry {
            id: memory.store.next(),
            at_ms: now_ms(),
            request_id: key.1.clone(),
            from,
            to: draft.to,
            about: draft.about,
            cause: None,
            say: draft.say,
        };
        memory
            .plans
            .permits(&entry, &self.session)
            .map_err(refused)?;
        let plan = memory.plans.apply(&entry).map_err(refused)?;
        if let Err(failed) = memory.store.append(&entry) {
            record.memory = None;
            return Err(failed);
        }
        memory.plans.keep(entry.id.number, plan);
        memory.sent.insert(key, entry.id.clone());
        Ok(entry.id)
    }

    pub fn plans(&self, named: Option<&str>) -> Result<(Vec<PlanView>, usize), String> {
        let layout = self.layout().clone();
        let mut record = self.record();
        let memory = record.memory(self.profile.as_deref())?;
        match memory.plans.read(&layout, &self.session, named) {
            Ok(plans) => Ok((plans, memory.unread.len())),
            Err(error) => Err(match memory.unreadable() {
                Some(unreadable) => format!("{error}. {unreadable}"),
                None => error,
            }),
        }
    }

    fn record(&self) -> MutexGuard<'_, Record> {
        self.record.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn layout(&self) -> MutexGuard<'_, Arc<Layout>> {
        self.layout.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn refused(reason: String) -> CallError {
    CallError::Rejected(format!("{reason}. Nothing was saved. {EXAMPLES}"))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

#[cfg(test)]
mod tests;

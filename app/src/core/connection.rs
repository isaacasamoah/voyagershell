use crate::core_state::RefusalKind;
use crate::{activity::Activity, wire::Frame};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    process::Child,
    sync::{Arc, Mutex, OnceLock, mpsc::SyncSender},
};

pub(super) const VIEW_LIMIT: usize = 1024 * 1024;
pub(super) const TOTAL_LIMIT: usize = 16 * 1024 * 1024;
pub const MAX_INPUT_BYTES: usize = 65536;

pub(super) type Replies = Arc<Mutex<HashMap<u64, SyncSender<Value>>>>;
pub(super) type Attaches = Arc<Mutex<HashSet<u64>>>;

#[derive(Clone, Debug)]
pub enum Error {
    Rejected { kind: RefusalKind, message: String },
    Uncertain(String),
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Uncertain(error.to_string())
    }
}

pub(super) struct Stream {
    pub(super) bytes: VecDeque<u8>,
    pub(super) closed: bool,
    pub(super) wake: async_channel::Sender<()>,
    pub(super) ready: async_channel::Receiver<()>,
}

impl Default for Stream {
    fn default() -> Self {
        let (wake, ready) = async_channel::bounded(1);
        Self {
            bytes: VecDeque::new(),
            closed: false,
            wake,
            ready,
        }
    }
}

impl Stream {
    fn occupied(&self) -> bool {
        !self.closed || !self.bytes.is_empty()
    }
}

#[derive(Default)]
pub(super) struct Streams {
    pub(super) buffers: HashMap<u32, Stream>,
    pub(super) total: usize,
}

impl Streams {
    pub(super) fn occupied(&self) -> usize {
        self.buffers
            .values()
            .filter(|stream| stream.occupied())
            .count()
    }
}

pub(super) fn disconnected(reason: &str, unsent: &str) -> Error {
    Error::Rejected {
        kind: RefusalKind::Disconnected,
        message: format!("Core connection ended ({reason}); {unsent}"),
    }
}

pub(super) fn lost(link: &OnceLock<String>, reason: String) {
    let report = format!("Core bridge disconnected: {reason}");
    if link.set(reason).is_ok() {
        eprintln!("{report}");
    }
}

pub(super) fn enqueue(
    link: &OnceLock<String>,
    queue: &SyncSender<Frame>,
    frame: Frame,
    unsent: &str,
) -> Result<(), Error> {
    if let Some(reason) = link.get() {
        return Err(disconnected(reason, unsent));
    }
    queue.try_send(frame).map_err(|_| match link.get() {
        Some(reason) => disconnected(reason, unsent),
        None => Error::Rejected {
            kind: RefusalKind::Busy,
            message: format!("Core output queue is full; {unsent}"),
        },
    })
}

#[derive(Default)]
pub(crate) struct LayoutKeep {
    pub(crate) kept: voyager_contract::layout_document::Kept,
    pub(crate) notice: Option<String>,
}

pub struct Core {
    pub(super) child: Child,
    pub(super) identity: String,
    pub(super) control: SyncSender<Frame>,
    pub(super) input: SyncSender<Frame>,
    pub(super) replies: Replies,
    pub(super) streams: Arc<Mutex<Streams>>,
    pub(super) attaches: Attaches,
    pub(super) link: Arc<OnceLock<String>>,
    pub(super) input_open: Arc<Mutex<bool>>,
    pub(super) sequence: u64,
    pub(super) activity: Arc<Mutex<Activity>>,
    pub(super) activity_supported: bool,
    pub(crate) layout: LayoutKeep,
}

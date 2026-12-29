use super::connection::{Core, Error, Replies, disconnected};
use crate::core_state::RefusalKind;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::{
    marker::PhantomData,
    sync::{
        OnceLock,
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

pub(crate) const PROCESS_EFFECTS: usize = 8;
const ADMINISTRATOR_READS: usize = 1;
const AGENTS_LIST_READS: usize = 1;
const CHOOSER_READS: usize = 1;
pub(crate) const PROCESS_READS: usize = ADMINISTRATOR_READS + AGENTS_LIST_READS + CHOOSER_READS;
const CALLS_PER_READ: usize = 2;
const OBSERVATION_LIST: usize = 1;
const FLIGHT: usize = 1;
const SUBSCRIPTION: usize = 1;
const OWNER_CALL: usize = 1;
pub(crate) const SCRIPT_CALLS: usize = 8;
const PENDING_LIMIT: usize = PROCESS_EFFECTS
    + PROCESS_READS * CALLS_PER_READ
    + OBSERVATION_LIST
    + FLIGHT
    + SUBSCRIPTION
    + OWNER_CALL
    + SCRIPT_CALLS;
pub(crate) const DEADLINE: Duration = Duration::from_secs(20);

pub(crate) struct Pending<R> {
    id: u64,
    method: &'static str,
    receiver: Receiver<Value>,
    replies: Replies,
    dispatched: Instant,
    trace: bool,
    result: PhantomData<R>,
}

impl<R: DeserializeOwned> Pending<R> {
    pub(super) fn register(
        id: u64,
        method: &'static str,
        replies: &Replies,
        link: &OnceLock<String>,
    ) -> Result<Self, Error> {
        let (sender, receiver) = mpsc::sync_channel(1);
        let mut waiting = replies
            .lock()
            .map_err(|error| Error::Uncertain(error.to_string()))?;
        if let Some(reason) = link.get() {
            return Err(disconnected(reason, "nothing was queued"));
        }
        if waiting.len() >= PENDING_LIMIT {
            return Err(Error::Rejected {
                kind: RefusalKind::Busy,
                message: "Core request limit reached; nothing was queued".into(),
            });
        }
        waiting.insert(id, sender);
        Ok(Self {
            id,
            method,
            receiver,
            replies: replies.clone(),
            dispatched: Instant::now(),
            trace: std::env::var_os("VOYAGER_TRACE_TOOLS").is_some(),
            result: PhantomData,
        })
    }

    pub(crate) fn wait(self) -> Result<R, Error> {
        let remaining = DEADLINE.saturating_sub(self.dispatched.elapsed());
        let response = self.receiver.recv_timeout(remaining).or_else(|_| {
            if let Ok(mut replies) = self.replies.lock() {
                replies.remove(&self.id);
            }
            self.receiver.try_recv().map_err(|_| {
                Error::Uncertain("Core result unconfirmed; no request was repeated".into())
            })
        });
        if self.trace {
            eprintln!(
                "voyager_timing core_request={} method={} elapsed_us={} reply_received={}",
                self.id,
                self.method,
                self.dispatched.elapsed().as_micros(),
                response.is_ok()
            );
        }
        Core::decode(self.method, Core::response(response?, self.id)?)
    }
}

impl<R> Drop for Pending<R> {
    fn drop(&mut self) {
        if let Ok(mut replies) = self.replies.lock() {
            replies.remove(&self.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_results_are_bounded_and_cleanup_only_their_own_identity() {
        let replies = Replies::default();
        let link = OnceLock::new();
        let register = |id| Pending::<Value>::register(id, "terminal.send", &replies, &link);
        let mut pending = (1..=PENDING_LIMIT as u64)
            .map(|id| register(id).unwrap())
            .collect::<Vec<_>>();
        let over = PENDING_LIMIT as u64 + 1;
        assert!(matches!(
            register(over),
            Err(Error::Rejected {
                kind: RefusalKind::Busy,
                ..
            })
        ));
        drop(pending.remove(0));
        assert!(!replies.lock().unwrap().contains_key(&1));
        assert_eq!(replies.lock().unwrap().len(), PENDING_LIMIT - 1);
        let ready = pending.remove(0);
        replies
            .lock()
            .unwrap()
            .remove(&2)
            .unwrap()
            .send(serde_json::json!({"jsonrpc":"2.0","id":2,"result":{"started":true}}))
            .unwrap();
        assert_eq!(ready.wait().unwrap()["started"], true);
        let abandoned = pending.remove(0);
        replies.lock().unwrap().clear();
        assert!(matches!(abandoned.wait(), Err(Error::Uncertain(_))));
        link.set("read failed".into()).unwrap();
        assert!(matches!(
            register(over),
            Err(Error::Rejected {
                kind: RefusalKind::Disconnected,
                ..
            })
        ));
    }
}

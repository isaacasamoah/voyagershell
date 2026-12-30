use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

use gpui_shell::{HostError, HostValue};
use serde_json::json;
use voyager_app::client::Client;
use voyager_contract::{VesselId, operations};

use super::readings::{ENDED, invocation, strings};
use crate::bridge::{Bridge, host_value};

pub(super) struct Programs {
    client: Client,
    vessel: VesselId,
    waits: RefCell<Vec<async_channel::WeakReceiver<()>>>,
}

impl Programs {
    pub(super) fn new(client: Client, vessel: VesselId) -> Self {
        Self {
            client,
            vessel,
            waits: RefCell::default(),
        }
    }

    fn watch_ends(&self) -> async_channel::Receiver<()> {
        let ends = self.client.watch_ends();
        let mut waits = self.waits.borrow_mut();
        waits.retain(|wait| wait.upgrade().is_some());
        waits.push(ends.downgrade());
        ends
    }
}

impl Drop for Programs {
    fn drop(&mut self) {
        for wait in self.waits.get_mut().drain(..) {
            if let Some(wait) = wait.upgrade() {
                wait.close();
            }
        }
    }
}

fn asking(programs: &Weak<Programs>) -> Result<(Rc<Programs>, Client, VesselId), HostError> {
    let programs = programs.upgrade().ok_or_else(|| HostError::new(ENDED))?;
    let client = programs.client.clone();
    let vessel = programs.vessel.clone();
    Ok((programs, client, vessel))
}

pub(super) fn bind(vessel: Bridge, programs: &Rc<Programs>) -> Bridge {
    let start = Rc::downgrade(programs);
    let list = start.clone();
    let finished = start.clone();
    let text = start.clone();
    let forget = start.clone();
    let show = start.clone();
    let open = start.clone();
    vessel
        .async_function("start", move |arguments| {
            let (_, client, of) = asking(&start)?;
            let run = invocation(arguments)?;
            Ok(async move { Ok(host_value(&json!(client.start_program(&of, run).await))) })
        })
        .async_function("programs", move |_| {
            let (_, client, of) = asking(&list)?;
            Ok(async move {
                let listed = client.started_programs(&of).await;
                listed
                    .map(|listed| host_value(&json!(listed)))
                    .map_err(HostError::new)
            })
        })
        .async_function(operations::FINISHED_CALL, move |arguments| {
            let (programs, client, of) = asking(&finished)?;
            let id = arguments.string(0)?.to_owned();
            let ends = programs.watch_ends();
            Ok(async move { Ok(host_value(&json!(client.program_end(&of, &id, ends).await))) })
        })
        .async_function("text", move |arguments| {
            let (_, client, of) = asking(&text)?;
            let id = arguments.string(0)?.to_owned();
            Ok(async move {
                let read = client.program_text(&of, &id).await;
                read.map(HostValue::from).map_err(HostError::new)
            })
        })
        .async_function("forget", move |arguments| {
            let (_, client, of) = asking(&forget)?;
            let id = arguments.string(0)?.to_owned();
            Ok(async move {
                let forgotten = client.forget_program(&of, &id).await;
                forgotten.map(|()| HostValue::Null).map_err(HostError::new)
            })
        })
        .async_function("show", move |arguments| {
            let (_, client, of) = asking(&show)?;
            let id = arguments.string(0)?.to_owned();
            Ok(async move {
                let shown = client.show_program(&of, &id).await;
                shown
                    .map(|life| host_value(&json!(life)))
                    .map_err(HostError::new)
            })
        })
        .async_function("openTerminal", move |arguments| {
            let (_, client, of) = asking(&open)?;
            let folder = arguments.string(0)?.to_owned();
            let command = strings(arguments, 1)?;
            Ok(async move {
                let opened = client.open_terminal(&of, folder, command).await;
                opened.map(|()| HostValue::Null).map_err(HostError::new)
            })
        })
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_wait_for_a_program_ends_with_the_version_of_the_script_that_asked() {
        let client = Client::open("script-vessel-tests".into(), "/tmp".into());
        let programs = Programs::new(client, VesselId("content-1".into()));
        let ends = programs.watch_ends();
        drop(programs);
        assert!(ends.is_closed());
    }
}

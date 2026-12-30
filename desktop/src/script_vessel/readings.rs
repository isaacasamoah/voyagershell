use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use gpui_shell::{HostArguments, HostError, HostValue};
use serde_json::json;
use voyager_app::launch::{
    program::Invocation,
    reading::{Output, Reading, Reads},
};

use crate::bridge::{Bridge, host_value};

pub(super) const ENDED: &str = "This version of the Vessel has ended";

#[derive(Default)]
pub(super) struct Readings {
    app: Reads,
    asked: Cell<u64>,
    by_id: RefCell<HashMap<String, Reading>>,
}

impl Readings {
    pub(super) fn new(app: Reads) -> Self {
        Self {
            app,
            ..Self::default()
        }
    }

    fn read(&self, run: Invocation) -> String {
        let mut by_id = self.by_id.borrow_mut();
        by_id.retain(|_, reading| !reading.is_spent());
        let number = self.asked.replace(self.asked.get() + 1);
        let id = format!("read-{number}");
        by_id.insert(id.clone(), self.app.begin(run));
        id
    }

    fn take_answer(&self, id: &str) -> Option<async_channel::Receiver<Output>> {
        self.by_id.borrow_mut().get_mut(id)?.take_answer()
    }

    fn cancel(&self, id: &str) {
        if let Some(reading) = self.by_id.borrow().get(id) {
            reading.cancel();
        }
    }
}

pub(super) fn strings(arguments: &HostArguments, at: usize) -> Result<Vec<String>, HostError> {
    Ok(arguments
        .value(at)?
        .as_array()
        .unwrap_or_default()
        .iter()
        .filter_map(|argument| argument.as_str().map(str::to_owned))
        .collect())
}

pub(super) fn invocation(arguments: &HostArguments) -> Result<Invocation, HostError> {
    Ok(Invocation {
        program: arguments.string(0)?.to_owned(),
        args: strings(arguments, 1)?,
        folder: arguments.string(2)?.to_owned(),
    })
}

fn output_value(output: Output) -> HostValue {
    HostValue::Object(vec![
        ("output".into(), HostValue::from(output.output)),
        ("error".into(), HostValue::from(output.error)),
        ("end".into(), host_value(&json!(output.end))),
    ])
}

pub(super) fn bind(vessel: Bridge, readings: &Rc<Readings>) -> Bridge {
    let reads = Rc::downgrade(readings);
    let outputs = reads.clone();
    let cancels = reads.clone();
    vessel
        .function("read", move |arguments| {
            let readings = reads.upgrade().ok_or_else(|| HostError::new(ENDED))?;
            Ok(readings.read(invocation(arguments)?).into())
        })
        .async_function("output", move |arguments| {
            let id = arguments.string(0)?.to_owned();
            let readings = outputs.upgrade();
            let answer = readings.and_then(|readings| readings.take_answer(&id));
            Ok(async move {
                let Some(answer) = answer else {
                    return Err(HostError::new(format!("No output waits under {id}")));
                };
                answer
                    .recv()
                    .await
                    .map(output_value)
                    .map_err(|_| HostError::new("The read ended without an answer"))
            })
        })
        .function("cancel", move |arguments| {
            if let Some(readings) = cancels.upgrade() {
                readings.cancel(arguments.string(0)?);
            }
            Ok(HostValue::Null)
        })
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_read_whose_output_was_taken_is_forgotten_once_it_is_over() {
        let readings = Readings::default();
        let run = || Invocation {
            program: "true".into(),
            args: Vec::new(),
            folder: "/".into(),
        };
        let first = readings.read(run());
        let answer = readings.take_answer(&first).unwrap();
        answer.recv_blocking().unwrap();
        let unasked = readings.read(run());
        assert!(!readings.by_id.borrow().contains_key(&first));
        while !readings.by_id.borrow()[&unasked].is_over() {
            std::thread::yield_now();
        }
        readings.read(run());
        assert!(readings.take_answer(&unasked).is_some());
    }
}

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

struct Read {
    reading: Reading,
    answer: Option<async_channel::Receiver<Output>>,
}

#[derive(Default)]
pub(super) struct Programs {
    app: Reads,
    started: Cell<u64>,
    reads: RefCell<HashMap<String, Read>>,
}

impl Programs {
    pub(super) fn new(app: Reads) -> Self {
        Self {
            app,
            ..Self::default()
        }
    }

    fn read(&self, run: Invocation) -> String {
        let mut reads = self.reads.borrow_mut();
        reads.retain(|_, read| read.answer.is_some() || !read.reading.is_over());
        let number = self.started.replace(self.started.get() + 1);
        let id = format!("read-{number}");
        let (reading, answer) = self.app.begin(run);
        reads.insert(
            id.clone(),
            Read {
                reading,
                answer: Some(answer),
            },
        );
        id
    }

    fn answer(&self, id: &str) -> Option<async_channel::Receiver<Output>> {
        self.reads.borrow_mut().get_mut(id)?.answer.take()
    }

    fn cancel(&self, id: &str) {
        if let Some(read) = self.reads.borrow().get(id) {
            read.reading.cancel();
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

fn read_value(output: Output) -> HostValue {
    HostValue::Object(vec![
        ("output".into(), HostValue::from(output.output)),
        ("error".into(), HostValue::from(output.error)),
        ("end".into(), host_value(&json!(output.end))),
    ])
}

pub(super) fn bind(vessel: Bridge, programs: &Rc<Programs>, cwd: String) -> Bridge {
    let reads = Rc::downgrade(programs);
    let outputs = reads.clone();
    let cancels = reads.clone();
    vessel
        .function("folder", move |_| Ok(HostValue::from(cwd.as_str())))
        .function("read", move |arguments| {
            let programs = reads.upgrade().ok_or_else(|| HostError::new(ENDED))?;
            Ok(programs.read(invocation(arguments)?).into())
        })
        .async_function("output", move |arguments| {
            let id = arguments.string(0)?.to_owned();
            let answer = outputs.upgrade().and_then(|programs| programs.answer(&id));
            Ok(async move {
                let Some(answer) = answer else {
                    return Err(HostError::new(format!("No output waits under {id}")));
                };
                answer
                    .recv()
                    .await
                    .map(read_value)
                    .map_err(|_| HostError::new("The read ended without an answer"))
            })
        })
        .function("cancel", move |arguments| {
            if let Some(programs) = cancels.upgrade() {
                programs.cancel(arguments.string(0)?);
            }
            Ok(HostValue::Null)
        })
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_read_whose_output_was_taken_is_forgotten_once_it_is_over() {
        let programs = Programs::default();
        let run = || Invocation {
            program: "true".into(),
            args: Vec::new(),
            folder: "/".into(),
        };
        let first = programs.read(run());
        let answer = programs.answer(&first).unwrap();
        answer.recv_blocking().unwrap();
        let unasked = programs.read(run());
        assert!(!programs.reads.borrow().contains_key(&first));
        while !programs.reads.borrow()[&unasked].reading.is_over() {
            std::thread::yield_now();
        }
        programs.read(run());
        assert!(programs.answer(&unasked).is_some());
    }
}

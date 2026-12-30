use super::{Core, Replies};
use crate::{activity::Activity, wire::Frame};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env,
    process::{Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
};

pub(crate) enum Answer {
    Refuse(&'static str),
    Hold,
    Lose,
}

type Behave = Box<dyn FnMut(&str, &Value, usize) -> Option<Answer> + Send>;

struct Held {
    id: u64,
    method: String,
    params: Value,
    sender: mpsc::SyncSender<Value>,
}

#[derive(Default)]
struct World {
    documents: HashMap<String, (Value, u64)>,
    terminals: Vec<Value>,
    log: Vec<(String, Value)>,
    held: Vec<Held>,
}

#[derive(Clone)]
pub(crate) struct Script(Arc<Mutex<World>>);

static PLANTED: Mutex<Vec<(String, Core)>> = Mutex::new(Vec::new());

pub(crate) fn terminal(address: &str, state: &str, reason: Option<&str>) -> Value {
    json!({
        "address": address, "labels": {}, "argv": ["sh"], "cwd": "/tmp", "state": state,
        "reason": reason, "created_ms": 1, "screen": "exact", "cols": 80, "rows": 24
    })
}

pub(crate) fn plant(
    session: &str,
    behave: impl FnMut(&str, &Value, usize) -> Option<Answer> + Send + 'static,
) -> Script {
    let (control, requests) = mpsc::sync_channel::<Frame>(64);
    let (input, _) = mpsc::sync_channel(1);
    let replies = Replies::default();
    let child = Command::new(env::current_exe().unwrap())
        .arg("--list")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let core = Core {
        child,
        identity: "scripted-core".into(),
        control,
        input,
        replies: replies.clone(),
        streams: Arc::default(),
        attaches: Default::default(),
        link: Arc::default(),
        input_open: Arc::new(Mutex::new(true)),
        sequence: 1,
        activity: Arc::default(),
        activity_supported: true,
        layout: Default::default(),
    };
    let world = Arc::new(Mutex::new(World::default()));
    let served = world.clone();
    thread::spawn(move || serve(&requests, &replies, &served, Box::new(behave)));
    PLANTED.lock().unwrap().push((session.into(), core));
    Script(world)
}

pub(crate) fn take(session: &str, activity: &Arc<Mutex<Activity>>) -> Option<Core> {
    let mut planted = PLANTED.lock().unwrap();
    let at = planted.iter().position(|(name, _)| name == session)?;
    let mut core = planted.remove(at).1;
    core.activity = activity.clone();
    Some(core)
}

fn refusal(id: u64, kind: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":kind,"data":{"kind":kind}}})
}

fn serve(
    requests: &mpsc::Receiver<Frame>,
    replies: &Replies,
    world: &Arc<Mutex<World>>,
    mut behave: Behave,
) {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for frame in requests {
        let Ok(request) = serde_json::from_slice::<Value>(&frame.payload) else {
            continue;
        };
        let (Some(id), Some(method)) = (request["id"].as_u64(), request["method"].as_str()) else {
            continue;
        };
        let params = request["params"].clone();
        let count = counts.entry(method.into()).or_default();
        *count += 1;
        let Some(sender) = replies.lock().unwrap().get(&id).cloned() else {
            continue;
        };
        let mut world = world.lock().unwrap();
        world.log.push((method.into(), params.clone()));
        let behaved = behave(method, &params, *count);
        if !matches!(behaved, Some(Answer::Hold)) {
            replies.lock().unwrap().remove(&id);
        }
        match behaved {
            Some(Answer::Hold) => world.held.push(Held {
                id,
                method: method.into(),
                params,
                sender,
            }),
            Some(Answer::Refuse(kind)) => drop(sender.send(refusal(id, kind))),
            Some(Answer::Lose) => drop(answer(&mut world, id, method, &params)),
            None => drop(sender.send(answer(&mut world, id, method, &params))),
        }
    }
}

fn answer(world: &mut World, id: u64, method: &str, params: &Value) -> Value {
    match perform(world, method, params) {
        Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
        Err(kind) => refusal(id, kind),
    }
}

fn perform(world: &mut World, method: &str, params: &Value) -> Result<Value, &'static str> {
    let name = params["name"].as_str().unwrap_or_default();
    match method {
        "doc.get" => {
            let (value, version) = world.documents.get(name).cloned().unwrap_or_default();
            Ok(json!({"value": value, "version": version}))
        }
        "doc.set" => {
            let current = world.documents.get(name).map_or(0, |(_, version)| *version);
            if params["version"].as_u64() != Some(current) {
                return Err("conflict");
            }
            world
                .documents
                .insert(name.into(), (params["value"].clone(), current + 1));
            Ok(json!({"version": current + 1}))
        }
        "terminal.list" => {
            let wanted = params["labels"].as_object().cloned().unwrap_or_default();
            let listed: Vec<_> = world
                .terminals
                .iter()
                .filter(|item| {
                    wanted
                        .iter()
                        .all(|(key, value)| &item["labels"][key] == value)
                })
                .collect();
            Ok(json!({"terminals": listed}))
        }
        "terminal.get" => world
            .terminals
            .iter()
            .find(|item| item["address"] == params["terminal"])
            .cloned()
            .ok_or("not_found"),
        "terminal.run" => {
            let address = format!("t{}", world.terminals.len() + 1);
            let mut started = terminal(&address, "live", None);
            for field in ["labels", "argv", "cwd"] {
                if !params[field].is_null() {
                    started[field] = params[field].clone();
                }
            }
            world.terminals.push(started.clone());
            Ok(started)
        }
        "terminal.label" => {
            let found = world
                .terminals
                .iter_mut()
                .find(|item| item["address"] == params["terminal"])
                .ok_or("not_found")?;
            for (name, value) in params["labels"].as_object().into_iter().flatten() {
                found["labels"][name] = value.clone();
            }
            Ok(found.clone())
        }
        "terminal.kill" => {
            let found = world
                .terminals
                .iter_mut()
                .find(|item| item["address"] == params["terminal"])
                .ok_or("not_found")?;
            end(found);
            Ok(found.clone())
        }
        "terminal.read" => {
            let found = world
                .terminals
                .iter()
                .find(|item| item["address"] == params["terminal"])
                .ok_or("not_found")?;
            let text = found["text"].as_str().unwrap_or_default();
            Ok(json!({"text": text, "complete": true, "how": "history"}))
        }
        "events.subscribe" => Ok(json!({"seq": 0, "channel": 9, "terminals": []})),
        "terminal.attach" => {
            let ended = world
                .terminals
                .iter()
                .any(|item| item["address"] == params["terminal"] && item["state"] == "finished");
            Err(if ended { "finished" } else { "blocked" })
        }
        _ => Err("unknown_method"),
    }
}

fn end(terminal: &mut Value) {
    terminal["state"] = "finished".into();
    terminal["reason"] = "killed".into();
}

impl Script {
    pub(crate) fn seed_document(&self, name: &str, value: Value) {
        self.0
            .lock()
            .unwrap()
            .documents
            .insert(name.into(), (value, 1));
    }

    pub(crate) fn seed_terminal(&self, record: Value) {
        self.0.lock().unwrap().terminals.push(record);
    }

    pub(crate) fn label_terminal(&self, address: &str, labels: Value) {
        let params = json!({"terminal": address, "labels": labels});
        perform(&mut self.0.lock().unwrap(), "terminal.label", &params).unwrap();
    }

    pub(crate) fn end_terminal(&self, address: &str) {
        let mut world = self.0.lock().unwrap();
        for item in world
            .terminals
            .iter_mut()
            .filter(|item| item["address"] == address)
        {
            end(item);
        }
    }

    pub(crate) fn remove_terminal(&self, address: &str) {
        let mut world = self.0.lock().unwrap();
        world.terminals.retain(|item| item["address"] != address);
    }

    pub(crate) fn document(&self, name: &str) -> Value {
        self.0
            .lock()
            .unwrap()
            .documents
            .get(name)
            .map(|(value, _)| value.clone())
            .unwrap_or_default()
    }

    pub(crate) fn requests(&self, method: &str) -> Vec<Value> {
        self.0
            .lock()
            .unwrap()
            .log
            .iter()
            .filter(|(sent, _)| sent == method)
            .map(|(_, params)| params.clone())
            .collect()
    }

    pub(crate) fn release(&self) {
        let mut world = self.0.lock().unwrap();
        for held in std::mem::take(&mut world.held) {
            let reply = answer(&mut world, held.id, &held.method, &held.params);
            drop(held.sender.send(reply));
        }
    }
}

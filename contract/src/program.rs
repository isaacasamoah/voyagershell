use serde::Serialize;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Started {
    pub id: String,
    pub program: String,
    pub args: Vec<String>,
    pub folder: String,
    pub life: Life,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Life {
    Running,
    NotStarted { why: String },
    Exited { code: i32 },
    Stopped { why: String },
    Unknown { why: String },
}

impl Life {
    pub fn ended_by_signal(signal: i32) -> Self {
        Self::Stopped {
            why: format!("It was ended by signal {signal}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::{Shape, Ty, VESSEL};
    use serde_json::{Value, json};
    use std::{collections::BTreeSet, iter::successors};

    fn next(life: &Life) -> Option<Life> {
        let why = String::new;
        match life {
            Life::Running => Some(Life::NotStarted { why: why() }),
            Life::NotStarted { .. } => Some(Life::Exited { code: 0 }),
            Life::Exited { .. } => Some(Life::Stopped { why: why() }),
            Life::Stopped { .. } => Some(Life::Unknown { why: why() }),
            Life::Unknown { .. } => None,
        }
    }

    fn sent(life: Life) -> BTreeSet<String> {
        let Value::Object(fields) = json!(life) else {
            panic!("{life:?} is not sent as an object");
        };
        fields
            .iter()
            .map(|(name, value)| match value {
                Value::Number(_) => format!("{name}: number"),
                _ if name == "state" => format!("{name}: {value}"),
                _ => format!("{name}: string"),
            })
            .collect()
    }

    fn declared(state: &str) -> BTreeSet<String> {
        let fields = state.trim_matches(['{', '}', ' ']);
        fields.split("; ").map(str::to_owned).collect()
    }

    #[test]
    fn a_script_receives_the_states_and_fields_that_are_declared() {
        let states: Vec<_> = successors(Some(Life::Running), next).map(sent).collect();
        let words = Ty::Life.declaration();
        assert_eq!(states, words.split(" | ").map(declared).collect::<Vec<_>>());

        let Some(Shape::Async {
            returns: Ty::Record(fields),
            ..
        }) = VESSEL.entry("start").map(|start| start.shape)
        else {
            panic!("start does not answer a record");
        };
        let started = json!(Started {
            id: String::new(),
            program: String::new(),
            args: Vec::new(),
            folder: String::new(),
            life: Life::Running,
        });
        assert_eq!(
            started
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect::<BTreeSet<_>>(),
            fields.iter().map(|field| field.name.to_owned()).collect()
        );
    }
}

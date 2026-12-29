use super::plans::{Author, who};
use serde::Serialize;
use std::{fmt::Write as _, num::NonZeroUsize};
use voyager_contract::bus::{ItemState, ItemView, PlanView, Proof, Proofs, Sender, SessionName};

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Printed {
    Agents {
        picture: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        unread: Option<NonZeroUsize>,
    },
}

#[must_use]
pub fn printed(
    named: Option<&str>,
    plans: &[PlanView],
    unread: usize,
    here: &SessionName,
) -> Printed {
    let mut picture = Vec::new();
    for plan in plans {
        picture.push(heading(plan, here));
        if named.is_some() {
            picture.extend(
                plan.items
                    .iter()
                    .map(|item| format!("  {}", line(item, &plan.owner, here))),
            );
        }
    }
    Printed::Agents {
        picture,
        unread: NonZeroUsize::new(unread),
    }
}

fn heading(plan: &PlanView, here: &SessionName) -> String {
    let tally = plan.tally();
    let mut line = format!(
        "{}: {} ({}), {} of {} done",
        who(&plan.owner, here),
        plan.title,
        plan.id,
        tally.done,
        tally.live()
    );
    for (count, word) in [
        (tally.unchecked, "not checked"),
        (tally.never_done, "never done"),
        (tally.dropped, "dropped"),
        (tally.added, "added"),
    ] {
        if count > 0 {
            let _ = write!(line, ", {count} {word}");
        }
    }
    if !plan.placed {
        line.push_str(", not placed");
    }
    line
}

fn line(item: &ItemView, owner: &Sender, here: &SessionName) -> String {
    let (label, mut notes) = match &item.state {
        ItemState::Open { reopened: None } => ("open", Vec::new()),
        ItemState::Open {
            reopened: Some(why),
        } => ("reopened", vec![why.to_string()]),
        ItemState::Started => ("started", Vec::new()),
        ItemState::Blocked { on } => ("blocked", vec![on.to_string()]),
        ItemState::Done { proof, by } => {
            let label = if proof.checked() {
                "done"
            } else {
                "done, not checked"
            };
            let mut notes = shown(proof);
            if Author::from(by) != Author::from(owner) {
                notes.push(format!("Ticked by {}", who(by, here)));
            }
            (label, notes)
        }
        ItemState::Dropped { why } => (
            "dropped",
            vec![
                why.as_ref()
                    .map_or_else(|| "No reason given".into(), ToString::to_string),
            ],
        ),
        ItemState::NeverDone => ("never done", Vec::new()),
    };
    let added = if item.added { ", added" } else { "" };
    if let Some(first) = &item.first_text {
        notes.push(format!("First said: {first}"));
    }
    let mut line = format!("{label}{added}: {} ({})", item.text, item.id);
    for note in notes {
        line.push_str(". ");
        line.push_str(&note);
    }
    line
}

fn shown(proofs: &Proofs) -> Vec<String> {
    let checked = proofs.checked();
    proofs
        .as_slice()
        .iter()
        .map(|proof| match proof {
            Proof::Ran { command, exit } => {
                let lines: Vec<&str> = command
                    .as_str()
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .collect();
                format!("Ran {}, exit {exit}", lines.join(" "))
            }
            Proof::Commit { folder, hash } => {
                format!("Commit {hash} in {}", folder.as_path().display())
            }
            Proof::Link { url } => format!("Link {url}"),
            Proof::Seen { what } => format!("Saw {what}"),
            Proof::Unchecked { why } if checked => format!("Not checked: {why}"),
            Proof::Unchecked { why } => why.to_string(),
        })
        .collect()
}

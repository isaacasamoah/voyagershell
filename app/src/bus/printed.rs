use super::plans::{Author, who};
use serde::Serialize;
use std::{fmt::Write as _, num::NonZeroUsize};
use voyager_contract::bus::{
    ItemState, ItemView, Line, PlanView, Proof, Proofs, Say, Sender, SessionName,
};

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
                    .map(|item| format!("  {}", line(plan, item, here))),
            );
        }
    }
    Printed::Agents {
        picture,
        unread: NonZeroUsize::new(unread),
    }
}

#[must_use]
pub fn reading(say: &Say) -> String {
    let plan = say.plan().as_str();
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte);
    if plan.bytes().all(plain) {
        format!("voyager agents {plan}")
    } else {
        format!("voyager agents '{}'", plan.replace('\'', r"'\''"))
    }
}

fn helper(plan: &PlanView, by: &Sender, here: &SessionName) -> Option<String> {
    (Author::from(by) != Author::from(&plan.owner)).then(|| who(by, here))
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
        (tally.failing, "with a failing check"),
        (tally.never_done, "never done"),
        (tally.dropped, "dropped"),
        (tally.added, "added"),
    ] {
        if count > 0 {
            let _ = write!(line, ", {count} {word}");
        }
    }
    if let Some(finished) = &plan.finished {
        line.push_str(", finished");
        if let Some(helper) = helper(plan, &finished.by, here) {
            let _ = write!(line, " by {helper}");
        }
    }
    if !plan.placed {
        line.push_str(", not placed");
    }
    line
}

fn line(plan: &PlanView, item: &ItemView, here: &SessionName) -> String {
    let (state, mut notes, did) = match &item.state {
        ItemState::Open { reopened: None } => ("open", Vec::new(), None),
        ItemState::Open {
            reopened: Some(why),
        } => ("reopened", vec![why.to_string()], Some("Reopened")),
        ItemState::Started => ("started", Vec::new(), Some("Started")),
        ItemState::Blocked { on } => ("blocked", vec![on.to_string()], Some("Marked blocked")),
        ItemState::Done { proof } => (ticked(proof), shown(proof), Some("Ticked")),
        ItemState::Dropped { why } => ("dropped", vec![reason(why.as_ref())], Some("Dropped")),
    };
    let label = if plan.never_done(item) {
        if let Some(why) = notes.first_mut() {
            *why = format!("Was {state}: {why}");
        }
        "never done"
    } else {
        state
    };
    if let Some(check) = &item.check {
        notes.insert(0, format!("Check: {check}"));
    }
    if let (Some(did), Some(helper)) = (did, helper(plan, &item.by, here)) {
        notes.push(format!("{did} by {helper}"));
    }
    if let Some(helper) = item.added_by.as_ref().and_then(|by| helper(plan, by, here)) {
        notes.push(format!("Added by {helper}"));
    }
    for drop in &item.earlier_drops {
        let by = helper(plan, &drop.by, here).map_or_else(String::new, |by| format!(" by {by}"));
        notes.push(format!(
            "Dropped earlier{by}: {}",
            reason(drop.why.as_ref())
        ));
    }
    if let Some(first) = &item.first_text {
        notes.push(format!("First said: {first}"));
    }
    let added = item.added_by.as_ref().map_or("", |_| ", added");
    let mut line = format!("{label}{added}: {} ({})", item.text, item.id);
    for note in notes {
        line.push_str(". ");
        line.push_str(&note);
    }
    line
}

fn reason(why: Option<&Line>) -> String {
    why.map_or_else(|| "No reason given".into(), ToString::to_string)
}

fn ticked(proofs: &Proofs) -> &'static str {
    if proofs.failing() {
        "done, with a failing check"
    } else if proofs.checked() {
        "done"
    } else {
        "done, not checked"
    }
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

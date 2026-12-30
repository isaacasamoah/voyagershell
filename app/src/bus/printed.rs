use super::{
    plans::{Author, who},
    utc,
};
use serde::Serialize;
use std::fmt::Write as _;
use voyager_contract::bus::{
    Item, ItemState, ItemView, Line, Listing, PlanId, PlanView, Proof, Say, Sender, SessionName,
    Settled, Unfinished,
};

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Printed {
    Agents {
        picture: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        unread: Option<String>,
    },
}

#[must_use]
pub fn printed(named: Option<&str>, listing: &Listing, here: &SessionName) -> Printed {
    let mut picture = Vec::new();
    for plan in &listing.plans {
        picture.push(heading(plan, here));
        if named.is_some() {
            picture.push(whereabouts(plan));
            picture.extend(
                plan.items
                    .iter()
                    .map(|item| format!("  {}", line(plan, item, here))),
            );
        }
    }
    if !listing.more_finished.is_empty() {
        let more: Vec<&str> = listing.more_finished.iter().map(PlanId::as_str).collect();
        picture.push(format!("also finished: {}", more.join(", ")));
    }
    Printed::Agents {
        picture,
        unread: listing.unread.clone(),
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
        (tally.outdated, "changed since the tick"),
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
    if plan.first_title != plan.title {
        let _ = write!(line, ", first called {}", plan.first_title);
    }
    if !plan.taken_from.is_empty() {
        let earlier: Vec<String> = plan.taken_from.iter().map(|from| who(from, here)).collect();
        let _ = write!(line, ", taken from {}", earlier.join(" and then "));
    }
    if !plan.placed {
        line.push_str(", not placed");
    }
    line
}

fn whereabouts(plan: &PlanView) -> String {
    let changed = utc::minute(plan.changed_ms);
    match &plan.folder {
        Some(folder) => format!(
            "  last changed {changed}, folder {}",
            folder.as_path().display()
        ),
        None => format!("  last changed {changed}"),
    }
}

fn line(plan: &PlanView, view: &ItemView, here: &SessionName) -> String {
    let ItemView {
        item, first, state, ..
    } = view;
    let mut notes = Vec::new();
    if let Some(check) = &item.check {
        notes.push(format!("Check: {check}"));
    }
    let (label, did) = match state {
        ItemState::Unfinished(state) => {
            let (label, did, why) = match state {
                Unfinished::Open { reopened: None } => {
                    let back = (!view.earlier.is_empty()).then_some("Put back");
                    ("open", back, None)
                }
                Unfinished::Open { reopened } => ("reopened", Some("Reopened"), reopened.as_ref()),
                Unfinished::Started => ("started", Some("Started"), None),
                Unfinished::Blocked { on } => ("blocked", Some("Marked blocked"), Some(on)),
            };
            if plan.finished.is_some() {
                notes.extend(why.map(|why| format!("Was {label}: {why}")));
                ("never done".to_owned(), did)
            } else {
                notes.extend(why.map(ToString::to_string));
                (label.to_owned(), did)
            }
        }
        ItemState::Settled(state) => {
            notes.extend(shown(state, item));
            let (label, did, quality) = settled(state);
            (format!("{label}{quality}"), Some(did))
        }
    };
    if let (Some(did), Some(helper)) = (did, helper(plan, &view.by, here)) {
        notes.push(format!("{did} by {helper}"));
    }
    if let Some(helper) = view.added_by.as_ref().and_then(|by| helper(plan, by, here)) {
        notes.push(format!("Added by {helper}"));
    }
    for earlier in &view.earlier {
        let (_, did, quality) = settled(&earlier.was);
        let by = helper(plan, &earlier.by, here).map_or_else(String::new, |by| format!(" by {by}"));
        notes.push(format!(
            "{did} earlier{by}{quality}: {}",
            shown(&earlier.was, item).join(". ")
        ));
    }
    if first.text != item.text {
        notes.push(format!("First said: {}", first.text));
    }
    if let Some(check) = &first.check
        && first.check != item.check
    {
        notes.push(format!("First check: {check}"));
    }
    let added = view.added_by.as_ref().map_or("", |_| ", added");
    let mut line = format!("{label}{added}: {} ({})", item.text, item.id);
    for note in notes {
        line.push_str(". ");
        line.push_str(&note);
    }
    line
}

fn settled(state: &Settled) -> (&'static str, &'static str, &'static str) {
    match state {
        Settled::Dropped { .. } => ("dropped", "Dropped", ""),
        Settled::Done { proof, .. } if proof.failing() => {
            ("done", "Ticked", ", with a failing check")
        }
        Settled::Done { proof, .. } if proof.checked() => ("done", "Ticked", ""),
        Settled::Done { .. } => ("done", "Ticked", ", not checked"),
    }
}

fn shown(state: &Settled, now: &Item) -> Vec<String> {
    let (proof, of) = match state {
        Settled::Done { proof, of } => (proof, of),
        Settled::Dropped { why } => {
            return vec![
                why.as_ref()
                    .map_or_else(|| "No reason given".into(), Line::to_string),
            ];
        }
    };
    let checked = proof.checked();
    let mut notes: Vec<String> = proof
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
        .collect();
    if of.text != now.text {
        notes.push(format!("Ticked when it said: {}", of.text));
    }
    if of.check != now.check {
        notes.push(match &of.check {
            Some(check) => format!("Ticked when the check was: {check}"),
            None => "Ticked when it had no check".into(),
        });
    }
    notes
}

use crate::panels::Group;
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    mem,
};
use voyager_contract::{
    Layout, Placement, VesselId,
    bus::{
        Dropped, Earlier, Entry, Finished, Item, ItemId, ItemState, ItemView, Line, PlanId,
        PlanView, Say, Sender, SessionName, Settled, Step, Unfinished,
    },
};

const LATEST: usize = 10;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum Author {
    Voyager,
    Vessel(SessionName, String),
}

impl From<&Sender> for Author {
    fn from(sender: &Sender) -> Self {
        match sender {
            Sender::Voyager => Self::Voyager,
            Sender::Vessel(sender) => Self::Vessel(sender.session.clone(), sender.vessel.0.clone()),
        }
    }
}

#[derive(Debug)]
struct Held {
    number: u64,
    plan: PlanView,
    senders: Vec<Sender>,
}

#[derive(Debug, Default)]
pub(super) struct Plans(HashMap<PlanId, Held>);

impl Plans {
    pub(super) fn permits(&self, entry: &Entry, here: &SessionName) -> Result<(), String> {
        let held = self.0.get(entry.say.plan()).map(|held| &held.plan);
        match &entry.say {
            Say::Plan { id, items, .. } => match held {
                Some(held) if held.finished.is_some() => {
                    let theirs = if Author::from(&held.owner) == Author::from(&entry.from) {
                        String::new()
                    } else {
                        format!(" belongs to {} and", who(&held.owner, here))
                    };
                    Err(format!(
                        "Plan \"{id}\"{theirs} is finished. Pick another id for new work, or go on with that plan by sending change or a step"
                    ))
                }
                Some(held) if Author::from(&held.owner) != Author::from(&entry.from) => {
                    Err(format!(
                        "Plan \"{id}\" belongs to {}. Send take for it first, or pick another id",
                        who(&held.owner, here)
                    ))
                }
                _ => once_each(items.iter().map(|item| &item.id)),
            },
            Say::Change { plan, add, drop } => {
                if add.is_empty() && drop.is_empty() {
                    return Err("This change adds nothing and drops nothing".into());
                }
                let taken = |item: &&Item| {
                    held.is_some_and(|held| {
                        held.items
                            .iter()
                            .any(|view| view.item.id == item.id && !is_dropped(view))
                    })
                };
                if let Some(item) = add.iter().find(taken) {
                    return Err(format!(
                        "Plan \"{plan}\" already has item \"{}\"; pick another id",
                        item.id
                    ));
                }
                let added = add.iter().map(|item| &item.id);
                once_each(added.chain(drop.iter().map(|dropped| &dropped.item)))
            }
            Say::Step { .. } | Say::Finish { .. } | Say::Take { .. } => Ok(()),
        }
    }

    pub(super) fn apply(&mut self, entry: &Entry) -> Result<(), String> {
        let from = &entry.from;
        let id = entry.say.plan();
        if let Say::Plan {
            title,
            items,
            folder,
            ..
        } = &entry.say
            && !self.0.contains_key(id)
        {
            let plan = PlanView {
                id: id.clone(),
                title: title.clone(),
                first_title: title.clone(),
                owner: from.clone(),
                taken_from: Vec::new(),
                placed: false,
                folder: folder.clone(),
                submitted_ms: entry.at_ms,
                changed_ms: entry.at_ms,
                finished: None,
                items: items.iter().map(|item| fresh(item, from)).collect(),
            };
            let held = Held {
                number: entry.id.number,
                plan,
                senders: vec![from.clone()],
            };
            self.0.insert(id.clone(), held);
            return Ok(());
        }
        let Some(Held {
            number,
            plan,
            senders,
        }) = self.0.get_mut(id)
        else {
            return Err(self.unknown(id));
        };
        let was_finished = plan.finished.is_some();
        match &entry.say {
            Say::Plan {
                title,
                items,
                folder,
                ..
            } => {
                plan.title.clone_from(title);
                plan.folder.clone_from(folder);
                plan.finished = None;
                plan.items = resubmitted(mem::take(&mut plan.items), items, from);
            }
            Say::Step { item, now, .. } => {
                let at = position(plan, item)?;
                let view = &mut plan.items[at];
                let state = match now {
                    Step::Done { proof } => ItemState::Settled(Settled::Done {
                        proof: proof.clone(),
                        of: view.item.clone(),
                    }),
                    Step::Started {} => ItemState::Unfinished(Unfinished::Started),
                    Step::Blocked { on } => {
                        ItemState::Unfinished(Unfinished::Blocked { on: on.clone() })
                    }
                    Step::Reopened { why } => ItemState::Unfinished(Unfinished::Open {
                        reopened: Some(why.clone()),
                    }),
                };
                if matches!(state, ItemState::Unfinished(_)) {
                    plan.finished = None;
                }
                put(view, state, from);
            }
            Say::Change { add, drop, .. } => change(plan, add, drop, from)?,
            Say::Finish { .. } => {
                plan.finished.get_or_insert_with(|| Finished {
                    at_ms: entry.at_ms,
                    by: from.clone(),
                });
            }
            Say::Take { .. } => {}
        }
        if Author::from(&plan.owner) == Author::from(from) {
            plan.owner = from.clone();
        } else if matches!(entry.say, Say::Plan { .. } | Say::Take { .. }) {
            plan.taken_from
                .push(mem::replace(&mut plan.owner, from.clone()));
        }
        plan.changed_ms = entry.at_ms;
        if !was_finished || plan.finished.is_none() {
            *number = entry.id.number;
        }
        if !senders.contains(from) {
            senders.push(from.clone());
        }
        Ok(())
    }

    pub(super) fn listed(&self, layout: &Layout, here: &SessionName) -> Vec<PlanView> {
        let latest_first = self.latest_first();
        let mut shown: HashSet<Author> = latest_first
            .iter()
            .filter(|held| held.plan.finished.is_none())
            .map(|held| Author::from(&held.plan.owner))
            .collect();
        latest_first
            .into_iter()
            .map(|held| &held.plan)
            .filter(|plan| {
                plan.finished.is_none()
                    || (shown.insert(Author::from(&plan.owner))
                        && placed(&plan.owner, layout, here))
            })
            .map(|plan| view(plan, layout, here))
            .collect()
    }

    pub(super) fn named(
        &self,
        wanted: &str,
        layout: &Layout,
        here: &SessionName,
    ) -> Result<(Vec<PlanView>, Vec<PlanId>), String> {
        let folded = wanted.to_lowercase();
        let is = |text: &str| text.to_lowercase() == folded;
        let called = |sender: &Sender| match renamed(sender, layout, here) {
            Sender::Voyager => "Voyager".to_owned(),
            Sender::Vessel(sender) => sender.name.map_or(sender.vessel.0, String::from),
        };
        let sent_it = |sender: &Sender| {
            is(&called(sender))
                || matches!(sender, Sender::Vessel(sender) if is(&sender.vessel.0)
                    || sender.name.as_ref().is_some_and(|name| is(name.as_str())))
        };
        let latest_first = self.latest_first();
        let mut found = Vec::new();
        let mut finished = 0;
        let mut more = Vec::new();
        for Held { plan, senders, .. } in &latest_first {
            if !is(plan.id.as_str()) {
                if !senders.iter().any(sent_it) {
                    continue;
                }
                if plan.finished.is_some() {
                    finished += 1;
                    if finished > LATEST {
                        more.push(plan.id.clone());
                        continue;
                    }
                }
            }
            found.push(view(plan, layout, here));
        }
        if !found.is_empty() {
            return Ok((found, more));
        }
        if latest_first.is_empty() {
            return Err("No plan has been sent yet".into());
        }
        let mut told = HashSet::new();
        let names: Vec<String> = latest_first
            .iter()
            .flat_map(|held| held.senders.iter().rev())
            .map(called)
            .filter(|name| told.insert(name.clone()))
            .collect();
        Err(format!(
            "No plan or agent is called \"{wanted}\". The names are {}",
            latest(&names)
        ))
    }

    fn latest_first(&self) -> Vec<&Held> {
        let mut held: Vec<&Held> = self.0.values().collect();
        held.sort_unstable_by_key(|held| Reverse(held.number));
        held
    }

    fn unknown(&self, id: &PlanId) -> String {
        let latest_first = self.latest_first();
        let ids: Vec<&str> = latest_first
            .iter()
            .map(|held| held.plan.id.as_str())
            .collect();
        if ids.is_empty() {
            format!("There is no plan \"{id}\"; no plan has been sent yet")
        } else {
            format!("There is no plan \"{id}\". The plans are {}", latest(&ids))
        }
    }
}

fn latest(names: &[impl AsRef<str>]) -> String {
    let (told, rest) = names.split_at(names.len().min(LATEST));
    let told: Vec<&str> = told.iter().map(AsRef::as_ref).collect();
    let told = told.join(", ");
    if rest.is_empty() {
        told
    } else {
        format!("{told} and {} more", rest.len())
    }
}

pub(super) fn who(sender: &Sender, here: &SessionName) -> String {
    match sender {
        Sender::Voyager => "Voyager".into(),
        Sender::Vessel(sender) => {
            let vessel = if &sender.session == here {
                sender.vessel.0.clone()
            } else {
                format!("{} in {}", sender.vessel.0, sender.session.0)
            };
            match &sender.name {
                Some(name) => format!("{name} ({vessel})"),
                None => vessel,
            }
        }
    }
}

pub(super) fn seat<'a>(layout: &'a Layout, vessel: &VesselId) -> Option<(&'a Placement, bool)> {
    layout
        .containers()
        .flat_map(|voyage| {
            let fleets = voyage.fleets.iter();
            let fleets = fleets.map(|fleet| (Group::of_fleet(fleet), fleet.closed));
            fleets
                .chain(Group::of_portals(voyage).map(|portals| (portals, false)))
                .map(|(group, closed)| (group, closed || voyage.closed))
        })
        .flat_map(|(group, closed)| {
            let seats = group.members.iter();
            seats.map(move |seat| (seat, !closed && group.placed(&seat.id)))
        })
        .filter(|(seat, _)| &seat.vessel == vessel)
        .max_by_key(|(_, placed)| *placed)
}

fn seated<'a>(
    sender: &Sender,
    layout: &'a Layout,
    here: &SessionName,
) -> Option<(&'a Placement, bool)> {
    match sender {
        Sender::Vessel(sender) if &sender.session == here => seat(layout, &sender.vessel),
        Sender::Vessel(_) | Sender::Voyager => None,
    }
}

fn placed(sender: &Sender, layout: &Layout, here: &SessionName) -> bool {
    matches!(sender, Sender::Voyager)
        || seated(sender, layout, here).is_some_and(|(_, placed)| placed)
}

fn renamed(sender: &Sender, layout: &Layout, here: &SessionName) -> Sender {
    let mut renamed = sender.clone();
    if let Sender::Vessel(vessel) = &mut renamed
        && let Some((seat, _)) = seated(sender, layout, here)
        && let Ok(name) = Line::try_from(seat.name.clone())
    {
        vessel.name = Some(name);
    }
    renamed
}

fn view(plan: &PlanView, layout: &Layout, here: &SessionName) -> PlanView {
    PlanView {
        owner: renamed(&plan.owner, layout, here),
        placed: placed(&plan.owner, layout, here),
        ..plan.clone()
    }
}

fn once_each<'a>(ids: impl IntoIterator<Item = &'a ItemId>) -> Result<(), String> {
    let mut seen = HashSet::new();
    for id in ids {
        if !seen.insert(id) {
            return Err(format!("Item \"{id}\" is in this entry twice"));
        }
    }
    Ok(())
}

fn fresh(item: &Item, by: &Sender) -> ItemView {
    ItemView {
        item: item.clone(),
        first: item.clone(),
        added_by: None,
        state: open(),
        by: by.clone(),
        earlier: Vec::new(),
    }
}

fn added(item: &Item, by: &Sender) -> ItemView {
    ItemView {
        added_by: Some(by.clone()),
        ..fresh(item, by)
    }
}

fn open() -> ItemState {
    ItemState::Unfinished(Unfinished::Open { reopened: None })
}

fn put(view: &mut ItemView, state: ItemState, by: &Sender) {
    let by = mem::replace(&mut view.by, by.clone());
    if let ItemState::Settled(was) = mem::replace(&mut view.state, state) {
        view.earlier.push(Earlier { was, by });
    }
}

fn is_dropped(view: &ItemView) -> bool {
    matches!(view.state, ItemState::Settled(Settled::Dropped { .. }))
}

fn revise(view: &mut ItemView, item: &Item, by: &Sender) {
    view.item = item.clone();
    if is_dropped(view) {
        put(view, open(), by);
    }
}

fn resubmitted(mut held: Vec<ItemView>, items: &[Item], by: &Sender) -> Vec<ItemView> {
    let mut sent = Vec::new();
    for item in items {
        match held.iter().position(|view| view.item.id == item.id) {
            Some(at) => {
                let mut view = held.remove(at);
                revise(&mut view, item, by);
                sent.push(view);
            }
            None => sent.push(added(item, by)),
        }
    }
    for view in &mut held {
        if matches!(view.state, ItemState::Unfinished(_)) {
            put(view, ItemState::Settled(Settled::Dropped { why: None }), by);
        }
    }
    sent.append(&mut held);
    sent
}

fn position(plan: &PlanView, id: &ItemId) -> Result<usize, String> {
    let ids: Vec<&str> = plan
        .items
        .iter()
        .map(|view| view.item.id.as_str())
        .collect();
    if let Some(at) = ids.iter().position(|held| *held == id.as_str()) {
        return Ok(at);
    }
    let listed = if ids.is_empty() {
        "it has no items".to_owned()
    } else {
        format!("its items are {}", ids.join(", "))
    };
    Err(format!(
        "Plan \"{}\" has no item \"{id}\"; {listed}",
        plan.id
    ))
}

fn change(plan: &mut PlanView, add: &[Item], drop: &[Dropped], by: &Sender) -> Result<(), String> {
    let places = drop.iter().map(|dropped| position(plan, &dropped.item));
    let places = places.collect::<Result<Vec<_>, _>>()?;
    for (at, dropped) in places.into_iter().zip(drop) {
        let why = Some(dropped.why.clone());
        let state = ItemState::Settled(Settled::Dropped { why });
        put(&mut plan.items[at], state, by);
    }
    if !add.is_empty() {
        plan.finished = None;
    }
    for item in add {
        match plan.items.iter_mut().find(|view| view.item.id == item.id) {
            Some(view) => revise(view, item, by),
            None => plan.items.push(added(item, by)),
        }
    }
    Ok(())
}

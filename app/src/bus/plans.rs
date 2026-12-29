use crate::panels::Group;
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    mem,
};
use voyager_contract::{
    Layout, Placement, VesselId,
    bus::{
        Dropped, EarlierDrop, Entry, Finished, Item, ItemId, ItemState, ItemView, Line, PlanId,
        PlanView, RouteName, Say, Sender, SessionName, Step,
    },
};

const NAMED_IN_A_REFUSAL: usize = 10;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum Author {
    Person,
    Voyager,
    Vessel(SessionName, String),
    Route(RouteName),
}

impl From<&Sender> for Author {
    fn from(sender: &Sender) -> Self {
        match sender {
            Sender::Person => Self::Person,
            Sender::Voyager => Self::Voyager,
            Sender::Vessel(sender) => Self::Vessel(sender.session.clone(), sender.vessel.0.clone()),
            Sender::Route(sender) => Self::Route(sender.route.clone()),
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Plans(HashMap<PlanId, (u64, PlanView)>);

impl Plans {
    pub(super) fn permits(&self, entry: &Entry, here: &SessionName) -> Result<(), String> {
        if let Say::Plan { id, .. } = &entry.say
            && let Some(held) = self.get(id)
            && Author::from(&held.owner) != Author::from(&entry.from)
        {
            return Err(format!(
                "Plan \"{id}\" belongs to {}. Send take for it first, or pick another id",
                who(&held.owner, here)
            ));
        }
        Ok(())
    }

    pub(super) fn apply(&self, entry: &Entry) -> Result<PlanView, String> {
        let from = &entry.from;
        let mut plan = match &entry.say {
            Say::Plan {
                id,
                title,
                items,
                folder,
            } => {
                once_each(items.iter().map(|item| &item.id))?;
                let held = self.get(id);
                PlanView {
                    id: id.clone(),
                    title: title.clone(),
                    owner: from.clone(),
                    placed: false,
                    folder: folder.clone(),
                    submitted_ms: held.map_or(entry.at_ms, |held| held.submitted_ms),
                    changed_ms: entry.at_ms,
                    finished: None,
                    items: match held {
                        Some(held) => resubmitted(&held.items, items, from),
                        None => items.iter().map(|item| fresh(item, from)).collect(),
                    },
                }
            }
            Say::Step { plan, item, now } => {
                let mut plan = self.existing(plan)?;
                if !matches!(now, Step::Done { .. }) {
                    plan.finished = None;
                }
                let state = match now {
                    Step::Started => ItemState::Started,
                    Step::Done { proof } => ItemState::Done {
                        proof: proof.clone(),
                    },
                    Step::Blocked { on } => ItemState::Blocked { on: on.clone() },
                    Step::Reopened { why } => ItemState::Open {
                        reopened: Some(why.clone()),
                    },
                };
                put(find(&mut plan, item)?, state, from);
                plan
            }
            Say::Change { plan, add, drop } => changed(self.existing(plan)?, add, drop, from)?,
            Say::Finish { plan } => {
                let mut plan = self.existing(plan)?;
                plan.finished.get_or_insert_with(|| Finished {
                    at_ms: entry.at_ms,
                    by: from.clone(),
                });
                plan
            }
            Say::Take { plan } => {
                let mut plan = self.existing(plan)?;
                plan.owner = from.clone();
                plan
            }
        };
        plan.changed_ms = entry.at_ms;
        Ok(plan)
    }

    pub(super) fn keep(&mut self, number: u64, plan: PlanView) {
        let number = match self.0.get(&plan.id) {
            Some((ended, held)) if held.finished.is_some() && plan.finished.is_some() => *ended,
            _ => number,
        };
        self.0.insert(plan.id.clone(), (number, plan));
    }

    pub(super) fn read(
        &self,
        layout: &Layout,
        here: &SessionName,
        named: Option<&str>,
    ) -> Result<Vec<PlanView>, String> {
        let latest_first = self.latest_first();
        let Some(wanted) = named else {
            let open = |plan: &PlanView| plan.finished.is_none();
            let mut shown: HashSet<Author> = latest_first
                .iter()
                .filter(|plan| open(plan))
                .map(|plan| Author::from(&plan.owner))
                .collect();
            return Ok(latest_first
                .into_iter()
                .filter(|plan| open(plan) || shown.insert(Author::from(&plan.owner)))
                .map(|plan| view(plan, layout, here))
                .filter(|plan| open(plan) || plan.placed)
                .collect());
        };
        let folded = wanted.to_lowercase();
        let is = |text: &str| text.to_lowercase() == folded;
        let mut names = Vec::new();
        let mut found = Vec::new();
        for held in latest_first {
            let shown = view(held, layout, here);
            let owned_by_it = match (&held.owner, &shown.owner) {
                (Sender::Vessel(saved), Sender::Vessel(current)) => {
                    is(&current.vessel.0)
                        || [&saved.name, &current.name]
                            .into_iter()
                            .flatten()
                            .any(|name| is(name.as_str()))
                }
                (Sender::Voyager, _) => is("voyager"),
                _ => false,
            };
            names.push(match &shown.owner {
                Sender::Vessel(sender) => sender
                    .name
                    .as_ref()
                    .map_or_else(|| sender.vessel.0.clone(), ToString::to_string),
                other => who(other, here),
            });
            if owned_by_it || is(held.id.as_str()) {
                found.push(shown);
            }
        }
        if !found.is_empty() {
            Ok(found)
        } else if names.is_empty() {
            Err("No plan has been sent yet".into())
        } else {
            let mut told = HashSet::new();
            names.retain(|name| told.insert(name.clone()));
            Err(format!(
                "No plan or agent is called \"{wanted}\". The names are {}",
                latest(&names)
            ))
        }
    }

    fn latest_first(&self) -> Vec<&PlanView> {
        let mut held: Vec<&(u64, PlanView)> = self.0.values().collect();
        held.sort_unstable_by_key(|(number, _)| Reverse(*number));
        held.into_iter().map(|(_, plan)| plan).collect()
    }

    fn get(&self, id: &PlanId) -> Option<&PlanView> {
        self.0.get(id).map(|(_, plan)| plan)
    }

    fn existing(&self, id: &PlanId) -> Result<PlanView, String> {
        self.get(id).cloned().ok_or_else(|| {
            let ids: Vec<&str> = self
                .latest_first()
                .into_iter()
                .map(|plan| plan.id.as_str())
                .collect();
            if ids.is_empty() {
                format!("There is no plan \"{id}\"; no plan has been sent yet")
            } else {
                format!("There is no plan \"{id}\". The plans are {}", latest(&ids))
            }
        })
    }
}

fn latest(names: &[impl AsRef<str>]) -> String {
    let (told, rest) = names.split_at(names.len().min(NAMED_IN_A_REFUSAL));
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
        Sender::Person => "the person".into(),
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
        Sender::Route(sender) => format!("route {}", sender.route),
    }
}

pub(super) fn seat<'a>(layout: &'a Layout, vessel: &VesselId) -> Option<(&'a Placement, bool)> {
    layout
        .containers()
        .flat_map(|voyage| {
            let fleets = voyage.fleets.iter().map(Group::of_fleet);
            fleets.chain(Group::of_portals(voyage))
        })
        .flat_map(|group| {
            let seats = group.members.iter();
            seats.map(move |seat| (seat, group.placed(&seat.id)))
        })
        .filter(|(seat, _)| &seat.vessel == vessel)
        .max_by_key(|(_, placed)| *placed)
}

fn view(plan: &PlanView, layout: &Layout, here: &SessionName) -> PlanView {
    let mut view = plan.clone();
    view.placed = match &mut view.owner {
        Sender::Vessel(sender) if &sender.session == here => match seat(layout, &sender.vessel) {
            Some((seat, placed)) => {
                if let Ok(name) = Line::try_from(seat.name.clone()) {
                    sender.name = Some(name);
                }
                placed
            }
            None => false,
        },
        Sender::Vessel(_) => false,
        Sender::Person | Sender::Voyager | Sender::Route(_) => true,
    };
    view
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
        id: item.id.clone(),
        text: item.text.clone(),
        first_text: None,
        check: item.check.clone(),
        added_by: None,
        state: ItemState::Open { reopened: None },
        by: by.clone(),
        earlier_drops: Vec::new(),
    }
}

fn added(item: &Item, by: &Sender) -> ItemView {
    ItemView {
        added_by: Some(by.clone()),
        ..fresh(item, by)
    }
}

fn put(item: &mut ItemView, state: ItemState, by: &Sender) {
    let earlier = mem::replace(&mut item.by, by.clone());
    if let ItemState::Dropped { why } = mem::replace(&mut item.state, state) {
        item.earlier_drops.push(EarlierDrop { why, by: earlier });
    }
}

fn revise(held: &mut ItemView, item: &Item, by: &Sender) {
    let text = mem::replace(&mut held.text, item.text.clone());
    let first = held.first_text.take().unwrap_or(text);
    held.first_text = (first != item.text).then_some(first);
    held.check.clone_from(&item.check);
    if matches!(held.state, ItemState::Dropped { .. }) {
        put(held, ItemState::Open { reopened: None }, by);
    }
}

fn resubmitted(held: &[ItemView], items: &[Item], by: &Sender) -> Vec<ItemView> {
    let sent = items
        .iter()
        .map(|item| match held.iter().find(|held| held.id == item.id) {
            Some(held) => {
                let mut held = held.clone();
                revise(&mut held, item, by);
                held
            }
            None => added(item, by),
        });
    let left_out = held
        .iter()
        .filter(|held| items.iter().all(|item| item.id != held.id))
        .map(|held| {
            let mut left = held.clone();
            if !matches!(
                left.state,
                ItemState::Done { .. } | ItemState::Dropped { .. }
            ) {
                put(&mut left, ItemState::Dropped { why: None }, by);
            }
            left
        });
    sent.chain(left_out).collect()
}

fn find<'a>(plan: &'a mut PlanView, id: &ItemId) -> Result<&'a mut ItemView, String> {
    let Some(index) = plan.items.iter().position(|item| &item.id == id) else {
        let ids: Vec<&str> = plan.items.iter().map(|item| item.id.as_str()).collect();
        let listed = if ids.is_empty() {
            "it has no items".to_owned()
        } else {
            format!("its items are {}", ids.join(", "))
        };
        return Err(format!(
            "Plan \"{}\" has no item \"{id}\"; {listed}",
            plan.id
        ));
    };
    Ok(&mut plan.items[index])
}

fn changed(
    mut plan: PlanView,
    add: &[Item],
    drop: &[Dropped],
    by: &Sender,
) -> Result<PlanView, String> {
    once_each(
        add.iter()
            .map(|item| &item.id)
            .chain(drop.iter().map(|dropped| &dropped.item)),
    )?;
    if !add.is_empty() {
        plan.finished = None;
    }
    for item in add {
        match plan.items.iter_mut().find(|held| held.id == item.id) {
            Some(held) if matches!(held.state, ItemState::Dropped { .. }) => {
                revise(held, item, by);
            }
            Some(_) => {
                return Err(format!(
                    "Plan \"{}\" already has item \"{}\"; pick another id",
                    plan.id, item.id
                ));
            }
            None => plan.items.push(added(item, by)),
        }
    }
    for dropped in drop {
        let state = ItemState::Dropped {
            why: Some(dropped.why.clone()),
        };
        put(find(&mut plan, &dropped.item)?, state, by);
    }
    Ok(plan)
}

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use voyager_contract::{
    Layout, Placement, VesselId,
    bus::{
        Dropped, Entry, Item, ItemId, ItemState, ItemView, Line, PlanId, PlanView, RouteName, Say,
        Sender, SessionName, Step,
    },
};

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
pub(super) struct Plans {
    oldest_first: BTreeMap<u64, PlanView>,
    turns: HashMap<PlanId, u64>,
}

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
                    owner: entry.from.clone(),
                    placed: false,
                    folder: folder.clone(),
                    submitted_ms: held.map_or(entry.at_ms, |held| held.submitted_ms),
                    changed_ms: entry.at_ms,
                    finished_ms: None,
                    items: match held {
                        Some(held) => resubmitted(&held.items, items),
                        None => items.iter().map(|item| fresh(item, false)).collect(),
                    },
                }
            }
            Say::Step { plan, item, now } => {
                let mut plan = self.existing(plan)?;
                find(&mut plan, item)?.state = match now {
                    Step::Started => ItemState::Started,
                    Step::Done { proof } => ItemState::Done {
                        proof: proof.clone(),
                        by: entry.from.clone(),
                    },
                    Step::Blocked { on } => ItemState::Blocked { on: on.clone() },
                    Step::Reopened { why } => ItemState::Open {
                        reopened: Some(why.clone()),
                    },
                };
                plan
            }
            Say::Change { plan, add, drop } => changed(self.existing(plan)?, add, drop)?,
            Say::Finish { plan } => {
                let mut plan = self.existing(plan)?;
                plan.finished_ms.get_or_insert(entry.at_ms);
                plan
            }
            Say::Take { plan } => {
                let mut plan = self.existing(plan)?;
                plan.owner = entry.from.clone();
                plan
            }
        };
        plan.changed_ms = entry.at_ms;
        Ok(plan)
    }

    pub(super) fn keep(&mut self, plan: PlanView) {
        let turn = self
            .oldest_first
            .last_key_value()
            .map_or(0, |(latest, _)| latest + 1);
        if let Some(earlier) = self.turns.insert(plan.id.clone(), turn) {
            self.oldest_first.remove(&earlier);
        }
        self.oldest_first.insert(turn, plan);
    }

    pub(super) fn read(
        &self,
        layout: &Layout,
        here: &SessionName,
        named: Option<&str>,
    ) -> Result<Vec<PlanView>, String> {
        let latest_first = self.oldest_first.values().rev();
        let Some(wanted) = named else {
            let mut owners = HashSet::new();
            return Ok(latest_first
                .filter(|plan| owners.insert(Author::from(&plan.owner)))
                .map(|plan| view(plan, layout, here))
                .filter(|plan| plan.placed || plan.finished_ms.is_none())
                .collect());
        };
        let folded = wanted.to_lowercase();
        let is = |text: &str| text.to_lowercase() == folded;
        let mut names = BTreeSet::new();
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
            names.insert(match &shown.owner {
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
            let names: Vec<String> = names.into_iter().collect();
            Err(format!(
                "No plan or agent is called \"{wanted}\". The names are {}",
                names.join(", ")
            ))
        }
    }

    fn get(&self, id: &PlanId) -> Option<&PlanView> {
        self.oldest_first.get(self.turns.get(id)?)
    }

    fn existing(&self, id: &PlanId) -> Result<PlanView, String> {
        self.get(id).cloned().ok_or_else(|| {
            let ids: Vec<&str> = self
                .oldest_first
                .values()
                .map(|plan| plan.id.as_str())
                .collect();
            if ids.is_empty() {
                format!("There is no plan \"{id}\"; no plan has been sent yet")
            } else {
                format!(
                    "There is no plan \"{id}\". The plans are {}",
                    ids.join(", ")
                )
            }
        })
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

pub(super) fn placement<'a>(layout: &'a Layout, vessel: &VesselId) -> Option<&'a Placement> {
    layout
        .containers()
        .flat_map(|voyage| {
            voyage
                .fleets
                .iter()
                .flat_map(|fleet| &fleet.placements)
                .chain(&voyage.portals)
        })
        .find(|placement| &placement.vessel == vessel)
}

fn view(plan: &PlanView, layout: &Layout, here: &SessionName) -> PlanView {
    let mut view = plan.clone();
    view.placed = true;
    if let Sender::Vessel(sender) = &mut view.owner {
        let resident = &sender.session == here;
        match placement(layout, &sender.vessel).filter(|_| resident) {
            Some(placed) => {
                if let Ok(name) = Line::try_from(placed.name.clone()) {
                    sender.name = Some(name);
                }
            }
            None => view.placed = false,
        }
    }
    if view.finished_ms.is_some() {
        for item in &mut view.items {
            if matches!(
                item.state,
                ItemState::Open { .. } | ItemState::Started | ItemState::Blocked { .. }
            ) {
                item.state = ItemState::NeverDone;
            }
        }
    }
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

fn fresh(item: &Item, added: bool) -> ItemView {
    ItemView {
        id: item.id.clone(),
        text: item.text.clone(),
        first_text: None,
        check: item.check.clone(),
        added,
        state: ItemState::Open { reopened: None },
    }
}

fn revised(held: &ItemView, item: &Item) -> ItemView {
    let first = held.first_text.clone().unwrap_or_else(|| held.text.clone());
    ItemView {
        id: item.id.clone(),
        text: item.text.clone(),
        first_text: (first != item.text).then_some(first),
        check: item.check.clone(),
        added: held.added,
        state: match &held.state {
            ItemState::Dropped { .. } => ItemState::Open { reopened: None },
            state => state.clone(),
        },
    }
}

fn resubmitted(held: &[ItemView], items: &[Item]) -> Vec<ItemView> {
    let sent = items
        .iter()
        .map(|item| match held.iter().find(|held| held.id == item.id) {
            Some(held) => revised(held, item),
            None => fresh(item, true),
        });
    let left_out = held
        .iter()
        .filter(|held| items.iter().all(|item| item.id != held.id))
        .map(|held| {
            let mut left = held.clone();
            if !matches!(left.state, ItemState::Dropped { .. }) {
                left.state = ItemState::Dropped { why: None };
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

fn changed(mut plan: PlanView, add: &[Item], drop: &[Dropped]) -> Result<PlanView, String> {
    once_each(
        add.iter()
            .map(|item| &item.id)
            .chain(drop.iter().map(|dropped| &dropped.item)),
    )?;
    for item in add {
        match plan.items.iter_mut().find(|held| held.id == item.id) {
            Some(held) if matches!(held.state, ItemState::Dropped { .. }) => {
                *held = revised(held, item);
            }
            Some(_) => {
                return Err(format!(
                    "Plan \"{}\" already has item \"{}\"; pick another id",
                    plan.id, item.id
                ));
            }
            None => plan.items.push(fresh(item, true)),
        }
    }
    for dropped in drop {
        find(&mut plan, &dropped.item)?.state = ItemState::Dropped {
            why: Some(dropped.why.clone()),
        };
    }
    Ok(plan)
}

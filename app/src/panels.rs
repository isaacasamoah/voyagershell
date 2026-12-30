mod name;

pub(crate) use name::Name;
use std::collections::BTreeSet;
use voyager_contract::{
    Axis, Fleet, Layout, Placement, PlacementId, PlacementInsertion, PlacementOwner, PortalLayout,
    Side, Split, SplitShare, Vessel, VesselId, Voyage, WorkspaceView, place::Place,
};

pub(crate) fn apply(layout: &mut Layout, action: voyager_contract::Action) -> Result<(), String> {
    use voyager_contract::{Action, Arrangement, SplitChild};
    match action {
        Action::SaveArrangement { owner, name } => {
            let name: String = Name::new(name.trim())
                .ok_or("A layout name must contain 1 to 128 bytes")?
                .into();
            let current = group(layout, &owner)?;
            let saved = Arrangement {
                owner: owner.clone(),
                name: name.clone(),
                root: visible(current.root, current.members),
            };
            if let Some(existing) = layout
                .arrangements
                .iter_mut()
                .find(|item| item.owner == owner && item.name == name)
            {
                *existing = saved;
            } else {
                layout.arrangements.push(saved);
            }
        }
        Action::LoadArrangement { owner, name } => {
            let root = layout
                .arrangements
                .iter()
                .find(|item| item.owner == owner && item.name == name.trim())
                .ok_or("Saved layout not found for this arrangement")?
                .root
                .clone();
            validate_tree(&root, group(layout, &owner)?.members, &layout.vessels)?;
            let current = group_mut(layout, &owner)?;
            for panel in current.members.iter_mut() {
                if contains(&root, &panel.id) {
                    panel.hidden = false;
                }
            }
            *current.root = root;
            repair_maximized(current);
        }
        Action::RemoveArrangement { owner, name } => {
            group(layout, &owner)?;
            let index = layout
                .arrangements
                .iter()
                .position(|saved| saved.owner == owner && saved.name == name.trim())
                .ok_or("Saved layout not found for this arrangement")?;
            layout.arrangements.remove(index);
        }
        Action::ResizePlacementSplit { owner, path, share } => {
            if path.len() > 128 {
                return Err("Split path exceeds 128 steps".into());
            }
            let mut node = group_mut(layout, &owner)?
                .root
                .as_mut()
                .ok_or("Split branch not found")?;
            for child in path {
                node = match (node, child) {
                    (Split::Branch { first, .. }, SplitChild::First) => first,
                    (Split::Branch { second, .. }, SplitChild::Second) => second,
                    _ => return Err("Split branch not found".into()),
                };
            }
            let Split::Branch { share: current, .. } = node else {
                return Err("Split branch not found".into());
            };
            *current = share;
        }
        Action::SetPlacementMaximized { id, maximized } => {
            let owner = owner_of(layout, &id)?;
            let current = group_mut(layout, &owner)?;
            let shown = visible(current.root, current.members);
            if !contains(&shown, &id)
                || (maximized && !matches!(shown, Some(Split::Branch { .. })))
                || (!maximized && current.maximized.as_ref() != Some(&id))
            {
                return Err("Panel cannot change maximization".into());
            }
            *current.maximized = maximized.then_some(id);
        }
        Action::SetPlacementHidden { id, hidden } => {
            let owner = owner_of(layout, &id)?;
            let current = group_mut(layout, &owner)?;
            if !contains(current.root, &id) {
                return Err("Panel is not in this layout".into());
            }
            current
                .members
                .iter_mut()
                .find(|panel| panel.id == id)
                .ok_or("Panel not found")?
                .hidden = hidden;
            repair_maximized(current);
        }
        Action::RemovePlacement { id } => {
            let owner = owner_of(layout, &id)?;
            let current = group_mut(layout, &owner)?;
            if !contains(current.root, &id) {
                return Err("Panel is not in this layout".into());
            }
            let root = current.root.take().ok_or("Panel layout is empty")?;
            *current.root = remove_leaf(root, &id).0;
            let empty = visible(current.root, current.members).is_none();
            repair_maximized(current);
            if let PlacementOwner::Portals { voyage } = owner
                && empty
                && let Some(column) = layout
                    .containers_mut()
                    .find(|item| item.id == voyage)
                    .and_then(|item| item.portal_layout.as_mut())
            {
                column.visible = false;
            }
        }
        Action::MovePlacement { id, target, side } => {
            let owner = owner_of(layout, &id)?;
            if owner_of(layout, &target)? != owner {
                return Err("Panels must belong to the same arrangement".into());
            }
            let current = group_mut(layout, &owner)?;
            let shown = visible(current.root, current.members);
            if !contains(&shown, &id) || !contains(&shown, &target) {
                return Err("Panel placement is not visible in this arrangement".into());
            }
            if id == target {
                return Ok(());
            }
            let root = current.root.clone().ok_or("Panel layout is empty")?;
            let (root, _) = remove_leaf(root, &id);
            let mut root = root.ok_or("Panel has no destination")?;
            if !insert_leaf(&mut root, &target, &id, side) {
                return Err("Panel destination changed".into());
            }
            *current.root = Some(root);
            repair_maximized(current);
        }
        Action::ReopenPlacement {
            id,
            destination: voyager_contract::ContentDestination::Placement { owner, insertion },
        } => {
            let source = owner_of(layout, &id)?;
            if source != owner {
                let same_voyage = matches!((&source, &owner),
                    (PlacementOwner::Fleet { id: source }, PlacementOwner::Fleet { id: target })
                        if layout.containers().any(|voyage|
                            voyage.fleets.iter().any(|fleet| &fleet.id == source)
                                && voyage.fleets.iter().any(|fleet| &fleet.id == target)));
                if !same_voyage {
                    return Err("Panel must remain in its Voyage and arrangement kind".into());
                }
            }
            let current = group(layout, &source)?;
            if contains(&visible(current.root, current.members), &id) {
                return Err("Panel is already placed in its arrangement".into());
            }
            insertion_cwd(layout, &owner, &insertion)?;
            let current = group_mut(layout, &source)?;
            let index = current
                .members
                .iter()
                .position(|panel| panel.id == id)
                .ok_or("Panel not found")?;
            let mut panel = current.members.remove(index);
            panel.hidden = false;
            if let Some(root) = current.root.take() {
                *current.root = remove_leaf(root, &id).0;
            }
            repair_maximized(current);
            if source != owner {
                for saved in layout
                    .arrangements
                    .iter_mut()
                    .filter(|saved| saved.owner == source)
                {
                    if let Some(root) = saved.root.take() {
                        saved.root = remove_leaf(root, &id).0;
                    }
                }
            }
            let group = group_mut(layout, &owner)?;
            insert(group, &owner, insertion, panel, Maximize::Clear)?;
        }
        Action::RevealPlacement { id } => {
            let owner = bring_up(layout, &id)?;
            go_to(layout, &owner)?;
        }
        Action::SetPortalPresentation {
            voyage,
            visible,
            mode,
            width,
        } => {
            if visible.is_none() && mode.is_none() && width.is_none() {
                return Err("No Portal presentation change was supplied".into());
            }
            if width.is_some_and(|width| width == 0 || width > 4096) {
                return Err("Portal width must be between 1 and 4096".into());
            }
            let column = layout
                .containers_mut()
                .find(|item| item.id == voyage)
                .and_then(|item| item.portal_layout.as_mut())
                .ok_or("Portal arrangement not found")?;
            if let Some(visible) = visible {
                column.visible = visible;
            }
            if let Some(mode) = mode {
                column.mode = mode;
            }
            if let Some(width) = width {
                column.width = width;
            }
        }
        _ => return Err("Unsupported panel action".into()),
    }
    Ok(())
}

fn voyage_of<'a>(layout: &'a Layout, owner: &PlacementOwner) -> Result<&'a Voyage, String> {
    layout
        .containers()
        .find(|voyage| match owner {
            PlacementOwner::Fleet { id } => voyage.fleets.iter().any(|fleet| &fleet.id == id),
            PlacementOwner::Portals { voyage: id } => &voyage.id == id,
        })
        .ok_or_else(|| "Panel owner not found".into())
}

pub(crate) fn bring_up(layout: &mut Layout, id: &PlacementId) -> Result<PlacementOwner, String> {
    let owner = owner_of(layout, id)?;
    let current = group_mut(layout, &owner)?;
    current
        .members
        .iter_mut()
        .find(|panel| &panel.id == id)
        .ok_or("Panel not found")?
        .hidden = false;
    if !contains(current.root, id) {
        let leaf = Split::Leaf {
            placement: id.clone(),
        };
        *current.root = Some(match current.root.take() {
            None => leaf,
            Some(root) => Split::Branch {
                axis: if matches!(owner, PlacementOwner::Fleet { .. }) {
                    Axis::Horizontal
                } else {
                    Axis::Vertical
                },
                share: SplitShare::default(),
                first: Box::new(root),
                second: Box::new(leaf),
            },
        });
    }
    if current.maximized.as_ref() != Some(id) {
        *current.maximized = None;
    }
    repair_maximized(current);
    if let PlacementOwner::Portals { voyage } = &owner {
        layout
            .containers_mut()
            .find(|item| &item.id == voyage)
            .and_then(|item| item.portal_layout.as_mut())
            .ok_or("Portal arrangement not found")?
            .visible = true;
    }
    Ok(owner)
}

fn go_to(layout: &mut Layout, owner: &PlacementOwner) -> Result<(), String> {
    let id = voyage_of(layout, owner)?.id.clone();
    let voyage = layout
        .containers_mut()
        .find(|voyage| voyage.id == id)
        .ok_or("Panel Voyage not found")?;
    voyage.closed = false;
    if let PlacementOwner::Fleet { id } = owner
        && let Some(fleet) = voyage.fleets.iter_mut().find(|fleet| &fleet.id == id)
    {
        fleet.closed = false;
    }
    if layout.home.as_ref().is_some_and(|home| home.id == id) {
        layout.view = WorkspaceView::Home;
        return Ok(());
    }
    let voyage = voyage_of(layout, owner)?;
    let mut open = voyage.fleets.iter().filter(|fleet| !fleet.closed);
    let fleet = match owner {
        PlacementOwner::Fleet { id } => Some(id.clone()),
        PlacementOwner::Portals { .. } => layout
            .selected_fleet
            .clone()
            .filter(|id| open.clone().any(|fleet| &fleet.id == id))
            .or_else(|| open.next().map(|fleet| fleet.id.clone())),
    };
    layout.selected_voyage = Some(id);
    layout.selected_fleet = fleet;
    layout.view = WorkspaceView::Fleet;
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) struct Group<'a> {
    pub members: &'a [Placement],
    pub root: &'a Option<Split>,
    pub maximized: &'a Option<PlacementId>,
}

impl<'a> Group<'a> {
    pub(crate) fn of_fleet(fleet: &'a Fleet) -> Self {
        Self {
            members: &fleet.placements,
            root: &fleet.root,
            maximized: &fleet.maximized_placement,
        }
    }

    pub(crate) fn of_portals(voyage: &'a Voyage) -> Option<Self> {
        voyage.portal_layout.as_ref().map(|presentation| Self {
            members: &voyage.portals,
            root: &presentation.root,
            maximized: &presentation.maximized_placement,
        })
    }

    pub(crate) fn placed(self, id: &PlacementId) -> bool {
        contains(self.root, id)
    }

    pub(crate) fn shown(self, id: &PlacementId) -> bool {
        self.placed(id)
            && self
                .members
                .iter()
                .any(|panel| &panel.id == id && !panel.hidden)
    }

    pub(crate) fn on_screen(self, id: &PlacementId) -> bool {
        self.shown(id)
            && self
                .maximized
                .as_ref()
                .is_none_or(|selected| selected == id)
    }
}

pub(crate) struct GroupMut<'a> {
    pub members: &'a mut Vec<Placement>,
    pub root: &'a mut Option<Split>,
    pub maximized: &'a mut Option<PlacementId>,
}

pub(crate) fn group<'a>(layout: &'a Layout, owner: &PlacementOwner) -> Result<Group<'a>, String> {
    for voyage in layout.containers() {
        match owner {
            PlacementOwner::Fleet { id } => {
                if let Some(fleet) = voyage.fleets.iter().find(|fleet| &fleet.id == id) {
                    return Ok(Group::of_fleet(fleet));
                }
            }
            PlacementOwner::Portals { voyage: id } if &voyage.id == id => {
                return Group::of_portals(voyage)
                    .ok_or_else(|| "Portal arrangement is unavailable".into());
            }
            _ => (),
        }
    }
    Err("Panel arrangement not found".into())
}

pub(crate) fn group_mut<'a>(
    layout: &'a mut Layout,
    owner: &PlacementOwner,
) -> Result<GroupMut<'a>, String> {
    for voyage in layout.containers_mut() {
        match owner {
            PlacementOwner::Fleet { id } => {
                if let Some(fleet) = voyage.fleets.iter_mut().find(|fleet| &fleet.id == id) {
                    return Ok(GroupMut {
                        members: &mut fleet.placements,
                        root: &mut fleet.root,
                        maximized: &mut fleet.maximized_placement,
                    });
                }
            }
            PlacementOwner::Portals { voyage: id } if &voyage.id == id => {
                let presentation = voyage
                    .portal_layout
                    .as_mut()
                    .ok_or("Portal arrangement is unavailable")?;
                return Ok(GroupMut {
                    members: &mut voyage.portals,
                    root: &mut presentation.root,
                    maximized: &mut presentation.maximized_placement,
                });
            }
            _ => (),
        }
    }
    Err("Panel arrangement not found".into())
}

pub(crate) fn owner_of(layout: &Layout, id: &PlacementId) -> Result<PlacementOwner, String> {
    for voyage in layout.containers() {
        for fleet in &voyage.fleets {
            if fleet.placements.iter().any(|panel| &panel.id == id) {
                return Ok(PlacementOwner::Fleet {
                    id: fleet.id.clone(),
                });
            }
        }
        if voyage.portals.iter().any(|panel| &panel.id == id) {
            return Ok(PlacementOwner::Portals {
                voyage: voyage.id.clone(),
            });
        }
    }
    Err("Panel not found".into())
}

pub(crate) fn owners(layout: &Layout) -> Vec<PlacementOwner> {
    layout
        .containers()
        .flat_map(|voyage| {
            voyage
                .fleets
                .iter()
                .map(|fleet| PlacementOwner::Fleet {
                    id: fleet.id.clone(),
                })
                .chain(std::iter::once(PlacementOwner::Portals {
                    voyage: voyage.id.clone(),
                }))
        })
        .collect()
}

pub(crate) fn placement_of(
    layout: &Layout,
    vessel: &VesselId,
) -> Option<(PlacementOwner, PlacementId)> {
    owners(layout).into_iter().find_map(|owner| {
        let members = group(layout, &owner).ok()?.members;
        let panel = members.iter().find(|panel| &panel.vessel == vessel)?;
        Some((owner, panel.id.clone()))
    })
}

pub(crate) fn require_open(layout: &Layout, owner: &PlacementOwner) -> Result<(), String> {
    let open = layout.containers().any(|voyage| {
        !voyage.closed
            && match owner {
                PlacementOwner::Fleet { id } => voyage
                    .fleets
                    .iter()
                    .any(|fleet| &fleet.id == id && !fleet.closed),
                PlacementOwner::Portals { voyage: id } => &voyage.id == id,
            }
    });
    if open {
        return Ok(());
    }
    Err(match owner {
        PlacementOwner::Fleet { id } => format!("no open Fleet {}", id.0),
        PlacementOwner::Portals { voyage } => format!("no open Voyage {}", voyage.0),
    })
}

pub(crate) fn require_beside(
    layout: &Layout,
    owner: &PlacementOwner,
    insertion: &PlacementInsertion,
) -> Result<(), String> {
    let target = group(layout, owner)?;
    match insertion {
        PlacementInsertion::Beside { id, .. } if !target.shown(id) => {
            Err(no_visible_placement(owner, id))
        }
        _ => Ok(()),
    }
}

pub(crate) fn open_in(layout: &Layout, id: &PlacementId) -> Option<String> {
    let mut open = layout.containers().filter(|voyage| !voyage.closed);
    open.find_map(|voyage| {
        let mut fleets = voyage.fleets.iter().filter(|fleet| !fleet.closed);
        let fleet = fleets.find(|fleet| Group::of_fleet(fleet).shown(id));
        let portals = Group::of_portals(voyage).filter(|portals| portals.shown(id));
        fleet
            .map(|fleet| format!("the Fleet {}", fleet.name))
            .or_else(|| portals.map(|_| format!("the Portals of {}", voyage.name)))
    })
}

pub(crate) fn beside(layout: &Layout, vessel: &VesselId) -> Result<Place, String> {
    let (owner, id) =
        placement_of(layout, vessel).ok_or("This Vessel is no longer on the canvas")?;
    let shown = group(layout, &owner)?.shown(&id);
    Ok(match owner {
        PlacementOwner::Fleet { id: fleet } => Place::Fleet {
            id: fleet,
            beside: shown.then_some((Side::Right, id)),
        },
        PlacementOwner::Portals { voyage } => Place::Portal { voyage },
    })
}

pub(crate) fn open_beside(layout: &Layout, vessel: &VesselId) -> Result<Place, String> {
    let place = beside(layout, vessel)?;
    require_open(layout, &place.clone().into_parts().0)?;
    Ok(place)
}

pub(crate) fn closed_among(layout: &Layout, mut asked: Vec<VesselId>) -> Vec<VesselId> {
    for voyage in layout.containers().filter(|voyage| !voyage.closed) {
        let open = voyage.fleets.iter().filter(|fleet| !fleet.closed);
        for group in open.map(Group::of_fleet).chain(Group::of_portals(voyage)) {
            for panel in group.members.iter().filter(|panel| group.placed(&panel.id)) {
                asked.retain(|vessel| vessel != &panel.vessel);
            }
        }
    }
    asked
}

pub(crate) fn contains(root: &Option<Split>, id: &PlacementId) -> bool {
    root.as_ref().is_some_and(|root| contains_leaf(root, id))
}

fn contains_leaf(root: &Split, id: &PlacementId) -> bool {
    match root {
        Split::Leaf { placement } => placement == id,
        Split::Branch { first, second, .. } => {
            contains_leaf(first, id) || contains_leaf(second, id)
        }
    }
}

pub(crate) fn visible(root: &Option<Split>, members: &[Placement]) -> Option<Split> {
    fn prune(root: &Split, members: &[Placement]) -> Option<Split> {
        match root {
            Split::Leaf { placement } => members
                .iter()
                .any(|panel| &panel.id == placement && !panel.hidden)
                .then(|| root.clone()),
            Split::Branch {
                axis,
                share,
                first,
                second,
            } => match (prune(first, members), prune(second, members)) {
                (Some(first), Some(second)) => Some(Split::Branch {
                    axis: *axis,
                    share: *share,
                    first: Box::new(first),
                    second: Box::new(second),
                }),
                (Some(child), None) | (None, Some(child)) => Some(child),
                (None, None) => None,
            },
        }
    }
    root.as_ref().and_then(|root| prune(root, members))
}

pub(crate) fn discard(layout: &mut Layout, id: &PlacementId) -> Result<(), String> {
    let owner = owner_of(layout, id)?;
    if contains(group(layout, &owner)?.root, id) {
        apply(
            layout,
            voyager_contract::Action::RemovePlacement { id: id.clone() },
        )?;
    }
    let current = group_mut(layout, &owner)?;
    current.members.retain(|panel| &panel.id != id);
    repair_maximized(current);
    for saved in layout
        .arrangements
        .iter_mut()
        .filter(|saved| saved.owner == owner)
    {
        if let Some(root) = saved.root.take() {
            saved.root = remove_leaf(root, id).0;
        }
    }
    Ok(())
}

pub(crate) fn take(layout: &mut Layout, id: &PlacementId) -> Result<Placement, String> {
    let owner = owner_of(layout, id)?;
    let mut members = group(layout, &owner)?.members.iter();
    let panel = members.find(|panel| &panel.id == id);
    let mut panel = panel.ok_or("Panel not found")?.clone();
    panel.hidden = false;
    discard(layout, id)?;
    Ok(panel)
}

pub(crate) fn repair_maximized(group: GroupMut<'_>) {
    let shown = visible(group.root, group.members);
    if group
        .maximized
        .as_ref()
        .is_some_and(|id| !contains(&shown, id) || !matches!(shown, Some(Split::Branch { .. })))
    {
        *group.maximized = None;
    }
}

pub(crate) fn no_visible_placement(owner: &PlacementOwner, id: &PlacementId) -> String {
    let scope = match owner {
        PlacementOwner::Fleet { id } => format!("Fleet {}", id.0),
        PlacementOwner::Portals { voyage } => format!("Voyage {}", voyage.0),
    };
    format!("{scope} has no visible placement {}", id.0)
}

pub(crate) fn insertion_cwd(
    layout: &Layout,
    owner: &PlacementOwner,
    insertion: &PlacementInsertion,
) -> Result<String, String> {
    let target = group(layout, owner)?;
    let shown = visible(target.root, target.members);
    match insertion {
        PlacementInsertion::Empty if shown.is_none() => (),
        PlacementInsertion::Beside { id, .. } if contains(&shown, id) => {
            let content = target
                .members
                .iter()
                .find(|panel| &panel.id == id)
                .and_then(|panel| {
                    layout
                        .vessels
                        .iter()
                        .find(|content| content.id == panel.vessel)
                })
                .ok_or("Panel content not found")?;
            return Ok(content.cwd.clone());
        }
        PlacementInsertion::Beside { id, .. } => return Err(no_visible_placement(owner, id)),
        PlacementInsertion::Empty => return Err("Panel insertion target changed".into()),
    }
    let voyage = voyage_of(layout, owner)?;
    voyage
        .cwd
        .clone()
        .or_else(|| {
            voyage
                .fleets
                .iter()
                .flat_map(|fleet| &fleet.placements)
                .chain(&voyage.portals)
                .find_map(|panel| {
                    layout
                        .vessels
                        .iter()
                        .find(|content| content.id == panel.vessel)
                        .map(|content| content.cwd.clone())
                })
        })
        .ok_or_else(|| "Panel owner has no configured folder".into())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Maximize {
    Clear,
    Keep,
}

pub(crate) fn insert(
    group: GroupMut<'_>,
    owner: &PlacementOwner,
    insertion: PlacementInsertion,
    panel: Placement,
    maximize: Maximize,
) -> Result<(), String> {
    match insertion {
        PlacementInsertion::Beside { id, side } => {
            if !group
                .root
                .as_mut()
                .is_some_and(|root| insert_leaf(root, &id, &panel.id, side))
            {
                return Err("Panel insertion target changed".into());
            }
        }
        PlacementInsertion::Empty => {
            let leaf = Split::Leaf {
                placement: panel.id.clone(),
            };
            *group.root = Some(match group.root.take() {
                None => leaf,
                Some(root) => Split::Branch {
                    axis: if matches!(owner, PlacementOwner::Fleet { .. }) {
                        Axis::Horizontal
                    } else {
                        Axis::Vertical
                    },
                    share: SplitShare::default(),
                    first: Box::new(root),
                    second: Box::new(leaf),
                },
            });
        }
    }
    group.members.push(panel);
    if maximize == Maximize::Clear {
        *group.maximized = None;
    }
    Ok(())
}

pub(crate) fn default_name(members: &[Placement], type_id: &str) -> String {
    let base = if type_id == crate::vessel_type::AGENTS_TYPE {
        "Agents"
    } else {
        "Terminal"
    };
    let mut suffix = 1_u64;
    loop {
        let candidate = format!("{base} {suffix}");
        if members.iter().all(|panel| panel.name != candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

pub(crate) fn normalize(layout: &mut Layout) -> Result<(), String> {
    let contents = layout.vessels.clone();
    let mode = layout.canvas.portal_mode;
    fn width(node: &voyager_contract::canvas::Node) -> Option<u16> {
        use voyager_contract::canvas::{Node, Region, Size};
        match node {
            Node::Block {
                region: Region::Portals,
                size: Size::Fixed { pixels },
            } => Some(*pixels),
            Node::Row { children, .. } | Node::Column { children, .. } => {
                children.iter().find_map(width)
            }
            Node::Stack {
                selected, children, ..
            } => children.get(usize::from(*selected)).and_then(width),
            _ => None,
        }
    }
    let portal_width = width(&layout.canvas.root).unwrap_or(340);
    for voyage in layout.containers_mut() {
        if voyage.portal_layout.is_none() {
            let mut root = None;
            for (index, panel) in voyage.portals.iter().enumerate() {
                let leaf = Split::Leaf {
                    placement: panel.id.clone(),
                };
                root = Some(match root {
                    None => leaf,
                    Some(first) => Split::Branch {
                        axis: Axis::Vertical,
                        share: SplitShare::try_from(
                            (index * 10000 / (index + 1)).clamp(1, 9999) as u16
                        )
                        .unwrap_or_default(),
                        first: Box::new(first),
                        second: Box::new(leaf),
                    },
                });
            }
            voyage.portal_layout = Some(PortalLayout {
                visible: root.is_some(),
                root,
                mode,
                width: portal_width,
                ..PortalLayout::default()
            });
        }
        if let Some(cwd) = &voyage.cwd
            && !std::path::Path::new(cwd).is_absolute()
        {
            return Err("Stored Voyage folder must be absolute".into());
        }
        for members in voyage
            .fleets
            .iter_mut()
            .map(|fleet| &mut fleet.placements)
            .chain(std::iter::once(&mut voyage.portals))
        {
            for index in 0..members.len() {
                if members[index].name.is_empty() {
                    let content = contents
                        .iter()
                        .find(|content| content.id == members[index].vessel)
                        .ok_or("Stored panel content is missing")?;
                    members[index].name = default_name(members, &content.type_id);
                }
            }
        }
    }
    validate(layout)
}

pub(crate) fn validate(layout: &Layout) -> Result<(), String> {
    let mut placements = BTreeSet::new();
    let mut vessel_ids = BTreeSet::new();
    for owner in owners(layout) {
        let current = group(layout, &owner)?;
        for panel in current.members {
            if !placements.insert(&panel.id.0) || !vessel_ids.insert(&panel.vessel.0) {
                return Err("Stored panel belongs to multiple arrangements".into());
            }
        }
        validate_tree(current.root, current.members, &layout.vessels)?;
        let shown = visible(current.root, current.members);
        if current
            .maximized
            .as_ref()
            .is_some_and(|id| !contains(&shown, id) || !matches!(shown, Some(Split::Branch { .. })))
        {
            return Err("Stored panel maximization is invalid".into());
        }
    }
    for voyage in layout.containers() {
        if voyage
            .portal_layout
            .as_ref()
            .is_some_and(|column| column.width == 0 || column.width > 4096)
        {
            return Err("Stored Portal width is invalid".into());
        }
    }
    Ok(())
}

pub(crate) fn validate_tree(
    root: &Option<Split>,
    members: &[Placement],
    contents: &[Vessel],
) -> Result<(), String> {
    fn check(
        root: &Split,
        members: &[Placement],
        contents: &[Vessel],
        seen: &mut BTreeSet<String>,
    ) -> Result<(), String> {
        match root {
            Split::Leaf { placement } => {
                let panel = members
                    .iter()
                    .find(|panel| &panel.id == placement)
                    .ok_or("Stored panel is outside its arrangement")?;
                if !seen.insert(placement.0.clone())
                    || !contents.iter().any(|content| content.id == panel.vessel)
                {
                    return Err("Stored panel is duplicated or its content is missing".into());
                }
            }
            Split::Branch { first, second, .. } => {
                check(first, members, contents, seen)?;
                check(second, members, contents, seen)?;
            }
        }
        Ok(())
    }
    if let Some(root) = root {
        check(root, members, contents, &mut BTreeSet::new())?;
    }
    Ok(())
}

pub(crate) fn remove_leaf(root: Split, id: &PlacementId) -> (Option<Split>, bool) {
    match root {
        Split::Leaf { placement } if &placement == id => (None, true),
        Split::Leaf { .. } => (Some(root), false),
        Split::Branch {
            axis,
            share,
            first,
            second,
        } => {
            let (first, removed) = remove_leaf(*first, id);
            let (second, removed) = if removed {
                (Some(*second), true)
            } else {
                remove_leaf(*second, id)
            };
            (
                match (first, second) {
                    (Some(first), Some(second)) => Some(Split::Branch {
                        axis,
                        share,
                        first: Box::new(first),
                        second: Box::new(second),
                    }),
                    (Some(child), None) | (None, Some(child)) => Some(child),
                    (None, None) => None,
                },
                removed,
            )
        }
    }
}

pub(crate) fn insert_leaf(
    root: &mut Split,
    target: &PlacementId,
    id: &PlacementId,
    side: Side,
) -> bool {
    match root {
        Split::Leaf { placement } if placement == target => {
            let (axis, before) = match side {
                Side::Left => (Axis::Horizontal, true),
                Side::Right => (Axis::Horizontal, false),
                Side::Top => (Axis::Vertical, true),
                Side::Bottom => (Axis::Vertical, false),
            };
            let source = Split::Leaf {
                placement: id.clone(),
            };
            let destination = Split::Leaf {
                placement: target.clone(),
            };
            let (first, second) = if before {
                (source, destination)
            } else {
                (destination, source)
            };
            *root = Split::Branch {
                axis,
                share: SplitShare::default(),
                first: Box::new(first),
                second: Box::new(second),
            };
            true
        }
        Split::Branch { first, second, .. } => {
            insert_leaf(first, target, id, side) || insert_leaf(second, target, id, side)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;

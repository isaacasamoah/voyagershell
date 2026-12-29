use crate::{
    agent_programs,
    offered::{offered, offered_request},
};
use voyager_contract::{
    Action, ContentDestination, Context, CoreTerminalId, DirectorySource, FleetId, PlacementId,
    PlacementInsertion, PlacementOwner, RenameTarget, Request, Side, SplitShare, VesselId,
    VoyageId,
    canvas::Canvas,
    content,
    launch::LaunchSpec,
    socket::{SocketRequest, VesselRequest},
    worktree,
};

const GUIDE: &str = include_str!("voyagershell.md");
const NEW: &str = "<new id>";
const EXAMPLES: [(&str, &str); 3] = [
    (
        "{tally-package}",
        include_str!("../../../content/examples/tally/vessel.json"),
    ),
    (
        "{tally-script}",
        include_str!("../../../content/examples/tally/main.js"),
    ),
    (
        "{flag-manifest}",
        include_str!("../../../content/examples/flag.json"),
    ),
];

enum Way {
    Label,
    Workspace(fn() -> Vec<Action>),
    Tool(fn() -> Vec<SocketRequest>),
}

struct Row {
    want: &'static str,
    uses: &'static str,
    way: Way,
}

fn voyage() -> VoyageId {
    VoyageId("<voyage id>".into())
}

fn fleet() -> FleetId {
    FleetId("<fleet id>".into())
}

fn placement() -> PlacementId {
    PlacementId("<placement id>".into())
}

fn vessel() -> VesselId {
    VesselId("<vessel id>".into())
}

fn contexts() -> Vec<Context> {
    vec![
        Context::Workspace,
        Context::Voyage { id: voyage() },
        Context::Fleet { id: fleet() },
        Context::Vessel { id: placement() },
        Context::Portal { id: placement() },
    ]
}

fn in_fleet() -> PlacementOwner {
    PlacementOwner::Fleet { id: fleet() }
}

fn owners() -> Vec<PlacementOwner> {
    vec![in_fleet(), PlacementOwner::Portals { voyage: voyage() }]
}

fn beside() -> PlacementInsertion {
    PlacementInsertion::Beside {
        id: placement(),
        side: Side::Right,
    }
}

fn insertions() -> Vec<PlacementInsertion> {
    vec![PlacementInsertion::Empty, beside()]
}

fn vessels(
    owner: fn(&PlacementOwner) -> bool,
    insertion: fn(&PlacementInsertion) -> bool,
) -> Vec<Action> {
    owners()
        .into_iter()
        .filter(owner)
        .flat_map(|owner| {
            insertions()
                .into_iter()
                .filter(insertion)
                .map(move |insertion| Action::CreateVessel {
                    type_id: "agent".into(),
                    destination: ContentDestination::Placement {
                        owner: owner.clone(),
                        insertion,
                    },
                    launch: agent(),
                })
        })
        .collect()
}

fn rename_targets() -> Vec<RenameTarget> {
    vec![
        RenameTarget::Voyage { id: voyage() },
        RenameTarget::Fleet { id: fleet() },
        RenameTarget::Vessel { id: placement() },
        RenameTarget::Portal { id: placement() },
    ]
}

fn agent() -> Option<LaunchSpec> {
    let program = agent_programs::table().agents.first()?;
    Some(LaunchSpec::Agent {
        kind: program.id.clone(),
        model: None,
        effort: None,
        permissions: None,
        network: false,
    })
}

fn from_voyage() -> DirectorySource {
    DirectorySource::Voyage {
        voyage_id: voyage(),
        cwd: "<voyage cwd>".into(),
    }
}

const ROWS: &[Row] = &[
    Row {
        want: "Add a terminal or agent Vessel to a Fleet. A maximized view stays maximized, even for Voyager",
        uses: "`hc run --label voyager.place=fleet:<fleet id>`",
        way: Way::Label,
    },
    Row {
        want: "Add a terminal or agent Vessel as a Portal",
        uses: "`hc run --label voyager.place=portal:<voyage id>`",
        way: Way::Label,
    },
    Row {
        want: "Split a placement with a terminal or agent Vessel. A maximized view stays maximized, even for Voyager",
        uses: "`hc run --label voyager.place=fleet:<fleet id>:<side>:<placement id>`",
        way: Way::Label,
    },
    Row {
        want: "Read the whole workspace",
        uses: "`inspect`",
        way: Way::Workspace(|| vec![Action::Inspect]),
    },
    Row {
        want: "Make an empty Fleet, or rename a Voyage, Fleet, Vessel or Portal",
        uses: "`create-fleet`, `rename`",
        way: Way::Workspace(|| {
            std::iter::once(Action::CreateFleet {
                voyage: voyage(),
                name: "Review".into(),
            })
            .chain(rename_targets().into_iter().map(|target| Action::Rename {
                target,
                name: "Review".into(),
            }))
            .collect()
        }),
    },
    Row {
        want: "Move a Voyage, a Fleet or a placement",
        uses: "`move-voyage`, `move-fleet`, `move-placement`",
        way: Way::Workspace(|| {
            vec![
                Action::MoveVoyage {
                    id: voyage(),
                    target: VoyageId("<other voyage id>".into()),
                    before: true,
                },
                Action::MoveFleet {
                    id: fleet(),
                    target: FleetId("<other fleet id>".into()),
                    before: true,
                },
                Action::MovePlacement {
                    id: placement(),
                    target: PlacementId("<other placement id>".into()),
                    side: Side::Right,
                },
            ]
        }),
    },
    Row {
        want: "Take a placement off the canvas. Its program keeps running",
        uses: "`remove-placement`",
        way: Way::Workspace(|| vec![Action::RemovePlacement { id: placement() }]),
    },
    Row {
        want: "Split a placement with a Vessel of any ready type. A maximized view stays maximized, unless Voyager splits it",
        uses: "`create-vessel` with a `fleet` owner and a `beside` insertion",
        way: Way::Workspace(|| {
            vessels(
                |owner| matches!(owner, PlacementOwner::Fleet { .. }),
                |insertion| matches!(insertion, PlacementInsertion::Beside { .. }),
            )
        }),
    },
    Row {
        want: "Open a Fleet or Voyage. Home is not one of them",
        uses: "`select-fleet`, `select-voyage`",
        way: Way::Workspace(|| {
            vec![
                Action::SelectFleet { id: fleet() },
                Action::SelectVoyage { id: voyage() },
            ]
        }),
    },
    Row {
        want: "Make a Fleet that holds one new Vessel of any ready type. The Voyage must be the open one, and `cwd` is its `cwd` in the `inspect` reply",
        uses: "`create-fleet-with-vessel`",
        way: Way::Workspace(|| {
            vec![Action::CreateFleetWithVessel {
                voyage: voyage(),
                name: "Review".into(),
                source: from_voyage(),
                type_id: "terminal".into(),
                launch: None,
            }]
        }),
    },
    Row {
        want: "Add a Vessel of any ready type to a Fleet without naming a placement",
        uses: "`create-vessel` with a `fleet` owner and an `empty` insertion",
        way: Way::Workspace(|| {
            vessels(
                |owner| matches!(owner, PlacementOwner::Fleet { .. }),
                |insertion| matches!(insertion, PlacementInsertion::Empty),
            )
        }),
    },
    Row {
        want: "Maximize or restore a placement",
        uses: "`set-placement-maximized`",
        way: Way::Workspace(|| {
            vec![Action::SetPlacementMaximized {
                id: placement(),
                maximized: true,
            }]
        }),
    },
    Row {
        want: "Resize a split. `path` is the `first` and `second` steps to it from the whole Fleet, and `share` is the first part out of 10000",
        uses: "`resize-placement-split`",
        way: Way::Workspace(|| {
            vec![Action::ResizePlacementSplit {
                owner: in_fleet(),
                path: Vec::new(),
                share: SplitShare::default(),
            }]
        }),
    },
    Row {
        want: "Take the person to a Voyage, Fleet, Vessel or Portal, and give a Vessel the keyboard. Do it only when they ask to go there",
        uses: "`dock`",
        way: Way::Workspace(|| {
            contexts()
                .into_iter()
                .map(|context| Action::Dock { context })
                .collect()
        }),
    },
    Row {
        want: "Add a Vessel to a Portal column",
        uses: "`create-vessel` with a `portals` owner",
        way: Way::Workspace(|| {
            vessels(
                |owner| matches!(owner, PlacementOwner::Portals { .. }),
                |_| true,
            )
        }),
    },
    Row {
        want: "Hide or reveal a placement",
        uses: "`set-placement-hidden`, `reveal-placement`",
        way: Way::Workspace(|| {
            vec![
                Action::SetPlacementHidden {
                    id: placement(),
                    hidden: true,
                },
                Action::RevealPlacement { id: placement() },
            ]
        }),
    },
    Row {
        want: "Create a Voyage, close or reopen a Voyage or Fleet, change the canvas, save or load an arrangement",
        uses: "`create-voyage`, `close-voyage`, `reopen-voyage`, `close-fleet`, `reopen-fleet`, `update-canvas`, `save-arrangement`, `load-arrangement`",
        way: Way::Workspace(|| {
            vec![
                Action::CreateVoyage {
                    name: "Alpha".into(),
                    cwd: "<folder>".into(),
                },
                Action::CloseVoyage { id: voyage() },
                Action::ReopenVoyage { id: voyage() },
                Action::CloseFleet { id: fleet() },
                Action::ReopenFleet { id: fleet() },
                Action::UpdateCanvas {
                    canvas: Canvas::default(),
                },
                Action::SaveArrangement {
                    owner: in_fleet(),
                    name: "Focus".into(),
                },
                Action::LoadArrangement {
                    owner: in_fleet(),
                    name: "Focus".into(),
                },
            ]
        }),
    },
    Row {
        want: "Any other workspace operation",
        uses: "`home`, `set-sidebar`, `set-portal-presentation`, `start-new-shell`, `reopen-placement`, `remove-arrangement`, `create-voyage-from-source`, `remove-vessel-package`, `restore-vessel-package`",
        way: Way::Workspace(|| {
            vec![
                Action::Home,
                Action::SetSidebar { collapsed: true },
                Action::SetPortalPresentation {
                    voyage: voyage(),
                    visible: Some(true),
                    mode: None,
                    width: None,
                },
                Action::StartNewShell {
                    vessel_id: vessel(),
                    expected_backend: CoreTerminalId("<terminal id>".into()),
                },
                Action::ReopenPlacement {
                    id: placement(),
                    destination: ContentDestination::Placement {
                        owner: in_fleet(),
                        insertion: PlacementInsertion::Empty,
                    },
                },
                Action::RemoveArrangement {
                    owner: in_fleet(),
                    name: "Focus".into(),
                },
                Action::CreateVoyageFromSource {
                    source: from_voyage(),
                },
                Action::RemoveVesselPackage {
                    type_id: "flag".into(),
                },
                Action::RestoreVesselPackage {
                    type_id: "flag".into(),
                },
            ]
        }),
    },
    Row {
        want: "Look at a Voyage, Fleet, Vessel or Portal without moving the person",
        uses: "`voyager do peek`",
        way: Way::Tool(|| {
            contexts()
                .into_iter()
                .map(|target| SocketRequest::Peek { target })
                .collect()
        }),
    },
    Row {
        want: "Read or act on a Vessel's content. `vesselId` is the `vessel` of its placement in the workspace `inspect` reply, and `expectedRevision` is the `revision` in the Vessel's own `inspect` reply. Inspect the Vessel again before you repeat an `invoke` whose result is unknown",
        uses: "`voyager do vessel`",
        way: Way::Tool(|| {
            [
                content::Action::Describe {
                    vessel_id: vessel(),
                },
                content::Action::Inspect {
                    vessel_id: vessel(),
                },
                content::Action::Invoke {
                    vessel_id: vessel(),
                    action: "flip".into(),
                    args: serde_json::json!({}),
                    expected_revision: "<revision>".into(),
                },
            ]
            .map(|action| SocketRequest::Vessel {
                request: Box::new(VesselRequest {
                    request_id: NEW.into(),
                    expected_version: 1,
                    action,
                }),
            })
            .into()
        }),
    },
    Row {
        want: "List, create, open or remove a Git worktree. Creating or opening one also opens its Voyage, and makes the Voyage if there is none. Removing one never forces, deletes a branch or stops a program",
        uses: "`voyager do worktree`",
        way: Way::Tool(|| {
            [
                worktree::Action::List,
                worktree::Action::Create {
                    name: "<name>".into(),
                    branch: "<branch>".into(),
                    base: "<base>".into(),
                },
                worktree::Action::Open {
                    path: "<path>".into(),
                },
                worktree::Action::Remove {
                    path: "<path>".into(),
                },
            ]
            .map(|action| SocketRequest::Worktree {
                request: Box::new(worktree::Request {
                    request_id: NEW.into(),
                    expected_version: 1,
                    voyage: voyage(),
                    action,
                }),
            })
            .into()
        }),
    },
    Row {
        want: "Confirm or cancel a Voyage close, or move the view to a placement",
        uses: "The person",
        way: Way::Workspace(|| {
            vec![
                Action::ConfirmVoyageClose {
                    id: voyage(),
                    plan: "<plan id>".into(),
                },
                Action::CancelVoyageClose {
                    id: voyage(),
                    plan: "<plan id>".into(),
                },
                Action::FocusVessel { id: placement() },
            ]
        }),
    },
];

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Who {
    Person,
    Voyager,
    AnyVessel,
}

impl Who {
    fn offered(to_any_vessel: bool, to_voyager: bool) -> Self {
        match (to_any_vessel, to_voyager) {
            (true, _) => Self::AnyVessel,
            (false, true) => Self::Voyager,
            (false, false) => Self::Person,
        }
    }

    fn of(action: &Action) -> Self {
        Self::offered(offered(action, false), offered(action, true))
    }

    fn of_request(request: &SocketRequest) -> Self {
        Self::offered(
            offered_request(request, false),
            offered_request(request, true),
        )
    }

    fn heading(self) -> &'static str {
        match self {
            Self::AnyVessel => "Any Vessel may",
            Self::Voyager => "Only Voyager may",
            Self::Person => "Only the person may",
        }
    }
}

fn json(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn command_line(request: &SocketRequest) -> Option<String> {
    let (family, body) = match request {
        SocketRequest::Workspace { request } => ("workspace", json(request)),
        SocketRequest::Peek { target } => ("peek", json(target)),
        SocketRequest::Vessel { request } => ("vessel", json(request)),
        SocketRequest::Worktree { request } => ("worktree", json(request)),
        SocketRequest::Status
        | SocketRequest::Overview
        | SocketRequest::Focus { .. }
        | SocketRequest::Reply { .. }
        | SocketRequest::Send { .. }
        | SocketRequest::Agents { .. } => return None,
    };
    Some(format!("voyager do {family} '{body}'"))
}

impl Row {
    fn who(&self) -> Who {
        match &self.way {
            Way::Label => Some(Who::AnyVessel),
            Way::Tool(requests) => requests().iter().map(Who::of_request).min(),
            Way::Workspace(actions) => actions().iter().map(Who::of).min(),
        }
        .unwrap_or(Who::Person)
    }

    fn examples(&self) -> Vec<String> {
        match &self.way {
            Way::Label => vec![self.uses.replace('`', "")],
            Way::Tool(requests) => requests().iter().filter_map(command_line).collect(),
            Way::Workspace(actions) => actions().iter().map(json).collect(),
        }
    }

    fn shown(&self) -> String {
        let mut lines = vec![format!("{}.", self.want)];
        if self.who() != Who::Person {
            lines.extend(self.examples().iter().map(|line| format!("  {line}")));
        }
        lines.join("\n")
    }
}

pub(crate) fn offered_to_every_vessel() -> String {
    let operations = ROWS
        .iter()
        .filter(|row| matches!(row.way, Way::Workspace(_)) && row.who() == Who::AnyVessel)
        .map(|row| row.uses.replace('`', ""))
        .collect::<Vec<_>>()
        .join(", ");
    match operations.rsplit_once(", ") {
        Some((first, last)) => format!("{first} and {last}"),
        None => operations,
    }
}

const VOYAGER: &str = "## If you are Voyager

- You usually have no place on the canvas, so act where the person is docked, unless they name somewhere else.
- Each change prints one plain sentence on standard error. Say it to the person as it is.

## Every change";

const HELP: &str = "Send a change with a new `requestId` and the `version` from `voyager status` as `expectedVersion`.

  {inspect}

Where an example below starts with `operation`, put it in `action`. Each change prints one plain sentence for the person on standard error, and its reply as JSON on standard output.";

pub fn help() -> String {
    let inspect = SocketRequest::Workspace {
        request: Box::new(Request {
            request_id: NEW.into(),
            expected_version: 1,
            action: Action::Inspect,
        }),
    };
    let lead = HELP.replacen("{inspect}", &command_line(&inspect).unwrap_or_default(), 1);
    let groups = [Who::AnyVessel, Who::Voyager, Who::Person].map(|who| {
        let rows = ROWS.iter().filter(|row| row.who() == who).map(Row::shown);
        std::iter::once(format!("## {}", who.heading()))
            .chain(rows)
            .collect::<Vec<_>>()
            .join("\n\n")
    });
    format!("{lead}\n\n{}\n", groups.join("\n\n"))
}

pub fn guide(voyager: bool) -> String {
    let guide = EXAMPLES
        .iter()
        .fold(GUIDE.to_owned(), |guide, (name, example)| {
            guide.replacen(name, example, 1)
        });
    if voyager {
        format!("{guide}\n{VOYAGER}\n\n{}", help())
    } else {
        guide
    }
}

#[cfg(test)]
mod tests;

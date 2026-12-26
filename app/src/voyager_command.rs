use crate::vessel_socket::{offered, offered_request};
use voyager_contract::{
    Action, ContentDestination, Context, CoreTerminalId, DirectorySource, FleetId, PlacementId,
    PlacementInsertion, PlacementOwner, RenameTarget, Side, SplitShare, VesselId, VoyageId,
    canvas::Canvas,
    content,
    place::Place,
    socket::{SocketRequest, VesselRequest},
    worktree,
};

const GUIDE: &str = include_str!("voyager_command.md");
const TABLE: &str = "{operations}";
const EXAMPLE: &str = "{flag-manifest}";
const FLAG: &str = include_str!("../../content/examples/flag.json");

enum Way {
    Label(fn() -> Place),
    Workspace(fn() -> Vec<Action>),
    Tool(fn() -> SocketRequest),
}

struct Row {
    want: &'static str,
    uses: &'static str,
    way: Way,
}

fn voyage() -> VoyageId {
    VoyageId("voyage-1".into())
}

fn fleet() -> FleetId {
    FleetId("fleet-1".into())
}

fn placement() -> PlacementId {
    PlacementId("placement-1".into())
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
                    type_id: "terminal".into(),
                    destination: ContentDestination::Placement {
                        owner: owner.clone(),
                        insertion,
                    },
                    launch: None,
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

fn fleet_label() -> Place {
    Place::Fleet {
        id: fleet(),
        beside: None,
    }
}

fn split_label() -> Place {
    Place::Fleet {
        id: fleet(),
        beside: Some((Side::Right, placement())),
    }
}

fn from_voyage() -> DirectorySource {
    DirectorySource::Voyage {
        voyage_id: voyage(),
        cwd: "/work".into(),
    }
}

const ROWS: &[Row] = &[
    Row {
        want: "Add a terminal or agent Vessel to a Fleet",
        uses: "`hc run --label voyager.place=fleet:<fleet id>`",
        way: Way::Label(fleet_label),
    },
    Row {
        want: "Split a placement with a terminal or agent Vessel",
        uses: "`hc run --label voyager.place=fleet:<fleet id>:<side>:<placement id>`",
        way: Way::Label(split_label),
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
                    target: VoyageId("voyage-2".into()),
                    before: true,
                },
                Action::MoveFleet {
                    id: fleet(),
                    target: FleetId("fleet-2".into()),
                    before: true,
                },
                Action::MovePlacement {
                    id: placement(),
                    target: PlacementId("placement-2".into()),
                    side: Side::Right,
                },
            ]
        }),
    },
    Row {
        want: "Take a placement off the canvas",
        uses: "`remove-placement`",
        way: Way::Workspace(|| vec![Action::RemovePlacement { id: placement() }]),
    },
    Row {
        want: "Split a placement with a Vessel of any ready type",
        uses: "`create-vessel` with a `fleet` owner and a `beside` insertion",
        way: Way::Workspace(|| {
            vessels(
                |owner| matches!(owner, PlacementOwner::Fleet { .. }),
                |insertion| matches!(insertion, PlacementInsertion::Beside { .. }),
            )
        }),
    },
    Row {
        want: "Open a Fleet or Voyage",
        uses: "`select-fleet`, `select-voyage`",
        way: Way::Workspace(|| {
            vec![
                Action::SelectFleet { id: fleet() },
                Action::SelectVoyage { id: voyage() },
            ]
        }),
    },
    Row {
        want: "Make a Fleet that holds one new Vessel of any ready type",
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
        want: "Resize a split",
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
        want: "Take the user to a Vessel",
        uses: "`dock`",
        way: Way::Workspace(|| {
            vec![Action::Dock {
                context: Context::Vessel { id: placement() },
            }]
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
                    cwd: "/work".into(),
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
                    vessel_id: VesselId("vessel-1".into()),
                    expected_backend: CoreTerminalId("t1".into()),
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
        want: "Look at a part of the workspace without moving the person",
        uses: "`voyager do peek`",
        way: Way::Tool(|| SocketRequest::Peek {
            target: Context::Workspace,
        }),
    },
    Row {
        want: "Read or act on a Vessel's content",
        uses: "`voyager do vessel`",
        way: Way::Tool(|| SocketRequest::Vessel {
            request: Box::new(VesselRequest {
                request_id: "vessel-1".into(),
                expected_version: 1,
                action: content::Action::Describe {
                    vessel_id: VesselId("vessel-1".into()),
                },
            }),
        }),
    },
    Row {
        want: "List, create, open or remove a Git worktree",
        uses: "`voyager do worktree`",
        way: Way::Tool(|| SocketRequest::Worktree {
            request: Box::new(worktree::Request {
                request_id: "worktree-1".into(),
                expected_version: 1,
                voyage: voyage(),
                action: worktree::Action::List,
            }),
        }),
    },
    Row {
        want: "Confirm or cancel a Voyage close, or move the view to a placement",
        uses: "The person",
        way: Way::Workspace(|| {
            vec![
                Action::ConfirmVoyageClose {
                    id: voyage(),
                    plan: "plan-1".into(),
                },
                Action::CancelVoyageClose {
                    id: voyage(),
                    plan: "plan-1".into(),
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

    fn words(self) -> &'static str {
        match self {
            Self::AnyVessel => "any Vessel",
            Self::Voyager => "Voyager only",
            Self::Person => "the person",
        }
    }
}

impl Row {
    fn who(&self) -> Who {
        match &self.way {
            Way::Label(_) => Who::AnyVessel,
            Way::Tool(request) => Who::of_request(&request()),
            Way::Workspace(actions) => actions().iter().map(Who::of).min().unwrap_or(Who::Person),
        }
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

fn table() -> String {
    std::iter::once("| You want to | Use | Who may |\n| --- | --- | --- |".to_owned())
        .chain(
            ROWS.iter()
                .map(|row| format!("| {} | {} | {} |", row.want, row.uses, row.who().words())),
        )
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn guide() -> String {
    GUIDE
        .replacen(TABLE, &table(), 1)
        .replacen(EXAMPLE, FLAG, 1)
}

#[cfg(test)]
#[path = "voyager_command_tests.rs"]
mod tests;

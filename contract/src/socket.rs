use crate::activity::ActivityState;
use crate::bus::{Draft, EntryId, PlanView};
use crate::context::Focus;
use crate::reply::ReplyEvent;
use crate::{
    Context, CoreTerminalId, FleetId, PlacementId, PlacementOwner, Reply, Request, VesselId,
    VoyageId, content, worktree,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "command", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SocketRequest {
    Status,
    Overview,
    Focus {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    Reply {
        event: ReplyEvent,
    },
    Workspace {
        request: Box<Request>,
    },
    Peek {
        target: Context,
    },
    Vessel {
        request: Box<VesselRequest>,
    },
    Worktree {
        request: Box<worktree::Request>,
    },
    Send {
        request: Box<SendRequest>,
    },
    Agents {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        named: Option<String>,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SendRequest {
    pub request_id: String,
    pub draft: Draft,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TurnKind {
    Spoken,
    Chat,
    App,
    #[default]
    Typed,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VesselRequest {
    pub request_id: String,
    #[serde(with = "crate::decimal")]
    #[schemars(with = "String")]
    pub expected_version: u64,
    pub action: content::Action,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VesselPlacement {
    pub placement: PlacementId,
    pub voyage: VoyageId,
    pub owner: PlacementOwner,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VesselStatus {
    pub vessel: VesselId,
    pub terminal: CoreTerminalId,
    #[serde(with = "crate::decimal")]
    #[schemars(with = "String")]
    pub version: u64,
    pub placements: Vec<VesselPlacement>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PieceOverview {
    pub placement: PlacementId,
    pub name: String,
    pub type_id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub you: bool,
    pub on_screen: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<CoreTerminalId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<ActivityState>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FleetOverview {
    pub id: FleetId,
    pub name: String,
    pub on_screen: bool,
    pub pieces: Vec<PieceOverview>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PortalsOverview {
    pub visible: bool,
    pub pieces: Vec<PieceOverview>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VoyageOverview {
    pub id: VoyageId,
    pub name: String,
    pub selected: bool,
    pub fleets: Vec<FleetOverview>,
    pub portals: PortalsOverview,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Overview {
    pub status: VesselStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    pub voyages: Vec<VoyageOverview>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SocketReply {
    Status {
        status: VesselStatus,
    },
    Overview {
        overview: Overview,
    },
    Focus {
        focus: Focus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<TurnKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instructions: Option<String>,
    },
    Noted,
    Workspace {
        reply: Reply,
    },
    Vessel {
        response: Box<content::Response>,
    },
    Worktree {
        response: Box<worktree::Response>,
    },
    Sent {
        entry: EntryId,
    },
    Agents {
        plans: Vec<PlanView>,
        #[schemars(transform = crate::bus::unformatted)]
        unread: usize,
    },
    Refused {
        message: String,
    },
    Uncertain {
        message: String,
    },
}

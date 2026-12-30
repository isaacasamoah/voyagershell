use voyager_contract::{
    Action, ContentDestination, PlacementInsertion, PlacementOwner, socket::SocketRequest,
};

fn beside_in_fleet(destination: &ContentDestination) -> bool {
    matches!(
        destination,
        ContentDestination::Placement {
            owner: PlacementOwner::Fleet { .. },
            insertion: PlacementInsertion::Beside { .. },
        }
    )
}

pub(crate) fn offered(action: &Action, bound: bool) -> bool {
    match action {
        Action::FocusVessel { .. }
        | Action::ConfirmVoyageClose { .. }
        | Action::CancelVoyageClose { .. } => false,
        _ if bound => true,
        Action::Inspect
        | Action::CreateFleet { .. }
        | Action::Rename { .. }
        | Action::MoveVoyage { .. }
        | Action::MoveFleet { .. }
        | Action::MovePlacement { .. }
        | Action::RemovePlacement { .. }
        | Action::SelectVoyage { .. }
        | Action::SelectFleet { .. } => true,
        Action::CreateVessel { destination, .. } => beside_in_fleet(destination),
        _ => false,
    }
}

pub(crate) fn offered_request(request: &SocketRequest, bound: bool) -> bool {
    match request {
        SocketRequest::Status
        | SocketRequest::Overview
        | SocketRequest::Focus { .. }
        | SocketRequest::Send { .. }
        | SocketRequest::Agents { .. } => true,
        SocketRequest::Reply { .. }
        | SocketRequest::Peek { .. }
        | SocketRequest::Vessel { .. }
        | SocketRequest::Worktree { .. } => bound,
        SocketRequest::Workspace { request } => offered(&request.action, bound),
    }
}

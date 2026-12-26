use crate::core::CallError;
use crate::replies::Replies;
use crate::spoken::{Kind, TurnLedger};
use crate::voyager_binding::Binding;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use voyager_contract::{
    Action, ContentDestination, Context, CoreTerminalId, Layout, PlacementInsertion,
    PlacementOwner, Reply, Request, Response, Unanswered, VesselId,
    activity::ReportedActivity,
    content,
    reply::ReplyEvent,
    socket::{Overview, SocketReply, SocketRequest, VesselPlacement, VesselRequest, VesselStatus},
    worktree,
};

const ADDRESS_LIMIT: usize = 128;

static STATUS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) type Call =
    Arc<dyn Fn(VesselId, Option<Context>, Request) -> Result<Response, Unanswered> + Send + Sync>;

pub(crate) type Activities =
    Arc<dyn Fn() -> std::collections::BTreeMap<String, ReportedActivity> + Send + Sync>;

pub(crate) trait Tools: Send + Sync {
    fn vessel(&self, request: VesselRequest) -> Result<Arc<content::Response>, CallError>;
    fn worktree(&self, request: worktree::Request) -> Result<Arc<worktree::Response>, CallError>;
}

#[derive(Clone)]
pub(crate) struct Services {
    pub(crate) call: Call,
    pub(crate) activities: Activities,
    pub(crate) tools: Arc<dyn Tools>,
}

pub fn directory(session: &str) -> Option<PathBuf> {
    crate::session_name::valid(session).then(|| {
        crate::core_endpoint::endpoint(session).with_file_name(format!("{session}.vessels"))
    })
}

pub fn path(session: &str, terminal: &str) -> Option<PathBuf> {
    let local = !terminal.is_empty()
        && terminal.len() <= ADDRESS_LIMIT
        && terminal
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    local
        .then(|| directory(session))
        .flatten()
        .map(|directory| directory.join(format!("{terminal}.sock")))
}

pub(crate) struct Sockets {
    session: String,
    services: Services,
    binding: Binding,
    synced: Option<Arc<Layout>>,
    synced_server: Option<CoreTerminalId>,
    open: HashMap<String, Listener>,
    replies: Replies,
}

impl Sockets {
    pub(crate) fn binding(&self) -> &Binding {
        &self.binding
    }

    pub(crate) fn turns(&self) -> Arc<Mutex<TurnLedger>> {
        self.replies.turns()
    }

    pub(crate) fn replies(&self) -> Replies {
        self.replies.clone()
    }

    pub(crate) fn new(
        session: &str,
        services: Services,
        binding: Binding,
        replies: Replies,
    ) -> Self {
        Self {
            session: session.into(),
            services,
            binding,
            synced: None,
            synced_server: None,
            open: HashMap::new(),
            replies,
        }
    }

    pub(crate) fn sync(&mut self, layout: &Arc<Layout>) {
        let server = self.binding.server();
        if self
            .synced
            .as_ref()
            .is_some_and(|synced| Arc::ptr_eq(synced, layout))
            && self.synced_server == server
        {
            return;
        }
        self.synced = Some(layout.clone());
        self.synced_server = server.clone();
        let mut wanted = placed_terminals(layout);
        if let Some(server) = server
            && layout.vessels.iter().any(crate::workspace::is_voyager)
        {
            wanted.insert(server.0, VesselId(crate::workspace::VOYAGER_VESSEL.into()));
        }
        self.open
            .retain(|terminal, listener| wanted.get(terminal) == Some(&listener.vessel));
        let turns = self.replies.turns();
        turns
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .keep_only(|vessel| wanted.values().any(|placed| placed.0 == vessel));
        for (terminal, vessel) in wanted {
            if !self.open.contains_key(&terminal)
                && let Some(listener) = Listener::bind(
                    &self.session,
                    &self.services,
                    &self.binding,
                    &turns,
                    &self.replies,
                    &CoreTerminalId(terminal.clone()),
                    vessel,
                )
            {
                self.open.insert(terminal, listener);
            }
        }
    }
}

fn placed_terminals(layout: &Layout) -> HashMap<String, VesselId> {
    let placed: Vec<&VesselId> = layout
        .containers()
        .flat_map(|voyage| {
            voyage
                .fleets
                .iter()
                .flat_map(|fleet| fleet.placements.iter())
                .chain(voyage.portals.iter())
        })
        .map(|placement| &placement.vessel)
        .collect();
    layout
        .vessels
        .iter()
        .filter(|content| {
            voyager_contract::launch::is_terminal_backed(&content.type_id)
                && (crate::workspace::is_voyager(content) || placed.contains(&&content.id))
        })
        .filter_map(|content| {
            content
                .backend
                .clone()
                .map(|backend| (backend.0, content.id.clone()))
        })
        .collect()
}

fn owners(
    layout: &Layout,
) -> Vec<(
    &voyager_contract::VoyageId,
    PlacementOwner,
    Vec<&voyager_contract::Placement>,
)> {
    let mut result = Vec::new();
    for voyage in layout.containers() {
        for fleet in &voyage.fleets {
            result.push((
                &voyage.id,
                PlacementOwner::Fleet {
                    id: fleet.id.clone(),
                },
                fleet
                    .placements
                    .iter()
                    .filter(|placement| crate::panels::Group::of_fleet(fleet).placed(&placement.id))
                    .collect(),
            ));
        }
        let portals = crate::panels::Group::of_portals(voyage);
        result.push((
            &voyage.id,
            PlacementOwner::Portals {
                voyage: voyage.id.clone(),
            },
            voyage
                .portals
                .iter()
                .filter(|placement| portals.is_some_and(|portals| portals.placed(&placement.id)))
                .collect(),
        ));
    }
    result
}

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
        SocketRequest::Status | SocketRequest::Overview | SocketRequest::Focus { .. } => true,
        SocketRequest::Reply { .. }
        | SocketRequest::Peek { .. }
        | SocketRequest::Vessel { .. }
        | SocketRequest::Worktree { .. } => bound,
        SocketRequest::Workspace { request } => offered(&request.action, bound),
    }
}

const PEEK_NOT_OFFERED: &str = "peek is offered only to Voyager; nothing was read";

const VESSEL_TOOL_NOT_OFFERED: &str = "vessel is offered only to Voyager; nothing was queued";

const WORKTREE_NOT_OFFERED: &str = "worktree is offered only to Voyager; nothing was queued";

const DOCK_NOT_OFFERED: &str = "dock is offered only to Voyager; nothing was queued";

const REPLY_NOT_OFFERED: &str = "reply is accepted only from Voyager; nothing was stored";

const FLEET_WITH_VESSEL_NOT_OFFERED: &str =
    "create-fleet-with-vessel is offered only to Voyager; nothing was queued";

const VESSEL_NOT_OFFERED: &str = "create-vessel from a Vessel other than Voyager must place beside a placement of a Fleet; nothing was queued";

const CLOSE_IS_THE_PERSONS: &str = "Confirming or cancelling a Voyage close is the person's own choice and is not offered through the voyager command; nothing was queued";

const FOCUS_NOT_OFFERED: &str = "focus-vessel moves the person's view and is not offered to agents. Use voyager do peek to look without moving them; nothing was queued";

const MAXIMIZE_NOT_OFFERED: &str =
    "set-placement-maximized is offered only to Voyager; nothing was queued";

const RESIZE_NOT_OFFERED: &str =
    "resize-placement-split is offered only to Voyager; nothing was queued";

fn not_offered() -> String {
    format!(
        "A Vessel other than Voyager is offered only {}; nothing was queued",
        crate::voyager_command::offered_to_every_vessel()
    )
}

fn workspace_refusal(action: &Action) -> String {
    match action {
        Action::FocusVessel { .. } => FOCUS_NOT_OFFERED.into(),
        Action::ConfirmVoyageClose { .. } | Action::CancelVoyageClose { .. } => {
            CLOSE_IS_THE_PERSONS.into()
        }
        Action::Dock { .. } => DOCK_NOT_OFFERED.into(),
        Action::CreateFleetWithVessel { .. } => FLEET_WITH_VESSEL_NOT_OFFERED.into(),
        Action::SetPlacementMaximized { .. } => MAXIMIZE_NOT_OFFERED.into(),
        Action::ResizePlacementSplit { .. } => RESIZE_NOT_OFFERED.into(),
        Action::CreateVessel { .. } => VESSEL_NOT_OFFERED.into(),
        _ => not_offered(),
    }
}

fn refusal(request: &SocketRequest, bound: bool) -> Option<String> {
    if offered_request(request, bound) {
        return None;
    }
    match request {
        SocketRequest::Workspace { request } => Some(workspace_refusal(&request.action)),
        SocketRequest::Reply { .. } => Some(REPLY_NOT_OFFERED.into()),
        SocketRequest::Peek { .. } => Some(PEEK_NOT_OFFERED.into()),
        SocketRequest::Vessel { .. } => Some(VESSEL_TOOL_NOT_OFFERED.into()),
        SocketRequest::Worktree { .. } => Some(WORKTREE_NOT_OFFERED.into()),
        SocketRequest::Status | SocketRequest::Overview | SocketRequest::Focus { .. } => None,
    }
}

fn status(call: &Call, vessel: &VesselId, terminal: &CoreTerminalId) -> SocketReply {
    let inspected = call(
        vessel.clone(),
        None,
        Request {
            request_id: format!(
                "voyager-status-{}-{}",
                std::process::id(),
                STATUS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ),
            expected_version: 0,
            action: Action::Inspect,
        },
    );
    match inspected {
        Err(unanswered) => SocketReply::Workspace {
            reply: Reply::Unanswered(unanswered),
        },
        Ok(response) => SocketReply::Status {
            status: vessel_status(&response, vessel, terminal),
        },
    }
}

fn vessel_status(
    response: &Response,
    vessel: &VesselId,
    terminal: &CoreTerminalId,
) -> VesselStatus {
    VesselStatus {
        vessel: vessel.clone(),
        terminal: terminal.clone(),
        version: response.version,
        placements: owners(&response.layout)
            .into_iter()
            .flat_map(|(voyage, owner, placements)| {
                placements
                    .into_iter()
                    .filter(|placement| &placement.vessel == vessel)
                    .map(move |placement| VesselPlacement {
                        placement: placement.id.clone(),
                        voyage: voyage.clone(),
                        owner: owner.clone(),
                        name: placement.name.clone(),
                    })
            })
            .collect(),
    }
}

fn overview(services: &Services, vessel: &VesselId, terminal: &CoreTerminalId) -> SocketReply {
    let inspected = (services.call)(
        vessel.clone(),
        None,
        Request {
            request_id: format!(
                "voyager-overview-{}-{}",
                std::process::id(),
                STATUS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ),
            expected_version: 0,
            action: Action::Inspect,
        },
    );
    match inspected {
        Err(unanswered) => SocketReply::Workspace {
            reply: Reply::Unanswered(unanswered),
        },
        Ok(response) => SocketReply::Overview {
            overview: Overview {
                status: vessel_status(&response, vessel, terminal),
                voyages: crate::vessel_overview::voyages(
                    &response.layout,
                    vessel,
                    &(services.activities)(),
                ),
            },
        },
    }
}

fn peek(services: &Services, vessel: &VesselId, target: Context) -> SocketReply {
    let request = Request {
        request_id: format!(
            "voyager-peek-{}-{}",
            std::process::id(),
            STATUS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ),
        expected_version: 0,
        action: Action::Inspect,
    };
    SocketReply::Workspace {
        reply: (services.call)(vessel.clone(), Some(target), request).into(),
    }
}

fn settled<T>(
    result: Result<Arc<T>, CallError>,
    reply: impl FnOnce(Box<T>) -> SocketReply,
) -> SocketReply
where
    T: Clone,
{
    match result {
        Ok(response) => reply(Box::new(Arc::unwrap_or_clone(response))),
        Err(CallError::Rejected(message)) => SocketReply::Refused { message },
        Err(CallError::Unconfirmed(message)) => SocketReply::Uncertain { message },
    }
}

fn focus(call: &Call, vessel: &VesselId) -> SocketReply {
    let inspected = call(
        vessel.clone(),
        None,
        Request {
            request_id: format!(
                "voyager-focus-{}-{}",
                std::process::id(),
                STATUS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ),
            expected_version: 0,
            action: Action::Inspect,
        },
    );
    match inspected {
        Err(unanswered) => SocketReply::Workspace {
            reply: Reply::Unanswered(unanswered),
        },
        Ok(response) => match crate::context::focus(&response.layout, response.version) {
            Ok(focus) => SocketReply::Focus {
                focus,
                source: None,
            },
            Err(message) => SocketReply::Refused { message },
        },
    }
}

fn answer(
    services: &Services,
    binding: &Binding,
    turns: &Mutex<TurnLedger>,
    replies: &Replies,
    vessel: &VesselId,
    terminal: &CoreTerminalId,
    line: &str,
) -> SocketReply {
    let request = match serde_json::from_str::<SocketRequest>(line) {
        Ok(request) => request,
        Err(error) => {
            return SocketReply::Refused {
                message: format!("Invalid voyager request: {error}; nothing was queued"),
            };
        }
    };
    let named = binding.names(terminal);
    if let Some(message) = refusal(&request, named) {
        return SocketReply::Refused { message };
    }
    match request {
        SocketRequest::Status => status(&services.call, vessel, terminal),
        SocketRequest::Overview => overview(services, vessel, terminal),
        SocketRequest::Focus { prompt, text } => {
            let reply = focus(&services.call, vessel);
            let bound = binding.names(terminal) && matches!(reply, SocketReply::Focus { .. });
            if binding.names(terminal)
                && let Some(id) = prompt.as_deref()
            {
                replies.prompt_arrived(id);
            }
            let ledger = || {
                turns
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
            };
            let source = match (bound, prompt) {
                (false, _) => None,
                (true, None) => {
                    ledger().typed_prompt(vessel);
                    Some(Kind::Typed)
                }
                (true, Some(prompt)) => {
                    let source =
                        ledger().arrived(vessel, &prompt, text.as_deref().unwrap_or_default());
                    match source {
                        Kind::Spoken => replies.spoken_arrived(&prompt),
                        Kind::Chat => replies.chat_joined(&prompt),
                        Kind::Typed | Kind::App => {}
                    }
                    Some(source)
                }
            };
            match reply {
                SocketReply::Focus { focus, .. } => SocketReply::Focus { focus, source },
                other => other,
            }
        }
        SocketRequest::Reply { event } => {
            if let ReplyEvent::Unreadable { event, error } = &event {
                eprintln!("Voyager's {event} hook input was unreadable: {error}");
            }
            replies.accept_with(event, |turn| {
                turns
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .observe(vessel, turn)
            });
            SocketReply::Noted
        }
        SocketRequest::Peek { target } => peek(services, vessel, target),
        SocketRequest::Vessel { request } => settled(services.tools.vessel(*request), |response| {
            SocketReply::Vessel { response }
        }),
        SocketRequest::Worktree { request } => {
            settled(services.tools.worktree(*request), |response| {
                SocketReply::Worktree { response }
            })
        }
        SocketRequest::Workspace { request } => SocketReply::Workspace {
            reply: (services.call)(
                vessel.clone(),
                named.then_some(Context::Workspace),
                *request,
            )
            .into(),
        },
    }
}

#[cfg(unix)]
struct Listener {
    vessel: VesselId,
    path: std::path::PathBuf,
    closed: Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(unix)]
impl Listener {
    fn bind(
        session: &str,
        services: &Services,
        binding: &Binding,
        turns: &Arc<Mutex<TurnLedger>>,
        replies: &Replies,
        terminal: &CoreTerminalId,
        vessel: VesselId,
    ) -> Option<Self> {
        use std::io::{BufRead, Read, Write};
        use std::os::unix::{fs::PermissionsExt, net::UnixListener};
        use std::sync::atomic::Ordering;
        let path = crate::vessel_socket::path(session, &terminal.0)?;
        let bound = path
            .parent()
            .ok_or_else(|| std::io::Error::other("Vessel socket has no directory"))
            .and_then(|directory| {
                std::fs::create_dir_all(directory)?;
                std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700))
            })
            .and_then(|()| match std::fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => UnixListener::bind(&path),
            });
        let listener = match bound {
            Ok(listener) => listener,
            Err(error) => {
                eprintln!("Vessel socket {} unavailable: {error}", path.display());
                return None;
            }
        };
        let closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopped = closed.clone();
        let (services, binding, turns, replies) = (
            services.clone(),
            binding.clone(),
            turns.clone(),
            replies.clone(),
        );
        let (owner, address) = (vessel.clone(), terminal.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stopped.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else {
                    continue;
                };
                let (services, binding, turns, replies) = (
                    services.clone(),
                    binding.clone(),
                    turns.clone(),
                    replies.clone(),
                );
                let (owner, address) = (owner.clone(), address.clone());
                std::thread::spawn(move || {
                    let mut line = String::new();
                    let limit = u64::try_from(crate::activity::LINE_LIMIT).unwrap_or(u64::MAX);
                    let reply =
                        match std::io::BufReader::new((&stream).take(limit)).read_line(&mut line) {
                            Ok(_) => answer(
                                &services, &binding, &turns, &replies, &owner, &address, &line,
                            ),
                            Err(error) => SocketReply::Refused {
                                message: format!(
                                    "Unreadable voyager request: {error}; nothing was queued"
                                ),
                            },
                        };
                    if let Ok(mut encoded) = serde_json::to_vec(&reply) {
                        encoded.push(b'\n');
                        let _ = stream.write_all(&encoded);
                    }
                });
            }
        });
        Some(Self {
            vessel,
            path,
            closed,
        })
    }
}

#[cfg(unix)]
impl Drop for Listener {
    fn drop(&mut self) {
        self.closed.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = std::os::unix::net::UnixStream::connect(&self.path);
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(not(unix))]
struct Listener {
    vessel: VesselId,
}

#[cfg(not(unix))]
impl Listener {
    fn bind(
        _: &str,
        _: &Services,
        _: &Binding,
        _: &Arc<Mutex<TurnLedger>>,
        _: &Replies,
        _: &CoreTerminalId,
        _: VesselId,
    ) -> Option<Self> {
        None
    }
}

#[cfg(test)]
#[path = "vessel_socket_tests.rs"]
mod tests;

#[cfg(test)]
mod dock_tests {
    use super::tests::{dock_line, recorded, services, terminal};
    use super::*;
    use voyager_principles::serves;

    #[test]
    fn dock_is_accepted_from_the_bound_terminal_and_refused_from_any_other() {
        let (call, seen) = recorded();
        let binding = Binding::unbound();
        binding.bind(terminal("t8")).unwrap();
        let vessel = VesselId("vessel-1".into());

        let refused = answer(
            &services(&call),
            &binding,
            &Mutex::default(),
            &Replies::default(),
            &vessel,
            &terminal("t9"),
            &dock_line(),
        );
        assert_eq!(
            refused,
            SocketReply::Refused {
                message: DOCK_NOT_OFFERED.into()
            }
        );
        assert!(seen.lock().unwrap().is_empty());

        let accepted = answer(
            &services(&call),
            &binding,
            &Mutex::default(),
            &Replies::default(),
            &vessel,
            &terminal("t8"),
            &dock_line(),
        );
        assert!(matches!(
            accepted,
            SocketReply::Workspace {
                reply: Reply::Answered(_)
            }
        ));
        assert!(matches!(
            seen.lock().unwrap().as_slice(),
            [Action::Dock { .. }]
        ));
    }

    serves!(
        Principle::AuthorityIsThePersons,
        dock_is_accepted_from_the_bound_terminal_and_refused_from_any_other
    );
}

#[cfg(test)]
#[path = "vessel_socket_wiring_tests.rs"]
mod wiring_tests;

#[cfg(test)]
#[path = "vessel_socket_authority_tests.rs"]
mod authority_tests;

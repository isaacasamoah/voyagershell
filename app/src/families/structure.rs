use crate::{core::Error, core_shapes::Terminal, observation, panels, scope, workspace::Model};
use std::{collections::HashMap, sync::Arc};
use voyager_contract::{
    Action, Actor, Context, CoreTerminalId, DirectorySource, Layout, PlacementId, Request,
    VesselId, VoyageId, WorkspaceView, caller::Caller, orchestration::Orchestration,
};

pub(crate) trait Calls {
    fn closing(&self, candidate: &Layout) -> Result<(), Error>;
    fn reopening(
        &mut self,
        candidate: &mut Layout,
        voyage: &VoyageId,
    ) -> Result<Vec<VesselId>, Error>;
    fn finished(&mut self, backend: &CoreTerminalId) -> Result<(), Error>;
    fn terminal(&mut self, backend: &CoreTerminalId) -> Result<Terminal, Error>;
}

pub(crate) enum Route<'a> {
    Close(&'a VoyageId),
    CancelClose { id: &'a VoyageId, plan: &'a str },
    ConfirmClose { id: &'a VoyageId, plan: &'a str },
    Package { type_id: &'a str },
    Edit,
}

pub(crate) struct Edit {
    pub(crate) candidate: Layout,
    pub(crate) reopening: Vec<VesselId>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Versions {
    pub(crate) sent: u64,
    pub(crate) now: u64,
}

pub(crate) fn changed(versions: Versions) -> String {
    let Versions { sent, now } = versions;
    format!(
        "Layout changed; part of what this change touches moved since version {sent}, and it is now {now}. Inspect the layout again, check your change still fits, then resend it with version {now}."
    )
}

pub(crate) fn route<'a>(
    fresh: bool,
    versions: Versions,
    current: impl FnOnce() -> bool,
    layout: &Arc<Layout>,
    scope: Option<&Context>,
    action: &'a Action,
) -> Result<Route<'a>, Error> {
    let cancelling = matches!(action, Action::CancelVoyageClose { .. });
    if !fresh && !cancelling {
        return Err(refused("Inspect the workspace before making a change"));
    }
    if !action.is_navigation() && !cancelling && !current() {
        return Err(refused(changed(versions)));
    }
    scope::check(layout, scope, action).map_err(refused)?;
    Ok(match action {
        Action::CloseVoyage { id } => Route::Close(id),
        Action::CancelVoyageClose { id, plan } => {
            native(
                scope,
                "Only the native user can cancel a Voyage confirmation",
            )?;
            Route::CancelClose { id, plan }
        }
        Action::ConfirmVoyageClose { id, plan } => {
            native(
                scope,
                "Human confirmation is required; agents cannot confirm Voyage shutdown",
            )?;
            Route::ConfirmClose { id, plan }
        }
        Action::RemoveVesselPackage { type_id } | Action::RestoreVesselPackage { type_id } => {
            Route::Package { type_id }
        }
        _ => Route::Edit,
    })
}

pub(crate) fn check_package(
    layout: &Arc<Layout>,
    scope: Option<&Context>,
    action: &Action,
    changed: bool,
) -> Result<(), Error> {
    if changed {
        return Err(refused(
            "Workspace changed; inspect before changing a Vessel package",
        ));
    }
    scope::check(layout, scope, action).map_err(refused)
}

pub(crate) fn source(action: &Action) -> Option<&DirectorySource> {
    match action {
        Action::CreateVoyageFromSource { source }
        | Action::CreateFleetWithVessel { source, .. } => Some(source),
        _ => None,
    }
}

pub(crate) fn check_source(
    layout: &Arc<Layout>,
    version: u64,
    source: &DirectorySource,
    listed: Option<Result<Vec<Terminal>, Error>>,
) -> Result<(), Error> {
    let terminals = listed
        .map(|listed| {
            listed.map_err(|error| {
                refused(format!("Live directory observation unavailable: {error:?}"))
            })
        })
        .transpose()?;
    observation::validate_source(layout, version, source, terminals.as_deref()).map_err(refused)
}

pub(crate) fn reloads_viewer(action: &Action) -> bool {
    matches!(
        action,
        Action::StartNewShell { .. } | Action::ReopenPlacement { .. }
    )
}

pub(crate) fn check_viewer(
    changed: bool,
    layout: &Arc<Layout>,
    scope: Option<&Context>,
    action: &Action,
) -> Result<(), Error> {
    if changed {
        return Err(refused(
            "Workspace changed; inspect before changing a terminal viewer",
        ));
    }
    scope::check(layout, scope, action).map_err(refused)
}

pub(crate) struct Writer<'a> {
    pub(crate) program: Option<&'a VesselId>,
    pub(crate) caller: Caller,
    pub(crate) config: &'a Orchestration,
    pub(crate) now: u64,
}

impl Writer<'_> {
    fn placed_in(&self, layout: &Layout, fleet: &voyager_contract::FleetId) -> Result<(), String> {
        match (self.caller, self.program) {
            (Caller::Agent, program) => scope::placed_in(layout, program, fleet),
            _ => Ok(()),
        }
    }

    fn actor(&self) -> Result<Actor, String> {
        match (self.caller, self.program) {
            (Caller::Person, None) => Ok(Actor::Person),
            (Caller::Voyager, Some(_)) => Ok(Actor::Voyager),
            (Caller::Agent, Some(id)) => Ok(Actor::Vessel { id: id.clone() }),
            _ => Err("The app could not tell who sent this state. Nothing was changed".into()),
        }
    }
}

pub(crate) fn edit(
    calls: &mut impl Calls,
    layout: &Layout,
    writer: &Writer<'_>,
    request: &Request,
    unconfirmed: &HashMap<String, String>,
) -> Result<Edit, Error> {
    let Writer {
        program, caller, ..
    } = *writer;
    let mut candidate = Model {
        layout: layout.clone(),
    };
    let ended = match &request.action {
        Action::RemovePlacement { id } => closed_program(layout, id, unconfirmed)
            .filter(|(_, backend)| ended(calls, backend))
            .map(|(vessel, _)| vessel),
        _ => None,
    };
    match (&request.action, ended) {
        (_, Some(vessel)) => {
            crate::workspace::discard_vessels(&mut candidate.layout, &[vessel]).map(drop)
        }
        (
            Action::StartNewShell {
                vessel_id,
                expected_backend,
            },
            None,
        ) => candidate.start_new_shell(vessel_id, expected_backend, &request.request_id),
        (Action::SetFleetState { fleet, word, line }, None) => writer
            .placed_in(layout, fleet)
            .and_then(|()| writer.actor())
            .and_then(|actor| {
                candidate.set_fleet_state(
                    fleet,
                    word.clone(),
                    line.clone(),
                    actor,
                    writer.now,
                    writer.config,
                )
            }),
        _ => candidate.apply_from(program, caller, request.action.clone()),
    }
    .map_err(refused)?;
    calls.closing(&candidate.layout)?;
    let reopening = match &request.action {
        Action::ReopenVoyage { id } => calls.reopening(&mut candidate.layout, id)?,
        _ => Vec::new(),
    };
    if let Action::StartNewShell {
        expected_backend, ..
    } = &request.action
    {
        calls.finished(expected_backend)?;
    }
    if let Action::ReopenPlacement { id, .. } = &request.action
        && let Some(backend) = reopen_backend(layout, id, unconfirmed).map_err(refused)?
    {
        let observed = calls.terminal(backend).map_err(|error| {
            refused(format!(
                "Terminal liveness unavailable; no viewer was reopened: {error:?}"
            ))
        })?;
        require_live(&observed, backend)?;
    }
    Ok(Edit {
        candidate: candidate.layout,
        reopening,
    })
}

fn closed_program(
    layout: &Layout,
    id: &PlacementId,
    unconfirmed: &HashMap<String, String>,
) -> Option<(VesselId, CoreTerminalId)> {
    let owner = panels::owner_of(layout, id).ok()?;
    let group = panels::group(layout, &owner).ok()?;
    if group.placed(id) {
        return None;
    }
    let vessel = &group.members.iter().find(|panel| &panel.id == id)?.vessel;
    let content = layout.vessels.iter().find(|item| &item.id == vessel)?;
    if !voyager_contract::launch::is_terminal_backed(&content.type_id)
        || crate::workspace::is_voyager(content)
        || content.start_pending.is_some()
        || content.shell_intent.is_some()
        || unconfirmed.contains_key(&content.id.0)
    {
        return None;
    }
    Some((vessel.clone(), content.backend.clone()?))
}

fn ended(calls: &mut impl Calls, backend: &CoreTerminalId) -> bool {
    match calls.terminal(backend) {
        Ok(observed) => observed.address == backend.0 && observed.has_ended(),
        Err(Error::Rejected { kind, .. }) => kind == "not_found",
        Err(Error::Uncertain(_)) => false,
    }
}

pub(crate) fn first_voyage(
    layout: Layout,
    cwd: &str,
    home_start: &str,
) -> Result<(Layout, VesselId), Error> {
    let mut model = Model { layout };
    model
        .apply(Action::CreateVoyage {
            name: "Voyager".into(),
            cwd: cwd.into(),
        })
        .map_err(refused)?;
    crate::workspace::drop_voyager_home_portal(&mut model.layout).map_err(refused)?;
    let home_terminal = model
        .add_first_home_terminal(cwd, home_start)
        .map_err(refused)?;
    Ok((model.layout, home_terminal))
}

pub(crate) fn visible_content(layout: &Layout, content: &VesselId) -> bool {
    let voyage = if layout.view == WorkspaceView::Home {
        layout.home.as_ref()
    } else {
        layout
            .voyages
            .iter()
            .find(|voyage| Some(&voyage.id) == layout.selected_voyage.as_ref())
    };
    let Some(voyage) = voyage else {
        return false;
    };
    if voyage
        .portal_layout
        .as_ref()
        .is_some_and(|column| column.visible)
        && let Some(portals) = panels::Group::of_portals(voyage)
        && voyage
            .portals
            .iter()
            .any(|panel| &panel.vessel == content && portals.on_screen(&panel.id))
    {
        return true;
    }
    let fleet = if layout.view == WorkspaceView::Home {
        voyage.fleets.first()
    } else {
        voyage
            .fleets
            .iter()
            .find(|fleet| Some(&fleet.id) == layout.selected_fleet.as_ref())
    };
    fleet.is_some_and(|fleet| {
        let group = panels::Group::of_fleet(fleet);
        fleet
            .placements
            .iter()
            .any(|panel| &panel.vessel == content && group.on_screen(&panel.id))
    })
}

pub(crate) fn reopen_backend<'a>(
    layout: &'a Layout,
    id: &PlacementId,
    unconfirmed: &HashMap<String, String>,
) -> Result<Option<&'a CoreTerminalId>, String> {
    let owner = panels::owner_of(layout, id)?;
    let panel = panels::group(layout, &owner)?
        .members
        .iter()
        .find(|panel| &panel.id == id)
        .ok_or("Panel not found")?;
    let content = layout
        .vessels
        .iter()
        .find(|item| item.id == panel.vessel)
        .ok_or("Panel content not found")?;
    if !voyager_contract::launch::is_terminal_backed(&content.type_id) {
        return Ok(None);
    }
    if content.start_pending.is_some()
        || content.shell_intent.is_some()
        || unconfirmed.contains_key(&content.id.0)
    {
        return Err("Terminal binding is unconfirmed; no viewer was reopened".into());
    }
    content
        .backend
        .as_ref()
        .map(Some)
        .ok_or_else(|| "Terminal has no confirmed backend; no program was started".into())
}

pub(crate) fn require_live(observed: &Terminal, expected: &CoreTerminalId) -> Result<(), Error> {
    if observed.address != expected.0
        || !observed.is_live()
        || observed.pid.is_none_or(|pid| pid == 0)
        || observed.start_unconfirmed()
    {
        return Err(refused(
            "Terminal is not confirmed live; no program was started",
        ));
    }
    Ok(())
}

fn native(scope: Option<&Context>, refusal: &str) -> Result<(), Error> {
    match scope {
        Some(_) => Err(refused(refusal)),
        None => Ok(()),
    }
}

fn refused(message: impl Into<String>) -> Error {
    Error::Rejected {
        kind: "invalid_workspace".into(),
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stale_change_is_refused_with_the_version_it_sent_and_the_current_one() {
        let mut model = Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "Crew".into(),
                cwd: "/tmp".into(),
            })
            .unwrap();
        let id = model.layout.voyages[0].fleets[0].id.clone();
        let layout = Arc::new(model.layout);
        let action = Action::Rename {
            target: voyager_contract::RenameTarget::Fleet { id },
            name: "Later".into(),
        };
        let versions = Versions { sent: 4, now: 7 };
        let Err(Error::Rejected { kind, message }) =
            route(true, versions, || false, &layout, None, &action)
        else {
            panic!("a stale rename was not refused");
        };
        assert_eq!(kind, "invalid_workspace");
        assert_eq!(
            message,
            "Layout changed; part of what this change touches moved since version 4, and it is now 7. Inspect the layout again, check your change still fits, then resend it with version 7."
        );
        assert!(route(true, versions, || true, &layout, None, &action).is_ok());
    }

    static NONE: Orchestration = Orchestration { states: None };

    fn agent() -> Writer<'static> {
        Writer {
            program: None,
            caller: Caller::Agent,
            config: &NONE,
            now: 0,
        }
    }

    struct Core(Result<Terminal, Error>, Result<(), Error>);

    impl Calls for Core {
        fn closing(&self, _: &Layout) -> Result<(), Error> {
            Ok(())
        }

        fn reopening(&mut self, _: &mut Layout, _: &VoyageId) -> Result<Vec<VesselId>, Error> {
            self.1.clone().map(|()| Vec::new())
        }

        fn finished(&mut self, _: &CoreTerminalId) -> Result<(), Error> {
            Ok(())
        }

        fn terminal(&mut self, _: &CoreTerminalId) -> Result<Terminal, Error> {
            self.0.clone()
        }
    }

    fn terminal(state: &str, reason: &str) -> Terminal {
        serde_json::from_value(serde_json::json!({
            "address": "t9", "labels": {}, "argv": ["bash"], "cwd": "/tmp", "state": state, "reason": reason, "pid": 123,
            "created_ms":0,"screen":"exact","cols":80,"rows":24,"status": {"state":"unknown", "turn":0, "reported":false}
        }))
        .unwrap()
    }

    fn closed_placement() -> (Layout, PlacementId) {
        let mut model = Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "Crew".into(),
                cwd: "/tmp".into(),
            })
            .unwrap();
        let placement = model.layout.voyages[0].fleets[0].placements[0].id.clone();
        let vessel = model.layout.voyages[0].fleets[0].placements[0]
            .vessel
            .clone();
        for content in model.layout.vessels.iter_mut().filter(|c| c.id == vessel) {
            content.backend = Some(CoreTerminalId("t9".into()));
            content.adopted = true;
        }
        model
            .apply(Action::RemovePlacement {
                id: placement.clone(),
            })
            .unwrap();
        (model.layout, placement)
    }

    fn remove(
        core: Result<Terminal, Error>,
        layout: &Layout,
        id: &PlacementId,
    ) -> Result<Edit, Error> {
        let request = Request {
            request_id: "remove".into(),
            expected_version: 1,
            action: Action::RemovePlacement { id: id.clone() },
        };
        edit(
            &mut Core(core, Ok(())),
            layout,
            &agent(),
            &request,
            &HashMap::new(),
        )
    }

    fn crew() -> (Layout, voyager_contract::FleetId, VesselId) {
        let mut model = Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "Crew".into(),
                cwd: "/tmp".into(),
            })
            .unwrap();
        model
            .apply(Action::CreateFleet {
                voyage: model.layout.voyages[0].id.clone(),
                name: "Other".into(),
            })
            .unwrap();
        let fleet = model.layout.voyages[0].fleets[0].id.clone();
        let vessel = model.layout.voyages[0].fleets[0].placements[0]
            .vessel
            .clone();
        (model.layout, fleet, vessel)
    }

    fn set_state(
        layout: &Layout,
        fleet: &voyager_contract::FleetId,
        word: &str,
        writer: &Writer<'_>,
    ) -> Result<Edit, Error> {
        let request = Request {
            request_id: "state".into(),
            expected_version: 1,
            action: Action::SetFleetState {
                fleet: fleet.clone(),
                word: voyager_contract::orchestration::StateWord::try_from(word.to_owned())
                    .unwrap(),
                line: "writing the parser".into(),
            },
        };
        edit(
            &mut Core(Ok(terminal("live", "")), Ok(())),
            layout,
            writer,
            &request,
            &HashMap::new(),
        )
    }

    #[test]
    fn a_state_write_names_the_bound_caller_as_its_setter() {
        let (layout, fleet, vessel) = crew();
        let cases = [
            (Caller::Person, None, Actor::Person),
            (
                Caller::Voyager,
                Some(VesselId("voyager".into())),
                Actor::Voyager,
            ),
            (
                Caller::Agent,
                Some(vessel.clone()),
                Actor::Vessel { id: vessel.clone() },
            ),
        ];
        for (caller, program, actor) in cases {
            let writer = Writer {
                program: program.as_ref(),
                caller,
                config: &NONE,
                now: 9,
            };
            let done = set_state(&layout, &fleet, "build", &writer).unwrap();
            let state = done.candidate.voyages[0].fleets[0].state.clone().unwrap();
            assert_eq!(state.set_by, actor, "{caller:?}");
            assert_eq!((state.since, state.updated), (9, 9));
        }
    }

    #[test]
    fn a_state_write_whose_caller_and_program_do_not_match_is_refused_not_attributed() {
        let (layout, fleet, vessel) = crew();
        for (caller, program) in [
            (Caller::Person, Some(&vessel)),
            (Caller::Voyager, None),
            (Caller::Agent, None),
        ] {
            let writer = Writer {
                program,
                caller,
                config: &NONE,
                now: 9,
            };
            assert!(
                matches!(
                    set_state(&layout, &fleet, "build", &writer),
                    Err(Error::Rejected { .. })
                ),
                "{caller:?} {program:?}"
            );
        }
    }

    #[test]
    fn an_agent_sets_only_a_fleet_that_holds_one_of_its_placements() {
        let (layout, fleet, vessel) = crew();
        let other = layout.voyages[0].fleets[1].id.clone();
        let writer = Writer {
            program: Some(&vessel),
            caller: Caller::Agent,
            config: &NONE,
            now: 9,
        };
        assert!(set_state(&layout, &fleet, "build", &writer).is_ok());
        let Err(Error::Rejected { message, .. }) = set_state(&layout, &other, "build", &writer)
        else {
            panic!("an agent set a Fleet it is not placed in");
        };
        assert!(message.contains("not placed in that Fleet"), "{message}");
        let voyager = Writer {
            program: Some(&vessel),
            caller: Caller::Voyager,
            config: &NONE,
            now: 9,
        };
        assert!(set_state(&layout, &other, "build", &voyager).is_ok());
    }

    #[test]
    fn a_listed_set_of_words_is_enforced_before_anything_is_saved() {
        use voyager_contract::orchestration::{Line, State, StateWord};
        let (layout, fleet, _) = crew();
        let config = Orchestration {
            states: Some(vec![State {
                word: StateWord::try_from("build".to_owned()).unwrap(),
                means: Line::try_from("code is written".to_owned()).unwrap(),
                when: Line::try_from("when the plan is approved".to_owned()).unwrap(),
            }]),
        };
        let writer = Writer {
            program: None,
            caller: Caller::Person,
            config: &config,
            now: 1,
        };
        assert!(set_state(&layout, &fleet, "build", &writer).is_ok());
        let Err(Error::Rejected { message, .. }) = set_state(&layout, &fleet, "shipping", &writer)
        else {
            panic!("an unlisted word was accepted");
        };
        assert!(message.contains("\"shipping\""), "{message}");
        assert!(message.contains("build (code is written)"), "{message}");
    }

    #[test]
    fn removing_a_closed_placement_whose_program_ended_deletes_it() {
        let (layout, id) = closed_placement();
        for ended in [
            Ok(terminal("finished", "exited")),
            Err(Error::Rejected {
                kind: "not_found".into(),
                message: "no such terminal".into(),
            }),
        ] {
            let edit = remove(ended, &layout, &id).unwrap();
            assert!(edit.candidate.voyages[0].fleets[0].placements.is_empty());
            assert!(
                edit.candidate
                    .vessels
                    .iter()
                    .all(|content| content.backend.as_ref().is_none_or(|b| b.0 != "t9"))
            );
            assert_eq!(edit.candidate.vessels.len(), layout.vessels.len() - 1);
        }
    }

    #[test]
    fn removing_a_closed_placement_whose_program_is_live_or_uncertain_stays_refused() {
        let (layout, id) = closed_placement();
        for answer in [
            Ok(terminal("live", "")),
            Ok(terminal("finished", "spawn_pending")),
            Err(Error::Uncertain("Core did not answer".into())),
            Err(Error::Rejected {
                kind: "internal".into(),
                message: "busy".into(),
            }),
        ] {
            let error = remove(answer, &layout, &id).err().unwrap();
            assert!(matches!(
                error,
                Error::Rejected { message, .. } if message == "Panel is not in this layout"
            ));
        }
    }

    #[test]
    fn reopening_a_voyage_while_core_cannot_answer_changes_nothing() {
        let (mut layout, _) = closed_placement();
        layout.voyages[0].closed = true;
        layout.voyages[0].fleets[0].closed = true;
        let id = layout.voyages[0].id.clone();
        let request = Request {
            request_id: "reopen".into(),
            expected_version: 1,
            action: Action::ReopenVoyage { id },
        };
        let mut core = Core(
            Ok(terminal("live", "")),
            Err(Error::Uncertain("Core did not answer".into())),
        );
        let error = edit(&mut core, &layout, &agent(), &request, &HashMap::new());
        assert!(matches!(error, Err(Error::Uncertain(_))));
    }
}

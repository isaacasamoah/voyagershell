use std::sync::Arc;

use crate::{core_shapes::Terminal, panels::Name, scope};
use voyager_contract::{
    Context, DirectorySource, Layout, NameOrigin, Placement, PlacementId, Vessel, WorkspaceView,
    context::{Branch, Directory as ContextDirectory, Facts},
    observation::{Directory, PlacementObservation, WorkspaceObservation},
};

pub(crate) fn effective_name(
    placement: &Placement,
    content: &Vessel,
    directory: &Directory,
) -> String {
    if placement.name_origin == NameOrigin::Deliberate
        || !voyager_contract::launch::is_terminal_backed(&content.type_id)
    {
        return placement.name.clone();
    }
    match directory {
        Directory::Live { path } | Directory::Starting { path } | Directory::Voyage { path } => {
            std::path::Path::new(path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("/")
                .to_owned()
        }
        Directory::Unavailable => "Folder unavailable".into(),
    }
}

pub(crate) fn agent_name(directory: &Directory) -> Option<String> {
    let Directory::Live { path } = directory else {
        return None;
    };
    Some(
        std::path::Path::new(path)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("/")
            .to_owned(),
    )
}

pub(crate) fn conversation_name(terminal: &Terminal) -> Option<String> {
    let title = terminal.title.trim();
    let program = terminal
        .foreground
        .as_ref()?
        .name
        .rsplit(['/', '\\'])
        .next()?;
    if !crate::agent_programs::is_agent_program(&program.to_ascii_lowercase())
        || title.is_empty()
        || title.len() > 192
        || title.chars().any(char::is_control)
        || title.eq_ignore_ascii_case(program)
        || title.starts_with(['/', '~'])
        || title.contains(['@', '\\'])
    {
        return None;
    }
    Some(title.to_owned())
}

pub(crate) fn voyage_names(
    layout: &Layout,
    terminals: &[Terminal],
) -> Vec<(voyager_contract::VoyageId, Name)> {
    layout
        .voyages
        .iter()
        .filter(|voyage| !voyage.closed && voyage.name_origin == NameOrigin::Automatic)
        .filter_map(|voyage| {
            let primary = voyage.primary_placement.as_ref()?;
            let panel = voyage
                .fleets
                .iter()
                .flat_map(|fleet| &fleet.placements)
                .find(|panel| &panel.id == primary)?;
            let content = layout
                .vessels
                .iter()
                .find(|content| content.id == panel.vessel)?;
            let backend = content.backend.as_ref()?;
            let terminal = terminals
                .iter()
                .find(|terminal| terminal.address == backend.0 && terminal.is_live())?;
            let name = agent_name(&directory(content, Some(terminal)))?;
            (name != voyage.name)
                .then(|| Name::new(name))
                .flatten()
                .map(|name| (voyage.id.clone(), name))
        })
        .collect()
}

pub(crate) fn directory(content: &Vessel, terminal: Option<&Terminal>) -> Directory {
    if voyager_contract::launch::is_terminal_backed(&content.type_id) && content.backend.is_some() {
        let Some(terminal) = terminal else {
            return Directory::Unavailable;
        };
        match &terminal.foreground {
            Some(process) if !process.cwd.is_empty() => Directory::Live {
                path: process.cwd.clone(),
            },
            None if terminal.is_live() && !terminal.cwd.is_empty() => Directory::Starting {
                path: terminal.cwd.clone(),
            },
            _ => Directory::Unavailable,
        }
    } else {
        Directory::Starting {
            path: content.cwd.clone(),
        }
    }
}

pub(crate) fn validate_source(
    layout: &Arc<Layout>,
    version: u64,
    source: &DirectorySource,
    terminals: Option<&[Terminal]>,
) -> Result<(), String> {
    let active = match source {
        DirectorySource::Live { placement_id, .. }
        | DirectorySource::Starting { placement_id, .. } => Some(placement_id.clone()),
        DirectorySource::Voyage { .. } => None,
    };
    let facts = capture(
        layout,
        version,
        &Context::Workspace,
        active.clone(),
        terminals,
    )?;
    let valid = match source {
        DirectorySource::Live {
            placement_id,
            vessel_id,
            backend,
            cwd,
        } => facts.panels.iter().any(|panel| {
            &panel.placement_id == placement_id
                && &panel.vessel_id == vessel_id
                && panel.backend.as_ref() == Some(backend)
                && matches!(&panel.directory, Directory::Live { path } if path == cwd)
        }),
        DirectorySource::Starting {
            placement_id,
            vessel_id,
            cwd,
        } => facts.panels.iter().any(|panel| {
            &panel.placement_id == placement_id
                && &panel.vessel_id == vessel_id
                && matches!(&panel.directory, Directory::Starting { path } if path == cwd)
        }),
        DirectorySource::Voyage { voyage_id, cwd } => {
            let selected = match &layout.view {
                WorkspaceView::Home => layout.home.as_ref(),
                WorkspaceView::Fleet => layout
                    .voyages
                    .iter()
                    .find(|voyage| Some(&voyage.id) == layout.selected_voyage.as_ref()),
            };
            selected
                .is_some_and(|voyage| &voyage.id == voyage_id && voyage.cwd.as_ref() == Some(cwd))
        }
    };
    if valid {
        Ok(())
    } else {
        Err("Working directory changed or is unavailable; reopen the choice".into())
    }
}

pub(crate) fn capture(
    layout: &Arc<Layout>,
    version: u64,
    scope: &Context,
    active: Option<PlacementId>,
    terminals: Option<&[Terminal]>,
) -> Result<WorkspaceObservation, String> {
    let visible = scope::project(layout, Some(scope));
    let panels = visible
        .containers()
        .flat_map(|voyage| {
            voyage
                .fleets
                .iter()
                .flat_map(|fleet| &fleet.placements)
                .chain(&voyage.portals)
        })
        .filter_map(|placement| {
            let content = visible
                .vessels
                .iter()
                .find(|item| item.id == placement.vessel)?;
            let terminal = content.backend.as_ref().and_then(|backend| {
                terminals?
                    .iter()
                    .find(|terminal| terminal.address == backend.0)
            });
            let foreground = terminal.and_then(|terminal| terminal.foreground.as_ref());
            let directory = directory(content, terminal);
            let name = effective_name(placement, content, &directory);
            Some(PlacementObservation {
                placement_id: placement.id.clone(),
                vessel_id: content.id.clone(),
                backend: content.backend.clone(),
                directory,
                program: foreground.map(|process| process.name.clone()),
                conversation_name: terminal.and_then(conversation_name),
                effective_name: name,
            })
        })
        .collect::<Vec<_>>();
    if let Some(id) = &active {
        let selected = match &layout.view {
            WorkspaceView::Home => layout.home.as_ref(),
            WorkspaceView::Fleet => layout
                .voyages
                .iter()
                .find(|voyage| Some(&voyage.id) == layout.selected_voyage.as_ref()),
        };
        let found = selected.is_some_and(|voyage| {
            voyage.fleets.iter().any(|fleet| {
                (matches!(layout.view, WorkspaceView::Home)
                    || Some(&fleet.id) == layout.selected_fleet.as_ref())
                    && crate::panels::Group::of_fleet(fleet).on_screen(id)
            }) || voyage
                .portal_layout
                .as_ref()
                .is_some_and(|column| column.visible)
                && crate::panels::Group::of_portals(voyage)
                    .is_some_and(|portals| portals.on_screen(id))
        });
        if !found || !panels.iter().any(|panel| &panel.placement_id == id) {
            return Err("Active placement is not visible in the selected workspace".into());
        }
    }
    let ended = active
        .as_ref()
        .and_then(|id| panels.iter().find(|panel| &panel.placement_id == id))
        .and_then(|panel| panel.backend.as_ref())
        .and_then(|backend| {
            terminals?
                .iter()
                .find(|terminal| terminal.address == backend.0)
        })
        .is_some_and(|terminal| terminal.has_ended());
    let directory = active
        .as_ref()
        .and_then(|id| panels.iter().find(|panel| &panel.placement_id == id))
        .and_then(|panel| (!ended).then(|| panel.directory.clone()))
        .or_else(|| {
            let voyage = match &visible.view {
                WorkspaceView::Home => visible.home.as_ref(),
                WorkspaceView::Fleet => visible
                    .voyages
                    .iter()
                    .find(|voyage| Some(&voyage.id) == visible.selected_voyage.as_ref()),
            }?;
            voyage
                .cwd
                .as_ref()
                .map(|path| Directory::Voyage { path: path.clone() })
        })
        .unwrap_or(Directory::Unavailable);
    Ok(WorkspaceObservation {
        version,
        active,
        directory,
        panels,
        branch: Branch::Unavailable,
    })
}

pub fn resolve(mut observation: WorkspaceObservation) -> WorkspaceObservation {
    let path = match &observation.directory {
        Directory::Live { path } | Directory::Voyage { path } | Directory::Starting { path } => {
            Some(path.clone())
        }
        Directory::Unavailable => None,
    };
    if let Some(path) = path {
        observation.branch = crate::context::resolve(Facts {
            version: observation.version,
            scope: Context::Workspace,
            path: Vec::new(),
            directory: ContextDirectory::Known { path },
            branch: Branch::Unavailable,
        })
        .branch;
    }
    observation
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Model;
    use voyager_contract::{Action, CoreTerminalId};

    #[test]
    fn automatic_voyage_name_follows_only_its_original_vessel() {
        let mut model = Model::default();
        model
            .apply(Action::CreateVoyageFromSource {
                source: DirectorySource::Voyage {
                    voyage_id: voyager_contract::VoyageId("source".into()),
                    cwd: "/tmp/original".into(),
                },
            })
            .unwrap();
        let first = model.layout.voyages[0].fleets[0].placements[0].clone();
        model
            .layout
            .vessels
            .iter_mut()
            .find(|item| item.id == first.vessel)
            .unwrap()
            .backend = Some(CoreTerminalId("t1".into()));
        model
            .apply(Action::CreateVessel {
                type_id: "terminal".into(),
                destination: voyager_contract::ContentDestination::Placement {
                    owner: voyager_contract::PlacementOwner::Fleet {
                        id: model.layout.voyages[0].fleets[0].id.clone(),
                    },
                    insertion: voyager_contract::PlacementInsertion::Beside {
                        id: first.id.clone(),
                        side: voyager_contract::Side::Left,
                    },
                },
                launch: None,
            })
            .unwrap();
        model.layout.voyages[0].fleets[0].placements.reverse();
        let mut terminal: Terminal = serde_json::from_value(serde_json::json!({ "address":"t1", "labels":{}, "argv":["bash"], "cwd":"/tmp/original", "state":"live", "created_ms":1, "screen":"exact", "cols":80, "rows":24, "foreground":{"pid":1,"name":"bash","argv":["bash"],"cwd":"/tmp/changed"} })).unwrap();
        assert_eq!(
            voyage_names(&model.layout, &[terminal.clone()]),
            vec![(
                model.layout.voyages[0].id.clone(),
                Name::new("changed").unwrap()
            )]
        );
        assert_eq!(
            model.layout.voyages[0].cwd.as_deref(),
            Some("/tmp/original")
        );
        terminal.address = "t2".into();
        assert!(voyage_names(&model.layout, &[terminal.clone()]).is_empty());
        terminal.address = "t1".into();
        model
            .apply(Action::Rename {
                target: voyager_contract::RenameTarget::Voyage {
                    id: model.layout.voyages[0].id.clone(),
                },
                name: "My Voyage".into(),
            })
            .unwrap();
        assert!(voyage_names(&model.layout, &[terminal]).is_empty());
    }

    #[test]
    fn bound_terminal_without_live_observation_never_reports_starting_cwd_as_live() {
        let mut model = Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "Project".into(),
                cwd: "/tmp".into(),
            })
            .unwrap();
        let placement = model.layout.voyages[0].fleets[0].placements[0].id.clone();
        let vessel_id = model.layout.voyages[0].fleets[0].placements[0]
            .vessel
            .clone();
        model
            .layout
            .vessels
            .iter_mut()
            .find(|content| content.id == vessel_id)
            .unwrap()
            .backend = Some(CoreTerminalId("t1".into()));
        let layout = Arc::new(model.layout);
        let observed = capture(
            &layout,
            7,
            &Context::Workspace,
            Some(placement.clone()),
            None,
        )
        .unwrap();
        let panel = observed
            .panels
            .iter()
            .find(|panel| panel.placement_id == placement)
            .unwrap();
        assert_eq!(panel.directory, Directory::Unavailable);
        assert_eq!(panel.backend, Some(CoreTerminalId("t1".into())));
        assert_eq!(observed.branch, Branch::Unavailable);
        let terminal: Terminal = serde_json::from_value(serde_json::json!({
            "address": "t1", "labels": {}, "argv": ["bash"], "cwd": "/tmp/old", "state": "finished", "pid": 123,
            "created_ms": 1, "screen": "", "cols": 80, "rows": 24
        })).unwrap();
        let ended = capture(
            &layout,
            7,
            &Context::Workspace,
            Some(placement.clone()),
            Some(&[terminal]),
        )
        .unwrap();
        assert_eq!(
            ended.directory,
            Directory::Voyage {
                path: "/tmp".into()
            }
        );
        assert_eq!(
            ended
                .panels
                .iter()
                .find(|panel| panel.placement_id == placement)
                .unwrap()
                .directory,
            Directory::Unavailable
        );
        assert!(
            capture(
                &layout,
                7,
                &Context::Workspace,
                Some(PlacementId("missing".into())),
                None
            )
            .is_err()
        );
    }

    #[test]
    fn live_terminal_before_its_first_foreground_sample_shows_its_start_folder() {
        let mut model = Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "Project".into(),
                cwd: "/tmp".into(),
            })
            .unwrap();
        let placement = model.layout.voyages[0].fleets[0].placements[0].clone();
        model
            .layout
            .vessels
            .iter_mut()
            .find(|content| content.id == placement.vessel)
            .unwrap()
            .backend = Some(CoreTerminalId("t1".into()));
        let layout = Arc::new(model.layout);
        let terminal = |foreground: serde_json::Value| -> Terminal {
            serde_json::from_value(serde_json::json!({
                "address": "t1", "labels": {}, "argv": ["bash"], "cwd": "/tmp/project", "state": "live",
                "created_ms": 1, "screen": "exact", "cols": 80, "rows": 24, "foreground": foreground
            }))
            .unwrap()
        };
        let observe = |terminal: Terminal| {
            capture(
                &layout,
                7,
                &Context::Workspace,
                Some(placement.id.clone()),
                Some(&[terminal]),
            )
            .unwrap()
        };
        let unsampled = observe(terminal(serde_json::Value::Null));
        assert_eq!(
            unsampled.directory,
            Directory::Starting {
                path: "/tmp/project".into()
            }
        );
        assert_eq!(unsampled.panels[0].effective_name, "project");
        let sampled = observe(terminal(serde_json::json!({
            "pid": 1, "name": "bash", "argv": ["bash"], "cwd": "/tmp/project"
        })));
        assert_eq!(
            sampled.directory,
            Directory::Live {
                path: "/tmp/project".into()
            }
        );
        assert_eq!(
            sampled.panels[0].effective_name,
            unsampled.panels[0].effective_name
        );
    }

    #[test]
    fn selected_voyage_directory_is_bound_to_its_identity() {
        let mut model = Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "Project".into(),
                cwd: "/tmp/project".into(),
            })
            .unwrap();
        let voyage = model.layout.voyages[0].id.clone();
        let layout = Arc::new(model.layout);
        let source = DirectorySource::Voyage {
            voyage_id: voyage,
            cwd: "/tmp/project".into(),
        };
        assert!(validate_source(&layout, 7, &source, None).is_ok());
        let stale = DirectorySource::Voyage {
            voyage_id: voyager_contract::VoyageId("wrong".into()),
            cwd: "/tmp/project".into(),
        };
        assert!(validate_source(&layout, 7, &stale, None).is_err());
        let mut candidate = Model {
            layout: (*layout).clone(),
        };
        candidate
            .apply(Action::CreateVoyageFromSource { source })
            .unwrap();
        let selected = candidate.layout.voyages.last().unwrap();
        assert_eq!(selected.name, "project");
        assert_eq!(selected.cwd.as_deref(), Some("/tmp/project"));
        assert_eq!(
            candidate.layout.selected_voyage.as_ref(),
            Some(&selected.id)
        );
        assert_eq!(
            candidate.layout.selected_fleet.as_ref(),
            Some(&selected.fleets[0].id)
        );
    }

    #[test]
    fn chosen_fleet_creates_only_the_selected_content_in_the_captured_directory() {
        let mut model = Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "Project".into(),
                cwd: "/tmp/project".into(),
            })
            .unwrap();
        let voyage = model.layout.voyages[0].id.clone();
        let source = DirectorySource::Voyage {
            voyage_id: voyage.clone(),
            cwd: "/tmp/project".into(),
        };
        let before = model.layout.vessels.len();
        model
            .apply(Action::CreateFleetWithVessel {
                voyage: voyage.clone(),
                name: "Fleet 2".into(),
                source: source.clone(),
                type_id: "dashboard".into(),
                launch: None,
            })
            .unwrap();
        let fleet = model.layout.voyages[0].fleets.last().unwrap();
        assert_eq!(model.layout.selected_fleet.as_ref(), Some(&fleet.id));
        assert_eq!(model.layout.vessels.len(), before + 1);
        let content = model
            .layout
            .vessels
            .iter()
            .find(|content| content.id == fleet.placements[0].vessel)
            .unwrap();
        assert_eq!(content.type_id, "dashboard");
        assert_eq!(content.cwd, "/tmp/project");
        assert!(content.backend.is_none());
        let saved = model.layout.clone();
        assert!(
            model
                .apply(Action::CreateFleetWithVessel {
                    voyage: voyager_contract::VoyageId("wrong".into()),
                    name: "Fleet".into(),
                    source,
                    type_id: "terminal".into(),
                    launch: None
                })
                .is_err()
        );
        assert_eq!(model.layout, saved);
    }

    #[test]
    fn legacy_and_explicit_names_survive_while_automatic_names_follow_directory() {
        let legacy: Placement = serde_json::from_value(
            serde_json::json!({"id":"p", "vessel":"c", "name":"Terminal 1"}),
        )
        .unwrap();
        assert_eq!(legacy.name_origin, NameOrigin::Deliberate);
        assert_eq!(
            agent_name(&Directory::Live {
                path: "/tmp/project".into()
            })
            .as_deref(),
            Some("project")
        );
        assert_eq!(agent_name(&Directory::Unavailable), None);
        assert_eq!(
            agent_name(&Directory::Starting {
                path: "/tmp/project".into()
            }),
            None
        );
        let mut model = Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "Project".into(),
                cwd: "/tmp/project".into(),
            })
            .unwrap();
        let panel = &model.layout.voyages[0].fleets[0].placements[0];
        let id = panel.id.clone();
        let content = model
            .layout
            .vessels
            .iter()
            .find(|content| content.id == panel.vessel)
            .unwrap();
        let dir = Directory::Live {
            path: "/tmp/changed".into(),
        };
        assert_eq!(effective_name(panel, content, &dir), "changed");
        model
            .apply(Action::Rename {
                target: voyager_contract::RenameTarget::Vessel { id },
                name: "My task".into(),
            })
            .unwrap();
        let panel = &model.layout.voyages[0].fleets[0].placements[0];
        let content = model
            .layout
            .vessels
            .iter()
            .find(|content| content.id == panel.vessel)
            .unwrap();
        assert_eq!(panel.name_origin, NameOrigin::Deliberate);
        assert_eq!(effective_name(panel, content, &dir), "My task");
    }

    #[test]
    fn closed_containers_reopen_the_same_content_without_changing_context() {
        let mut model = Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "Project".into(),
                cwd: "/tmp/project".into(),
            })
            .unwrap();
        let voyage = model.layout.voyages[0].id.clone();
        let fleet = model.layout.voyages[0].fleets[0].id.clone();
        let panel = model.layout.voyages[0].fleets[0].placements[0].clone();
        model
            .layout
            .vessels
            .iter_mut()
            .find(|content| content.id == panel.vessel)
            .unwrap()
            .backend = Some(CoreTerminalId("t1".into()));
        model
            .apply(Action::Dock {
                context: Context::Vessel {
                    id: panel.id.clone(),
                },
            })
            .unwrap();
        let context = model.layout.context.clone();
        model
            .apply(Action::CloseFleet { id: fleet.clone() })
            .unwrap();
        assert_eq!(model.layout.selected_fleet, None);
        assert_eq!(model.layout.context, context);
        assert!(model.layout.voyages[0].fleets[0].closed);
        model
            .apply(Action::ReopenFleet { id: fleet.clone() })
            .unwrap();
        model
            .apply(Action::CloseVoyage { id: voyage.clone() })
            .unwrap();
        assert_eq!(model.layout.view, WorkspaceView::Home);
        assert_eq!(model.layout.voyages[0].closed_order, 1);
        assert_eq!(model.layout.context, context);
        model
            .apply(Action::ReopenVoyage { id: voyage.clone() })
            .unwrap();
        model
            .apply(Action::CloseVoyage { id: voyage.clone() })
            .unwrap();
        assert_eq!(model.layout.voyages[0].closed_order, 2);
        model.apply(Action::ReopenVoyage { id: voyage }).unwrap();
        assert_eq!(model.layout.selected_fleet.as_ref(), Some(&fleet));
        assert_eq!(model.layout.voyages[0].fleets[0].placements[0].id, panel.id);
        assert_eq!(
            model
                .layout
                .vessels
                .iter()
                .find(|content| content.id == panel.vessel)
                .unwrap()
                .backend,
            Some(CoreTerminalId("t1".into()))
        );
    }

    #[test]
    fn an_active_portal_is_observed_only_while_its_column_shows_it() {
        let mut model = Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "Project".into(),
                cwd: "/tmp".into(),
            })
            .unwrap();
        let voyage = model.layout.voyages[0].id.clone();
        for address in ["t1", "t2"] {
            model
                .adopt(
                    voyager_contract::place::Place::Portal {
                        voyage: voyage.clone(),
                    },
                    &CoreTerminalId(address.into()),
                    "/tmp".into(),
                    voyager_contract::launch::Launch::Terminal,
                    None,
                    voyager_contract::caller::Caller::Agent,
                )
                .unwrap();
        }
        let portal = model.layout.voyages[0].portals[0].id.clone();
        let other = model.layout.voyages[0].portals[1].id.clone();
        let observe = |model: &Model| {
            capture(
                &Arc::new(model.layout.clone()),
                7,
                &Context::Workspace,
                Some(portal.clone()),
                None,
            )
        };
        assert!(observe(&model).is_ok());
        for visible in [false, true] {
            model
                .apply(Action::SetPortalPresentation {
                    voyage: voyage.clone(),
                    visible: Some(visible),
                    mode: None,
                    width: None,
                })
                .unwrap();
            assert_eq!(observe(&model).is_ok(), visible);
        }
        model
            .apply(Action::SetPlacementMaximized {
                id: other,
                maximized: true,
            })
            .unwrap();
        assert!(observe(&model).is_err());
    }
}

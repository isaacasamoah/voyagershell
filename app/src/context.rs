use std::{collections::BTreeSet, fs, io::Read, path::Path, sync::Arc};
use voyager_contract::{
    Context, Layout, Placement,
    context::{Branch, Directory, Facts, Focus},
};

pub(crate) fn capture(layout: &Arc<Layout>, version: u64) -> Result<Facts, String> {
    let focus = focus(layout, version)?;
    let scoped = crate::scope::project(layout, Some(&layout.context));
    let directories: BTreeSet<_> = scoped
        .vessels
        .iter()
        .map(|content| content.cwd.as_str())
        .collect();
    let directory = match directories.len() {
        1 => directories
            .first()
            .filter(|path| path.len() <= 4096)
            .map_or(Directory::Unavailable, |path| Directory::Known {
                path: (*path).to_owned(),
            }),
        0 => Directory::Unavailable,
        _ => Directory::Multiple,
    };
    Ok(Facts {
        version,
        scope: layout.context.clone(),
        path: focus.path,
        directory,
        branch: Branch::Unavailable,
    })
}

pub fn resolve(mut facts: Facts) -> Facts {
    if let Directory::Known { path } = &facts.directory {
        facts.branch = branch(Path::new(path));
    }
    facts
}

fn small_file(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(4097)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= 4096)
        .then(|| String::from_utf8(bytes).ok())
        .flatten()
}

fn branch(cwd: &Path) -> Branch {
    if !cwd.is_dir() {
        return Branch::Unavailable;
    }
    for parent in cwd.ancestors().take(128) {
        let marker = parent.join(".git");
        match fs::symlink_metadata(&marker) {
            Ok(_) => (),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Branch::Unavailable,
        }
        let git = if marker.is_dir() {
            marker
        } else if marker.is_file() {
            let Some(value) = small_file(&marker) else {
                return Branch::Unavailable;
            };
            let Some(path) = value.trim().strip_prefix("gitdir: ") else {
                return Branch::Unavailable;
            };
            parent.join(path)
        } else {
            return Branch::Unavailable;
        };
        let Some(value) = small_file(&git.join("HEAD")) else {
            return Branch::Unavailable;
        };
        let head = value.trim();
        if let Some(name) = head.strip_prefix("ref: refs/heads/") {
            return if !name.is_empty() && !name.contains(['\n', '\r']) {
                Branch::Named { name: name.into() }
            } else {
                Branch::Unavailable
            };
        }
        return if matches!(head.len(), 40 | 64) && head.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            Branch::Detached
        } else {
            Branch::Unavailable
        };
    }
    Branch::Unavailable
}

pub(crate) fn focus(layout: &Layout, revision: u64) -> Result<Focus, String> {
    let mut focus = Focus {
        scope: layout.context.clone(),
        path: vec!["Overwatch".into()],
        cwd: None,
        revision,
    };
    if layout.context == Context::Workspace {
        return Ok(focus);
    }
    for voyage in layout.containers() {
        let home = layout
            .home
            .as_ref()
            .is_some_and(|home| home.id == voyage.id);
        let prefix = if home {
            vec!["Home".to_owned()]
        } else {
            vec![voyage.name.clone()]
        };
        if matches!(&layout.context, Context::Voyage { id } if id == &voyage.id) {
            focus.path = prefix.clone();
            focus.cwd = directory(
                layout,
                voyage
                    .fleets
                    .iter()
                    .flat_map(|fleet| fleet.placements.iter())
                    .chain(voyage.portals.iter()),
            );
            return Ok(focus);
        }
        for fleet in &voyage.fleets {
            if matches!(&layout.context, Context::Fleet { id } if id == &fleet.id) {
                focus.path = prefix.clone();
                if !home {
                    focus.path.push(fleet.name.clone());
                }
                focus.cwd = directory(layout, fleet.placements.iter());
                return Ok(focus);
            }
            if let Some(placement) = fleet
                .placements
                .iter()
                .find(|p| matches!(&layout.context, Context::Vessel { id } if id == &p.id))
            {
                let content = layout
                    .vessels
                    .iter()
                    .find(|c| c.id == placement.vessel)
                    .ok_or("Focused content is missing")?;
                focus.path = prefix.clone();
                if !home {
                    focus.path.push(fleet.name.clone());
                }
                focus.path.push(placement.name.clone());
                focus.cwd = Some(content.cwd.clone());
                return Ok(focus);
            }
        }
        if let Some(placement) = voyage
            .portals
            .iter()
            .find(|p| matches!(&layout.context, Context::Portal { id } if id == &p.id))
        {
            let content = layout
                .vessels
                .iter()
                .find(|c| c.id == placement.vessel)
                .ok_or("Focused content is missing")?;
            focus.path = prefix;
            focus.path.push(placement.name.clone());
            focus.cwd = Some(content.cwd.clone());
            return Ok(focus);
        }
    }
    Err("Focused workspace target is missing".into())
}

fn directory<'a>(
    layout: &Layout,
    placements: impl Iterator<Item = &'a Placement>,
) -> Option<String> {
    let mut dirs =
        placements.filter_map(|placement| layout.vessels.iter().find(|c| c.id == placement.vessel));
    let first = &dirs.next()?.cwd;
    dirs.all(|content| &content.cwd == first)
        .then(|| first.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use voyager_contract::Action;

    #[test]
    fn focus_names_and_directory_follow_the_dock_not_navigation() {
        let mut model = crate::workspace::Model::default();
        model
            .apply(voyager_contract::Action::CreateVoyage {
                name: "Alpha".into(),
                cwd: "/alpha".into(),
            })
            .unwrap();
        let voyage = model.layout.voyages[0].id.clone();
        let fleet = model.layout.voyages[0].fleets[0].id.clone();
        let placement = model.layout.voyages[0].fleets[0].placements[0].clone();
        model
            .apply(voyager_contract::Action::CreateVoyage {
                name: "Beta".into(),
                cwd: "/beta".into(),
            })
            .unwrap();
        model
            .apply(voyager_contract::Action::Dock {
                context: Context::Vessel {
                    id: placement.id.clone(),
                },
            })
            .unwrap();
        let captured = focus(&model.layout, 42).unwrap();
        assert_eq!(captured.scope, model.layout.context);
        assert_eq!(captured.path, ["Alpha", "Fleet 1", "Terminal 1"]);
        assert_eq!(captured.cwd.as_deref(), Some("/alpha"));
        assert_eq!(captured.revision, 42);
        model.layout.voyages[0].name = "Renamed".into();
        assert_eq!(captured.path[0], "Alpha");
        model.layout.context = Context::Fleet { id: fleet };
        assert_eq!(
            focus(&model.layout, 43).unwrap().path,
            ["Renamed", "Fleet 1"]
        );
        model.layout.context = Context::Voyage { id: voyage };
        assert_eq!(focus(&model.layout, 44).unwrap().path, ["Renamed"]);
        assert_eq!(
            focus(&model.layout, 44).unwrap().cwd.as_deref(),
            Some("/alpha")
        );
        model.layout.voyages[0].portals.push(Placement {
            id: voyager_contract::PlacementId("portal".into()),
            vessel: placement.vessel,
            name: "Portal test".into(),
            name_origin: voyager_contract::NameOrigin::Deliberate,
            hidden: false,
        });
        model.layout.context = Context::Portal {
            id: voyager_contract::PlacementId("portal".into()),
        };
        assert_eq!(
            focus(&model.layout, 45).unwrap().path,
            ["Renamed", "Portal test"]
        );
        model.layout.context = Context::Workspace;
        assert_eq!(focus(&model.layout, 46).unwrap().path, ["Overwatch"]);
        assert_eq!(focus(&model.layout, 46).unwrap().scope, Context::Workspace);
        assert!(focus(&model.layout, 46).unwrap().cwd.is_none());
    }

    #[test]
    fn dock_facts_read_worktree_metadata_and_keep_multiple_directories_honest() {
        let root = std::env::temp_dir().join(format!("voyager-context-{}", std::process::id()));
        let project = root.join("project");
        let git = root.join("metadata");
        fs::create_dir_all(project.join("nested")).unwrap();
        fs::create_dir_all(&git).unwrap();
        fs::write(project.join(".git"), "gitdir: ../metadata\n").unwrap();
        fs::write(git.join("HEAD"), "ref: refs/heads/feature/work\n").unwrap();
        let mut model = crate::workspace::Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "One".into(),
                cwd: project.join("nested").to_string_lossy().into_owned(),
            })
            .unwrap();
        let facts = resolve(capture(&Arc::new(model.layout.clone()), 42).unwrap());
        assert_eq!(facts.scope, Context::Workspace);
        assert_eq!(facts.version, 42);
        assert_eq!(
            facts.branch,
            Branch::Named {
                name: "feature/work".into()
            }
        );
        fs::write(
            git.join("HEAD"),
            "0123456789abcdef0123456789abcdef01234567\n",
        )
        .unwrap();
        assert_eq!(
            resolve(capture(&Arc::new(model.layout.clone()), 43).unwrap()).branch,
            Branch::Detached
        );
        model
            .apply(Action::CreateVoyage {
                name: "Two".into(),
                cwd: "/different".into(),
            })
            .unwrap();
        let facts = resolve(capture(&Arc::new(model.layout.clone()), 44).unwrap());
        assert_eq!(facts.directory, Directory::Multiple);
        assert_eq!(facts.branch, Branch::Unavailable);
        fs::remove_dir_all(root).unwrap();
    }
}

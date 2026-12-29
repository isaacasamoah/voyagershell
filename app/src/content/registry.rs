use super::{
    manifest,
    package::read_bounded,
    problem::{Problem, joined},
    script::{self, VesselPackage},
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};
use voyager_contract::content::{
    Actions, Availability, Backend, BackendKind, DataDescription, Description, Manifest,
    NativeHost, NativeView, Placement,
};

const FILE: &str = "manifest.json";
const REMOVED_SUFFIX: &str = ".removed";

type Stamp = (SystemTime, u64);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Signature {
    Manifest(Stamp),
    Script {
        file: Stamp,
        has_entry: bool,
        has_toolkit_file: bool,
    },
}

#[derive(Clone, Debug)]
pub(crate) enum Listing {
    Manifest(Option<Box<Manifest>>),
    Script(Option<VesselPackage>),
}

struct Package {
    signature: Option<Signature>,
    removed: bool,
    listing: Listing,
    problems: Vec<Problem>,
}

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub folder: String,
    pub removed: bool,
    pub listing: Listing,
    pub problems: Vec<Problem>,
}

impl Entry {
    fn type_id(&self) -> &str {
        match &self.listing {
            Listing::Manifest(Some(manifest)) => &manifest.id,
            _ => &self.folder,
        }
    }

    fn works(&self) -> bool {
        !self.removed
            && matches!(
                self.listing,
                Listing::Manifest(Some(_)) | Listing::Script(Some(_))
            )
    }

    pub(crate) fn into_manifest(self) -> Result<Box<Manifest>, String> {
        if self.removed {
            return Err("Vessel package is removed".into());
        }
        match self.listing {
            Listing::Manifest(Some(manifest)) => Ok(manifest),
            _ => Err(format!(
                "Vessel type is unavailable: {}",
                joined(&self.problems)
            )),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InstalledType {
    Manifest(Box<Manifest>),
    Script(PathBuf),
}

pub struct Registry {
    dir: PathBuf,
    limit: usize,
    reserved: fn(&str) -> bool,
    packages: Mutex<BTreeMap<String, Package>>,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let metadata = fs::metadata(path).ok()?;
    Some((metadata.modified().ok()?, metadata.len()))
}

fn signature(folder: &Path) -> Option<Signature> {
    if folder.join(script::FILE).is_file() {
        Some(Signature::Script {
            file: stamp(&folder.join(script::FILE))?,
            has_entry: folder.join(script::ENTRY).is_file(),
            has_toolkit_file: script::has_toolkit_file(folder),
        })
    } else {
        stamp(&folder.join(FILE)).map(Signature::Manifest)
    }
}

fn holds_package(folder: &Path) -> bool {
    folder.join(script::FILE).is_file() || folder.join(FILE).is_file()
}

impl Registry {
    pub fn new(dir: PathBuf, limit: usize, reserved: fn(&str) -> bool) -> Self {
        Self {
            dir,
            limit,
            reserved,
            packages: Mutex::new(BTreeMap::new()),
        }
    }

    fn folders(&self) -> BTreeMap<String, (PathBuf, bool)> {
        let mut found = BTreeMap::new();
        let Ok(listing) = fs::read_dir(&self.dir) else {
            return found;
        };
        for entry in listing.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            match name
                .strip_prefix('.')
                .and_then(|hidden| hidden.strip_suffix(REMOVED_SUFFIX))
            {
                Some(original) if holds_package(&path) => {
                    found.entry(original.to_owned()).or_insert((path, true));
                }
                Some(_) => {}
                None if holds_package(&path) => {
                    found.insert(name, (path, false));
                }
                None => {}
            }
        }
        found
    }

    fn read_manifest(&self, folder: &Path) -> Result<Manifest, Vec<Problem>> {
        let exists = |relative: &str| folder.join(relative).is_file();
        let reserved = |id: &str| (self.reserved)(id);
        let environment = manifest::Environment {
            exists: &exists,
            reserved: &reserved,
        };
        read_bounded(&folder.join(FILE), self.limit)
            .map_err(|error| vec![Problem::new(FILE, error)])
            .and_then(|bytes| manifest::load(&bytes, &environment))
    }

    fn reread(&self, name: &str, folder: &Path, package: &mut Package) {
        if matches!(package.signature, Some(Signature::Script { .. })) {
            match script::check(folder, name, self.limit, self.reserved) {
                Ok(read) => {
                    package.listing = Listing::Script(Some(read));
                    package.problems.clear();
                }
                Err(problems) => {
                    if matches!(package.listing, Listing::Manifest(_)) {
                        package.listing = Listing::Script(None);
                    }
                    package.problems = problems;
                }
            }
            return;
        }
        match self.read_manifest(folder) {
            Ok(manifest) => {
                package.listing = Listing::Manifest(Some(Box::new(manifest)));
                package.problems.clear();
            }
            Err(problems) => {
                if matches!(package.listing, Listing::Script(_)) {
                    package.listing = Listing::Manifest(None);
                }
                package.problems = problems;
            }
        }
    }

    pub(crate) fn refresh(&self) -> Vec<Entry> {
        let folders = self.folders();
        let mut packages = self
            .packages
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        packages.retain(|folder, _| folders.contains_key(folder));
        for (folder, (path, removed)) in &folders {
            let package = packages.entry(folder.clone()).or_insert_with(|| Package {
                signature: None,
                removed: *removed,
                listing: Listing::Manifest(None),
                problems: Vec::new(),
            });
            let current = signature(path);
            if package.signature == current && package.removed == *removed && current.is_some() {
                continue;
            }
            package.signature = current;
            package.removed = *removed;
            self.reread(folder, path, package);
        }
        let mut owners: BTreeMap<String, String> = packages
            .iter()
            .filter(|(_, package)| {
                !package.removed && matches!(package.listing, Listing::Script(Some(_)))
            })
            .map(|(folder, _)| (folder.clone(), folder.clone()))
            .collect();
        packages
            .iter()
            .map(|(folder, package)| {
                let mut problems = package.problems.clone();
                let mut listing = package.listing.clone();
                if let Listing::Manifest(Some(good)) = &listing {
                    match owners.get(&good.id) {
                        Some(other) => {
                            problems.push(Problem::new(
                                "id",
                                format!("\"{}\" is also declared by package \"{other}\"", good.id),
                            ));
                            listing = Listing::Manifest(None);
                        }
                        None => {
                            owners.insert(good.id.clone(), folder.clone());
                        }
                    }
                }
                Entry {
                    folder: folder.clone(),
                    removed: package.removed,
                    listing,
                    problems,
                }
            })
            .collect()
    }

    fn of_type(&self, type_id: &str) -> Vec<Entry> {
        if (self.reserved)(type_id) {
            return Vec::new();
        }
        let mut entries = self.refresh();
        entries.retain(|entry| entry.type_id() == type_id);
        entries.sort_by_key(|entry| !entry.works());
        entries
    }

    pub(crate) fn find(&self, type_id: &str) -> Option<Entry> {
        self.of_type(type_id).into_iter().next()
    }

    pub(crate) fn removable(&self, type_id: &str) -> Result<String, String> {
        let (removed, installed): (Vec<_>, Vec<_>) = self
            .of_type(type_id)
            .into_iter()
            .partition(|entry| entry.removed);
        let already_removed = removed.iter().any(|entry| entry.folder == type_id);
        match installed.into_iter().next() {
            Some(other) if already_removed => Err(format!(
                "Vessel package \"{type_id}\" is already removed. Package \"{}\" has the same type id and was kept. To remove it too, move its folder out of vessels",
                other.folder
            )),
            Some(package) => Ok(package.folder),
            None if removed.is_empty() => Err("This Vessel type has no removable package".into()),
            None => Err("Vessel package is already removed".into()),
        }
    }

    pub(crate) fn restorable(&self, type_id: &str) -> Result<String, String> {
        self.of_type(type_id)
            .into_iter()
            .filter(|entry| entry.removed)
            .min_by_key(|entry| entry.folder != type_id)
            .map(|entry| entry.folder)
            .ok_or_else(|| "This Vessel type has no removed package".into())
    }

    pub fn installed(&self, type_id: &str) -> Result<InstalledType, Option<String>> {
        let entry = self.find(type_id).ok_or(None)?;
        match entry.listing {
            Listing::Manifest(Some(manifest)) if !entry.removed => {
                Ok(InstalledType::Manifest(manifest))
            }
            Listing::Manifest(manifest) => Err(manifest.map(|manifest| manifest.name)),
            Listing::Script(_) if !entry.removed => {
                Ok(InstalledType::Script(self.dir.join(entry.folder)))
            }
            Listing::Script(package) => Err(package.map(|package| package.name)),
        }
    }

    pub fn describe(&self, type_id: &str) -> Option<Description> {
        self.find(type_id).as_ref().map(describe)
    }

    pub fn descriptions(&self) -> Vec<Description> {
        self.refresh().iter().map(describe).collect()
    }
}

fn reason(subject: &str, problems: &[Problem]) -> String {
    format!(
        "{subject} has {} problem{}: {}",
        problems.len(),
        if problems.len() == 1 { "" } else { "s" },
        joined(problems)
    )
}

fn describe(entry: &Entry) -> Description {
    let subject = match entry.listing {
        Listing::Manifest(_) => "Manifest",
        Listing::Script(_) => "Vessel package",
    };
    let availability = if entry.removed {
        Availability::Removed
    } else {
        Availability::Ready
    };
    let mut description = Description {
        type_id: entry.type_id().to_owned(),
        name: entry.folder.clone(),
        availability: Availability::Unavailable {
            reason: reason(subject, &entry.problems),
        },
        host: NativeHost {
            runtime: "gpui-shell".into(),
            version: "0.8.1".into(),
        },
        view: NativeView {
            module: "voyager_content_view".into(),
            component: "Vessel".into(),
        },
        placements: vec![Placement::Fleet, Placement::Voyage],
        state: None,
        actions: None::<Actions>,
        backend: None,
        problems: entry.problems.iter().map(Problem::to_string).collect(),
    };
    match &entry.listing {
        Listing::Manifest(Some(manifest)) => {
            description.name = manifest.name.clone();
            description.availability = availability;
            description.state = (!entry.removed).then(|| DataDescription {
                schema: Some(manifest.state.schema.clone()),
                defaults: manifest.state.initial.clone(),
            });
            description.actions = (!entry.removed)
                .then(|| manifest::operations::actions(manifest).ok())
                .flatten();
            description.backend = manifest
                .backend
                .as_ref()
                .filter(|backend| backend.kind == BackendKind::CoreTerminal)
                .map(|_| Backend::CoreTerminal);
        }
        Listing::Script(Some(package)) => {
            description.name = package.name.clone();
            description.availability = availability;
        }
        Listing::Manifest(None) | Listing::Script(None) => {}
    }
    description
}

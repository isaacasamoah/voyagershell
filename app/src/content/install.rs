use super::package::{move_new, removed_path};
use diff::unified;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
};

const RECORD: &str = "installed.json";
const UPDATES: &str = "updates";
const PACKAGES: &str = "vessels/";
const UNFINISHED: &str = "installing";
const HISTORY: &str = include_str!("pre-record-history.tsv");

#[derive(Clone, Copy, Debug)]
pub struct Shipped<'a> {
    pub path: &'a str,
    pub bytes: &'a [u8],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reason {
    Edited,
    Unrecorded,
    WithPackage,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Update {
    pub path: String,
    pub reason: Reason,
    pub diff_file: PathBuf,
    pub diff: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Installed {
    pub updates: Vec<Update>,
    pub kept: Vec<String>,
    pub left_out: BTreeMap<String, String>,
}

#[derive(Default, Deserialize, Serialize)]
struct Record {
    version: u32,
    files: BTreeMap<String, String>,
}

#[derive(Debug, Eq, PartialEq)]
enum Stance {
    Absent,
    Current,
    Untouched,
    Edited { installed: u64 },
    Unrecorded,
    Withheld(Held),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Held {
    Removed,
    Theirs,
}

pub fn fingerprint(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn classify(
    current: Option<u64>,
    shipped: u64,
    record: Option<u64>,
    shipped_before: bool,
) -> Stance {
    match current {
        None => Stance::Absent,
        Some(current) if current == shipped => Stance::Current,
        Some(current) => match record {
            Some(installed) if installed == current => Stance::Untouched,
            Some(installed) => Stance::Edited { installed },
            None if shipped_before => Stance::Untouched,
            None => Stance::Unrecorded,
        },
    }
}

fn history() -> HashSet<(&'static str, u64)> {
    HISTORY
        .lines()
        .filter_map(|line| {
            let (path, hash) = line.split_once('\t')?;
            Some((path, u64::from_str_radix(hash, 16).ok()?))
        })
        .collect()
}

impl Record {
    fn read(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save(path: &Path, files: BTreeMap<String, String>) -> io::Result<()> {
        let mut text = serde_json::to_string_pretty(&Self { version: 1, files })?;
        text.push('\n');
        save(path, text.as_bytes()).map_err(at(path))
    }

    fn of_package(&self, name: Option<&str>) -> impl Iterator<Item = &str> {
        let paths = self.files.keys().map(String::as_str);
        paths.filter(move |path| package(path) == name && plain(path))
    }

    fn installed(&self, path: &str) -> Option<u64> {
        u64::from_str_radix(self.files.get(path)?, 16).ok()
    }
}

pub(super) fn at(path: &Path) -> impl FnOnce(io::Error) -> io::Error {
    move |error| io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

fn plain(path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

fn read_optional(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) if !path.parent().is_some_and(Path::is_dir) => Ok(None),
        Err(error) => Err(at(path)(error)),
    }
}

fn read_from_package(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match read_optional(path) {
        Err(_) if is_there(path)? => Ok(Some(Vec::new())),
        read => read,
    }
}

fn is_there(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(at(path)(error)),
    }
}

fn holds_a_file(folder: &Path) -> io::Result<bool> {
    let mut unread = None;
    for entry in fs::read_dir(folder).map_err(at(folder))? {
        let held = entry
            .and_then(|entry| Ok(!entry.file_type()?.is_dir() || holds_a_file(&entry.path())?));
        match held {
            Ok(true) => return Ok(true),
            Ok(false) => {}
            Err(error) => unread = Some(error),
        }
    }
    unread.map_or(Ok(false), Err)
}

fn beside(target: &Path, ending: &str) -> PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    target.with_file_name(format!(".{name}.{ending}"))
}

fn stage(target: &Path, ending: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    let staged = beside(target, ending);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staged)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    or_remove(written, &staged)?;
    Ok(staged)
}

fn save(target: &Path, bytes: &[u8]) -> io::Result<()> {
    if fs::read(target).is_ok_and(|held| held == bytes) {
        return Ok(());
    }
    let staged = stage(target, UNFINISHED, bytes)?;
    fs::rename(&staged, target)
}

fn or_remove(done: io::Result<()>, staged: &Path) -> io::Result<()> {
    done.inspect_err(|_| {
        let _ = fs::remove_file(staged);
    })
}

fn write_new(target: &Path, bytes: &[u8]) -> io::Result<()> {
    use io::ErrorKind::{AlreadyExists, InvalidInput, Unsupported};
    let staged = stage(target, UNFINISHED, bytes)?;
    let placed = match move_new(&staged, target) {
        Err(error) if matches!(error.kind(), InvalidInput | Unsupported) => {
            fs::hard_link(&staged, target).and_then(|()| fs::remove_file(&staged))
        }
        placed => placed,
    };
    match or_remove(placed, &staged) {
        Err(error) if error.kind() == AlreadyExists => Ok(()),
        placed => placed,
    }
}

fn clear_unfinished(target: &Path) {
    let _ = fs::remove_file(beside(target, UNFINISHED));
}

#[derive(Debug, Eq, PartialEq)]
enum Swap {
    Done,
    Changed,
}

#[cfg(target_os = "linux")]
fn exchange(first: &Path, second: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    renameat_with(CWD, first, CWD, second, RenameFlags::EXCHANGE).map_err(io::Error::from)
}

#[cfg(target_os = "linux")]
fn replace(target: &Path, bytes: &[u8], expected: u64) -> io::Result<Swap> {
    let staged = stage(target, &format!("{}.new", std::process::id()), bytes)?;
    or_remove(exchange(&staged, target), &staged)?;
    let previous = fs::read(&staged)?;
    if fingerprint(&previous) == expected {
        fs::remove_file(&staged)?;
        return Ok(Swap::Done);
    }
    exchange(&staged, target)?;
    if fs::read(&staged).is_ok_and(|held| held == bytes) {
        fs::remove_file(&staged)?;
        return Ok(Swap::Changed);
    }
    Err(io::Error::other(format!(
        "it changed while it was being updated; its newest text is kept in {}",
        staged.display()
    )))
}

#[cfg(not(target_os = "linux"))]
fn replace(target: &Path, bytes: &[u8], expected: u64) -> io::Result<Swap> {
    let staged = stage(target, &format!("{}.new", std::process::id()), bytes)?;
    if fs::read(target).map(|held| fingerprint(&held))? != expected {
        fs::remove_file(&staged)?;
        return Ok(Swap::Changed);
    }
    fs::rename(&staged, target)?;
    Ok(Swap::Done)
}

fn diff_name(path: &str) -> String {
    format!("{}.diff", path.replace('/', "__"))
}

fn update(profile: &Path, file: &Shipped, current: &[u8], reason: Reason) -> Update {
    let path = file.path.to_owned();
    let diff = unified(
        &format!("{path} (yours)"),
        &format!("{path} (new version)"),
        &String::from_utf8_lossy(current),
        &String::from_utf8_lossy(file.bytes),
    );
    Update {
        diff_file: profile.join(UPDATES).join(diff_name(&path)),
        path,
        reason,
        diff,
    }
}

fn clear_diffs(profile: &Path, unwanted: impl Fn(&str) -> bool) {
    let entries = fs::read_dir(profile.join(UPDATES)).into_iter().flatten();
    for entry in entries.flatten() {
        if unwanted(&entry.file_name().to_string_lossy()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

struct Judged<'a> {
    file: &'a Shipped<'a>,
    current: Option<Vec<u8>>,
    installed: Option<u64>,
    stance: Stance,
}

fn package(path: &str) -> Option<&str> {
    let named = path.strip_prefix(PACKAGES)?.find('/')?;
    Some(&path[..PACKAGES.len() + named])
}

fn judge<'a>(
    profile: &Path,
    record: &Record,
    before: &HashSet<(&'static str, u64)>,
    file: &'a Shipped<'a>,
) -> io::Result<Judged<'a>> {
    let path = profile.join(file.path);
    let current = match package(file.path) {
        Some(_) => read_from_package(&path),
        None => read_optional(&path),
    }?;
    let installed = record.installed(file.path);
    let found = current.as_deref().map(fingerprint);
    let stance = classify(
        found,
        fingerprint(file.bytes),
        installed,
        found.is_some_and(|found| before.contains(&(file.path, found))),
    );
    Ok(Judged {
        file,
        current,
        installed,
        stance,
    })
}

fn holder(
    profile: &Path,
    record: &Record,
    judged: &[Judged],
    name: &str,
) -> io::Result<Option<Held>> {
    let mut recorded = record.of_package(Some(name)).peekable();
    let folder = profile.join(name);
    if !is_there(&folder)? {
        let removed = recorded.peek().is_some() || is_there(&removed_path(&folder))?;
        return Ok(removed.then_some(Held::Removed));
    }
    let mut ours = judged.iter().any(|judged| judged.stance != Stance::Absent);
    let mut edited = judged
        .iter()
        .any(|judged| matches!(judged.stance, Stance::Edited { .. } | Stance::Unrecorded));
    for dropped in recorded.filter(|path| judged.iter().all(|judged| judged.file.path != *path)) {
        if let Some(current) = read_from_package(&profile.join(dropped))? {
            ours = true;
            edited |= record.installed(dropped) != Some(fingerprint(&current));
        }
    }
    let theirs = edited || !ours && (!folder.is_dir() || holds_a_file(&folder)?);
    Ok(theirs.then_some(Held::Theirs))
}

fn hold(
    next: &mut BTreeMap<String, String>,
    updates: &mut Vec<Update>,
    kept: &mut Vec<String>,
    profile: &Path,
    file: &Shipped,
    current: &[u8],
    installed: Option<u64>,
) {
    kept.push(file.path.to_owned());
    match installed {
        Some(installed) => {
            next.insert(file.path.to_owned(), format!("{installed:016x}"));
            if installed != fingerprint(file.bytes) {
                updates.push(update(profile, file, current, Reason::Edited));
            }
        }
        None => updates.push(update(profile, file, current, Reason::Unrecorded)),
    }
}

fn settle(
    profile: &Path,
    record: &Record,
    before: &HashSet<(&'static str, u64)>,
    name: Option<&str>,
    files: &[&Shipped],
    next: &mut BTreeMap<String, String>,
) -> io::Result<Installed> {
    let mut done = Installed::default();
    for path in files
        .iter()
        .map(|file| file.path)
        .chain(record.of_package(name))
    {
        clear_unfinished(&profile.join(path));
    }
    let mut judged = files
        .iter()
        .map(|file| judge(profile, record, before, file))
        .collect::<io::Result<Vec<_>>>()?;
    let held = match name.filter(|_| !files.is_empty()) {
        Some(name) => holder(profile, record, &judged, name)?,
        None => None,
    };
    for judged in &mut judged {
        if matches!(judged.stance, Stance::Absent | Stance::Untouched)
            && let Some(held) = held
        {
            judged.stance = Stance::Withheld(held);
        }
    }
    let mut planned = BTreeMap::new();
    for Judged { file, .. } in judged
        .iter()
        .filter(|judged| judged.stance == Stance::Absent)
    {
        let path = profile.join(file.path);
        let folder = path.parent().unwrap_or(profile);
        fs::create_dir_all(folder).map_err(at(folder))?;
        let shipped = format!("{:016x}", fingerprint(file.bytes));
        planned.insert(file.path.to_owned(), shipped);
    }
    if !planned.is_empty() {
        let mut files = record.files.clone();
        files.extend(next.clone());
        files.extend(planned);
        Record::save(&profile.join(RECORD), files)?;
    }
    for Judged {
        file,
        current,
        installed,
        stance,
    } in judged
    {
        let target = profile.join(file.path);
        let shipped = fingerprint(file.bytes);
        match stance {
            Stance::Withheld(held) => {
                if let Some(installed) = installed {
                    next.insert(file.path.to_owned(), format!("{installed:016x}"));
                }
                if held == Held::Theirs && installed != Some(shipped) {
                    let current = current.unwrap_or_default();
                    done.updates
                        .push(update(profile, file, &current, Reason::WithPackage));
                }
            }
            Stance::Absent => {
                write_new(&target, file.bytes).map_err(at(&target))?;
                next.insert(file.path.to_owned(), format!("{shipped:016x}"));
            }
            Stance::Current => {
                next.insert(file.path.to_owned(), format!("{shipped:016x}"));
            }
            Stance::Untouched => {
                let found = current.as_deref().map(fingerprint).unwrap_or_default();
                match replace(&target, file.bytes, found).map_err(at(&target))? {
                    Swap::Done => {
                        next.insert(file.path.to_owned(), format!("{shipped:016x}"));
                    }
                    Swap::Changed => {
                        let latest = fs::read(&target).map_err(at(&target))?;
                        hold(
                            next,
                            &mut done.updates,
                            &mut done.kept,
                            profile,
                            file,
                            &latest,
                            installed,
                        );
                    }
                }
            }
            Stance::Edited { installed } => hold(
                next,
                &mut done.updates,
                &mut done.kept,
                profile,
                file,
                &current.unwrap_or_default(),
                Some(installed),
            ),
            Stance::Unrecorded => hold(
                next,
                &mut done.updates,
                &mut done.kept,
                profile,
                file,
                &current.unwrap_or_default(),
                None,
            ),
        }
    }
    for path in record.of_package(name) {
        if files.iter().any(|file| file.path == path) {
            continue;
        }
        if held.is_some() {
            next.insert(path.to_owned(), record.files[path].clone());
            continue;
        }
        let target = profile.join(path);
        let current = read_optional(&target)?;
        if let (Some(installed), Some(current)) = (record.installed(path), current)
            && fingerprint(&current) == installed
        {
            fs::remove_file(&target).map_err(at(&target))?;
        }
    }
    for Update {
        diff_file, diff, ..
    } in &done.updates
    {
        fs::create_dir_all(profile.join(UPDATES))
            .and_then(|()| save(diff_file, diff.as_bytes()))
            .map_err(at(diff_file))?;
    }
    Ok(done)
}

pub fn install(profile: &Path, files: &[Shipped]) -> io::Result<Installed> {
    let record_path = profile.join(RECORD);
    clear_unfinished(&record_path);
    clear_diffs(profile, |name| {
        name.ends_with(&format!(".diff.{UNFINISHED}"))
    });
    let record = Record::read(&record_path);
    let before = history();
    let known = files
        .iter()
        .map(|file| file.path)
        .chain(record.files.keys().map(String::as_str))
        .collect::<BTreeSet<_>>();
    let mut next = BTreeMap::new();
    let mut done = Installed::default();
    for name in known
        .iter()
        .map(|path| package(path))
        .collect::<BTreeSet<_>>()
    {
        let files = files
            .iter()
            .filter(|file| package(file.path) == name)
            .collect::<Vec<_>>();
        match (
            settle(profile, &record, &before, name, &files, &mut next),
            name,
        ) {
            (Err(error), Some(name)) => {
                for path in record.of_package(Some(name)) {
                    let was = || record.files[path].clone();
                    next.entry(path.to_owned()).or_insert_with(was);
                }
                done.left_out.insert(name.to_owned(), error.to_string());
            }
            (settled, _) => {
                let settled = settled?;
                done.updates.extend(settled.updates);
                done.kept.extend(settled.kept);
            }
        }
    }
    done.updates.sort_by(|a, b| a.path.cmp(&b.path));
    done.kept.sort();
    clear_diffs(profile, |name| {
        let is_of = |path: &str| diff_name(path) == name;
        !done.updates.iter().any(|update| is_of(&update.path))
            && known.iter().any(|path| is_of(path))
    });
    match Record::save(&record_path, next) {
        Err(error) if !done.left_out.is_empty() => {
            done.left_out.insert(RECORD.to_owned(), error.to_string());
        }
        saved => saved?,
    }
    Ok(done)
}

mod diff;

#[cfg(test)]
mod tests;

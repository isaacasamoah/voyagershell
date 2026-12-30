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
        save(path, text.as_bytes())
    }

    fn installed(&self, path: &str) -> Option<u64> {
        u64::from_str_radix(self.files.get(path)?, 16).ok()
    }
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
        Err(error) => Err(error),
    }
}

fn is_there(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn holds_a_file(folder: &Path) -> io::Result<bool> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() || holds_a_file(&entry.path())? {
            return Ok(true);
        }
    }
    Ok(false)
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
    file.write_all(bytes)?;
    file.sync_all()?;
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

fn clear_unfinished(profile: &Path, known: &HashSet<String>) -> io::Result<()> {
    let paths = known.iter().map(String::as_str).filter(|path| plain(path));
    for path in paths.chain([RECORD]) {
        let left = beside(&profile.join(path), UNFINISHED);
        if left.is_file() {
            fs::remove_file(left)?;
        }
    }
    Ok(())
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
    exchange(&staged, target)?;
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
        "{} changed while it was being updated; its newest text is kept in {}",
        target.display(),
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

fn keep_diffs(profile: &Path, updates: &[Update], known: &HashSet<String>) -> io::Result<()> {
    let directory = profile.join(UPDATES);
    let kept = updates
        .iter()
        .map(|update| diff_name(&update.path))
        .collect::<HashSet<_>>();
    for entry in fs::read_dir(&directory).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let stale = !kept.contains(&name) && known.iter().any(|path| diff_name(path) == name);
        if stale || name.ends_with(&format!(".diff.{UNFINISHED}")) {
            fs::remove_file(entry.path())?;
        }
    }
    for update in updates {
        fs::create_dir_all(&directory)?;
        save(&update.diff_file, update.diff.as_bytes())?;
    }
    Ok(())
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
    let current = read_optional(&profile.join(file.path))?;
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

fn held_packages<'a>(
    profile: &Path,
    record: &Record,
    judged: &[Judged<'a>],
) -> io::Result<BTreeMap<&'a str, Held>> {
    let mut held = BTreeMap::new();
    let shipped = judged
        .iter()
        .filter_map(|judged| package(judged.file.path))
        .collect::<BTreeSet<_>>();
    for name in shipped {
        let mut recorded = record
            .files
            .keys()
            .filter(|path| package(path) == Some(name) && plain(path))
            .peekable();
        let folder = profile.join(name);
        if !is_there(&folder)? {
            if recorded.peek().is_some() || is_there(&removed_path(&folder))? {
                held.insert(name, Held::Removed);
            }
            continue;
        }
        let (mut ours, mut edited) = (false, false);
        for judged in judged {
            if package(judged.file.path) == Some(name) {
                ours |= judged.stance != Stance::Absent;
                edited |= matches!(judged.stance, Stance::Edited { .. } | Stance::Unrecorded);
            }
        }
        for dropped in recorded.filter(|path| judged.iter().all(|judged| judged.file.path != *path))
        {
            if let Some(current) = read_optional(&profile.join(dropped))? {
                ours = true;
                edited |= record.installed(dropped) != Some(fingerprint(&current));
            }
        }
        if edited || !ours && (!folder.is_dir() || holds_a_file(&folder)?) {
            held.insert(name, Held::Theirs);
        }
    }
    Ok(held)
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

pub fn install(profile: &Path, files: &[Shipped]) -> io::Result<Installed> {
    let record_path = profile.join(RECORD);
    let mut record = Record::read(&record_path);
    let known = files
        .iter()
        .map(|file| file.path.to_owned())
        .chain(record.files.keys().cloned())
        .collect::<HashSet<_>>();
    clear_unfinished(profile, &known)?;
    let before = history();
    let mut next = BTreeMap::new();
    let mut updates = Vec::new();
    let mut kept = Vec::new();
    let mut judged = files
        .iter()
        .map(|file| judge(profile, &record, &before, file))
        .collect::<io::Result<Vec<_>>>()?;
    let withheld = held_packages(profile, &record, &judged)?;
    for judged in &mut judged {
        if matches!(judged.stance, Stance::Absent | Stance::Untouched)
            && let Some(&held) = package(judged.file.path).and_then(|name| withheld.get(name))
        {
            judged.stance = Stance::Withheld(held);
        }
    }
    for Judged { file, .. } in judged
        .iter()
        .filter(|judged| judged.stance == Stance::Absent)
    {
        fs::create_dir_all(profile.join(file.path).parent().unwrap_or(profile))?;
        let shipped = format!("{:016x}", fingerprint(file.bytes));
        record.files.insert(file.path.to_owned(), shipped);
    }
    Record::save(&record_path, record.files.clone())?;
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
                    updates.push(update(profile, file, &current, Reason::WithPackage));
                }
            }
            Stance::Absent => {
                write_new(&target, file.bytes)?;
                next.insert(file.path.to_owned(), format!("{shipped:016x}"));
            }
            Stance::Current => {
                next.insert(file.path.to_owned(), format!("{shipped:016x}"));
            }
            Stance::Untouched => {
                let found = current.as_deref().map(fingerprint).unwrap_or_default();
                match replace(&target, file.bytes, found)? {
                    Swap::Done => {
                        next.insert(file.path.to_owned(), format!("{shipped:016x}"));
                    }
                    Swap::Changed => {
                        let latest = fs::read(&target)?;
                        hold(
                            &mut next,
                            &mut updates,
                            &mut kept,
                            profile,
                            file,
                            &latest,
                            installed,
                        );
                    }
                }
            }
            Stance::Edited { installed } => hold(
                &mut next,
                &mut updates,
                &mut kept,
                profile,
                file,
                &current.unwrap_or_default(),
                Some(installed),
            ),
            Stance::Unrecorded => hold(
                &mut next,
                &mut updates,
                &mut kept,
                profile,
                file,
                &current.unwrap_or_default(),
                None,
            ),
        }
    }
    let shipped_paths = files.iter().map(|file| file.path).collect::<HashSet<_>>();
    for (path, recorded) in &record.files {
        if shipped_paths.contains(path.as_str()) || !plain(path) {
            continue;
        }
        if package(path).is_some_and(|name| withheld.contains_key(name)) {
            next.insert(path.clone(), recorded.clone());
            continue;
        }
        let target = profile.join(path);
        if let (Some(installed), Some(held)) = (record.installed(path), read_optional(&target)?)
            && fingerprint(&held) == installed
        {
            fs::remove_file(&target)?;
        }
    }
    updates.sort_by(|a, b| a.path.cmp(&b.path));
    kept.sort();
    keep_diffs(profile, &updates, &known)?;
    Record::save(&record_path, next)?;
    Ok(Installed { updates, kept })
}

mod diff;

#[cfg(test)]
mod tests;

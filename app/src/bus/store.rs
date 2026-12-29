use super::printed::reading;
use crate::core::CallError;
use serde::Deserialize;
use std::{
    fmt,
    fs::{self, DirBuilder, File, OpenOptions},
    hash::{BuildHasher, RandomState},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use voyager_contract::bus::{Entry, EntryId, ProfileId};

pub(super) const FOLDER: &str = "record";

const DAY_MS: u64 = 86_400_000;

#[derive(Debug)]
pub(super) struct Store {
    folder: PathBuf,
    profile: ProfileId,
    last: u64,
}

#[derive(Debug)]
pub(super) struct Opened {
    pub(super) store: Store,
    pub(super) entries: Vec<(Place, Entry)>,
    pub(super) unread: Vec<Unread>,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Place {
    month: Arc<Path>,
    line: usize,
}

impl fmt::Display for Place {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "line {} of {}", self.line, self.month.display())
    }
}

#[derive(Debug)]
pub(super) struct Unread {
    pub(super) place: Place,
    pub(super) reason: String,
}

#[derive(Deserialize)]
struct Numbered {
    id: EntryId,
}

impl Store {
    pub(super) fn open(profile: &Path) -> Result<Opened, String> {
        let folder = profile.join(FOLDER);
        let mut entries = Vec::new();
        let mut unread = Vec::new();
        let mut newest: Option<EntryId> = None;
        let months = months(&folder).map_err(|error| failed(&folder, "read", &error))?;
        for month in months {
            let held = fs::read(&month).map_err(|error| failed(&month, "read", &error))?;
            let month: Arc<Path> = month.into();
            for (index, line) in held
                .split(|byte| *byte == b'\n')
                .enumerate()
                .filter(|(_, line)| !line.is_empty())
            {
                let place = Place {
                    month: month.clone(),
                    line: index + 1,
                };
                let id = match serde_json::from_slice::<Entry>(line) {
                    Ok(entry) => {
                        let id = entry.id.clone();
                        entries.push((place, entry));
                        Some(id)
                    }
                    Err(error) => {
                        let reason = error.to_string().replace(" at line 1 ", " at ");
                        unread.push(Unread { place, reason });
                        serde_json::from_slice::<Numbered>(line)
                            .ok()
                            .map(|line| line.id)
                    }
                };
                if let Some(id) = id
                    && newest.as_ref().is_none_or(|held| held.number < id.number)
                {
                    newest = Some(id);
                }
            }
        }
        entries.sort_by_key(|(_, entry)| entry.id.number);
        let (profile, last) = match newest {
            Some(id) => (id.profile, id.number),
            None => (ProfileId::new(RandomState::new().hash_one(0_u8)), 0),
        };
        Ok(Opened {
            store: Self {
                folder,
                profile,
                last,
            },
            entries,
            unread,
        })
    }

    pub(super) fn next(&self) -> EntryId {
        EntryId {
            profile: self.profile.clone(),
            number: self.last + 1,
        }
    }

    pub(super) fn append(&mut self, entry: &Entry) -> Result<(), CallError> {
        let path = self.folder.join(month_file(entry.at_ms));
        let unsaved = |error: io::Error| {
            CallError::Rejected(format!(
                "{}. Nothing was saved",
                failed(&path, "written", &error)
            ))
        };
        let mut line = serde_json::to_vec(entry).map_err(|error| unsaved(error.into()))?;
        line.push(b'\n');
        private_folder(&self.folder).map_err(unsaved)?;
        let mut file = private_file(&path).map_err(unsaved)?;
        let before = file.metadata().map_err(unsaved)?.len();
        if torn(&mut file, before).map_err(unsaved)? {
            line.insert(0, b'\n');
        }
        file.write_all(&line)
            .and_then(|()| file.sync_data())
            .and_then(|()| match before {
                0 => sync_new(&self.folder),
                _ => Ok(()),
            })
            .map_err(
                |error| match file.set_len(before).and_then(|()| file.sync_data()) {
                    Ok(()) => unsaved(error),
                    Err(_) => CallError::Unconfirmed(format!(
                        "{}, and it could not be cut back. Run {} before you send it again",
                        failed(&path, "written", &error),
                        reading(&entry.say)
                    )),
                },
            )?;
        self.last = entry.id.number;
        Ok(())
    }
}

fn failed(path: &Path, what: &str, error: &io::Error) -> String {
    format!("{} could not be {what}: {error}", path.display())
}

fn torn(file: &mut File, length: u64) -> io::Result<bool> {
    if length == 0 {
        return Ok(false);
    }
    let mut last = [0];
    file.seek(SeekFrom::End(-1))?;
    file.read_exact(&mut last)?;
    Ok(last != *b"\n")
}

fn private_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

fn private_folder(folder: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

#[cfg(unix)]
fn sync_new(folder: &Path) -> io::Result<()> {
    for listing in [Some(folder), folder.parent()].into_iter().flatten() {
        fs::File::open(listing)?.sync_all()?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn sync_new(_: &Path) -> io::Result<()> {
    Ok(())
}

fn months(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let listed = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        listed => listed?,
    };
    let mut months = Vec::new();
    for file in listed {
        let path = file?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "jsonl")
        {
            months.push(path);
        }
    }
    Ok(months)
}

fn month_file(at_ms: u64) -> String {
    let days = at_ms / DAY_MS + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let from_march = (5 * day_of_year + 2) / 153;
    let month = if from_march < 10 {
        from_march + 3
    } else {
        from_march - 9
    };
    let year = era * 400 + year_of_era + u64::from(month <= 2);
    format!("{year:04}-{month:02}.jsonl")
}

#[cfg(test)]
mod tests {
    use super::month_file;

    #[test]
    fn an_entry_is_filed_under_its_month_in_utc() {
        for (at_ms, month) in [
            (0, "1970-01.jsonl"),
            (1_798_761_599_999, "2026-12.jsonl"),
            (1_798_761_600_000, "2027-01.jsonl"),
            (1_835_481_599_999, "2028-02.jsonl"),
            (1_835_481_600_000, "2028-03.jsonl"),
        ] {
            assert_eq!(month_file(at_ms), month, "{at_ms}");
        }
    }
}

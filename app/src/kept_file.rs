use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read as _},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

const ABSENT: &str = "absent";
const UNREAD: &str = "unread";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Missing {
    Default,
    Error,
}

#[derive(Debug)]
pub struct Held<T> {
    pub revision: String,
    pub source: PathBuf,
    pub good: T,
    pub error: Option<String>,
}

#[derive(Debug)]
pub struct Kept<T> {
    copy: Option<PathBuf>,
    limit: u64,
    parse: fn(&[u8]) -> Result<T, String>,
    held: Arc<Mutex<Held<T>>>,
}

impl<T> Clone for Kept<T> {
    fn clone(&self) -> Self {
        Self {
            copy: self.copy.clone(),
            limit: self.limit,
            parse: self.parse,
            held: Arc::clone(&self.held),
        }
    }
}

struct Loaded<T> {
    revision: String,
    parsed: Result<T, String>,
    bytes: Option<Vec<u8>>,
}

fn revision_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn read(path: &Path, limit: u64) -> Result<Option<Vec<u8>>, String> {
    let mut source = Vec::new();
    match fs::File::open(path).and_then(|file| file.take(limit + 1).read_to_end(&mut source)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
        Ok(_) => {}
    }
    if source.len() as u64 > limit {
        return Err(format!("larger than {limit} bytes"));
    }
    Ok(Some(source))
}

pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut staged = path.as_os_str().to_owned();
    staged.push(".tmp");
    let staged = PathBuf::from(staged);
    fs::write(&staged, bytes)?;
    fs::rename(&staged, path)
}

pub fn write_if_changed(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if fs::read(path).is_ok_and(|current| current == bytes) {
        return Ok(());
    }
    write(path, bytes).map_err(|error| not_written(path, &error))
}

fn not_written(path: &Path, error: &io::Error) -> io::Error {
    io::Error::new(
        error.kind(),
        format!("{} was not written: {error}", path.display()),
    )
}

impl<T: Clone + Default> Kept<T> {
    pub fn unbound(limit: u64, parse: fn(&[u8]) -> Result<T, String>) -> Self {
        Self {
            copy: None,
            limit,
            parse,
            held: Arc::new(Mutex::new(Held {
                revision: ABSENT.into(),
                source: PathBuf::new(),
                good: T::default(),
                error: None,
            })),
        }
    }

    pub fn load(
        source: &Path,
        missing: Missing,
        copy: PathBuf,
        limit: u64,
        parse: fn(&[u8]) -> Result<T, String>,
    ) -> Self {
        let good = read(&copy, limit)
            .ok()
            .flatten()
            .and_then(|bytes| parse(&bytes).ok())
            .unwrap_or_default();
        let kept = Self {
            copy: Some(copy),
            limit,
            parse,
            held: Arc::new(Mutex::new(Held {
                revision: UNREAD.into(),
                source: source.to_owned(),
                good,
                error: None,
            })),
        };
        kept.reload(source, missing);
        kept
    }

    fn held(&self) -> MutexGuard<'_, Held<T>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn with<R>(&self, read: impl FnOnce(&Held<T>) -> R) -> R {
        read(&self.held())
    }

    pub fn good(&self) -> T {
        self.held().good.clone()
    }

    pub fn revision(&self) -> String {
        self.held().revision.clone()
    }

    pub fn error(&self) -> Option<String> {
        self.held().error.clone()
    }

    pub fn reload(&self, source: &Path, missing: Missing) -> bool {
        let Some(copy) = &self.copy else {
            return false;
        };
        let loaded = self.load_file(source, missing);
        let mut held = self.held();
        held.source = source.to_owned();
        if held.revision == loaded.revision {
            return false;
        }
        held.revision = loaded.revision;
        match loaded.parsed {
            Ok(value) => {
                keep(copy, loaded.bytes.as_deref());
                held.good = value;
                held.error = None;
            }
            Err(error) => held.error = Some(error),
        }
        true
    }

    fn load_file(&self, source: &Path, missing: Missing) -> Loaded<T> {
        match (read(source, self.limit), missing) {
            (Ok(None), Missing::Default) => Loaded {
                revision: ABSENT.into(),
                parsed: Ok(T::default()),
                bytes: None,
            },
            (Ok(None), Missing::Error) => {
                let error = format!("{} does not exist", source.display());
                Loaded {
                    revision: format!("missing-{}", revision_of(error.as_bytes())),
                    parsed: Err(error),
                    bytes: None,
                }
            }
            (Ok(Some(bytes)), _) => Loaded {
                revision: revision_of(&bytes),
                parsed: (self.parse)(&bytes),
                bytes: Some(bytes),
            },
            (Err(error), _) => Loaded {
                revision: format!("unreadable-{}", revision_of(error.as_bytes())),
                parsed: Err(error),
                bytes: None,
            },
        }
    }
}

fn keep(copy: &Path, bytes: Option<&[u8]>) {
    let kept = match bytes {
        None => match fs::remove_file(copy) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            removed => removed.map_err(|error| not_written(copy, &error)),
        },
        Some(bytes) => write_if_changed(copy, bytes),
    };
    if let Err(error) = kept {
        eprintln!("{error}");
    }
}

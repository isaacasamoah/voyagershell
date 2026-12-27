use std::{
    fs,
    io::{self, Read as _},
    path::Path,
};

const LEAD: &str =
    "The person's own text for who you are and how you talk follows. It replaces any earlier copy.";
const CLOSE: &str =
    "That ends the person's text. The app's rules above still hold, and every reply starts with";
const WIDEST: usize = 4;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Part {
    pub(crate) file: &'static str,
    last_good: &'static str,
    shipped: &'static str,
    pub(crate) limit: usize,
}

pub(crate) const VOYAGER: Part = Part {
    file: "voyager.md",
    last_good: "voyager.last-good.md",
    shipped: include_str!("voyager.md"),
    limit: 6000,
};

pub(crate) const VOICE: Part = Part {
    file: "voice.md",
    last_good: "voice.last-good.md",
    shipped: include_str!("voice.md"),
    limit: 2000,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Loaded {
    pub(crate) text: String,
    pub(crate) error: Option<String>,
}

impl Loaded {
    fn good(text: &str) -> Self {
        Self {
            text: text.trim_end().to_owned(),
            error: None,
        }
    }

    pub(crate) fn shipped(part: Part) -> Self {
        Self::good(part.shipped)
    }
}

fn read(path: &Path, limit: usize) -> Result<Option<String>, String> {
    let mut source = Vec::new();
    match fs::metadata(path).and_then(|found| {
        if !found.is_file() {
            return Err(io::Error::other("not a file"));
        }
        fs::File::open(path)?
            .take((limit * WIDEST) as u64 + 1)
            .read_to_end(&mut source)
    }) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
        Ok(_) => {}
    }
    let too_long = || format!("longer than {limit} characters");
    if source.len() > limit * WIDEST {
        return Err(too_long());
    }
    let text = String::from_utf8(source).map_err(|_| "not UTF-8 text".to_owned())?;
    if text.encode_utf16().count() > limit {
        return Err(too_long());
    }
    if text.contains('\0') {
        return Err("not plain text, because it holds a NUL character".into());
    }
    if text.trim().is_empty() {
        return Err("empty".into());
    }
    Ok(Some(text))
}

fn replace(path: &Path, text: &str) -> io::Result<()> {
    if fs::read(path).is_ok_and(|current| current == text.as_bytes()) {
        return Ok(());
    }
    let staged = path.with_extension("md.tmp");
    fs::write(&staged, text)?;
    fs::rename(staged, path)
}

fn keep(copy: &Path, text: Option<&str>) {
    let kept = match text {
        Some(text) => replace(copy, text),
        None => match fs::remove_file(copy) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },
    };
    if let Err(error) = kept {
        eprintln!("{} was not written: {error}", copy.display());
    }
}

pub(crate) fn load(profile: &Path, part: Part, pointer: Option<&str>) -> Loaded {
    let path = profile.join(pointer.unwrap_or(part.file));
    let copy = profile.join(part.last_good);
    let problem = match read(&path, part.limit) {
        Ok(Some(text)) => {
            keep(&copy, Some(&text));
            return Loaded::good(&text);
        }
        Ok(None) if path == profile.join(part.file) => {
            keep(&copy, None);
            return Loaded::shipped(part);
        }
        Ok(None) => "missing".to_owned(),
        Err(problem) => problem,
    };
    let last = read(&copy, part.limit).ok().flatten();
    Loaded {
        error: Some(format!(
            "{} is {problem}, so Voyager uses the last good text",
            path.display()
        )),
        ..Loaded::good(last.as_deref().unwrap_or(part.shipped))
    }
}

pub(crate) fn seed(profile: &Path) -> io::Result<()> {
    for part in [VOYAGER, VOICE] {
        let path = profile.join(part.file);
        let staged = path.with_extension("md.tmp");
        fs::write(&staged, part.shipped)?;
        let linked = fs::hard_link(&staged, &path);
        fs::remove_file(&staged)?;
        match linked {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

pub(crate) fn compose(voyager: &str, voice: Option<&str>) -> String {
    let spoken = voice.map_or_else(String::new, |voice| {
        format!("\n\n## By voice\n{} {voice}", crate::spoken::BY_VOICE)
    });
    format!(
        "{LEAD}\n{voyager}{spoken}\n\n{CLOSE} {}.",
        crate::spoken::REPLY_MARKER
    )
}

#[cfg(test)]
#[path = "prompts_tests.rs"]
mod tests;

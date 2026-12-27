use anyhow::{Context, Result, ensure};
use std::fmt::Write as _;
use std::fs::{self, Permissions};
use std::io::{self, Write as _};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const PACKAGES: [(&str, &str); 4] = [
    ("gpui-base", "base"),
    ("gpui-fps", "fps"),
    ("gpui-kit", "kit"),
    ("gpui-shell", "shell"),
];

#[derive(Debug, Eq, PartialEq)]
pub enum Found {
    Missing,
    Current,
    OlderPatches(String),
    WithoutLinux(String),
    Foreign,
}

pub struct Config {
    text: String,
    without_linux: String,
    cache: String,
}

fn quoted(path: &Path) -> Result<String> {
    let path = path
        .to_str()
        .with_context(|| format!("{} is not UTF-8", path.display()))?;
    let mut quoted = String::from("\"");
    for character in path.chars() {
        match (character, u32::from(character)) {
            ('"' | '\\', _) => quoted.extend(['\\', character]),
            (' '..='~', _) => quoted.push(character),
            (_, code @ ..=0xffff) => write!(quoted, "\\u{code:04x}")?,
            (_, code) => write!(quoted, "\\U{code:08x}")?,
        }
    }
    quoted.push('"');
    Ok(quoted)
}

fn without_cache_names(text: &str, cache: &str) -> String {
    let mut pieces = text.split(cache);
    let mut shape = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        shape.push_str("SDK");
        shape.push_str(piece.find('"').map_or("", |end| &piece[end..]));
    }
    shape
}

fn existing(file: &Path) -> Result<Option<String>> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("{}", file.display())),
    }
}

impl Config {
    pub fn new(repository: &str, checkout: &Path, linux_source: &Path) -> Result<Self> {
        let mut without_linux = format!("[patch.\"{repository}\"]\n");
        for (package, folder) in PACKAGES {
            let path = quoted(&checkout.join("crates").join(folder))?;
            writeln!(without_linux, "{package} = {{ path = {path} }}")?;
        }
        let cache = checkout
            .parent()
            .context("the SDK checkout has no parent folder")?;
        Ok(Self {
            text: format!(
                "{without_linux}\n[patch.crates-io]\ngpui-pre-linux = {{ path = {} }}\n",
                quoted(linux_source)?
            ),
            without_linux,
            cache: format!("{}/", quoted(cache)?.trim_end_matches('"')),
        })
    }

    pub fn find(&self, file: &Path) -> Result<Found> {
        let shape = |text: &str| without_cache_names(text, &self.cache);
        Ok(match existing(file)? {
            None => Found::Missing,
            Some(text) if text == self.text => Found::Current,
            Some(text) if shape(&text) == shape(&self.text) => Found::OlderPatches(text),
            Some(text) if text == self.without_linux => Found::WithoutLinux(text),
            Some(_) => Found::Foreign,
        })
    }

    pub fn write(&self, file: &Path, found: &Found) -> Result<()> {
        let now = self.find(file)?;
        if now == Found::Current {
            return Ok(());
        }
        let changed = || format!("Preserving changed Cargo configuration: {}", file.display());
        ensure!(now == *found, changed());
        let folder = file
            .parent()
            .context("the Cargo configuration has no parent folder")?;
        fs::create_dir_all(folder)?;
        let mut fresh = tempfile::Builder::new()
            .prefix(".config-")
            .permissions(Permissions::from_mode(0o666))
            .tempfile_in(folder)?;
        fresh.write_all(self.text.as_bytes())?;
        if now != Found::Missing {
            fresh.persist(file)?;
            return Ok(());
        }
        match fresh.persist_noclobber(file) {
            Ok(_) => Ok(()),
            Err(_) if self.find(file)? == Found::Current => Ok(()),
            Err(error) => Err(error).with_context(changed),
        }
    }
}

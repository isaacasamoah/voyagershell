use anyhow::{Context, Result};
use std::fs::{self, File};
use std::path::Path;

const LOCK: &str = ".prepare.lock";

pub fn publish(target: &Path, build: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let folder = target
        .parent()
        .context("a prepared source has no parent folder")?;
    let name = target
        .file_name()
        .context("a prepared source has no name")?
        .to_string_lossy();
    fs::create_dir_all(folder)?;
    let lock = File::create(folder.join(LOCK))?;
    lock.lock()?;
    if target.exists() {
        return Ok(());
    }
    let unfinished = folder.join(format!(".{name}.unfinished"));
    if unfinished.exists() {
        fs::remove_dir_all(&unfinished)?;
    }
    build(&unfinished)?;
    fs::rename(&unfinished, target)
        .with_context(|| format!("could not publish {}", target.display()))
}

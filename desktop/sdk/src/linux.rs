use crate::command::{feed, output, run};
use crate::publish::publish;
use crate::{LinuxPins, Mode, Sdk, digest};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

pub type Files = BTreeMap<PathBuf, Vec<u8>>;

impl LinuxPins<'_> {
    pub fn package(&self) -> String {
        format!("gpui-pre-linux-{}", self.version)
    }
}

pub fn files(root: &Path) -> Result<Files> {
    let mut files = Files::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                folders.push(path);
            } else if path.is_file() {
                files.insert(path.strip_prefix(root)?.to_owned(), fs::read(&path)?);
            }
        }
    }
    Ok(files)
}

fn unpack(archive: &[u8], folder: &Path) -> Result<()> {
    fs::create_dir(folder)?;
    feed(
        Command::new("tar")
            .args(["-xzf", "-", "--strip-components=1", "-C"])
            .arg(folder),
        archive,
    )
}

impl Sdk<'_> {
    fn linux_archive(&self) -> Result<Vec<u8>> {
        let package = self.pins.linux.package();
        let name = format!("{package}.crate");
        let registries = self.host.cargo_home.join("registry").join("cache");
        let cached = fs::read_dir(registries)
            .into_iter()
            .flatten()
            .flatten()
            .map(|registry| registry.path().join(&name))
            .find(|archive| archive.exists());
        let archive = match cached {
            Some(archive) => fs::read(archive)?,
            None => output(
                Command::new("curl")
                    .args(["--fail", "--silent", "--show-error", "--location"])
                    .args(["--connect-timeout", "30"])
                    .args(["--speed-limit", "1", "--speed-time", "30"])
                    .arg(format!(
                        "https://static.crates.io/crates/gpui-pre-linux/{name}"
                    )),
            )?,
        };
        ensure!(
            digest(&archive) == self.pins.linux.sha256,
            "Native Linux source differs from the pinned archive"
        );
        Ok(archive)
    }

    fn unpack_patched(&self, archive: &[u8], folder: &Path) -> Result<()> {
        unpack(archive, folder)?;
        let above = folder
            .parent()
            .context("the platform source has no parent folder")?;
        run(Command::new("git")
            .arg("apply")
            .args(&self.linux_patches)
            .current_dir(folder)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env("GIT_CEILING_DIRECTORIES", above))
    }

    pub(crate) fn prepare_linux(&self, mode: Mode) -> Result<()> {
        let archive = self.linux_archive()?;
        if !self.linux_source.exists() {
            ensure!(mode == Mode::Prepare, "Native Linux source is not prepared");
            publish(&self.linux_source, |folder| {
                self.unpack_patched(&archive, folder)
            })?;
        }
        let folder = temporary()?;
        let expected = folder.path().join("patched");
        self.unpack_patched(&archive, &expected)?;
        ensure!(
            files(&self.linux_source)? == files(&expected)?,
            "Preserving modified native Linux source"
        );
        Ok(())
    }

    pub(crate) fn unpatched_linux(&self) -> Result<Files> {
        let folder = temporary()?;
        let source = folder.path().join("unpatched");
        unpack(&self.linux_archive()?, &source)?;
        files(&source)
    }
}

fn temporary() -> Result<TempDir> {
    Ok(tempfile::Builder::new()
        .prefix("voyager-platform-")
        .tempdir()?)
}

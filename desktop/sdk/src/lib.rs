mod command;
#[cfg(feature = "patch-tests")]
mod command_line;
mod config;
mod linux;
#[cfg(feature = "patch-tests")]
mod patch_tests;
mod publish;
#[cfg(feature = "patch-tests")]
mod test_names;
mod toolchain;
mod zig_package;

#[cfg(feature = "patch-tests")]
pub use {command_line::command_line, patch_tests::FLAKY};

use anyhow::{Context, Result, bail, ensure};
use command::{read, run};
use config::{Config, Found};
use publish::publish;
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
pub use zig_package::ZigPackage;

#[derive(Clone, Copy, Debug)]
pub struct Pins<'a> {
    pub repository: &'a str,
    pub revision: &'a str,
    pub patches: &'a [&'a str],
    pub linux: LinuxPins<'a>,
    pub zig_package: ZigPackage<'a>,
}

#[derive(Clone, Copy, Debug)]
pub struct LinuxPins<'a> {
    pub version: &'a str,
    pub sha256: &'a str,
    pub patches: &'a [&'a str],
}

pub const PINS: Pins<'static> = Pins {
    repository: "https://github.com/longbridge/gpui-kit",
    revision: "944803984cf0ba3111861d6e1aa9d6265c109ff9",
    patches: &[
        "desktop/patches/gpui-shell-native-overlay.patch",
        "desktop/patches/gpui-shell-engine-limits.patch",
        "desktop/patches/gpui-shell-window-drag.patch",
    ],
    linux: LinuxPins {
        version: "0.3.10",
        sha256: "7c6ffd2dce7b75cce0bb3382994912f84c2a05389a4a236bb8bd72cb098fc083",
        patches: &[
            "desktop/patches/gpui-linux-mailbox.patch",
            "desktop/patches/gpui-linux-monitor-clock.patch",
        ],
    },
    zig_package: ZigPackage {
        url: "git+https://github.com/Vexu/arocc#d0c8c4d9c55daa7ef6e40cf0f630a5b5e900989b",
        hash: "aro-0.0.0-JSD1QtuBNwCASyBtNF3pqTl_W3oAJQGEVyFAtrBSE_Pa",
    },
};

#[derive(Clone, Debug)]
pub struct Host {
    pub root: PathBuf,
    pub cache: PathBuf,
    pub zig_cache: PathBuf,
    pub cargo_home: PathBuf,
    pub path: OsString,
    pub library_path: OsString,
}

impl Host {
    pub fn current(root: &Path) -> Result<Self> {
        let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
        let folder = |name: &str, fallback: &str| -> Result<PathBuf> {
            match set(name) {
                Some(value) => Ok(value.into()),
                None => Ok(std::env::home_dir()
                    .with_context(|| format!("neither {name} nor a home folder is set"))?
                    .join(fallback)),
            }
        };
        let cache = folder("XDG_CACHE_HOME", ".cache")?;
        Ok(Self {
            root: root.to_owned(),
            zig_cache: set("ZIG_GLOBAL_CACHE_DIR").map_or_else(|| cache.join("zig"), PathBuf::from),
            cache,
            cargo_home: folder("CARGO_HOME", ".cargo")?,
            path: set("PATH").unwrap_or_default(),
            library_path: set("LIBRARY_PATH").unwrap_or_default(),
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Prepare,
    Check,
}

#[derive(Debug)]
pub struct Sdk<'a> {
    pins: &'a Pins<'a>,
    host: &'a Host,
    patches: Vec<PathBuf>,
    linux_patches: Vec<PathBuf>,
    checkout: PathBuf,
    linux_source: PathBuf,
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn patches_digest(patches: &[PathBuf]) -> Result<String> {
    let mut bytes = Vec::new();
    for patch in patches {
        let text = std::fs::read(patch).with_context(|| format!("{}", patch.display()))?;
        bytes.extend(text);
    }
    Ok(digest(&bytes)[..12].to_owned())
}

impl<'a> Sdk<'a> {
    pub fn new(pins: &'a Pins<'a>, host: &'a Host) -> Result<Self> {
        let located = |patches: &[&str]| -> Vec<PathBuf> {
            patches.iter().map(|patch| host.root.join(patch)).collect()
        };
        let patches = located(pins.patches);
        let linux_patches = located(pins.linux.patches);
        let folder = host.cache.join("voyagershell").join("sdk");
        Ok(Self {
            checkout: folder.join(format!("{}-{}", pins.revision, patches_digest(&patches)?)),
            linux_source: folder.join(format!(
                "{}-{}",
                pins.linux.package(),
                patches_digest(&linux_patches)?
            )),
            pins,
            host,
            patches,
            linux_patches,
        })
    }

    pub fn checkout(&self) -> &Path {
        &self.checkout
    }

    pub fn linux_source(&self) -> &Path {
        &self.linux_source
    }

    pub fn config_file(&self) -> PathBuf {
        self.host.root.join(".cargo").join("config.toml")
    }

    fn git(&self) -> Command {
        git_in(&self.checkout)
    }

    fn reviewed_tree(&self) -> Result<String> {
        let folder = tempfile::Builder::new()
            .prefix("voyager-sdk-index-")
            .tempdir()?;
        let index = folder.path().join("index");
        let git = || {
            let mut git = self.git();
            git.env("GIT_INDEX_FILE", &index);
            git
        };
        run(git().args(["read-tree", self.pins.revision]))?;
        run(git().args(["apply", "--cached"]).args(&self.patches))?;
        Ok(read(git().arg("write-tree"))?.trim().to_owned())
    }

    fn clone_into(&self, folder: &Path) -> Result<()> {
        run(Command::new("git")
            .args(["clone", "--filter=blob:none", "--no-checkout"])
            .arg(self.pins.repository)
            .arg(folder))?;
        run(git_in(folder).args(["checkout", "--detach", self.pins.revision]))?;
        run(git_in(folder).arg("apply").args(&self.patches))
    }

    fn prepare_checkout(&self, mode: Mode) -> Result<()> {
        if !self.checkout.exists() {
            ensure!(
                mode == Mode::Prepare,
                "Native SDK is not prepared; run desktop/prepare-sdk"
            );
            publish(&self.checkout, |folder| self.clone_into(folder))?;
        }
        ensure!(
            read(self.git().args(["rev-parse", "HEAD"]))?.trim() == self.pins.revision,
            "Native SDK revision differs from the pinned source"
        );
        ensure!(
            read(
                self.git()
                    .args(["ls-files", "--others", "--exclude-standard"])
            )?
            .trim()
            .is_empty(),
            "Native SDK contains untracked source; preserving it unchanged"
        );
        let differs = |from: &str| -> Result<bool> {
            Ok(!read(self.git().args(["diff", "--binary", from]))?.is_empty())
        };
        ensure!(
            differs("HEAD")?,
            "Native SDK is not patched, as an interrupted run leaves it. Delete {} and run desktop/prepare-sdk",
            self.checkout.display()
        );
        ensure!(
            !differs(&self.reviewed_tree()?)?,
            "Native SDK differs from the reviewed overlay patches"
        );
        Ok(())
    }

    pub fn prepare(&self, mode: Mode) -> Result<()> {
        let problems = toolchain::problems(self.host)?;
        ensure!(
            problems.is_empty(),
            "Build toolchain: {}",
            problems.join("; ")
        );
        let file = self.config_file();
        let config = Config::new(self.pins.repository, &self.checkout, &self.linux_source)?;
        let found = config.find(&file)?;
        match (&found, mode) {
            (Found::OlderPatches(_), Mode::Check) => bail!(
                "{} points at an SDK prepared from an older patch list, so builds \
                 would miss newer patches. Run desktop/prepare-sdk to refresh it.",
                file.display()
            ),
            (Found::Foreign, _) => {
                bail!(
                    "Preserving existing Cargo configuration: {}",
                    file.display()
                )
            }
            _ => {}
        }
        self.prepare_checkout(mode)?;
        self.prepare_linux(mode)?;
        if found != Found::Current {
            ensure!(
                mode == Mode::Prepare,
                "Native SDK Cargo configuration is missing"
            );
            config.write(&file, &found)?;
        }
        if mode == Mode::Prepare {
            self.fetch_zig_package()?;
        }
        println!(
            "Native SDK ready: {}, reviewed overlay patches, coherent shared crates",
            self.pins.revision
        );
        Ok(())
    }
}

fn git_in(folder: &Path) -> Command {
    let mut git = Command::new("git");
    git.arg("-C").arg(folder);
    git
}

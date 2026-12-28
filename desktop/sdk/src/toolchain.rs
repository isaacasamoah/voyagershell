use crate::Host;
use anyhow::{Context, Result};
use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const WORKFLOW: &str = ".github/workflows/checks.yml";
const LINK_LIBRARIES: [&str; 2] = ["xkbcommon", "xkbcommon-x11"];
const LIBRARY_FOLDERS: [&str; 6] = [
    "/usr/lib64",
    "/usr/lib",
    "/usr/lib/x86_64-linux-gnu",
    "/usr/lib/aarch64-linux-gnu",
    "/lib64",
    "/lib",
];

fn pinned_zig(root: &Path) -> Result<String> {
    let workflow = fs::read_to_string(root.join(WORKFLOW)).context(WORKFLOW)?;
    workflow
        .lines()
        .find_map(|line| line.trim().strip_prefix("ZIG_VERSION:"))
        .map(|version| version.trim().to_owned())
        .with_context(|| format!("{WORKFLOW} pins no ZIG_VERSION"))
}

fn is_program(file: &Path) -> bool {
    file.metadata()
        .is_ok_and(|found| found.is_file() && found.permissions().mode() & 0o111 != 0)
}

pub fn zig(path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|folder| folder.join("zig"))
        .find(|file| is_program(file))
}

fn zig_problem(host: &Host) -> Result<Option<String>> {
    let wanted = pinned_zig(&host.root)?;
    let Some(zig) = zig(&host.path) else {
        return Ok(Some(format!(
            "zig is not on PATH. libghostty-vt-sys builds with Zig {wanted}, \
             the version {WORKFLOW} pins"
        )));
    };
    let output = Command::new(&zig)
        .arg("version")
        .output()
        .with_context(|| format!("could not start {}", zig.display()))?;
    let found = String::from_utf8_lossy(&output.stdout);
    let found = found.trim();
    Ok((found != wanted).then(|| {
        let found = if found.is_empty() {
            "of an unknown version"
        } else {
            found
        };
        format!(
            "{} is Zig {found}, not {wanted}, the version {WORKFLOW} pins",
            zig.display()
        )
    }))
}

pub fn problems(host: &Host) -> Result<Vec<String>> {
    let mut problems: Vec<String> = zig_problem(host)?.into_iter().collect();
    if cfg!(target_os = "linux") {
        let folders: Vec<PathBuf> = std::env::split_paths(&host.library_path)
            .filter(|folder| !folder.as_os_str().is_empty())
            .chain(LIBRARY_FOLDERS.map(PathBuf::from))
            .collect();
        for name in LINK_LIBRARIES {
            let library = format!("lib{name}.so");
            if !folders.iter().any(|folder| folder.join(&library).exists()) {
                problems.push(format!(
                    "the linker cannot find {library}. Install the development \
                     package that .github/native-apt-packages.txt names, or add a \
                     folder holding it to LIBRARY_PATH"
                ));
            }
        }
    }
    Ok(problems)
}

use std::path::{Path, PathBuf};
use std::process::Command;

const APP_INPUTS: &[&str] = &[
    "app",
    "contract",
    "content",
    "desktop",
    "distribution",
    "Cargo.toml",
    "Cargo.lock",
];

fn main() {
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    let root = Path::new(&manifest).parent().expect("workspace root");
    for input in [
        ".cargo/config.toml",
        "desktop/prepare-sdk.py",
        "desktop/patches",
    ] {
        println!("cargo:rerun-if-changed={}", root.join(input).display());
    }
    let status = Command::new("python3")
        .arg(root.join("desktop/prepare-sdk.py"))
        .arg("--check")
        .current_dir(root)
        .status()
        .expect("python3 is required to verify the native SDK");
    if !status.success() {
        panic!("native SDK check failed; run python3 desktop/prepare-sdk.py");
    }
    for input in APP_INPUTS {
        println!("cargo:rerun-if-changed={}", root.join(input).display());
    }
    for watched in head_files(root) {
        println!("cargo:rerun-if-changed={}", watched.display());
    }
    println!("cargo:rustc-env=VOYAGER_SOURCE={}", source(root));
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn head_files(root: &Path) -> Vec<PathBuf> {
    let folder = |flag: &str| git(root, &["rev-parse", "--path-format=absolute", flag]);
    let (Some(own), Some(common)) = (folder("--git-dir"), folder("--git-common-dir")) else {
        return Vec::new();
    };
    let (own, common) = (PathBuf::from(own), PathBuf::from(common));
    let mut files = vec![
        own.join("HEAD"),
        own.join("logs/HEAD"),
        common.join("packed-refs"),
        common.join("reftable"),
    ];
    if let Some(branch) = git(root, &["symbolic-ref", "-q", "HEAD"]) {
        files.push(common.join(branch));
    }
    files.retain(|file| file.exists());
    files
}

fn source(root: &Path) -> String {
    let Some(head) = git(root, &["rev-parse", "--verify", "HEAD"]) else {
        return "unknown".to_owned();
    };
    let mut status = vec!["status", "--porcelain", "--untracked-files=normal", "--"];
    status.extend(APP_INPUTS);
    match git(root, &status) {
        Some(changes) if changes.is_empty() => head,
        Some(_) => format!("{head}-dirty"),
        None => "unknown".to_owned(),
    }
}

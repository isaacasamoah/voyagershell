use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;
use tempfile::TempDir;
use voyager_sdk::{FLAKY, Host, LinuxPins, Mode, Pins, Sdk};

pub const SHELL_BEFORE: &str = "mod old {\n    #[test]\n    fn kept() {}\n    #[test]\n    #[ignore = \"slow\"]\n    fn slow() {}\n}\n";
const LINUX_BEFORE: &str = "fn one() {}\n";
const LINUX_AFTER: &str = "fn two() {}\n";
const PACKAGE: &str = "gpui-pre-linux-0.0.0";
const PATCHES: [&str; 1] = ["patches/shell.patch"];
const LINUX_PATCHES: [&str; 1] = ["patches/linux.patch"];

#[derive(Clone, Copy, PartialEq)]
pub enum Start {
    Empty,
    Prepared,
}

pub struct Fixture {
    base: TempDir,
    pub host: Host,
    revision: String,
    archive_digest: String,
}

fn put(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

fn run(folder: &Path, program: &str, arguments: &[&str]) -> Vec<u8> {
    let output = Command::new(program)
        .args(arguments)
        .current_dir(folder)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{program} {arguments:?}: {output:?}"
    );
    output.stdout
}

fn repository(folder: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        put(&folder.join(name), text);
    }
    run(folder, "git", &["init", "-q"]);
    run(folder, "git", &["add", "."]);
    run(
        folder,
        "git",
        &[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-q",
            "-m",
            "base",
        ],
    );
}

fn patch(folder: &Path, changes: &[(&str, &str)]) -> String {
    for (name, text) in changes {
        put(&folder.join(name), text);
    }
    let patch = String::from_utf8(run(folder, "git", &["diff"])).unwrap();
    run(folder, "git", &["checkout", "-q", "."]);
    patch
}

fn collect(folder: &Path, found: &mut BTreeMap<PathBuf, SystemTime>) {
    for entry in fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name() == ".git" {
            continue;
        }
        if entry.file_type().unwrap().is_dir() {
            collect(&entry.path(), found);
        }
        found.insert(entry.path(), entry.metadata().unwrap().modified().unwrap());
    }
}

impl Fixture {
    pub fn new(start: Start) -> Self {
        let fixture = Self::build(SHELL_BEFORE, LINUX_AFTER);
        if start == Start::Prepared {
            fixture.with_sdk(|sdk| sdk.prepare(Mode::Prepare).unwrap());
        }
        fixture
    }

    pub fn patched_with(shell: &str, linux: Option<&str>) -> Self {
        let fixture = Self::build(shell, linux.unwrap_or(LINUX_AFTER));
        fixture.with_sdk(|sdk| sdk.prepare(Mode::Prepare).unwrap());
        fixture
    }

    fn build(shell: &str, linux: &str) -> Self {
        let base = tempfile::tempdir().unwrap();
        let at = |name: &str| base.path().join(name);
        run(base.path(), "git", &["init", "-q"]);
        let upstream = at("upstream");
        repository(
            &upstream,
            &[
                ("notes.txt", "one\n"),
                ("crates/shell/src/lib.rs", SHELL_BEFORE),
            ],
        );
        let revision = String::from_utf8(run(&upstream, "git", &["rev-parse", "HEAD"])).unwrap();
        let root = at("root");
        put(
            &root.join(PATCHES[0]),
            &patch(
                &upstream,
                &[("notes.txt", "two\n"), ("crates/shell/src/lib.rs", shell)],
            ),
        );
        let package = at("package").join(PACKAGE);
        repository(&package, &[("src/linux.rs", LINUX_BEFORE)]);
        put(
            &root.join(LINUX_PATCHES[0]),
            &patch(&package, &[("src/linux.rs", linux)]),
        );
        fs::remove_dir_all(package.join(".git")).unwrap();
        let archive = run(&at("package"), "tar", &["-czf", "-", PACKAGE]);
        let registry = at("cargo/registry/cache/index");
        fs::create_dir_all(&registry).unwrap();
        fs::write(registry.join(format!("{PACKAGE}.crate")), &archive).unwrap();
        for library in ["libxkbcommon.so", "libxkbcommon-x11.so"] {
            put(&at("lib").join(library), "");
        }
        put(
            &root.join("desktop/Cargo.toml"),
            "[dependencies.gpui-shell]\ndefault-features = false\nfeatures = [\n  \"quickjs\",\n]\n",
        );
        fs::create_dir_all(root.join("answers")).unwrap();
        let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sdk/tools");
        let mut path = OsString::from(tools);
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap());
        let fixture = Self {
            host: Host {
                root,
                cache: at("cache"),
                cargo_home: at("cargo"),
                path,
                library_path: at("lib").into(),
            },
            revision: revision.trim().to_owned(),
            archive_digest: format!("{:x}", Sha256::digest(&archive)),
            base,
        };
        fixture.pin_zig("0.0.0");
        fixture
    }

    pub fn pin_zig(&self, version: &str) {
        put(
            &self.host.root.join(".github/workflows/checks.yml"),
            &format!("env:\n  ZIG_VERSION: {version}\n"),
        );
    }

    pub fn with_sdk<T>(&self, body: impl FnOnce(&Sdk) -> T) -> T {
        let repository = self.base.path().join("upstream");
        let pins = Pins {
            repository: repository.to_str().unwrap(),
            revision: &self.revision,
            patches: &PATCHES,
            linux: LinuxPins {
                version: "0.0.0",
                sha256: &self.archive_digest,
                patches: &LINUX_PATCHES,
            },
        };
        body(&Sdk::new(&pins, &self.host).unwrap())
    }

    pub fn archive(&self) -> PathBuf {
        self.host
            .cargo_home
            .join("registry/cache/index")
            .join(format!("{PACKAGE}.crate"))
    }

    pub fn expected_config(&self, sdk: &Sdk) -> String {
        let mut config = format!("[patch.\"{}/upstream\"]\n", self.base.path().display());
        for name in ["base", "fps", "kit", "shell"] {
            writeln!(
                config,
                "gpui-{name} = {{ path = \"{}/crates/{name}\" }}",
                sdk.checkout().display()
            )
            .unwrap();
        }
        format!(
            "{config}\n[patch.crates-io]\ngpui-pre-linux = {{ path = \"{}\" }}\n",
            sdk.linux_source().display()
        )
    }

    pub fn cache_state(&self) -> BTreeMap<PathBuf, SystemTime> {
        let mut found = BTreeMap::new();
        collect(&self.host.cache, &mut found);
        found
    }

    pub fn answers(&self) -> PathBuf {
        self.host.root.join("answers")
    }

    pub fn answer(&self, tests: &[(&str, &str)]) {
        let mut listed = String::new();
        let mut ran = String::new();
        for name in FLAKY {
            writeln!(listed, "{name}: test").unwrap();
        }
        for (name, result) in tests {
            writeln!(listed, "{name}: test").unwrap();
            writeln!(ran, "test {name} ... {result}").unwrap();
        }
        put(&self.answers().join("listed"), &listed);
        put(&self.answers().join("ran"), &ran);
    }
}

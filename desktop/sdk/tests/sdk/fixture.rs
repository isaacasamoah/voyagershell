use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;
use voyager_sdk::{FLAKY, Host, LinuxPins, Mode, Pins, Sdk, ZigPackage};

pub const SHELL_BEFORE: &str = "mod old {\n    #[test]\n    fn kept() {}\n    #[test]\n    #[ignore = \"slow\"]\n    fn slow() {}\n}\n";
pub const LINUX_AFTER: &str = "fn two() {}\n";
const PACKAGE: &str = "gpui-pre-linux-0.0.0";
const PATCHES: [&str; 1] = ["patches/shell.patch"];
const LINUX_PATCHES: [&str; 1] = ["patches/linux.patch"];
pub const ZIG_PACKAGE: &str = "pinned-0.0.0-hash";
const NEW_COMMIT: &str = "git init -q && git add . && git -c user.name=test -c user.email=test@example.invalid -c commit.gpgsign=false -c core.hooksPath=/dev/null commit -qm base";

pub struct Fixture {
    base: TempDir,
    host: Host,
    revision: String,
    archive_digest: String,
}

fn put(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

pub fn sh(folder: &Path, script: &str) -> Vec<u8> {
    let mut command = Command::new("sh");
    command.args(["-c", script]).current_dir(folder);
    let output = command.output().unwrap();
    assert!(output.status.success(), "{script}: {output:?}");
    output.stdout
}

fn patch(folder: &Path, changes: &[(&str, &str)], patch: &Path) {
    for (name, text) in changes {
        put(&folder.join(name), text);
    }
    let diff = String::from_utf8(sh(folder, "git diff && git checkout -q .")).unwrap();
    put(patch, &diff);
}

impl Fixture {
    pub fn patched_with(shell: &str, linux: &str) -> Self {
        let fixture = Self::empty(shell, linux);
        fixture.with_sdk(|sdk| sdk.prepare(Mode::Prepare).unwrap());
        fixture
    }

    pub fn empty(shell: &str, linux: &str) -> Self {
        let base = tempfile::tempdir().unwrap();
        let at = |name: &str| base.path().join(name);
        sh(base.path(), "git init -q");
        let (root, upstream, package) = (at("root"), at("upstream"), at(PACKAGE));

        put(&upstream.join("notes.txt"), "one\n");
        put(&upstream.join("crates/shell/src/lib.rs"), SHELL_BEFORE);
        sh(&upstream, NEW_COMMIT);
        let revision = String::from_utf8(sh(&upstream, "git rev-parse HEAD")).unwrap();
        let changes = [("notes.txt", "two\n"), ("crates/shell/src/lib.rs", shell)];
        patch(&upstream, &changes, &root.join(PATCHES[0]));

        put(&package.join("src/linux.rs"), "fn one() {}\n");
        sh(&package, NEW_COMMIT);
        let changes = [("src/linux.rs", linux)];
        patch(&package, &changes, &root.join(LINUX_PATCHES[0]));
        let archive = sh(base.path(), &format!("tar --exclude=.git -czf - {PACKAGE}"));

        put(&at("zig-package"), ZIG_PACKAGE);
        put(&at("lib/libxkbcommon.so"), "");
        put(&at("lib/libxkbcommon-x11.so"), "");
        put(
            &root.join(".github/workflows/checks.yml"),
            "env:\n  ZIG_VERSION: 0.0.0\n",
        );
        put(
            &root.join("desktop/Cargo.toml"),
            "[dependencies.gpui-shell]\nfeatures = [\"quickjs\"]\n",
        );
        let mut path = OsString::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/sdk/tools:"));
        path.push(std::env::var_os("PATH").unwrap());
        let fixture = Self {
            host: Host {
                root,
                cache: at("cache"),
                zig_cache: at("cache/zig"),
                cargo_home: at("cargo"),
                path,
                library_path: at("lib").into(),
            },
            revision: revision.trim().to_owned(),
            archive_digest: format!("{:x}", Sha256::digest(&archive)),
            base,
        };
        put(&fixture.archive(), "");
        fs::write(fixture.archive(), archive).unwrap();
        fixture
    }

    pub fn with_sdk<T>(&self, body: impl FnOnce(&Sdk) -> T) -> T {
        let repository = self.base.path().join("upstream");
        let zig_package = self.zig_package();
        let pins = Pins {
            repository: repository.to_str().unwrap(),
            revision: &self.revision,
            patches: &PATCHES,
            linux: LinuxPins {
                version: "0.0.0",
                sha256: &self.archive_digest,
                patches: &LINUX_PATCHES,
            },
            zig_package: ZigPackage {
                url: zig_package.to_str().unwrap(),
                hash: ZIG_PACKAGE,
            },
        };
        body(&Sdk::new(&pins, &self.host).unwrap())
    }

    pub fn archive(&self) -> PathBuf {
        let registry = self.host.cargo_home.join("registry/cache/index");
        registry.join(format!("{PACKAGE}.crate"))
    }

    pub fn zig_package(&self) -> PathBuf {
        self.base.path().join("zig-package")
    }

    pub fn zig_packages(&self) -> PathBuf {
        self.host.zig_cache.join("p")
    }

    pub fn answer(&self, tests: &[(&str, &str)]) {
        let names = FLAKY.iter().chain(tests.iter().map(|(name, _)| name));
        let listed: String = names.map(|name| format!("{name}: test\n")).collect();
        let ran: String = tests
            .iter()
            .map(|(name, result)| format!("test {name} ... {result}\n"))
            .collect();
        put(&self.host.root.join("answers/listed"), &listed);
        put(&self.host.root.join("answers/ran"), &ran);
    }
}

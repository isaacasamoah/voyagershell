use crate::command::read;
use crate::test_names::{Tests, tests_in};
use crate::{Mode, Sdk};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub const FLAKY: [&str; 6] = [
    "engine::quickjs::standard::connect::tests::dns_resolution_is_bounded_by_the_shared_deadline",
    "engine::quickjs::standard::connect::tests::dns_resolution_consumes_the_same_deadline_as_connect",
    "engine::quickjs::standard::connect::tests::queued_dns_work_observes_its_own_deadline",
    "tests::benchmark::one_recorded_call_is_priced_stage_by_stage",
    "tests::template::what_automatic_templating_of_the_safe_helpers_would_buy",
    "tests::network::websocket_sends_ordinary_and_custom_protocol_headers",
];
const SHELL_SOURCE: &str = "crates/shell/src/";
const TARGET_PREFIX: &str = "sdk-";

#[derive(Default)]
struct PatchTests {
    added: BTreeSet<String>,
    ran_before: BTreeSet<String>,
}

struct Tally {
    passed: usize,
    ignored: usize,
}

fn outcome(line: &str) -> Option<(&str, &str)> {
    let (name, result) = line.strip_prefix("test ")?.rsplit_once(" ... ")?;
    let result = result.split(|c: char| !c.is_alphanumeric()).next()?;
    Some((name.trim_end_matches(" - should panic"), result))
}

fn select(listing: &[String], patches: &PatchTests) -> Result<Vec<String>> {
    let listed: BTreeSet<&str> = listing
        .iter()
        .filter_map(|line| line.trim_end().strip_suffix(": test"))
        .collect();
    let gone: Vec<&str> = FLAKY
        .into_iter()
        .filter(|name| !listed.contains(name))
        .collect();
    ensure!(
        gone.is_empty(),
        "These known-flaky tests are gone, drop them: {gone:?}"
    );
    let selected: Vec<String> = listed
        .into_iter()
        .filter(|name| !FLAKY.contains(name))
        .map(str::to_owned)
        .collect();
    let missing: Vec<&String> = patches
        .added
        .iter()
        .filter(|name| !selected.contains(name))
        .collect();
    ensure!(
        !selected.is_empty() && missing.is_empty(),
        "The patches add tests that the listing lacks: {missing:?}"
    );
    Ok(selected)
}

fn judge(selected: &[String], lines: &[String], patches: &PatchTests) -> Result<Tally> {
    let results: BTreeMap<&str, &str> = lines.iter().filter_map(|line| outcome(line)).collect();
    let mut tally = Tally {
        passed: 0,
        ignored: 0,
    };
    let mut unproven = Vec::new();
    for name in selected {
        match results.get(name.as_str()) {
            Some(&"ok") => tally.passed += 1,
            Some(&"ignored")
                if !patches.added.contains(name) && !patches.ran_before.contains(name) =>
            {
                tally.ignored += 1;
            }
            _ => unproven.push(name),
        }
    }
    ensure!(
        unproven.is_empty(),
        "These patched tests did not pass: {unproven:?}"
    );
    Ok(tally)
}

struct Ran {
    code: u8,
    lines: Vec<String>,
}

impl Sdk<'_> {
    fn sdk_patch_tests(&self) -> Result<PatchTests> {
        let tree = self.reviewed_tree()?;
        let changes = read(self.git().args([
            "diff",
            "--name-status",
            "--no-renames",
            "--diff-filter=d",
            "-z",
            self.pins.revision,
            &tree,
        ]))?;
        let changes: Vec<&str> = changes.split_terminator('\0').collect();
        let mut patches = PatchTests::default();
        for &[status, path] in changes.as_chunks().0 {
            if !path.ends_with(".rs") {
                continue;
            }
            let file = path.strip_prefix(SHELL_SOURCE).unwrap_or(path);
            let tests = |revision: &str| {
                let source = read(self.git().args(["show", &format!("{revision}:{path}")]))?;
                tests_in(file, &source)
            };
            let after = tests(&tree)?;
            let before = if status == "A" {
                Tests::default()
            } else {
                tests(self.pins.revision)?
            };
            let added = after.named.difference(&before.named);
            patches.added.extend(added.cloned());
            let ran = before.named.difference(&before.ignored);
            patches.ran_before.extend(ran.cloned());
        }
        Ok(patches)
    }

    fn refuse_linux_tests(&self) -> Result<()> {
        for patch in &self.linux_patches {
            for line in fs::read_to_string(patch)?.lines() {
                if line.starts_with('+') && line.contains("#[") && line.contains("test") {
                    bail!(
                        "{} adds a test, and this check runs only the gpui-shell tests: {line}",
                        patch.display()
                    );
                }
            }
        }
        Ok(())
    }

    fn shipped_features(&self) -> Result<Vec<String>> {
        const MANIFEST: &str = "desktop/Cargo.toml";
        let manifest: toml::Table = fs::read_to_string(self.host.root.join(MANIFEST))
            .context(MANIFEST)?
            .parse()?;
        let shell = manifest
            .get("dependencies")
            .and_then(|dependencies| dependencies.get("gpui-shell"))
            .with_context(|| format!("{MANIFEST} has no gpui-shell dependency"))?;
        let defaults = shell
            .get("default-features")
            .and_then(toml::Value::as_bool)
            .unwrap_or(true);
        let features: Vec<&str> = shell
            .get("features")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_str)
            .collect();
        let mut arguments = Vec::new();
        if !defaults {
            arguments.push("--no-default-features".to_owned());
        }
        arguments.extend(["--features".to_owned(), features.join(",")]);
        Ok(arguments)
    }

    fn target(&self) -> PathBuf {
        let mut name = std::ffi::OsString::from(TARGET_PREFIX);
        name.push(self.checkout.file_name().unwrap_or_default());
        self.host.root.join("target").join(name)
    }

    fn remove_other_targets(&self) -> Result<()> {
        let kept = self.target();
        for entry in fs::read_dir(self.host.root.join("target"))
            .into_iter()
            .flatten()
        {
            let entry = entry?;
            let named = entry
                .file_name()
                .to_string_lossy()
                .starts_with(TARGET_PREFIX);
            if named && entry.path() != kept {
                fs::remove_dir_all(entry.path())?;
            }
        }
        Ok(())
    }

    fn libtest(&self, target: &str, arguments: &[String], out: &mut impl Write) -> Result<Ran> {
        let mut child = Command::new("cargo")
            .args(["test", "--locked", "-p", "gpui-shell"])
            .args(self.shipped_features()?)
            .args([target, "--"])
            .args(arguments)
            .current_dir(&self.checkout)
            .env("PATH", &self.host.path)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("CARGO_TARGET_DIR", self.target())
            .stdout(Stdio::piped())
            .spawn()
            .context("could not start cargo")?;
        let mut output = BufReader::new(child.stdout.take().context("cargo has no output")?);
        let mut lines = Vec::new();
        let mut line = Vec::new();
        while output.read_until(b'\n', &mut line)? > 0 {
            let text = String::from_utf8_lossy(&line).into_owned();
            out.write_all(text.as_bytes())?;
            lines.push(text);
            line.clear();
        }
        let status = child.wait()?;
        Ok(Ran {
            code: status
                .code()
                .and_then(|code| u8::try_from(code).ok())
                .unwrap_or(1),
            lines,
        })
    }

    pub fn test(&self, out: &mut impl Write) -> Result<u8> {
        self.prepare(Mode::Check)?;
        self.refuse_linux_tests()?;
        let patches = self.sdk_patch_tests()?;
        self.remove_other_targets()?;
        let listing = self.libtest("--lib", &["--list".to_owned()], &mut std::io::sink())?;
        if listing.code != 0 {
            return Ok(listing.code);
        }
        let selected = select(&listing.lines, &patches)?;
        let mut arguments = vec!["--exact".to_owned()];
        arguments.extend(selected.iter().cloned());
        let ran = self.libtest("--lib", &arguments, out)?;
        if ran.code != 0 {
            return Ok(ran.code);
        }
        let Tally { passed, ignored } = judge(&selected, &ran.lines, &patches)?;
        writeln!(
            out,
            "Patched SDK tests passed: {passed}, {ignored} ignored upstream, {} flaky skipped",
            FLAKY.len()
        )?;
        Ok(self.libtest("--doc", &[], out)?.code)
    }
}

use crate::command::read;
use crate::linux::files;
use crate::test_names::tests_in;
use crate::{Mode, Sdk};
use anyhow::{Context, Result, ensure};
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

#[derive(Debug, Default)]
struct PatchTests {
    added: BTreeSet<String>,
    ran_before: BTreeSet<String>,
}

impl PatchTests {
    fn compare(&mut self, file: &str, before: &str, after: &str) -> Result<()> {
        let old = tests_in(file, before)?;
        let new = tests_in(file, after)?;
        ensure!(
            new.in_macros <= old.in_macros,
            "The patches add tests inside a macro in {file}, where this check cannot name them"
        );
        self.added.extend(new.named.difference(&old.named).cloned());
        self.ran_before
            .extend(old.named.difference(&old.ignored).cloned());
        Ok(())
    }
}

#[derive(Debug, Eq, PartialEq)]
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
        let show = |revision: &str, path: &str| {
            read(self.git().args(["show", &format!("{revision}:{path}")]))
        };
        let mut patches = PatchTests::default();
        for &[status, path] in changes.as_chunks().0 {
            if !path.ends_with(".rs") {
                continue;
            }
            let before = if status == "A" {
                String::new()
            } else {
                show(self.pins.revision, path)?
            };
            let after = show(&tree, path)?;
            match path.strip_prefix(SHELL_SOURCE) {
                Some(file) => patches.compare(file, &before, &after)?,
                None => ensure_no_added_tests(path, &before, &after)?,
            }
        }
        Ok(patches)
    }

    fn refuse_linux_tests(&self) -> Result<()> {
        let before = self.unpatched_linux()?;
        for (path, after) in files(&self.linux_source)? {
            let old = before.get(&path);
            if path.extension().is_none_or(|kind| kind != "rs") || old == Some(&after) {
                continue;
            }
            ensure_no_added_tests(
                &format!("{}/{}", self.pins.linux.package(), path.display()),
                &String::from_utf8_lossy(old.map_or(&[], Vec::as_slice)),
                &String::from_utf8_lossy(&after),
            )?;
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

fn ensure_no_added_tests(file: &str, before: &str, after: &str) -> Result<()> {
    let mut patches = PatchTests::default();
    patches.compare(file, before, after)?;
    ensure!(
        patches.added.is_empty(),
        "The patches add tests to {file}, and this check runs only the gpui-shell library tests: {:?}",
        patches.added
    );
    Ok(())
}

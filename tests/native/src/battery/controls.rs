use super::{pairs, wait};
use crate::inputs::External;
use crate::journey::Journey;
use crate::journey::controls::{Patched, Registered};
use crate::system::{self, Pinned};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

const PATCHES: &str = "tests/native/controls";
const TARGET: &str = "target";

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Make {
    patch: Option<String>,
    release: bool,
    newer: bool,
}

impl Make {
    fn label(&self) -> String {
        let mut label = self.patch.clone().unwrap_or_else(|| "clean".to_owned());
        if self.release {
            label.push_str("-release");
        }
        if self.newer {
            label.push_str("-newer");
        }
        label
    }
}

struct Needs {
    candidate: Make,
    second: Option<Make>,
}

fn needs(journey: Journey, row: &Registered) -> Needs {
    let external = journey.inputs().external;
    let release = external.contains(&External::ReleaseBuild);
    let patch = Some(row.name().to_owned());
    let (on_candidate, on_second) = match row.build {
        Patched::Candidate => (patch, None),
        Patched::Second => (None, patch),
    };
    Needs {
        candidate: Make {
            patch: on_candidate,
            release,
            newer: false,
        },
        second: external.contains(&External::SecondBuild).then_some(Make {
            patch: on_second,
            release: false,
            newer: release,
        }),
    }
}

fn patched(journey: Journey, row: &Registered) -> Make {
    let Needs { candidate, second } = needs(journey, row);
    match row.build {
        Patched::Candidate => candidate,
        Patched::Second => second.expect("a control of the second build has a second build"),
    }
}

fn newer_version(manifest: &str) -> Result<String> {
    let mut in_package = false;
    let mut done = false;
    let lines: Vec<String> = manifest
        .lines()
        .map(|line| {
            if line.starts_with('[') {
                in_package = line.trim() == "[workspace.package]";
            }
            let Some(version) = line
                .strip_prefix("version = \"")
                .and_then(|rest| rest.strip_suffix('"'))
                .filter(|_| in_package && !done)
            else {
                return line.to_owned();
            };
            let mut parts: Vec<u64> = version
                .split('.')
                .map(|part| part.parse().unwrap_or(0))
                .collect();
            if let Some(patch) = parts.get_mut(2) {
                *patch += 1;
                done = true;
            }
            format!(
                "version = \"{}\"",
                parts
                    .iter()
                    .map(u64::to_string)
                    .collect::<Vec<_>>()
                    .join(".")
            )
        })
        .collect();
    ensure!(
        done,
        "The workspace manifest has no [workspace.package] version of three parts"
    );
    Ok(lines.join("\n") + "\n")
}

struct Supplied {
    codex: Option<(PathBuf, String)>,
    claude: Option<(PathBuf, String)>,
    voice: Option<PathBuf>,
}

impl Supplied {
    fn lacks(&self, journey: Journey) -> Option<String> {
        journey
            .inputs()
            .external
            .iter()
            .find(|input| match input {
                External::Codex => self.codex.is_none(),
                External::Claude => self.claude.is_none(),
                External::VoiceEngine => self.voice.is_none(),
                External::SecondBuild | External::ReleaseBuild => false,
            })
            .map(|input| {
                format!(
                    "it needs {}, which this run was not given",
                    input.asks_for()
                )
            })
    }

    fn arguments(&self, journey: Journey) -> Vec<OsString> {
        let mut args: Vec<OsString> = Vec::new();
        for input in journey.inputs().external {
            match input {
                External::Codex => {
                    if let Some((folder, sha)) = &self.codex {
                        args.extend(["--codex".into(), folder.into()]);
                        args.extend(["--codex-sha256".into(), sha.into()]);
                    }
                }
                External::Claude => {
                    if let Some((folder, sha)) = &self.claude {
                        args.extend(["--claude".into(), folder.into()]);
                        args.extend(["--claude-sha256".into(), sha.into()]);
                    }
                }
                External::VoiceEngine => {
                    if let Some(folder) = &self.voice {
                        args.extend(["--audio".into(), "on".into()]);
                        args.extend(["--voice-engine".into(), folder.into()]);
                    }
                }
                External::SecondBuild | External::ReleaseBuild => {}
            }
        }
        args
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    Caught,
    Uncaught,
    NotRun,
}

#[derive(Clone, Debug, Serialize)]
struct RowResult {
    journey: Journey,
    patch: String,
    case: String,
    run: String,
    detail: Vec<String>,
    status: Status,
    verdict: String,
    reason: Option<String>,
    observed: Value,
    evidence: Option<String>,
    seconds: f64,
}

fn outcome(journey: Journey, row: &Registered, folder: &str, checks: Option<&Value>) -> RowResult {
    let verdict = checks
        .and_then(|value| value["control"]["verdict"].as_str())
        .map(str::to_owned);
    let caught = checks.is_some_and(|value| value["control"]["caught"] == true);
    RowResult {
        journey,
        patch: row.patch.clone(),
        case: row.case.clone(),
        run: row.runs_as(),
        detail: row.detail.clone(),
        status: if caught {
            Status::Caught
        } else {
            Status::Uncaught
        },
        verdict: verdict.unwrap_or_else(|| "no-verdict".to_owned()),
        reason: None,
        observed: checks.map_or(Value::Null, |value| value["firstFailingCheck"].clone()),
        evidence: Some(folder.to_owned()),
        seconds: 0.0,
    }
}

fn not_run(journey: Journey, row: &Registered, reason: String) -> RowResult {
    RowResult {
        journey,
        patch: row.patch.clone(),
        case: row.case.clone(),
        run: row.runs_as(),
        detail: row.detail.clone(),
        status: Status::NotRun,
        verdict: "not-run".to_owned(),
        reason: Some(reason),
        observed: Value::Null,
        evidence: None,
        seconds: 0.0,
    }
}

fn summary(results: &[RowResult], total: usize, commit: &str) -> Value {
    let names = |status: Status| -> Vec<String> {
        results
            .iter()
            .filter(|result| result.status == status)
            .map(|result| format!("{}: {}", result.journey.name(), result.patch))
            .collect()
    };
    let caught = names(Status::Caught);
    let unrecorded: Vec<String> = results
        .iter()
        .filter(|result| result.status == Status::Caught && result.detail.is_empty())
        .map(|result| format!("{}: {}", result.journey.name(), result.patch))
        .collect();
    let uncaught = names(Status::Uncaught);
    let unrun = names(Status::NotRun);
    let done = caught.len() + uncaught.len() + unrun.len() == total;
    json!({
        "schema": 1,
        "result": if done && uncaught.is_empty() && unrun.is_empty() { "caught" } else { "uncaught" },
        "commit": commit,
        "rows": total,
        "caught": caught,
        "uncaught": uncaught,
        "notRun": unrun,
        "caughtWithNoRecordedText": unrecorded,
        "results": results,
    })
}

fn markdown(summary: &Value, results: &[RowResult]) -> String {
    let count = |key: &str| summary[key].as_array().map_or(0, Vec::len);
    let mut text = format!(
        "# Controls {}\n\nCommit {}. {} rows: {} caught, {} uncaught, {} not run.\n",
        summary["result"].as_str().unwrap_or(""),
        summary["commit"].as_str().unwrap_or(""),
        summary["rows"],
        count("caught"),
        count("uncaught"),
        count("notRun")
    );
    for (heading, status) in [("Uncaught", Status::Uncaught), ("Not run", Status::NotRun)] {
        let listed: Vec<&RowResult> = results
            .iter()
            .filter(|result| result.status == status)
            .collect();
        if listed.is_empty() {
            continue;
        }
        text += &format!(
            "\n## {heading}\n\n| Journey | Patch | Case | Verdict | Why |\n| --- | --- | --- | --- | --- |\n"
        );
        for result in listed {
            let why = result.reason.clone().unwrap_or_else(|| {
                format!(
                    "{} failed {}: {}",
                    result.observed["blame"].as_str().unwrap_or("nothing"),
                    result.observed["check"].as_str().unwrap_or("-"),
                    result.observed["detail"].as_str().unwrap_or("")
                )
            });
            text += &format!(
                "| {} | {} | {} | {} | {} |\n",
                result.journey.name(),
                result.patch,
                result.case,
                result.verdict,
                why.replace('|', "/").replace('\n', " ")
            );
        }
    }
    let unrecorded = summary["caughtWithNoRecordedText"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    if !unrecorded.is_empty() {
        text += "\n## Caught on the case alone\n\nThese rows record no failure text, so the run checked only the case. The detail each run showed:\n\n";
        for result in results
            .iter()
            .filter(|result| result.status == Status::Caught && result.detail.is_empty())
        {
            text += &format!(
                "- {} {}: {}\n",
                result.journey.name(),
                result.patch,
                result.observed["detail"].as_str().unwrap_or("")
            );
        }
    }
    text
}

struct Options {
    checkout: PathBuf,
    evidence: PathBuf,
    journeys: Vec<Journey>,
    supplied: Supplied,
}

fn package(
    given: &BTreeMap<&str, &str>,
    folder: &str,
    sha: &str,
) -> Result<Option<(PathBuf, String)>> {
    match (given.get(folder), given.get(sha)) {
        (Some(path), Some(hash)) => Ok(Some((
            fs::canonicalize(path).with_context(|| format!("{folder} {path}"))?,
            (*hash).to_owned(),
        ))),
        (None, None) => Ok(None),
        _ => bail!("{folder} and {sha} go together"),
    }
}

fn parse(args: &[String]) -> Result<Options> {
    let given = pairs(
        args,
        &[
            "--checkout",
            "--evidence",
            "--journeys",
            "--voice-engine",
            "--codex",
            "--codex-sha256",
            "--claude",
            "--claude-sha256",
        ],
    )?;
    let need = |name: &str| -> Result<&str> {
        given
            .get(name)
            .copied()
            .with_context(|| format!("Missing {name}"))
    };
    let journeys = match given.get("--journeys") {
        None => Journey::ALL.to_vec(),
        Some(list) => list
            .split(',')
            .map(Journey::parse)
            .collect::<Result<Vec<_>>>()?,
    };
    ensure!(!journeys.is_empty(), "--journeys named no journey");
    Ok(Options {
        checkout: fs::canonicalize(need("--checkout")?).context("The checkout")?,
        evidence: PathBuf::from(need("--evidence")?),
        journeys,
        supplied: Supplied {
            codex: package(&given, "--codex", "--codex-sha256")?,
            claude: package(&given, "--claude", "--claude-sha256")?,
            voice: given
                .get("--voice-engine")
                .map(fs::canonicalize)
                .transpose()
                .context("The voice engine folder")?,
        },
    })
}

fn git(checkout: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(checkout)
        .args(args)
        .output()
        .context("git did not start")?;
    ensure!(
        output.status.success(),
        "git {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn clean(checkout: &Path) -> Result<()> {
    let dirty = git(checkout, &["status", "--porcelain"])?;
    ensure!(
        dirty.is_empty(),
        "The checkout {} holds changes that are not committed, so the battery cannot tell its own patch from them:\n{dirty}",
        checkout.display()
    );
    Ok(())
}

struct Undo {
    name: String,
    args: Vec<String>,
}

#[derive(Debug)]
struct Unreverted(String);

impl std::fmt::Display for Unreverted {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Unreverted {}

struct Planted<'a> {
    checkout: &'a Path,
    undo: Vec<Undo>,
}

impl<'a> Planted<'a> {
    fn new(checkout: &'a Path) -> Self {
        Self {
            checkout,
            undo: Vec::new(),
        }
    }

    fn patch(&mut self, name: &str) -> Result<()> {
        let file = format!("{PATCHES}/{name}.patch");
        git(self.checkout, &["apply", &file])
            .with_context(|| format!("The patch {file} does not apply to this checkout"))?;
        self.undo.push(Undo {
            name: file.clone(),
            args: vec!["apply".into(), "-R".into(), file],
        });
        Ok(())
    }

    fn newer(&mut self) -> Result<()> {
        let manifest = self.checkout.join("Cargo.toml");
        let text = fs::read_to_string(&manifest)?;
        fs::write(&manifest, newer_version(&text)?)?;
        self.undo.push(Undo {
            name: "the version bump of Cargo.toml".into(),
            args: vec![
                "checkout".into(),
                "--".into(),
                "Cargo.toml".into(),
                "Cargo.lock".into(),
            ],
        });
        Ok(())
    }

    fn revert(&mut self) -> Result<()> {
        let mut stuck = Vec::new();
        while let Some(undo) = self.undo.pop() {
            let args: Vec<&str> = undo.args.iter().map(String::as_str).collect();
            if let Err(error) = git(self.checkout, &args) {
                stuck.push(format!("{} was not reverted: {error:#}", undo.name));
            }
        }
        if stuck.is_empty() {
            return Ok(());
        }
        Err(Unreverted(format!(
            "The checkout {} still holds a change the battery made, so no later build is of its commit:\n{}",
            self.checkout.display(),
            stuck.join("\n")
        ))
        .into())
    }
}

impl Drop for Planted<'_> {
    fn drop(&mut self) {
        let _ = self.revert();
    }
}

fn not_built(error: anyhow::Error) -> Result<String> {
    ensure!(!system::interrupted(), "Battery cancelled");
    if error.is::<Unreverted>() {
        return Err(error);
    }
    Ok(format!("{error:#}"))
}

fn cargo_release(checkout: &Path) -> Command {
    let mut cargo = Command::new("cargo");
    cargo
        .current_dir(checkout)
        .args(["build", "--release", "--target-dir"])
        .arg(checkout.join(TARGET));
    cargo
}

#[derive(Clone)]
struct Built {
    folder: PathBuf,
    binary: PathBuf,
    sha256: String,
}

struct Battery {
    options: Options,
    verifier: PathBuf,
    hc: Pinned,
    clean: BTreeMap<Make, Built>,
    results: Vec<RowResult>,
    total: usize,
    commit: String,
}

impl Battery {
    fn compile(
        &self,
        make: &Make,
        planted: &mut Planted,
        label: &str,
        folder: &Path,
    ) -> Result<()> {
        let checkout = &self.options.checkout;
        let log = fs::File::create(
            self.options
                .evidence
                .join("logs")
                .join(format!("build-{label}.log")),
        )?;
        if let Some(name) = &make.patch {
            planted.patch(name)?;
        }
        if make.newer {
            planted.newer()?;
        }
        let mut cargo = cargo_release(checkout);
        if !make.newer {
            cargo.arg("--locked");
        }
        cargo
            .args(["-p", "voyager-desktop", "-p", "voyager-app"])
            .args(["--bin", "voyager-shell", "--bin", "voyager"]);
        if make.release {
            cargo.env("VOYAGER_RELEASE", "1");
        } else {
            cargo.env_remove("VOYAGER_RELEASE");
        }
        let mut child = cargo
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()
            .context("cargo did not start")?;
        let status = wait(&mut child, "Battery cancelled; the build was told to end")?;
        ensure!(
            status.success(),
            "The build {label} failed; logs/build-{label}.log has the compiler output"
        );
        for name in ["voyager-shell", "voyager"] {
            fs::copy(
                checkout.join(TARGET).join("release").join(name),
                folder.join(name),
            )
            .with_context(|| format!("The build {label} left no {name}"))?;
        }
        Ok(())
    }

    fn build(&self, make: &Make) -> Result<Built> {
        let checkout = &self.options.checkout;
        let label = make.label();
        let folder = self.options.evidence.join("builds").join(&label);
        fs::create_dir_all(&folder)?;
        let mut planted = Planted::new(checkout);
        let compiled = self.compile(make, &mut planted, &label, &folder);
        planted.revert()?;
        compiled?;
        clean(checkout)?;
        let binary = folder.join("voyager-shell");
        Ok(Built {
            sha256: system::digest(&binary)?,
            binary,
            folder,
        })
    }

    fn clean_build(&mut self, make: &Make) -> Result<Built> {
        if let Some(built) = self.clean.get(make) {
            return Ok(built.clone());
        }
        let built = self.build(make)?;
        self.clean.insert(make.clone(), built.clone());
        Ok(built)
    }

    fn arguments(
        &mut self,
        journey: Journey,
        row: &Registered,
        patched: &Built,
        evidence: &Path,
    ) -> Result<Vec<OsString>> {
        let wanted = needs(journey, row);
        let mut builds = Vec::new();
        for make in [Some(wanted.candidate), wanted.second] {
            builds.push(match make {
                Some(make) if make.patch.is_some() => Some(patched.clone()),
                Some(make) => Some(self.clean_build(&make)?),
                None => None,
            });
        }
        let [Some(candidate), second] = &builds[..] else {
            bail!("A run has a candidate");
        };
        let mut args: Vec<OsString> = vec![
            "run".into(),
            "--journey".into(),
            journey.name().into(),
            "--control".into(),
            row.patch.clone().into(),
        ];
        if !row.picked.is_empty() {
            args.extend(["--case".into(), row.picked.join(",").into()]);
        }
        args.extend(["--binary".into(), candidate.binary.clone().into()]);
        args.extend(["--sha256".into(), candidate.sha256.clone().into()]);
        args.extend(["--hc-sha256".into(), self.hc.sha256.clone().into()]);
        args.extend([
            "--assets".into(),
            self.options.checkout.join("desktop/assets").into(),
        ]);
        args.extend(["--evidence".into(), evidence.into()]);
        if let Some(second) = second {
            args.extend(["--second-binary".into(), second.binary.clone().into()]);
            args.extend(["--second-sha256".into(), second.sha256.clone().into()]);
        }
        args.extend(self.options.supplied.arguments(journey));
        Ok(args)
    }

    fn row(
        &mut self,
        index: usize,
        journey: Journey,
        row: &Registered,
        patched: &Built,
    ) -> Result<()> {
        let folder = format!("{index:03}-{}", row.name());
        let evidence = self.options.evidence.join("controls").join(&folder);
        let name = format!("run-{folder}");
        let args = match self.arguments(journey, row, patched, &evidence) {
            Ok(args) => args,
            Err(error) => {
                self.results
                    .push(not_run(journey, row, format!("{error:#}")));
                return Ok(());
            }
        };
        let stderr = fs::File::create(
            self.options
                .evidence
                .join("logs")
                .join(format!("{name}.stderr")),
        )?;
        let mut child = Command::new(&self.verifier)
            .args(&args)
            .stdout(Stdio::null())
            .stderr(stderr)
            .spawn()
            .context("The run could not start")?;
        let started = Instant::now();
        wait(
            &mut child,
            "Battery cancelled; the running control was told to end",
        )?;
        let checks: Option<Value> = fs::read(evidence.join("checks.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let mut result = outcome(journey, row, &format!("controls/{folder}"), checks.as_ref());
        result.seconds = started.elapsed().as_secs_f64();
        eprintln!(
            "{} {}: {:?} ({}) in {:.1} s",
            journey.name(),
            row.patch,
            result.status,
            result.verdict,
            result.seconds
        );
        self.results.push(result);
        Ok(())
    }

    fn save(&self) -> Result<Value> {
        let summary = summary(&self.results, self.total, &self.commit);
        system::save(self.options.evidence.join("controls.json"), &summary)?;
        fs::write(
            self.options.evidence.join("controls.md"),
            markdown(&summary, &self.results),
        )?;
        Ok(summary)
    }
}

pub fn run(args: &[String]) -> Result<i32> {
    let options = parse(args)?;
    ensure!(
        options.evidence.is_absolute(),
        "Evidence path must be absolute"
    );
    crate::checked_source(&options.checkout.join("tests/native"))?;
    clean(&options.checkout)?;
    fs::create_dir(&options.evidence)
        .context("Evidence must be a new directory with an existing parent")?;
    fs::create_dir_all(options.evidence.join("logs"))?;
    fs::create_dir_all(options.evidence.join("controls"))?;
    system::listen_for_cancel()?;
    let hc_path = system::core_binary()?;
    let hc = Pinned::check(&hc_path, &system::digest(&hc_path)?).context("Core")?;
    let rows: Vec<(Journey, Registered)> = options
        .journeys
        .iter()
        .flat_map(|journey| {
            journey
                .controls()
                .into_iter()
                .map(|row| (*journey, row))
                .collect::<Vec<_>>()
        })
        .collect();
    let mut groups: Vec<(Make, Vec<usize>)> = Vec::new();
    for (index, (journey, row)) in rows.iter().enumerate() {
        let make = patched(*journey, row);
        match groups.iter_mut().find(|(known, _)| *known == make) {
            Some((_, members)) => members.push(index),
            None => groups.push((make, vec![index])),
        }
    }
    let commit = git(&options.checkout, &["rev-parse", "HEAD"])?;
    let mut battery = Battery {
        verifier: std::env::current_exe()?,
        hc,
        clean: BTreeMap::new(),
        results: Vec::new(),
        total: rows.len(),
        commit,
        options,
    };
    for (make, members) in groups {
        let runnable: Vec<usize> = members
            .iter()
            .copied()
            .filter(|index| {
                let (journey, row) = &rows[*index];
                match battery.options.supplied.lacks(*journey) {
                    Some(reason) => {
                        battery.results.push(not_run(*journey, row, reason));
                        false
                    }
                    None => true,
                }
            })
            .collect();
        if runnable.is_empty() {
            continue;
        }
        let built = match battery.build(&make) {
            Ok(built) => built,
            Err(error) => {
                battery.save()?;
                let reason = not_built(error)?;
                for index in runnable {
                    let (journey, row) = &rows[index];
                    battery.results.push(not_run(*journey, row, reason.clone()));
                }
                battery.save()?;
                continue;
            }
        };
        for index in runnable {
            let (journey, row) = &rows[index];
            battery.row(index + 1, *journey, row, &built)?;
            battery.save()?;
        }
        fs::remove_dir_all(&built.folder)?;
    }
    let summary = battery.save()?;
    println!("{}", serde_json::to_string_pretty(&summary)?);
    Ok(i32::from(summary["result"] != "caught"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(journey: Journey, patch: &str) -> Registered {
        journey
            .controls()
            .into_iter()
            .find(|row| row.name() == patch)
            .expect("the row is registered")
    }

    fn rows() -> Vec<(Journey, Registered)> {
        Journey::ALL
            .iter()
            .flat_map(|journey| journey.controls().into_iter().map(|row| (*journey, row)))
            .collect()
    }

    #[test]
    fn a_control_of_the_candidate_patches_the_candidate_and_builds_nothing_else() {
        let wanted = needs(
            Journey::TerminalScrollingAndExit,
            &row(
                Journey::TerminalScrollingAndExit,
                "terminal-scrolling-and-exit",
            ),
        );
        assert_eq!(
            wanted.candidate.patch.as_deref(),
            Some("terminal-scrolling-and-exit")
        );
        assert!(!wanted.candidate.release && wanted.second.is_none());
    }

    #[test]
    fn a_journey_with_a_second_build_gets_a_clean_one() {
        let control = row(
            Journey::StartingAndSwitchingBuilds,
            "starting-and-switching-builds",
        );
        let wanted = needs(Journey::StartingAndSwitchingBuilds, &control);
        let second = wanted
            .second
            .expect("starting and switching builds runs two builds");
        assert_eq!(second.patch, None);
        assert!(!second.newer && !wanted.candidate.release);
    }

    #[test]
    fn a_release_update_control_runs_a_release_build_against_a_newer_source_build() {
        let on_candidate = row(Journey::ReleaseUpdate, "release-update");
        let wanted = needs(Journey::ReleaseUpdate, &on_candidate);
        assert_eq!(wanted.candidate.patch.as_deref(), Some("release-update"));
        assert!(wanted.candidate.release);
        let second = wanted.second.expect("release update runs two builds");
        assert!(second.patch.is_none() && second.newer && !second.release);
        let on_second = row(Journey::ReleaseUpdate, "release-update-refusal");
        assert_eq!(on_second.build, Patched::Second);
        let wanted = needs(Journey::ReleaseUpdate, &on_second);
        assert_eq!(wanted.candidate.patch, None);
        assert_eq!(
            wanted.second.and_then(|second| second.patch).as_deref(),
            Some("release-update-refusal")
        );
    }

    #[test]
    fn every_control_of_the_second_build_belongs_to_a_journey_that_runs_one() {
        for (journey, row) in rows()
            .iter()
            .filter(|(_, row)| row.build == Patched::Second)
        {
            assert!(
                journey.inputs().external.contains(&External::SecondBuild),
                "{} patches a second build the journey never runs",
                row.patch
            );
            assert!(patched(*journey, row).patch.is_some());
        }
    }

    #[test]
    fn rows_that_share_a_patched_build_are_built_once() {
        let makes: Vec<Make> = Journey::Portals
            .controls()
            .iter()
            .filter(|row| row.name() == "avatar-click-portal")
            .map(|row| patched(Journey::Portals, row))
            .collect();
        assert_eq!(makes.len(), 2);
        assert_eq!(makes[0], makes[1]);
        assert!(
            rows()
                .iter()
                .all(|(journey, row)| patched(*journey, row).patch.is_some())
        );
    }

    #[test]
    fn a_row_whose_journey_needs_an_input_that_was_not_given_is_not_run_with_the_reason() {
        let none = Supplied {
            codex: None,
            claude: None,
            voice: None,
        };
        assert!(none.lacks(Journey::TerminalScrollingAndExit).is_none());
        assert!(none.lacks(Journey::StartingAndSwitchingBuilds).is_none());
        assert!(none.lacks(Journey::ReleaseUpdate).is_none());
        assert!(
            none.lacks(Journey::Voice)
                .is_some_and(|reason| reason.contains("--voice-engine"))
        );
        assert!(
            none.lacks(Journey::Settings)
                .is_some_and(|reason| reason.contains("--codex"))
        );
        assert!(
            none.lacks(Journey::VoyagerOnClaude)
                .is_some_and(|reason| reason.contains("--claude"))
        );
        let voice_only = Supplied {
            codex: Some((PathBuf::from("/c"), "h".to_owned())),
            claude: None,
            voice: None,
        };
        assert!(
            voice_only
                .lacks(Journey::VoyagerOnCodex)
                .is_some_and(|reason| reason.contains("--voice-engine"))
        );
        assert!(voice_only.lacks(Journey::VoyagerAgentSwitch).is_none());
    }

    #[test]
    fn a_supplied_package_and_engine_reach_the_run_of_the_journey_that_needs_them() {
        let all = Supplied {
            codex: Some((PathBuf::from("/c"), "h1".to_owned())),
            claude: Some((PathBuf::from("/l"), "h2".to_owned())),
            voice: Some(PathBuf::from("/v")),
        };
        let text = |journey: Journey| -> Vec<String> {
            all.arguments(journey)
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(
            text(Journey::VoyagerOnCodex),
            [
                "--codex",
                "/c",
                "--codex-sha256",
                "h1",
                "--audio",
                "on",
                "--voice-engine",
                "/v"
            ]
        );
        assert_eq!(
            text(Journey::VoyagerOnClaude),
            ["--claude", "/l", "--claude-sha256", "h2"]
        );
        assert!(text(Journey::TerminalScrollingAndExit).is_empty());
    }

    #[test]
    fn the_second_build_is_one_patch_higher_in_the_workspace_package_only() {
        let manifest = "[package]\nversion = \"9.9.9\"\n\n[workspace.package]\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nversion = \"3.3.3\"\n";
        let newer = newer_version(manifest).unwrap();
        assert!(
            newer.contains("[workspace.package]\nversion = \"0.1.1\"\n"),
            "{newer}"
        );
        assert!(newer.contains("[package]\nversion = \"9.9.9\""));
        assert!(newer.contains("[dependencies]\nversion = \"3.3.3\""));
        assert!(newer_version("[workspace.package]\nedition = \"2024\"\n").is_err());
    }

    fn checks(verdict: &str, caught: bool) -> Value {
        json!({"control":{"verdict":verdict,"caught":caught},"firstFailingCheck":{"check":"c","blame":"product","detail":"d"}})
    }

    #[test]
    fn a_run_is_caught_only_when_its_control_record_says_so() {
        let journey = Journey::TerminalInput;
        let row = row(
            journey,
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late",
        );
        let caught = outcome(
            journey,
            &row,
            "controls/001-p",
            Some(&checks("caught", true)),
        );
        assert_eq!(caught.status, Status::Caught);
        let missed = outcome(
            journey,
            &row,
            "controls/001-p",
            Some(&checks("passed", false)),
        );
        assert_eq!(
            (missed.status, missed.verdict.as_str()),
            (Status::Uncaught, "passed")
        );
        let none = outcome(journey, &row, "controls/001-p", None);
        assert_eq!(
            (none.status, none.verdict.as_str()),
            (Status::Uncaught, "no-verdict")
        );
    }

    #[test]
    fn the_summary_is_caught_only_when_every_row_ran_and_was_caught() {
        let journey = Journey::TerminalInput;
        let row = row(
            journey,
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late",
        );
        let caught = outcome(
            journey,
            &row,
            "controls/001-p",
            Some(&checks("caught", true)),
        );
        let missed = outcome(
            journey,
            &row,
            "controls/002-p",
            Some(&checks("another-case", false)),
        );
        let skipped = not_run(journey, &row, "it needs --codex".to_owned());
        let all = summary(std::slice::from_ref(&caught), 1, "abc");
        assert_eq!(all["result"], "caught");
        let early = summary(std::slice::from_ref(&caught), 2, "abc");
        assert_eq!(early["result"], "uncaught");
        let mixed = summary(&[caught.clone(), missed.clone(), skipped.clone()], 3, "abc");
        assert_eq!(mixed["result"], "uncaught");
        assert_eq!(mixed["caught"].as_array().unwrap().len(), 1);
        assert_eq!(mixed["uncaught"].as_array().unwrap().len(), 1);
        assert_eq!(mixed["notRun"].as_array().unwrap().len(), 1);
        let text = markdown(&mixed, &[caught, missed, skipped]);
        assert!(text.contains("1 caught, 1 uncaught, 1 not run"), "{text}");
        assert!(text.contains("another-case"), "{text}");
        assert!(text.contains("it needs --codex"), "{text}");
    }

    #[test]
    fn a_caught_row_with_no_recorded_text_is_listed_with_what_the_run_showed() {
        let journey = Journey::TerminalScrollingAndExit;
        let row = row(journey, "terminal-scrolling-and-exit");
        let silent = Registered {
            detail: Vec::new(),
            ..row
        };
        let caught = outcome(
            journey,
            &silent,
            "controls/001-p",
            Some(&checks("caught", true)),
        );
        let report = summary(std::slice::from_ref(&caught), 1, "abc");
        assert_eq!(
            report["caughtWithNoRecordedText"].as_array().unwrap().len(),
            1
        );
        assert!(markdown(&report, &[caught]).contains("- terminal-scrolling-and-exit"));
    }

    fn repository(label: &str) -> crate::scratch::Scratch {
        let scratch = crate::scratch::Scratch::new(label).unwrap();
        let root = scratch.path();
        fs::create_dir_all(root.join(PATCHES)).unwrap();
        fs::write(root.join("file.txt"), "one\n").unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[workspace.package]\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(root.join("Cargo.lock"), "lock\n").unwrap();
        fs::write(
            root.join(PATCHES).join("p.patch"),
            "diff --git a/file.txt b/file.txt\n--- a/file.txt\n+++ b/file.txt\n@@ -1 +1 @@\n-one\n+two\n",
        )
        .unwrap();
        for args in [
            &["init", "-q"][..],
            &["add", "."],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "-m",
                "x",
            ],
        ] {
            git(root, args).unwrap();
        }
        scratch
    }

    #[test]
    fn a_patch_and_a_version_bump_are_put_back_when_the_build_ends() {
        let scratch = repository("planted");
        let root = scratch.path();
        {
            let mut planted = Planted::new(root);
            planted.patch("p").unwrap();
            planted.newer().unwrap();
            assert_eq!(fs::read_to_string(root.join("file.txt")).unwrap(), "two\n");
            assert!(
                fs::read_to_string(root.join("Cargo.toml"))
                    .unwrap()
                    .contains("0.1.1")
            );
            assert!(clean(root).is_err());
        }
        assert_eq!(fs::read_to_string(root.join("file.txt")).unwrap(), "one\n");
        assert!(
            fs::read_to_string(root.join("Cargo.toml"))
                .unwrap()
                .contains("0.1.0")
        );
        clean(root).unwrap();
    }

    #[test]
    fn a_patch_that_does_not_apply_is_refused_by_name_and_leaves_nothing_behind() {
        let scratch = repository("planted-bad");
        let root = scratch.path();
        fs::write(
            root.join(PATCHES).join("q.patch"),
            "diff --git a/file.txt b/file.txt\n--- a/file.txt\n+++ b/file.txt\n@@ -1 +1 @@\n-zero\n+two\n",
        )
        .unwrap();
        git(root, &["add", "."]).unwrap();
        git(
            root,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "-m",
                "y",
            ],
        )
        .unwrap();
        let error = format!("{:#}", Planted::new(root).patch("q").unwrap_err());
        assert!(error.contains("q.patch does not apply"), "{error}");
        clean(root).unwrap();
    }

    #[test]
    fn a_revert_that_fails_stops_the_battery_and_names_the_patch() {
        let scratch = repository("planted-stuck");
        let root = scratch.path();
        let mut planted = Planted::new(root);
        planted.patch("p").unwrap();
        fs::write(root.join("file.txt"), "three\n").unwrap();
        let error = planted.revert().unwrap_err();
        assert!(error.is::<Unreverted>());
        let text = format!("{error:#}");
        assert!(
            text.contains("tests/native/controls/p.patch was not reverted")
                && text.contains(&root.display().to_string()),
            "{text}"
        );
        let stopped = not_built(error).unwrap_err();
        assert!(stopped.is::<Unreverted>(), "{stopped:#}");
        let failed = not_built(anyhow::anyhow!("The build clean failed")).unwrap();
        assert_eq!(failed, "The build clean failed");
    }

    #[test]
    fn a_version_bump_that_cannot_be_put_back_is_named() {
        let scratch = repository("planted-bump");
        let root = scratch.path();
        let mut planted = Planted::new(root);
        planted.newer().unwrap();
        fs::remove_dir_all(root.join(".git")).unwrap();
        let text = format!("{:#}", planted.revert().unwrap_err());
        assert!(
            text.contains("the version bump of Cargo.toml was not reverted"),
            "{text}"
        );
    }

    #[test]
    fn the_build_lands_in_the_checkouts_own_target_whatever_cargo_is_told_elsewhere() {
        let scratch = crate::scratch::Scratch::new("target-dir").unwrap();
        let elsewhere = crate::scratch::Scratch::new("target-elsewhere").unwrap();
        let root = scratch.path();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
        )
        .unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        let built = cargo_release(root)
            .env("CARGO_TARGET_DIR", elsewhere.path())
            .env("CARGO_BUILD_TARGET_DIR", elsewhere.path())
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        assert!(root.join(TARGET).join("release/probe").is_file());
        assert!(!elsewhere.path().join("release").exists());
    }

    #[test]
    fn a_verifier_built_from_other_source_than_the_checkout_runs_nothing() {
        let scratch = crate::scratch::Scratch::new("battery-source").unwrap();
        let root = scratch.path();
        for (name, bytes) in crate::SOURCES {
            let file = root.join("tests/native").join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, bytes).unwrap();
        }
        let evidence = root.join("evidence");
        let args = [
            "--checkout".to_owned(),
            root.display().to_string(),
            "--evidence".to_owned(),
            evidence.display().to_string(),
        ];
        let same = format!("{:#}", run(&args).unwrap_err());
        assert!(!same.contains("built from other source"), "{same}");
        let changed = root.join("tests/native/src/manifest.rs");
        let mut text = fs::read(&changed).unwrap();
        text.extend_from_slice(b"\n");
        fs::write(&changed, text).unwrap();
        let other = format!("{:#}", run(&args).unwrap_err());
        assert!(other.contains("built from other source"), "{other}");
        assert!(!evidence.exists());
    }
}

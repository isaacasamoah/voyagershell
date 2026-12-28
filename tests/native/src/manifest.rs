use crate::features::{self, git};
use crate::journey::Journey;
use crate::system;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

pub const FILE: &str = "verdict.json";
const SCHEMA: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Head,
    Trunk,
    Control,
    Mutant,
}

impl Role {
    pub fn parse(text: &str) -> Result<Self> {
        serde_json::from_value(Value::String(text.to_owned()))
            .with_context(|| format!("--role is head, trunk, control or mutant, not {text}"))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub pr: u64,
    pub head: String,
    pub runs: Vec<RunInput>,
    #[serde(default)]
    pub gates: Vec<Gate>,
    #[serde(default)]
    pub mutants: Vec<Mutant>,
    #[serde(default)]
    pub perf: Vec<PerfPair>,
    #[serde(default)]
    pub media: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunInput {
    pub path: String,
    pub role: Option<Role>,
    #[serde(default)]
    pub partial: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gate {
    pub name: String,
    pub result: GateResult,
    pub log: String,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GateResult {
    Passed,
    Failed,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mutant {
    pub name: String,
    pub run: Option<String>,
    pub log: Option<String>,
    pub caught: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerfPair {
    pub metric: String,
    pub trunk: String,
    pub head: String,
}

#[derive(Serialize)]
struct Run {
    path: String,
    role: Role,
    #[serde(rename = "roleFrom")]
    role_from: &'static str,
    journey: String,
    #[serde(rename = "runtimeResult")]
    runtime_result: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    blame: Option<String>,
    sha256: String,
    checks: String,
    partial: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    selection: Option<Value>,
}

#[derive(Serialize)]
struct Manifest {
    schema: u32,
    pr: u64,
    head: String,
    runs: Vec<Run>,
    gates: Vec<Gate>,
    mutants: Vec<Mutant>,
    perf: Vec<PerfPair>,
    media: Vec<String>,
}

fn inside(folder: &Path, cited: &str) -> Result<PathBuf> {
    let relative = Path::new(cited);
    ensure!(
        !cited.is_empty()
            && relative
                .components()
                .all(|part| matches!(part, Component::Normal(_))),
        "{cited} is not a path inside the verdict folder"
    );
    Ok(folder.join(relative))
}

fn cite(folder: &Path, cited: &str) -> Result<()> {
    let path = inside(folder, cited)?;
    ensure!(
        path.exists(),
        "The manifest cites {cited}, which does not exist"
    );
    Ok(())
}

fn normal(cited: &str) -> Result<String> {
    inside(Path::new(""), cited).map(|path| {
        path.components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    })
}

fn listed_checks(folder: &Path, found: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            listed_checks(&entry.path(), found)?;
        } else if kind.is_file() && entry.file_name() == "checks.json" {
            found.push(folder.to_path_buf());
        }
    }
    Ok(())
}

fn field(checks: &Value, name: &str, at: &str) -> Result<String> {
    checks
        .get(name)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .with_context(|| format!("{at}/checks.json has no {name}"))
}

fn caught(checks: &Value, at: &str) -> Result<()> {
    let control = checks
        .get("control")
        .filter(|value| value.is_object())
        .with_context(|| {
            format!(
                "{at}/checks.json is a control run with no control verdict; run it with --control"
            )
        })?;
    ensure!(
        control["caught"] == true,
        "{at} is a control run that was not caught: control {} ended {}",
        control["patch"].as_str().unwrap_or("?"),
        control["verdict"].as_str().unwrap_or("?")
    );
    Ok(())
}

fn run(folder: &Path, input: &RunInput) -> Result<Run> {
    let checks_path = format!("{}/checks.json", input.path);
    cite(folder, &checks_path)?;
    let checks: Value = serde_json::from_slice(&fs::read(inside(folder, &checks_path)?)?)
        .with_context(|| format!("{checks_path} is not JSON"))?;
    let recorded = match checks.get("role") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            serde_json::from_value::<Role>(value.clone())
                .with_context(|| format!("{checks_path} has an unknown role"))?,
        ),
    };
    let (role, role_from) = match (recorded, input.role) {
        (Some(recorded), Some(declared)) => {
            ensure!(
                recorded == declared,
                "{checks_path} records role {recorded:?} but the input declares {declared:?}"
            );
            (recorded, "checks")
        }
        (Some(recorded), None) => (recorded, "checks"),
        (None, Some(declared)) => (declared, "declared"),
        (None, None) => bail!("Run {} has no role", input.path),
    };
    if role == Role::Control {
        caught(&checks, &input.path)?;
    }
    let selection = checks.get("selection").filter(|value| !value.is_null());
    let partial = selection
        .and_then(|value| value.get("partial"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    ensure!(
        partial == input.partial,
        "{checks_path} records a {} run, but the input declares it {}; a partial run must be listed with \"partial\": true and is never a full pass",
        if partial { "partial" } else { "full" },
        if input.partial { "partial" } else { "full" }
    );
    Ok(Run {
        partial,
        selection: partial.then(|| selection.cloned()).flatten(),
        journey: field(&checks, "journey", &input.path)?,
        runtime_result: field(&checks, "runtimeResult", &input.path)?,
        blame: checks["firstFailingCheck"]["blame"]
            .as_str()
            .map(str::to_owned),
        sha256: field(&checks, "sha256", &input.path)?,
        path: normal(&input.path)?,
        role,
        role_from,
        checks: checks_path,
    })
}

fn role_of<'a>(runs: &'a [Run], path: &str, wanted: Role, by: &str) -> Result<&'a Run> {
    let found = runs
        .iter()
        .find(|run| run.path == path)
        .with_context(|| format!("{by} cites run {path}, which the manifest does not list"))?;
    ensure!(
        found.role == wanted,
        "{by} cites run {path} as {wanted:?}, but its role is {:?}",
        found.role
    );
    Ok(found)
}

pub fn build(folder: &Path, input: Input) -> Result<Value> {
    let runs = input
        .runs
        .iter()
        .map(|item| run(folder, item))
        .collect::<Result<Vec<_>>>()?;
    let mut seen = BTreeMap::new();
    for item in &runs {
        let resolved = fs::canonicalize(folder.join(&item.path))?;
        ensure!(
            seen.insert(resolved, ()).is_none(),
            "Run {} is listed twice",
            item.path
        );
    }
    let mut found = Vec::new();
    listed_checks(folder, &mut found)?;
    for run_folder in found {
        let resolved = fs::canonicalize(&run_folder)?;
        ensure!(
            seen.contains_key(&resolved),
            "{} holds a checks.json that the input does not list",
            run_folder
                .strip_prefix(folder)
                .unwrap_or(&run_folder)
                .display()
        );
    }
    for gate in &input.gates {
        cite(folder, &gate.log)?;
    }
    for mutant in &input.mutants {
        ensure!(
            mutant.run.is_some() || mutant.log.is_some(),
            "Mutant {} cites neither a run nor a log",
            mutant.name
        );
        if let Some(path) = &mutant.run {
            let cited = role_of(
                &runs,
                &normal(path)?,
                Role::Mutant,
                &format!("Mutant {}", mutant.name),
            )?;
            let result = cited.runtime_result.as_str();
            ensure!(
                result == "passed" || result == "failed",
                "Mutant {} cites run {path}, which ended {result}, so it is neither caught nor missed",
                mutant.name
            );
            ensure!(
                mutant.caught == (result == "failed"),
                "Mutant {} says caught {}, but its run {path} ended {result}",
                mutant.name,
                mutant.caught
            );
        }
        if let Some(log) = &mutant.log {
            cite(folder, log)?;
        }
    }
    for pair in &input.perf {
        role_of(
            &runs,
            &normal(&pair.trunk)?,
            Role::Trunk,
            &format!("Perf {}", pair.metric),
        )?;
        role_of(
            &runs,
            &normal(&pair.head)?,
            Role::Head,
            &format!("Perf {}", pair.metric),
        )?;
    }
    for media in &input.media {
        cite(folder, media)?;
    }
    Ok(serde_json::to_value(Manifest {
        schema: SCHEMA,
        pr: input.pr,
        head: input.head,
        runs,
        gates: input.gates,
        mutants: input.mutants,
        perf: input.perf,
        media: input.media,
    })?)
}

pub fn write(folder: &Path, input_file: &Path) -> Result<PathBuf> {
    let input: Input = serde_json::from_slice(
        &fs::read(input_file)
            .with_context(|| format!("Manifest input {} is not readable", input_file.display()))?,
    )
    .context("Manifest input is not valid")?;
    let manifest = build(folder, input)?;
    let target = folder.join(FILE);
    system::save(&target, &manifest)?;
    Ok(target)
}

pub fn run_command(args: &[String]) -> Result<i32> {
    ensure!(
        args.len() == 4 && args[0] == "--folder" && args[2] == "--input",
        "manifest --folder VERDICT_FOLDER --input INPUT_JSON"
    );
    let folder = fs::canonicalize(&args[1]).context("Verdict folder")?;
    println!("{}", write(&folder, Path::new(&args[3]))?.display());
    Ok(0)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    Merge,
    Full,
}

impl Scope {
    fn context(self) -> &'static str {
        match self {
            Scope::Merge => "journeys/merge",
            Scope::Full => "journeys/full",
        }
    }

    fn statuses(self) -> &'static [Scope] {
        match self {
            Scope::Merge => &[Scope::Merge],
            Scope::Full => &[Scope::Merge, Scope::Full],
        }
    }

    fn publish(self, mut post: impl FnMut(Scope) -> Result<()>) -> Result<()> {
        self.statuses().iter().try_for_each(|status| post(*status))
    }
}

#[derive(Debug)]
pub struct Passed {
    journey: String,
    build: String,
    left_out: BTreeSet<String>,
}

pub fn missing<'a>(required: &[&'a str], passed: &[Passed]) -> Vec<&'a str> {
    required
        .iter()
        .copied()
        .filter(|journey| {
            let mut builds: BTreeMap<&str, Option<BTreeSet<&str>>> = BTreeMap::new();
            for run in passed.iter().filter(|run| run.journey == *journey) {
                let unrun = builds.entry(&run.build).or_default();
                let left: BTreeSet<&str> = run.left_out.iter().map(String::as_str).collect();
                *unrun = Some(match unrun.take() {
                    None => left,
                    Some(before) => before.intersection(&left).copied().collect(),
                });
            }
            !builds.values().flatten().any(BTreeSet::is_empty)
        })
        .collect()
}

fn built_from(stamp: Option<&str>) -> String {
    match stamp {
        None => "an app that records no source commit".to_owned(),
        Some("unknown") => "an app built without git".to_owned(),
        Some(stamp) => match stamp.strip_suffix("-dirty") {
            Some(commit) => format!("an app built from uncommitted changes on {commit}"),
            None => format!("an app built from {stamp}"),
        },
    }
}

fn passed_head_runs(
    folder: &Path,
    verdict: &Value,
    source: &str,
    head: &str,
) -> Result<Vec<Passed>> {
    let mut passed = Vec::new();
    for run in verdict["runs"]
        .as_array()
        .context("verdict.json has no runs")?
    {
        if run["role"] != "head" || run["runtimeResult"] != "passed" {
            continue;
        }
        let cited = run["checks"].as_str().context("A run has no checks path")?;
        let checks: Value = serde_json::from_slice(&fs::read(inside(folder, cited)?)?)
            .with_context(|| format!("{cited} is not JSON"))?;
        ensure!(
            checks["verificationSource"] == source,
            "{cited} was recorded by a verifier built from other source; rerun it with the verifier built at this commit"
        );
        let stamp = checks["sourceCommit"].as_str();
        ensure!(
            stamp == Some(head),
            "{cited} tested {}, not {head}; rebuild the app at this commit and rerun the journey",
            built_from(stamp)
        );
        let left_out = checks["selection"]["leftOut"]
            .as_array()
            .map(|cases| {
                cases
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        passed.push(Passed {
            journey: field(&checks, "journey", cited)?,
            build: field(&checks, "sha256", cited)?,
            left_out,
        });
    }
    Ok(passed)
}

fn covered(verdict: &Value, needed: &[&str], passed: &[Passed]) -> Result<()> {
    let absent = missing(needed, passed);
    ensure!(
        absent.is_empty(),
        "No passing head run on one build covers every case of: {}{}",
        absent.join(", "),
        stalled(verdict, &absent)
    );
    Ok(())
}

fn stalled(verdict: &Value, absent: &[&str]) -> String {
    let stalled: BTreeSet<&str> = verdict["runs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|run| {
            run["role"] == "head"
                && run["runtimeResult"] == "inconclusive"
                && run["blame"] == "host"
        })
        .filter_map(|run| run["journey"].as_str())
        .filter(|journey| absent.contains(journey))
        .collect();
    if stalled.is_empty() {
        return String::new();
    }
    format!(
        ". The machine stalled during a timed check of {}, so that run is inconclusive and counts as no pass; rerun it on a quiet machine, because only a result from a quiet machine decides it",
        stalled.into_iter().collect::<Vec<_>>().join(", ")
    )
}

pub fn repository() -> Result<PathBuf> {
    Ok(PathBuf::from(
        git(Path::new("."), &["rev-parse", "--show-toplevel"])?.trim(),
    ))
}

fn post(root: &Path, commit: &str, scope: Scope, description: &str) -> Result<()> {
    let output = Command::new("gh")
        .current_dir(root)
        .args(["api", "-X", "POST"])
        .arg(format!("repos/{{owner}}/{{repo}}/statuses/{commit}"))
        .args(["-f", "state=success", "-f"])
        .arg(format!("context={}", scope.context()))
        .arg("-f")
        .arg(format!("description={description}"))
        .output()
        .context("gh")?;
    ensure!(
        output.status.success(),
        "gh could not post {}: {}",
        scope.context(),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    println!("Posted {} on {commit}: {description}", scope.context());
    Ok(())
}

fn required(root: &Path, scope: Scope, range: &str) -> Result<Vec<&'static str>> {
    Ok(match scope {
        Scope::Full => Journey::names(),
        Scope::Merge => features::after_merge(root, &features::load(root)?, range)?
            .before_merge()
            .to_vec(),
    })
}

pub fn status_command(args: &[String], root: &Path, source: &str) -> Result<i32> {
    let usage =
        "status --folder VERDICT_FOLDER [--full] | status --no-app-change BASE..HEAD --commit SHA";
    if let [flag, range, commit_flag, commit] = args
        && flag == "--no-app-change"
        && commit_flag == "--commit"
    {
        let needed = required(root, Scope::Merge, range)?;
        if needed.is_empty() {
            post(root, commit, Scope::Merge, "No app source changed")?;
        } else {
            println!("Journeys needed before merge: {}", needed.join(", "));
        }
        return Ok(0);
    }
    let scope = match args {
        [flag, _] if flag == "--folder" => Scope::Merge,
        [flag, _, full] if flag == "--folder" && full == "--full" => Scope::Full,
        _ => bail!(usage),
    };
    ensure!(
        git(root, &["status", "--porcelain", "--untracked-files=no"])?.is_empty(),
        "Commit every change first, because the status names the commit"
    );
    let head = git(root, &["rev-parse", "HEAD"])?.trim().to_owned();
    let folder = fs::canonicalize(&args[1]).context("Verdict folder")?;
    let verdict: Value = serde_json::from_slice(
        &fs::read(folder.join(FILE))
            .context("The folder has no verdict.json; run manifest first")?,
    )?;
    ensure!(
        verdict["head"] == head.as_str(),
        "verdict.json names head {}, but this checkout is at {head}",
        verdict["head"]
    );
    let base = git(root, &["merge-base", "origin/main", "HEAD"])?;
    let needed = required(root, scope, &format!("{}..HEAD", base.trim()))?;
    let passed = passed_head_runs(&folder, &verdict, source, &head)?;
    covered(&verdict, &needed, &passed)?;
    let description = format!("{} journeys passed", needed.len());
    scope.publish(|status| post(root, &head, status, &description))?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passed(journey: &str, build: &str, left_out: &[&str]) -> Passed {
        Passed {
            journey: journey.to_owned(),
            build: build.to_owned(),
            left_out: left_out.iter().map(|case| (*case).to_owned()).collect(),
        }
    }

    fn published(scope: Scope, refused: Option<Scope>) -> Vec<&'static str> {
        let mut posted = Vec::new();
        let result = scope.publish(|status| {
            ensure!(Some(status) != refused, "refused");
            posted.push(status.context());
            Ok(())
        });
        assert_eq!(result.is_err(), refused.is_some());
        posted
    }

    #[test]
    fn a_full_verdict_posts_the_merge_status_before_the_full_one() {
        assert_eq!(
            published(Scope::Full, None),
            ["journeys/merge", "journeys/full"]
        );
        assert_eq!(published(Scope::Merge, None), ["journeys/merge"]);
    }

    #[test]
    fn a_failed_post_never_leaves_the_full_status_alone() {
        assert!(published(Scope::Full, Some(Scope::Merge)).is_empty());
        assert_eq!(
            published(Scope::Full, Some(Scope::Full)),
            ["journeys/merge"]
        );
    }

    #[test]
    fn a_full_passing_run_covers_its_journey() {
        let runs = [passed("portals", "b1", &[])];
        assert!(missing(&["portals"], &runs).is_empty());
        assert_eq!(missing(&["portals", "workspace"], &runs), ["workspace"]);
    }

    #[test]
    fn partial_runs_on_one_build_cover_a_journey_only_together() {
        let one = passed("voyager-on-claude", "b1", &["installed-default"]);
        let other = passed("voyager-on-claude", "b1", &["bare"]);
        assert_eq!(
            missing(&["voyager-on-claude"], &[one]),
            ["voyager-on-claude"]
        );
        let one = passed("voyager-on-claude", "b1", &["installed-default"]);
        assert!(missing(&["voyager-on-claude"], &[one, other]).is_empty());
    }

    #[test]
    fn partial_runs_on_different_builds_do_not_combine() {
        let runs = [
            passed("voyager-on-claude", "b1", &["installed-default"]),
            passed("voyager-on-claude", "b2", &["bare"]),
        ];
        assert_eq!(
            missing(&["voyager-on-claude"], &runs),
            ["voyager-on-claude"]
        );
    }
    use crate::journey::controls::Verdict;
    use crate::scratch::Scratch;
    use serde_json::json;

    const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";
    const OTHER: &str = "89abcdef0123456789abcdef0123456789abcdef";

    fn status_runs(stamp: Value, recorded_by: &str) -> Result<Vec<Passed>> {
        let scratch = Scratch::new("status").unwrap();
        let run = scratch.path().join("head-1");
        fs::create_dir_all(&run).unwrap();
        let checks = json!({"journey":"portals","sha256":"b1","verificationSource":recorded_by,"sourceCommit":stamp});
        fs::write(run.join("checks.json"), checks.to_string()).unwrap();
        let verdict = json!({"runs":[{"role":"head","runtimeResult":"passed","checks":"head-1/checks.json"}]});
        passed_head_runs(scratch.path(), &verdict, "verifier", HEAD)
    }

    fn refused(stamp: Value, recorded_by: &str, says: &str) {
        let error = format!("{:#}", status_runs(stamp, recorded_by).unwrap_err());
        assert!(error.contains(says), "{error}");
    }

    #[test]
    fn a_run_the_machine_stalled_counts_as_no_pass_and_asks_for_a_quiet_rerun() {
        let scratch = Scratch::new("stalled").unwrap();
        let run = scratch.path().join("head-1");
        fs::create_dir_all(&run).unwrap();
        let checks = json!({"journey":"terminal-input","runtimeResult":"inconclusive","sha256":"b1","role":"head","firstFailingCheck":{"check":"typed-keys-echo-within-60-ms-and-never-past-100-ms","blame":"host"}});
        fs::write(run.join("checks.json"), checks.to_string()).unwrap();
        let input = Input {
            pr: 1,
            head: HEAD.into(),
            runs: vec![RunInput {
                path: "head-1".into(),
                role: None,
                partial: false,
            }],
            gates: Vec::new(),
            mutants: Vec::new(),
            perf: Vec::new(),
            media: Vec::new(),
        };
        let verdict = build(scratch.path(), input).unwrap();
        assert_eq!(verdict["runs"][0]["blame"], "host");
        let passed = passed_head_runs(scratch.path(), &verdict, "verifier", HEAD).unwrap();
        let refusal = covered(&verdict, &["terminal-input"], &passed).unwrap_err();
        let refusal = refusal.to_string();
        assert!(refusal.contains("terminal-input"), "{refusal}");
        assert!(refusal.contains("rerun it on a quiet machine"), "{refusal}");
        let failed = json!({"runs":[{"role":"head","journey":"terminal-input","runtimeResult":"failed","blame":"product"}]});
        let refusal = covered(&failed, &["terminal-input"], &[])
            .unwrap_err()
            .to_string();
        assert!(!refusal.contains("quiet machine"), "{refusal}");
    }

    #[test]
    fn a_run_of_an_app_built_at_the_head_commit_counts() {
        let passed = status_runs(json!(HEAD), "verifier").unwrap();
        assert!(missing(&["portals"], &passed).is_empty());
    }

    #[test]
    fn a_run_of_an_app_built_from_another_commit_is_refused() {
        refused(
            json!(OTHER),
            "verifier",
            &format!("an app built from {OTHER}, not {HEAD}"),
        );
    }

    #[test]
    fn a_run_of_an_app_built_from_uncommitted_changes_is_refused() {
        refused(
            json!(format!("{HEAD}-dirty")),
            "verifier",
            &format!("an app built from uncommitted changes on {HEAD}"),
        );
    }

    #[test]
    fn a_run_of_an_app_without_a_known_commit_is_refused() {
        refused(json!("unknown"), "verifier", "an app built without git");
        refused(
            Value::Null,
            "verifier",
            "an app that records no source commit",
        );
    }

    #[test]
    fn a_run_recorded_by_another_verifier_is_refused() {
        refused(
            json!(HEAD),
            "older verifier",
            "recorded by a verifier built from other source",
        );
    }

    fn checks(folder: &Path, path: &str, role: Option<&str>) {
        let run = folder.join(path);
        fs::create_dir_all(&run).unwrap();
        let mut value =
            json!({"journey":"quit-and-restore","runtimeResult":"passed","sha256":"ab"});
        if let Some(role) = role {
            value["role"] = json!(role);
        }
        fs::write(run.join("checks.json"), value.to_string()).unwrap();
    }

    fn input(value: Value) -> Input {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_run_with_no_role_anywhere_is_refused() {
        let scratch = Scratch::new("manifest").unwrap();
        checks(scratch.path(), "head-1", None);
        let error = build(
            scratch.path(),
            input(json!({"pr":1,"head":"h","runs":[{"path":"head-1"}]})),
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("has no role"));
    }

    fn partial_checks(folder: &Path, path: &str) {
        let run = folder.join(path);
        fs::create_dir_all(&run).unwrap();
        let value = json!({"journey":"docking-and-keyboard-focus","runtimeResult":"passed","sha256":"ab","role":"head","selection":{"partial":true,"picked":["a-second-dock-on-the-same-vessel-takes-the-keyboard-back"],"included":["a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard"],"leftOut":["a-rename-from-voyager-leaves-the-keyboard-on-the-clicked-vessel"]}});
        fs::write(run.join("checks.json"), value.to_string()).unwrap();
    }

    #[test]
    fn a_partial_run_is_refused_unless_the_input_declares_it_partial() {
        let scratch = Scratch::new("manifest").unwrap();
        partial_checks(scratch.path(), "head-1");
        let error = build(
            scratch.path(),
            input(json!({"pr":1,"head":"h","runs":[{"path":"head-1"}]})),
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("partial run must be listed"));
        let manifest = build(
            scratch.path(),
            input(json!({"pr":1,"head":"h","runs":[{"path":"head-1","partial":true}]})),
        )
        .unwrap();
        assert_eq!(manifest["runs"][0]["partial"], true);
        assert_eq!(
            manifest["runs"][0]["selection"]["leftOut"],
            json!(["a-rename-from-voyager-leaves-the-keyboard-on-the-clicked-vessel"])
        );
    }

    #[test]
    fn a_full_run_declared_partial_is_refused() {
        let scratch = Scratch::new("manifest").unwrap();
        checks(scratch.path(), "head-1", Some("head"));
        let error = build(
            scratch.path(),
            input(json!({"pr":1,"head":"h","runs":[{"path":"head-1","partial":true}]})),
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("records a full run"));
    }

    #[test]
    fn a_run_with_a_role_is_listed_with_where_the_role_came_from() {
        let scratch = Scratch::new("manifest").unwrap();
        checks(scratch.path(), "head-1", Some("head"));
        checks(scratch.path(), "old", None);
        let manifest = build(
            scratch.path(),
            input(
                json!({"pr":1,"head":"h","runs":[{"path":"head-1"},{"path":"old","role":"trunk"}]}),
            ),
        )
        .unwrap();
        assert_eq!(manifest["runs"][0]["role"], "head");
        assert_eq!(manifest["runs"][0]["roleFrom"], "checks");
        assert_eq!(manifest["runs"][1]["role"], "trunk");
        assert_eq!(manifest["runs"][1]["roleFrom"], "declared");
    }

    #[test]
    fn a_declared_role_that_contradicts_checks_is_refused() {
        let scratch = Scratch::new("manifest").unwrap();
        checks(scratch.path(), "head-1", Some("head"));
        let error = build(
            scratch.path(),
            input(json!({"pr":1,"head":"h","runs":[{"path":"head-1","role":"control"}]})),
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("records role"));
    }

    #[test]
    fn a_cited_file_that_does_not_exist_is_refused() {
        let scratch = Scratch::new("manifest").unwrap();
        checks(scratch.path(), "head-1", Some("head"));
        for extra in [
            json!({"media":["missing.png"]}),
            json!({"gates":[{"name":"fmt","result":"passed","log":"missing.log"}]}),
            json!({"mutants":[{"name":"m","log":"missing.log","caught":true}]}),
        ] {
            let mut value = json!({"pr":1,"head":"h","runs":[{"path":"head-1"}]});
            value
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            let error = build(scratch.path(), input(value)).unwrap_err();
            assert!(format!("{error:#}").contains("does not exist"), "{error:#}");
        }
        let error = build(
            scratch.path(),
            input(json!({"pr":1,"head":"h","runs":[{"path":"gone","role":"head"}]})),
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("does not exist"));
    }

    #[test]
    fn a_path_outside_the_folder_is_refused() {
        let scratch = Scratch::new("manifest").unwrap();
        checks(scratch.path(), "head-1", Some("head"));
        for media in ["../x.png", "/etc/passwd", ""] {
            let error = build(
                scratch.path(),
                input(json!({"pr":1,"head":"h","runs":[{"path":"head-1"}],"media":[media]})),
            )
            .unwrap_err();
            assert!(
                format!("{error:#}").contains("not a path inside"),
                "{media}"
            );
        }
    }

    #[test]
    fn mutants_and_perf_pairs_must_cite_runs_of_the_right_role() {
        let scratch = Scratch::new("manifest").unwrap();
        checks(scratch.path(), "head-1", Some("head"));
        checks(scratch.path(), "trunk-1", Some("trunk"));
        result(scratch.path(), "mut-1", "mutant", "failed");
        let runs = json!([{"path":"head-1"},{"path":"trunk-1"},{"path":"mut-1"}]);
        let good = build(
            scratch.path(),
            input(json!({"pr":1,"head":"h","runs":runs,
                "mutants":[{"name":"m","run":"mut-1","caught":true}],
                "perf":[{"metric":"seconds","trunk":"trunk-1","head":"head-1"}]})),
        )
        .unwrap();
        assert_eq!(good["mutants"][0]["run"], "mut-1");
        for bad in [
            json!({"mutants":[{"name":"m","run":"head-1","caught":true}]}),
            json!({"perf":[{"metric":"s","trunk":"head-1","head":"head-1"}]}),
            json!({"mutants":[{"name":"m","run":"nowhere","caught":true}]}),
        ] {
            let mut value = json!({"pr":1,"head":"h","runs":runs});
            value
                .as_object_mut()
                .unwrap()
                .extend(bad.as_object().unwrap().clone());
            assert!(build(scratch.path(), input(value)).is_err());
        }
    }

    #[test]
    fn the_writer_saves_verdict_json_beside_the_runs() {
        let scratch = Scratch::new("manifest").unwrap();
        checks(scratch.path(), "head-1", Some("head"));
        let file = scratch.path().join("input.json");
        fs::write(
            &file,
            json!({"pr":1,"head":"h","runs":[{"path":"head-1"}]}).to_string(),
        )
        .unwrap();
        let written = write(scratch.path(), &file).unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(written).unwrap()).unwrap();
        assert_eq!(saved["schema"], 1);
        assert_eq!(saved["runs"][0]["role"], "head");
    }

    fn result(folder: &Path, path: &str, role: &str, result: &str) {
        checks(folder, path, Some(role));
        let file = folder.join(path).join("checks.json");
        let mut value: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        value["runtimeResult"] = json!(result);
        fs::write(file, value.to_string()).unwrap();
    }

    #[test]
    fn a_mutant_is_caught_only_when_its_run_failed() {
        let scratch = Scratch::new("manifest").unwrap();
        result(scratch.path(), "mut-pass", "mutant", "passed");
        result(scratch.path(), "mut-fail", "mutant", "failed");
        result(scratch.path(), "mut-open", "mutant", "inconclusive");
        let with = |run: &str, caught: bool| {
            build(
                scratch.path(),
                input(json!({"pr":1,"head":"h",
                    "runs":[{"path":"mut-pass"},{"path":"mut-fail"},{"path":"mut-open"}],
                    "mutants":[{"name":"m","run":run,"caught":caught}]})),
            )
        };
        assert!(with("mut-fail", true).is_ok());
        assert!(with("mut-pass", false).is_ok());
        assert!(with("mut-pass", true).is_err());
        assert!(with("mut-fail", false).is_err());
        assert!(with("mut-open", true).is_err());
        assert!(with("mut-open", false).is_err());
    }

    #[test]
    fn one_folder_listed_two_ways_is_one_run() {
        let scratch = Scratch::new("manifest").unwrap();
        result(scratch.path(), "head-pass", "head", "passed");
        let error = build(
            scratch.path(),
            input(json!({"pr":1,"head":"h","runs":[{"path":"head-pass"},{"path":"head-pass/"}]})),
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("twice"), "{error:#}");
    }

    #[test]
    fn a_run_in_the_folder_that_the_input_omits_is_refused() {
        let scratch = Scratch::new("manifest").unwrap();
        result(scratch.path(), "head-pass", "head", "passed");
        result(scratch.path(), "deep/head-fail", "head", "failed");
        let error = build(
            scratch.path(),
            input(json!({"pr":1,"head":"h","runs":[{"path":"head-pass"}]})),
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("deep/head-fail"), "{error:#}");
        assert!(
            build(
                scratch.path(),
                input(json!({"pr":1,"head":"h","runs":[{"path":"head-pass"},{"path":"deep/head-fail"}]})),
            )
            .is_ok()
        );
    }

    fn control_run(folder: &Path, path: &str, control: Option<Value>) {
        result(folder, path, "control", "failed");
        let file = folder.join(path).join("checks.json");
        let mut value: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        if let Some(control) = control {
            value["control"] = control;
        }
        fs::write(file, value.to_string()).unwrap();
    }

    fn listed_control(control: Option<Value>) -> Result<Value> {
        let scratch = Scratch::new("manifest").unwrap();
        control_run(scratch.path(), "control-1", control);
        build(
            scratch.path(),
            input(json!({"pr":1,"head":"h","runs":[{"path":"control-1"}]})),
        )
    }

    #[test]
    fn a_control_run_is_listed_only_when_it_was_caught() {
        for verdict in Verdict::ALL {
            let name = serde_json::to_value(verdict).unwrap();
            let control = json!({"patch":"tests/native/controls/p.patch","caught":verdict == Verdict::Caught,"verdict":name});
            let listed = listed_control(Some(control));
            if verdict == Verdict::Caught {
                assert_eq!(listed.unwrap()["runs"][0]["role"], "control");
                continue;
            }
            let error = format!("{:#}", listed.unwrap_err());
            assert!(
                error.contains("not caught")
                    && error.contains("p.patch")
                    && error.contains(name.as_str().unwrap()),
                "{verdict:?}: {error}"
            );
        }
    }

    #[test]
    fn a_control_run_with_no_verdict_is_refused() {
        let error = format!("{:#}", listed_control(None).unwrap_err());
        assert!(error.contains("no control verdict"), "{error}");
    }

    #[test]
    fn roles_parse_and_unknown_ones_are_refused() {
        assert_eq!(Role::parse("mutant").unwrap(), Role::Mutant);
        assert!(Role::parse("candidate").is_err());
    }
}

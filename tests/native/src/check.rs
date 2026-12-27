use crate::features::git;
use crate::manifest;
use anyhow::{Context, Result, bail, ensure};
use std::io::{self, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use voyager_principles::Principle;
use voyager_sdk::PINS;

pub const AMBIENT: [&str; 7] = [
    "HC_SOCKET",
    "HC_SESSION",
    "HC_TERMINAL_ID",
    "HC_SCOPE",
    "HC_TERMINAL_SOCKET",
    "DISPLAY",
    "WAYLAND_DISPLAY",
];

const DEFAULT_BASE: &str = "HEAD^1";

macro_rules! jobs {
    ($($variant:ident => $name:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum Job {
            $($variant),+
        }

        impl Job {
            pub const ALL: &'static [Job] = &[$(Job::$variant),+];

            pub const fn name(self) -> &'static str {
                match self {
                    $(Job::$variant => $name),+
                }
            }

            pub fn names() -> String {
                Self::ALL
                    .iter()
                    .map(|job| job.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        }
    };
}

jobs! {
    Node => "node",
    Rust => "rust",
    Verifier => "verifier",
    Model => "model",
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Part {
    Whole,
    Lines(&'static str),
    Dependency(&'static str),
}

struct Watch {
    path: String,
    part: Part,
}

impl Watch {
    fn file(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            part: Part::Whole,
        }
    }

    fn part(path: &str, part: Part) -> Self {
        Self {
            path: path.to_owned(),
            part,
        }
    }

    fn changed(&self, base: &str, root: &Path) -> Result<bool> {
        let pickaxe = match self.part {
            Part::Whole => None,
            Part::Lines(lines) => Some(format!("-G{lines}")),
            Part::Dependency(name) => {
                let before = git(root, &["show", &format!("{base}:{}", self.path)])?;
                let after = std::fs::read_to_string(root.join(&self.path))
                    .with_context(|| format!("could not read {}", self.path))?;
                return Ok(dependency(&before, name)? != dependency(&after, name)?);
            }
        };
        let mut args = vec!["diff", "--name-only"];
        args.extend(pickaxe.as_deref());
        args.extend([base, "--", self.path.as_str()]);
        Ok(!git(root, &args)?.trim().is_empty())
    }
}

fn dependency(manifest: &str, name: &str) -> Result<Option<toml::Value>> {
    let manifest: toml::Table = manifest.parse()?;
    Ok(manifest
        .get("dependencies")
        .and_then(|dependencies| dependencies.get(name))
        .cloned())
}

#[derive(Clone, Copy)]
enum Needed {
    Always,
    WhenChanged(fn(&Path) -> Result<Vec<Watch>>),
}

pub struct Check {
    pub id: &'static str,
    job: Job,
    run: &'static [&'static str],
    base: bool,
    needed: Needed,
    pub serves: &'static [Principle],
}

const MODEL_RECORD: &str = "tests/formal/core-viewers/covered.sha256";

fn core_viewers_watched(root: &Path) -> Result<Vec<Watch>> {
    let record = std::fs::read_to_string(root.join(MODEL_RECORD))
        .with_context(|| format!("could not read {MODEL_RECORD}"))?;
    let mut watched = vec![
        Watch::file("tests/formal/core-viewers"),
        Watch::file(".agents/skills/core-viewers"),
    ];
    for line in record.lines() {
        let (_, path) = line.split_once("  ").with_context(|| {
            format!("{MODEL_RECORD} has a line that is not a digest and a path: {line}")
        })?;
        watched.push(Watch::file(path));
    }
    Ok(watched)
}

fn sdk_inputs_watched(_: &Path) -> Result<Vec<Watch>> {
    let patches = PINS.patches.iter().chain(PINS.linux.patches);
    let mut watched: Vec<Watch> = patches.map(|patch| Watch::file(*patch)).collect();
    watched.extend([
        Watch::file("desktop/sdk"),
        Watch::file("desktop/prepare-sdk"),
        Watch::part("desktop/Cargo.toml", Part::Dependency("gpui-shell")),
        Watch::part(
            ".github/workflows/checks.yml",
            Part::Lines(r"^\s*(RUST_TOOLCHAIN|ZIG_VERSION):"),
        ),
        Watch::file(".github/native-apt-packages.txt"),
        Watch::file("tests/native/src/check.rs"),
    ]);
    Ok(watched)
}

pub const CHECKS: &[Check] = &[
    Check {
        id: "hook-tests",
        job: Job::Node,
        run: &[
            "python3",
            "-m",
            "unittest",
            "discover",
            "-s",
            ".claude/hooks",
            "-p",
            "test_*.py",
        ],
        base: false,
        needed: Needed::Always,
        serves: &[Principle::ChecksTellTheTruth],
    },
    Check {
        id: "format",
        job: Job::Node,
        run: &["npm", "run", "format:check"],
        base: false,
        needed: Needed::Always,
        serves: &[],
    },
    Check {
        id: "node-tests",
        job: Job::Node,
        run: &["npm", "test"],
        base: false,
        needed: Needed::Always,
        serves: &[Principle::ChecksTellTheTruth],
    },
    Check {
        id: "contract",
        job: Job::Node,
        run: &["npm", "run", "contract:check"],
        base: false,
        needed: Needed::Always,
        serves: &[Principle::OneSourceForEachFact],
    },
    Check {
        id: "architecture",
        job: Job::Node,
        run: &["npm", "run", "architecture:check"],
        base: false,
        needed: Needed::Always,
        serves: &[Principle::OneSourceForEachFact],
    },
    Check {
        id: "feature-map",
        job: Job::Verifier,
        run: &[
            "cargo",
            "run",
            "--locked",
            "--manifest-path",
            "tests/native/Cargo.toml",
            "--",
            "features",
            "--check",
        ],
        base: false,
        needed: Needed::Always,
        serves: &[Principle::OneSourceForEachFact],
    },
    Check {
        id: "notices",
        job: Job::Node,
        run: &["npm", "run", "notices:check", "--"],
        base: true,
        needed: Needed::Always,
        serves: &[Principle::OneSourceForEachFact],
    },
    Check {
        id: "core-schema",
        job: Job::Node,
        run: &["npm", "run", "core-schema:check"],
        base: false,
        needed: Needed::Always,
        serves: &[Principle::OneSourceForEachFact],
    },
    Check {
        id: "comments",
        job: Job::Node,
        run: &["npm", "run", "comments:check", "--"],
        base: true,
        needed: Needed::Always,
        serves: &[Principle::OneSourceForEachFact],
    },
    Check {
        id: "prose",
        job: Job::Node,
        run: &["npm", "run", "prose:check", "--"],
        base: true,
        needed: Needed::Always,
        serves: &[Principle::OneSourceForEachFact],
    },
    Check {
        id: "rust-format",
        job: Job::Rust,
        run: &["cargo", "fmt", "--all", "--check"],
        base: false,
        needed: Needed::Always,
        serves: &[],
    },
    Check {
        id: "rust-tests",
        job: Job::Rust,
        run: &["cargo", "test", "--workspace", "--locked"],
        base: false,
        needed: Needed::Always,
        serves: &[],
    },
    Check {
        id: "sdk-patch-tests",
        job: Job::Rust,
        run: &["sh", "desktop/prepare-sdk", "--test"],
        base: false,
        needed: Needed::WhenChanged(sdk_inputs_watched),
        serves: &[Principle::ChecksTellTheTruth],
    },
    Check {
        id: "sdk-preparer-tests",
        job: Job::Rust,
        run: &[
            "cargo",
            "test",
            "--locked",
            "--manifest-path",
            "desktop/sdk/Cargo.toml",
            "--target-dir",
            "target/prepare-sdk",
        ],
        base: false,
        needed: Needed::Always,
        serves: &[Principle::ChecksTellTheTruth],
    },
    Check {
        id: "sdk-preparer-lints",
        job: Job::Rust,
        run: &[
            "cargo",
            "clippy",
            "--all-targets",
            "--locked",
            "--manifest-path",
            "desktop/sdk/Cargo.toml",
            "--target-dir",
            "target/prepare-sdk",
            "--",
            "-D",
            "warnings",
        ],
        base: false,
        needed: Needed::Always,
        serves: &[],
    },
    Check {
        id: "rust-lints",
        job: Job::Rust,
        run: &[
            "cargo",
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
        base: false,
        needed: Needed::Always,
        serves: &[],
    },
    Check {
        id: "verifier-format",
        job: Job::Verifier,
        run: &[
            "cargo",
            "fmt",
            "--check",
            "--manifest-path",
            "tests/native/Cargo.toml",
        ],
        base: false,
        needed: Needed::Always,
        serves: &[],
    },
    Check {
        id: "verifier-lints",
        job: Job::Verifier,
        run: &[
            "cargo",
            "clippy",
            "--all-targets",
            "--locked",
            "--manifest-path",
            "tests/native/Cargo.toml",
            "--",
            "-D",
            "warnings",
        ],
        base: false,
        needed: Needed::Always,
        serves: &[],
    },
    Check {
        id: "journey-deadlines",
        job: Job::Verifier,
        run: &[
            "cargo",
            "run",
            "--locked",
            "--manifest-path",
            "tests/native/Cargo.toml",
            "--",
            "lint",
        ],
        base: false,
        needed: Needed::Always,
        serves: &[Principle::ChecksTellTheTruth],
    },
    Check {
        id: "verifier-tests",
        job: Job::Verifier,
        run: &[
            "cargo",
            "test",
            "--locked",
            "--manifest-path",
            "tests/native/Cargo.toml",
        ],
        base: false,
        needed: Needed::Always,
        serves: &[Principle::ChecksTellTheTruth],
    },
    Check {
        id: "core-viewers-fingerprint",
        job: Job::Model,
        run: &["sh", "tests/formal/core-viewers/covered.sh"],
        base: false,
        needed: Needed::Always,
        serves: &[Principle::ProgramsOutliveViews],
    },
    Check {
        id: "core-viewers-model",
        job: Job::Model,
        run: &["sh", "tests/formal/core-viewers/check.sh"],
        base: false,
        needed: Needed::WhenChanged(core_viewers_watched),
        serves: &[Principle::ProgramsOutliveViews],
    },
];

#[derive(Debug, Eq, PartialEq)]
struct Options {
    base: String,
    everything: bool,
    only: Option<Vec<String>>,
    job: Option<Job>,
}

fn parse(args: &[String], table: &[Check]) -> Result<Options> {
    let mut base = None;
    let mut only = None;
    let mut job = None;
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "--base" => base = Some(rest.next().context("--base needs a revision")?.clone()),
            "--only" => {
                only = Some(
                    rest.next()
                        .context("--only needs a check id or a comma-separated list")?
                        .split(',')
                        .map(str::to_owned)
                        .collect::<Vec<_>>(),
                );
            }
            "--job" => {
                let name = rest.next().context("--job needs a job name")?;
                job = Some(
                    Job::ALL
                        .iter()
                        .copied()
                        .find(|job| job.name() == name)
                        .with_context(|| {
                            format!("unknown job {name}; the jobs are {}", Job::names())
                        })?,
                );
            }
            other => bail!("check takes --base REV, --only ID[,ID] and --job NAME, not {other}"),
        }
    }
    if let Some(ids) = &only {
        for id in ids {
            ensure!(
                table.iter().any(|check| check.id == id),
                "unknown check {id}; the checks are {}",
                table
                    .iter()
                    .map(|check| check.id)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
    let base = base.unwrap_or_else(|| DEFAULT_BASE.to_owned());
    let everything = base.bytes().all(|byte| byte == b'0');
    Ok(Options {
        base: if everything {
            DEFAULT_BASE.to_owned()
        } else {
            base
        },
        everything,
        only,
        job,
    })
}

fn command(check: &Check, base: &str, root: &Path) -> Command {
    let (program, arguments) = check
        .run
        .split_first()
        .expect("every check names a program");
    let mut command = Command::new(program);
    command
        .args(arguments)
        .current_dir(root)
        .stdin(Stdio::null());
    if check.base {
        command.args(["--base", base]);
    }
    for name in AMBIENT {
        command.env_remove(name);
    }
    command
}

#[derive(Debug, Eq, PartialEq)]
enum Outcome {
    Passed,
    NotNeeded,
    Exited(i32),
    Signaled(i32),
    NotStarted(String),
}

fn needed(check: &Check, options: &Options, root: &Path) -> Result<bool> {
    let Needed::WhenChanged(watched) = check.needed else {
        return Ok(true);
    };
    if options.everything || options.only.is_some() {
        return Ok(true);
    }
    for watch in watched(root)? {
        if watch.changed(&options.base, root)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn run_one(check: &Check, options: &Options, root: &Path) -> (Outcome, Duration) {
    let started = Instant::now();
    let outcome = match needed(check, options, root) {
        Err(error) => Outcome::NotStarted(format!(
            "could not tell whether the diff against {} needs it: {error:#}",
            options.base
        )),
        Ok(false) => Outcome::NotNeeded,
        Ok(true) => match command(check, &options.base, root).status() {
            Ok(status) if status.success() => Outcome::Passed,
            Ok(status) => match (status.code(), status.signal()) {
                (Some(code), _) => Outcome::Exited(code),
                (None, signal) => Outcome::Signaled(signal.unwrap_or_default()),
            },
            Err(error) => Outcome::NotStarted(format!("could not start {}: {error}", check.run[0])),
        },
    };
    (outcome, started.elapsed())
}

fn line(id: &str, outcome: &Outcome, took: Duration) -> String {
    let seconds = took.as_secs_f64();
    match outcome {
        Outcome::NotNeeded => format!("SKIP {id} (not needed for this diff)"),
        Outcome::Passed => format!("PASS {id} ({seconds:.1} s)"),
        Outcome::Exited(code) => format!("FAIL {id} (exit {code}, {seconds:.1} s)"),
        Outcome::Signaled(signal) => format!("FAIL {id} (signal {signal}, {seconds:.1} s)"),
        Outcome::NotStarted(reason) => format!("FAIL {id} ({reason}, {seconds:.1} s)"),
    }
}

fn execute(
    table: &[Check],
    options: &Options,
    root: &Path,
    out: &mut impl Write,
) -> io::Result<Vec<&'static str>> {
    let selected: Vec<&Check> = table
        .iter()
        .filter(|check| {
            options.job.is_none_or(|job| job == check.job)
                && options
                    .only
                    .as_ref()
                    .is_none_or(|ids| ids.iter().any(|id| id == check.id))
        })
        .collect();
    let began = Instant::now();
    let mut failed = Vec::new();
    let mut not_needed = 0;
    for check in &selected {
        let (outcome, took) = run_one(check, options, root);
        writeln!(out, "{}", line(check.id, &outcome, took))?;
        match outcome {
            Outcome::Passed => {}
            Outcome::NotNeeded => not_needed += 1,
            _ => failed.push(check.id),
        }
    }
    let total = began.elapsed().as_secs_f64();
    let ran = selected.len() - not_needed;
    if failed.is_empty() {
        let skipped = if not_needed == 0 {
            String::new()
        } else {
            format!(", {not_needed} not needed")
        };
        writeln!(out, "{ran} checks passed{skipped} ({total:.1} s)")?;
    } else {
        writeln!(
            out,
            "{} of {ran} checks failed ({total:.1} s): {}",
            failed.len(),
            failed.join(", ")
        )?;
    }
    Ok(failed)
}

fn check_with(table: &[Check], args: &[String], root: &Path, out: &mut impl Write) -> Result<i32> {
    let options = parse(args, table)?;
    let failed = execute(table, &options, root, out)?;
    Ok(i32::from(!failed.is_empty()))
}

pub fn run(args: &[String]) -> Result<i32> {
    check_with(
        CHECKS,
        args,
        &manifest::repository()?,
        &mut io::stdout().lock(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alone::alone_with;
    use crate::scratch::Scratch;
    use std::path::PathBuf;
    use std::process::Output;

    const PASSES: Check = Check {
        id: "passes",
        job: Job::Node,
        run: &["sh", "-c", "exit 0"],
        base: false,
        needed: Needed::Always,
        serves: &[],
    };
    const FAILS: Check = Check {
        id: "fails",
        job: Job::Rust,
        run: &["sh", "-c", "exit 3"],
        base: false,
        needed: Needed::Always,
        serves: &[],
    };
    const LATER: Check = Check {
        id: "later",
        job: Job::Rust,
        run: &["sh", "-c", "exit 0"],
        base: false,
        needed: Needed::Always,
        serves: &[],
    };
    const WITH_BASE: Check = Check {
        id: "with-base",
        job: Job::Node,
        run: &["sh", "-c", "test \"$0 $1\" = '--base some-rev'"],
        base: true,
        needed: Needed::Always,
        serves: &[],
    };
    const WITH_FIRST_PARENT: Check = Check {
        id: "with-first-parent",
        job: Job::Node,
        run: &["sh", "-c", "test \"$0 $1\" = '--base HEAD^1'"],
        base: true,
        needed: Needed::Always,
        serves: &[],
    };
    const WITHOUT_BASE: Check = Check {
        id: "without-base",
        job: Job::Node,
        run: &["sh", "-c", "test \"$#\" -eq 0 && test \"$0\" != --base"],
        base: false,
        needed: Needed::Always,
        serves: &[],
    };

    fn root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
    }

    fn arguments(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_owned()).collect()
    }

    fn go(table: &[Check], args: &[&str]) -> (Result<i32>, Vec<String>) {
        go_in(root(), table, args)
    }

    fn go_in(root: &Path, table: &[Check], args: &[&str]) -> (Result<i32>, Vec<String>) {
        let mut out = Vec::new();
        let code = check_with(table, &arguments(args), root, &mut out);
        let lines = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        (code, lines)
    }

    #[test]
    fn a_failing_check_exits_one_names_its_id_and_leaves_the_rest_running() {
        let (code, lines) = go(&[PASSES, FAILS, LATER], &[]);
        assert_eq!(code.unwrap(), 1);
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert!(lines[0].starts_with("PASS passes ("), "{lines:?}");
        assert!(lines[1].starts_with("FAIL fails (exit 3, "), "{lines:?}");
        assert!(lines[2].starts_with("PASS later ("), "{lines:?}");
        assert!(
            lines[3].starts_with("1 of 3 checks failed (") && lines[3].ends_with("): fails"),
            "{lines:?}"
        );
    }

    #[test]
    fn checks_that_all_pass_exit_zero() {
        let (code, lines) = go(&[PASSES, LATER], &[]);
        assert_eq!(code.unwrap(), 0);
        assert!(lines[2].starts_with("2 checks passed ("), "{lines:?}");
    }

    #[test]
    fn a_program_that_cannot_start_fails_its_check_and_names_the_program() {
        const MISSING: Check = Check {
            id: "missing",
            job: Job::Node,
            run: &["voyager-no-such-program"],
            base: false,
            needed: Needed::Always,
            serves: &[],
        };
        let (code, lines) = go(&[MISSING, LATER], &[]);
        assert_eq!(code.unwrap(), 1);
        assert!(
            lines[0].starts_with("FAIL missing (could not start voyager-no-such-program: "),
            "{lines:?}"
        );
        assert!(lines[1].starts_with("PASS later ("), "{lines:?}");
    }

    #[test]
    fn a_check_stopped_by_a_signal_fails_and_names_the_signal() {
        const KILLED: Check = Check {
            id: "killed",
            job: Job::Node,
            run: &["sh", "-c", "kill -9 $$"],
            base: false,
            needed: Needed::Always,
            serves: &[],
        };
        let (code, lines) = go(&[KILLED], &[]);
        assert_eq!(code.unwrap(), 1);
        assert!(lines[0].starts_with("FAIL killed (signal 9, "), "{lines:?}");
    }

    #[test]
    fn only_runs_the_named_checks_in_table_order() {
        let (code, lines) = go(&[PASSES, FAILS, LATER], &["--only", "later,passes"]);
        assert_eq!(code.unwrap(), 0);
        assert!(lines[0].starts_with("PASS passes ("), "{lines:?}");
        assert!(lines[1].starts_with("PASS later ("), "{lines:?}");
        assert!(lines[2].starts_with("2 checks passed ("), "{lines:?}");
    }

    #[test]
    fn an_unknown_only_id_is_refused_before_any_check_runs() {
        let (code, lines) = go(&[PASSES, FAILS], &["--only", "passes,nope"]);
        let error = code.unwrap_err().to_string();
        assert!(
            error.starts_with("unknown check nope; the checks are passes, fails"),
            "{error}"
        );
        assert!(lines.is_empty(), "{lines:?}");
    }

    #[test]
    fn a_job_runs_only_its_checks_in_table_order() {
        let (code, lines) = go(&[PASSES, FAILS, LATER], &["--job", "rust"]);
        assert_eq!(code.unwrap(), 1);
        assert!(lines[0].starts_with("FAIL fails (exit 3, "), "{lines:?}");
        assert!(lines[1].starts_with("PASS later ("), "{lines:?}");
        assert!(
            lines[2].starts_with("1 of 2 checks failed (") && lines[2].ends_with("): fails"),
            "{lines:?}"
        );
        let (code, lines) = go(&[PASSES, FAILS, LATER], &["--job", "node"]);
        assert_eq!(code.unwrap(), 0);
        assert!(lines[0].starts_with("PASS passes ("), "{lines:?}");
        assert!(lines[1].starts_with("1 checks passed ("), "{lines:?}");
    }

    #[test]
    fn a_job_and_an_id_together_run_only_the_checks_that_match_both() {
        let (code, lines) = go(
            &[PASSES, FAILS, LATER],
            &["--job", "rust", "--only", "later"],
        );
        assert_eq!(code.unwrap(), 0);
        assert!(lines[0].starts_with("PASS later ("), "{lines:?}");
        assert!(lines[1].starts_with("1 checks passed ("), "{lines:?}");
    }

    #[test]
    fn an_unknown_job_is_refused_before_any_check_runs() {
        let (code, lines) = go(&[PASSES, FAILS], &["--job", "nope"]);
        let error = code.unwrap_err().to_string();
        assert_eq!(
            error,
            "unknown job nope; the jobs are node, rust, verifier, model"
        );
        assert!(lines.is_empty(), "{lines:?}");
    }

    #[test]
    fn an_unknown_option_or_a_missing_value_is_refused() {
        for args in [
            &["--bsae", "x"][..],
            &["--only"],
            &["--only", ""],
            &["--job"],
            &["--job", ""],
        ] {
            let (code, lines) = go(&[PASSES], args);
            assert!(code.is_err(), "{args:?}");
            assert!(lines.is_empty(), "{args:?} {lines:?}");
        }
    }

    #[test]
    fn the_base_is_appended_only_to_checks_that_take_one() {
        let (code, lines) = go(&[WITH_BASE, WITHOUT_BASE], &["--base", "some-rev"]);
        assert_eq!(code.unwrap(), 0, "{lines:?}");
    }

    #[test]
    fn the_base_defaults_to_the_first_parent_of_head() {
        let options = parse(&[], CHECKS).unwrap();
        assert_eq!(options.base, "HEAD^1");
        assert_eq!(options.only, None);
        assert_eq!(options.job, None);
        let (code, lines) = go(&[WITH_BASE], &[]);
        assert_eq!(code.unwrap(), 1, "{lines:?}");
    }

    #[test]
    fn no_check_inherits_an_ambient_variable() -> Result<()> {
        let script: &'static str = Box::leak(
            format!("test -z \"$(env | grep -E '^({})=')\"", AMBIENT.join("|")).into_boxed_str(),
        );
        let run: &'static [&'static str] = Box::leak(Box::new(["sh", "-c", script]));
        let leaked: Vec<(&str, &str)> = AMBIENT.iter().map(|name| (*name, "leaked")).collect();
        alone_with(&leaked, || {
            for name in AMBIENT {
                ensure!(
                    std::env::var_os(name).is_some(),
                    "{name} is not set in this process, so the check would pass for nothing"
                );
            }
            let sees_none = Check {
                id: "sees-none",
                job: Job::Node,
                run,
                base: false,
                needed: Needed::Always,
                serves: &[],
            };
            let (code, lines) = go(&[sees_none], &[]);
            ensure!(
                code? == 0,
                "a check inherited an ambient variable: {lines:?}"
            );
            Ok(())
        })
    }

    fn watches_the_watched_folder(_: &Path) -> Result<Vec<Watch>> {
        Ok(vec![Watch::file("watched")])
    }

    const GATED: Check = Check {
        id: "gated",
        job: Job::Node,
        run: &["sh", "-c", "exit 3"],
        base: false,
        needed: Needed::WhenChanged(watches_the_watched_folder),
        serves: &[],
    };

    fn commit(folder: &Scratch, files: &[(&str, &str)]) {
        for (path, text) in files {
            let file = folder.path().join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        git(folder.path(), &["add", "-A"]).unwrap();
        git(
            folder.path(),
            &[
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
                "commit",
                "-q",
                "-m",
                "step",
            ],
        )
        .unwrap();
    }

    fn repo(then: &[(&str, &str)]) -> Scratch {
        let folder = Scratch::new("check-gate").unwrap();
        git(folder.path(), &["init", "-q"]).unwrap();
        commit(&folder, &[("watched/a", "1"), ("other/b", "1")]);
        commit(&folder, then);
        folder
    }

    #[test]
    fn a_check_is_not_needed_when_the_diff_leaves_what_it_watches_alone() {
        let folder = repo(&[("other/b", "2")]);
        let (code, lines) = go_in(folder.path(), &[GATED], &["--base", "HEAD^1"]);
        assert_eq!(code.unwrap(), 0, "{lines:?}");
        assert_eq!(lines[0], "SKIP gated (not needed for this diff)");
        assert!(
            lines[1].starts_with("0 checks passed, 1 not needed ("),
            "{lines:?}"
        );
    }

    #[test]
    fn a_check_runs_when_the_diff_changes_deletes_or_adds_what_it_watches() {
        for change in [("watched/a", "2"), ("watched/new", "1")] {
            let folder = repo(&[change]);
            let (code, lines) = go_in(folder.path(), &[GATED], &["--base", "HEAD^1"]);
            assert_eq!(code.unwrap(), 1, "{change:?} {lines:?}");
            assert!(
                lines[0].starts_with("FAIL gated (exit 3, "),
                "{change:?} {lines:?}"
            );
            assert!(
                lines[1].starts_with("1 of 1 checks failed (") && lines[1].ends_with("): gated"),
                "{change:?} {lines:?}"
            );
        }
        let folder = repo(&[("other/b", "2")]);
        std::fs::remove_file(folder.path().join("watched/a")).unwrap();
        let (code, lines) = go_in(folder.path(), &[GATED], &["--base", "HEAD^1"]);
        assert_eq!(code.unwrap(), 1, "{lines:?}");
    }

    #[test]
    fn naming_a_check_runs_it_even_when_the_diff_leaves_it_alone() {
        let folder = repo(&[("other/b", "2")]);
        let (code, lines) = go_in(
            folder.path(),
            &[GATED],
            &["--base", "HEAD^1", "--only", "gated"],
        );
        assert_eq!(code.unwrap(), 1, "{lines:?}");
        assert!(lines[0].starts_with("FAIL gated (exit 3, "), "{lines:?}");
    }

    #[test]
    fn a_diff_that_cannot_be_read_fails_the_check_instead_of_skipping_it() {
        let folder = repo(&[("other/b", "2")]);
        let (code, lines) = go_in(folder.path(), &[GATED], &["--base", "no-such-rev"]);
        assert_eq!(code.unwrap(), 1, "{lines:?}");
        assert!(
            lines[0].starts_with(
                "FAIL gated (could not tell whether the diff against no-such-rev needs it"
            ),
            "{lines:?}"
        );
    }

    #[test]
    fn a_base_that_is_empty_or_all_zeros_runs_every_check_and_leaves_the_diff_checks_on_the_first_parent()
     {
        let folder = repo(&[("other/b", "2")]);
        for base in ["", "0000000000000000000000000000000000000000"] {
            let (code, lines) = go_in(
                folder.path(),
                &[GATED, WITH_FIRST_PARENT],
                &["--base", base],
            );
            assert_eq!(code.unwrap(), 1, "{base:?} {lines:?}");
            assert!(
                lines[0].starts_with("FAIL gated (exit 3, "),
                "{base:?} {lines:?}"
            );
            assert!(
                lines[1].starts_with("PASS with-first-parent ("),
                "{base:?} {lines:?}"
            );
        }
    }

    fn repository() -> PathBuf {
        root().join("../..")
    }

    #[test]
    fn the_model_check_watches_the_model_its_skill_and_every_covered_file() {
        let model = CHECKS
            .iter()
            .find(|check| check.id == "core-viewers-model")
            .unwrap();
        let Needed::WhenChanged(watched) = model.needed else {
            panic!("the model check runs on every diff");
        };
        let watched = watched(&repository()).unwrap();
        for path in [
            "tests/formal/core-viewers",
            ".agents/skills/core-viewers",
            "app/src/core.rs",
            "desktop/src/terminal.rs",
        ] {
            assert!(watched.iter().any(|found| found.path == path), "{path}");
        }
        for watch in &watched {
            assert!(
                repository().join(&watch.path).exists(),
                "{} is not a file",
                watch.path
            );
        }
        let fingerprint = CHECKS
            .iter()
            .find(|check| check.id == "core-viewers-fingerprint")
            .unwrap();
        assert!(matches!(fingerprint.needed, Needed::Always));
    }

    fn sdk_row() -> &'static Check {
        CHECKS
            .iter()
            .find(|check| check.id == "sdk-patch-tests")
            .unwrap()
    }

    #[test]
    fn the_sdk_check_runs_the_test_mode_in_the_rust_job_and_watches_every_patch_the_preparer_applies()
     {
        let sdk = sdk_row();
        assert_eq!(sdk.job, Job::Rust);
        assert_eq!(sdk.run, ["sh", "desktop/prepare-sdk", "--test"]);
        assert!(!sdk.base);
        let Needed::WhenChanged(watched) = sdk.needed else {
            panic!("the sdk check runs on every diff");
        };
        let watched = watched(&repository()).unwrap();
        let watched: Vec<(&str, Part)> = watched
            .iter()
            .map(|watch| (watch.path.as_str(), watch.part))
            .collect();
        for (path, _) in &watched {
            assert!(repository().join(path).exists(), "{path} does not exist");
        }
        assert_eq!(
            watched,
            [
                (
                    "desktop/patches/gpui-shell-native-overlay.patch",
                    Part::Whole
                ),
                (
                    "desktop/patches/gpui-shell-engine-limits.patch",
                    Part::Whole
                ),
                ("desktop/patches/gpui-shell-window-drag.patch", Part::Whole),
                ("desktop/patches/gpui-linux-mailbox.patch", Part::Whole),
                (
                    "desktop/patches/gpui-linux-monitor-clock.patch",
                    Part::Whole
                ),
                ("desktop/sdk", Part::Whole),
                ("desktop/prepare-sdk", Part::Whole),
                ("desktop/Cargo.toml", Part::Dependency("gpui-shell")),
                (
                    ".github/workflows/checks.yml",
                    Part::Lines(r"^\s*(RUST_TOOLCHAIN|ZIG_VERSION):")
                ),
                (".github/native-apt-packages.txt", Part::Whole),
                ("tests/native/src/check.rs", Part::Whole),
            ]
        );
    }

    #[test]
    fn the_sdk_check_runs_for_each_edit_that_can_change_its_result_and_for_no_other() {
        const CARGO: &str = "[dependencies]\nserde = \"1\"\ngpui-shell = { features = [\n  \"quickjs\",\n] }\n[dependencies.other]\nversion = \"3\"\n";
        const TABLE: &str = "[dependencies]\nserde = \"1\"\n[dependencies.gpui-shell]\nfeatures = [\"quickjs\"]\n[dependencies.other]\nversion = \"3\"\n";
        const WORKFLOW: &str = "  RUST_TOOLCHAIN: 1.99.1\n  ZIG_VERSION: 0.17.0\n  HC_VERSION: 1\n";
        const CARGO_FILE: &str = "desktop/Cargo.toml";
        const WORKFLOW_FILE: &str = ".github/workflows/checks.yml";
        let mut edits: Vec<(String, &str, String, bool)> = Vec::new();
        for (name, runs) in [
            ("gpui-shell-native-overlay.patch", true),
            ("gpui-shell-engine-limits.patch", true),
            ("gpui-shell-window-drag.patch", true),
            ("gpui-linux-mailbox.patch", true),
            ("gpui-linux-monitor-clock.patch", true),
            ("README.md", false),
        ] {
            edits.push((format!("desktop/patches/{name}"), "1", "2".to_owned(), runs));
        }
        for path in [
            "desktop/sdk/src/lib.rs",
            "desktop/prepare-sdk",
            ".github/native-apt-packages.txt",
            "tests/native/src/check.rs",
        ] {
            edits.push((path.to_owned(), "1", "2".to_owned(), true));
        }
        for (path, original, edited, runs) in [
            (CARGO_FILE, CARGO, CARGO.replace("quickjs", "other"), true),
            (CARGO_FILE, CARGO, CARGO.replace("\"1\"", "\"2\""), false),
            (CARGO_FILE, CARGO, CARGO.replace("\"3\"", "\"4\""), false),
            (CARGO_FILE, CARGO, TABLE.to_owned(), false),
            (CARGO_FILE, CARGO, TABLE.replace("quickjs", "other"), true),
            (
                WORKFLOW_FILE,
                WORKFLOW,
                WORKFLOW.replace("1.99.1", "1.99.2"),
                true,
            ),
            (
                WORKFLOW_FILE,
                WORKFLOW,
                WORKFLOW.replace("0.17.0", "0.17.1"),
                true,
            ),
            (
                WORKFLOW_FILE,
                WORKFLOW,
                WORKFLOW.replace("HC_VERSION: 1", "HC_VERSION: 2"),
                false,
            ),
        ] {
            edits.push((path.to_owned(), original, edited, runs));
        }
        let folder = Scratch::new("check-sdk-gate").unwrap();
        git(folder.path(), &["init", "-q"]).unwrap();
        let before: Vec<(&str, &str)> = edits
            .iter()
            .map(|(path, text, ..)| (path.as_str(), *text))
            .collect();
        commit(&folder, &before);
        for (path, original, edited, runs) in edits {
            let stands_in = Check {
                run: &["sh", "-c", "exit 3"],
                ..*sdk_row()
            };
            std::fs::write(folder.path().join(&path), &edited).unwrap();
            let (code, lines) = go_in(folder.path(), &[stands_in], &["--base", "HEAD"]);
            std::fs::write(folder.path().join(&path), original).unwrap();
            assert_eq!(code.unwrap() == 1, runs, "{path} {edited:?} {lines:?}");
        }
    }

    fn fingerprint(folder: &Scratch, arguments: &[&str]) -> Output {
        Command::new("sh")
            .arg(repository().join("tests/formal/core-viewers/covered.sh"))
            .args(arguments)
            .current_dir(folder.path())
            .output()
            .unwrap()
    }

    fn fingerprint_repo(table: &str) -> Scratch {
        let folder = Scratch::new("check-fingerprint").unwrap();
        git(folder.path(), &["init", "-q"]).unwrap();
        commit(
            &folder,
            &[
                (".agents/skills/core-viewers/SKILL.md", table),
                ("tests/formal/core-viewers/covered.sha256", ""),
                ("app/a.rs", "one"),
                ("app/b.rs", "two"),
            ],
        );
        folder
    }

    #[test]
    fn an_edited_covered_file_fails_the_fingerprint_until_it_is_recorded_again() {
        let folder = fingerprint_repo("| File | Items |\n|---|---|\n| `app/a.rs` | `f` |\n");
        assert!(fingerprint(&folder, &["record"]).status.success());
        assert!(fingerprint(&folder, &[]).status.success());

        std::fs::write(folder.path().join("app/a.rs"), "edited").unwrap();
        let drifted = fingerprint(&folder, &[]);
        assert!(!drifted.status.success());
        let shown = String::from_utf8_lossy(&drifted.stdout);
        assert!(shown.contains("app/a.rs: FAILED"), "{shown}");
        assert!(shown.contains("covered.sh record"), "{shown}");

        assert!(fingerprint(&folder, &["record"]).status.success());
        assert!(fingerprint(&folder, &[]).status.success());

        std::fs::write(
            folder.path().join(".agents/skills/core-viewers/SKILL.md"),
            "| `app/a.rs` | `f` |\n| `app/b.rs` | `g` |\n",
        )
        .unwrap();
        let unlisted = fingerprint(&folder, &[]);
        assert!(!unlisted.status.success());
        assert!(String::from_utf8_lossy(&unlisted.stdout).contains("name different covered files"));
    }

    #[test]
    fn a_malformed_digest_in_the_record_fails_the_fingerprint() {
        let both = "| `app/a.rs` | `f` |\n| `app/b.rs` | `g` |\n";
        let record = "tests/formal/core-viewers/covered.sha256";
        for digest in ["936a2620", &"g".repeat(64)] {
            let folder = fingerprint_repo(both);
            assert!(fingerprint(&folder, &["record"]).status.success());
            let recorded = std::fs::read_to_string(folder.path().join(record)).unwrap();
            let (_, rest) = recorded.split_once("  app/a.rs\n").unwrap();
            std::fs::write(
                folder.path().join(record),
                format!("{digest}  app/a.rs\n{rest}"),
            )
            .unwrap();
            assert!(!fingerprint(&folder, &[]).status.success(), "{digest}");
        }
    }

    #[test]
    fn the_table_has_unique_kebab_case_ids_and_a_program_each() {
        let mut seen = Vec::new();
        for check in CHECKS {
            assert!(
                check
                    .id
                    .split('-')
                    .all(|word| !word.is_empty()
                        && word.bytes().all(|byte| byte.is_ascii_lowercase())),
                "{}",
                check.id
            );
            assert!(!seen.contains(&check.id), "{} is listed twice", check.id);
            seen.push(check.id);
            assert!(!check.run.is_empty(), "{} runs nothing", check.id);
        }
    }

    #[test]
    fn every_job_has_a_distinct_kebab_case_name_and_at_least_one_check() {
        let mut seen = Vec::new();
        for &job in Job::ALL {
            let name = job.name();
            assert!(
                !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_lowercase()),
                "{name}"
            );
            assert!(!seen.contains(&name), "{name} is listed twice");
            seen.push(name);
            assert!(
                CHECKS.iter().any(|check| check.job == job),
                "{name} has no check, so check --job {name} would pass for nothing"
            );
        }
    }

    fn workflow() -> String {
        std::fs::read_to_string(root().join("../../.github/workflows/checks.yml")).unwrap()
    }

    struct WorkflowJob {
        id: String,
        keys: Vec<String>,
        steps: Vec<Vec<String>>,
        lines: Vec<String>,
    }

    impl WorkflowJob {
        fn new(id: &str) -> Self {
            Self {
                id: id.to_owned(),
                keys: Vec::new(),
                steps: Vec::new(),
                lines: Vec::new(),
            }
        }

        fn push(&mut self, line: &str) {
            let line = line.trim_end();
            self.lines.push(line.to_owned());
            if let Some(key) = line
                .strip_prefix("    ")
                .filter(|rest| !rest.starts_with(' ') && !rest.starts_with('-'))
            {
                self.keys
                    .push(key.split(':').next().unwrap_or(key).to_owned());
            } else if line.starts_with("      - ") {
                self.steps.push(vec![line.to_owned()]);
            } else if let Some(step) = self.steps.last_mut() {
                step.push(line.to_owned());
            }
        }

        fn text(&self) -> String {
            self.lines.join("\n")
        }
    }

    fn jobs(text: &str) -> Vec<WorkflowJob> {
        let mut jobs: Vec<WorkflowJob> = Vec::new();
        let mut inside = false;
        for line in text.lines() {
            if line == "jobs:" {
                inside = true;
                continue;
            }
            if !inside || line.trim().is_empty() {
                continue;
            }
            if !line.starts_with(' ') {
                inside = false;
                continue;
            }
            let id = line
                .strip_prefix("  ")
                .and_then(|rest| rest.strip_suffix(':'))
                .filter(|id| {
                    !id.is_empty()
                        && id.bytes().all(|byte| {
                            byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
                        })
                });
            match (id, jobs.last_mut()) {
                (Some(id), _) => jobs.push(WorkflowJob::new(id)),
                (None, Some(job)) => job.push(line),
                (None, None) => {}
            }
        }
        jobs
    }

    fn call(job: Job) -> String {
        format!(
            "      - run: cargo run --locked --manifest-path tests/native/Cargo.toml -- check --job {} --base \"$CHECK_BASE\"",
            job.name()
        )
    }

    const GATE: &str = r#"    needs: [NAMES]
    if: ${{ always() }}
    runs-on: ubuntu-24.04
    timeout-minutes: 5
    steps:
      - name: Every job passed
        env:
          RESULTS: ${{ join(needs.*.result, ' ') }}
        run: |
          echo "job results: $RESULTS"
          for result in $RESULTS; do
            [ "$result" = success ] || exit 1
          done"#;

    #[test]
    fn the_workflow_has_one_job_per_group_and_the_checks_job() {
        let text = workflow();
        let mut ids: Vec<String> = jobs(&text).into_iter().map(|job| job.id).collect();
        let mut expected: Vec<String> = Job::ALL.iter().map(|job| job.name().to_owned()).collect();
        expected.push("checks".to_owned());
        ids.sort();
        expected.sort();
        assert_eq!(ids, expected);
    }

    #[test]
    fn each_group_job_makes_its_one_call_as_a_step_with_nothing_else_on_it() {
        let text = workflow();
        let jobs = jobs(&text);
        for &job in Job::ALL {
            let found = jobs
                .iter()
                .find(|found| found.id == job.name())
                .unwrap_or_else(|| panic!("checks.yml has no job {}", job.name()));
            let mut keys = found.keys.clone();
            keys.sort();
            assert_eq!(
                keys,
                ["runs-on", "steps", "timeout-minutes"],
                "{}",
                job.name()
            );
            let calls: Vec<&Vec<String>> = found
                .steps
                .iter()
                .filter(|step| step[0].contains("-- check "))
                .collect();
            assert_eq!(calls, [&vec![call(job)]], "{}", job.name());
        }
        assert_eq!(text.matches("-- check ").count(), Job::ALL.len());
    }

    #[test]
    fn the_workflow_runs_no_check_command_directly() {
        let text = workflow();
        for line in text.lines() {
            for forbidden in ["npm run", "cargo test", "cargo clippy", "cargo fmt"] {
                assert!(!line.contains(forbidden), "{line}");
            }
        }
        for check in CHECKS {
            let command = check.run.join(" ");
            assert!(
                !text.contains(&command),
                "{} is a step of its own",
                check.id
            );
        }
    }

    #[test]
    fn the_checks_job_fails_unless_every_group_succeeded() {
        let text = workflow();
        let jobs = jobs(&text);
        let gate = jobs
            .iter()
            .find(|found| found.id == "checks")
            .expect("checks.yml has no job named checks, which branch protection requires");
        let expected = GATE.replace("NAMES", &Job::names());
        assert_eq!(gate.text(), expected);
    }

    const CHECK_BASE: &str = "  CHECK_BASE: ${{ github.event_name == 'pull_request' && 'HEAD^1' || github.event.before }}";
    const FETCH_DEPTH: &str =
        "          fetch-depth: ${{ github.event_name == 'pull_request' && 2 || 0 }}";

    #[test]
    fn a_push_is_judged_from_the_commit_it_replaced_and_a_pull_request_from_its_first_parent() {
        let text = workflow();
        assert_eq!(text.lines().filter(|line| *line == CHECK_BASE).count(), 1);
        assert_eq!(text.matches("fetch-depth").count(), Job::ALL.len());
        assert_eq!(
            text.lines().filter(|line| *line == FETCH_DEPTH).count(),
            Job::ALL.len()
        );
        assert!(!text.contains("--base HEAD^1"));
    }

    #[test]
    fn the_journey_status_step_is_in_exactly_one_job() {
        let text = workflow();
        assert_eq!(text.matches("status --no-app-change").count(), 1);
    }

    #[test]
    fn the_sandbox_setup_runs_before_the_checks_that_need_it() {
        let text = workflow();
        let jobs = jobs(&text);
        let verifier = jobs
            .iter()
            .find(|found| found.id == Job::Verifier.name())
            .unwrap();
        let body = verifier.text();
        let sandbox = body.find("kernel.apparmor_restrict_unprivileged_userns=0");
        let checks = body.find(&call(Job::Verifier));
        assert!(sandbox.is_some() && sandbox < checks);
        assert_eq!(
            text.matches("kernel.apparmor_restrict_unprivileged_userns=0")
                .count(),
            1
        );
    }
}

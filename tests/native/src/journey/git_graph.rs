use super::vessel_packages::{made, open_picker};
use super::{Cases, Verdict, cases};
use crate::inspection::Target;
use crate::native::{Native, PAST_ONE_GRAPH_CHECK, PAST_TWO_GRAPH_CHECKS, Seen, Terminal, hold};
use crate::sandbox::{HOME, PROJECT};
use anyhow::{Context as _, Result, ensure};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;
use voyager_contract::RenameTarget;

cases! {
    Draws => "the-graph-draws-the-commits-of-its-voyages-folder",
    Follows => "a-commit-made-in-a-terminal-appears-by-itself",
    Hidden => "a-hidden-graph-runs-no-git-and-catches-up-when-shown",
    Damaged => "a-damaged-branch-hides-no-later-change",
    NotARepository => "a-folder-that-is-not-a-repository-shows-gits-own-words";
    "a-commit-made-in-a-terminal-appears-by-itself" needs "the-graph-draws-the-commits-of-its-voyages-folder",
    "a-hidden-graph-runs-no-git-and-catches-up-when-shown" needs "a-commit-made-in-a-terminal-appears-by-itself",
    "a-damaged-branch-hides-no-later-change" needs "a-hidden-graph-runs-no-git-and-catches-up-when-shown",
    "a-folder-that-is-not-a-repository-shows-gits-own-words" needs "a-damaged-branch-hides-no-later-change",
}

pub const CONTROL: Case = Case::Draws;

const TYPE: &str = "git-graph";
const FIRST_AUTHOR: &str = "Fixture Author";
const SECOND_AUTHOR: &str = "Second Author";
const MARCH_2024: u32 = 1_709_283_600;
const DAY: u32 = 86_400;
const TERMINAL_AUTHOR: &str = "Terminal Author";
const WHILE_SHOWN: &str = "From the terminal";
const WHILE_HIDDEN: &str = "Made while hidden";
const WHILE_DAMAGED: &str = "Beside a damaged branch";

struct Commit {
    hash: String,
    subject: String,
    author: &'static str,
}

#[derive(Default)]
struct History {
    commits: Vec<Commit>,
}

impl History {
    fn record(&mut self, author: &'static str, subject: &str, args: &[&str]) -> Result<()> {
        let date = format!(
            "{} +0000",
            MARCH_2024 + u32::try_from(self.commits.len())? * DAY
        );
        run(Command::new("git")
            .args(args)
            .env("GIT_AUTHOR_NAME", author)
            .env("GIT_AUTHOR_EMAIL", "author@example.invalid")
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_NAME", author)
            .env("GIT_COMMITTER_EMAIL", "author@example.invalid")
            .env("GIT_COMMITTER_DATE", &date))?;
        self.commits.push(Commit {
            hash: git(&["rev-parse", "HEAD"])?,
            subject: subject.to_owned(),
            author,
        });
        Ok(())
    }

    fn commit(&mut self, author: &'static str, subject: &str) -> Result<()> {
        self.record(
            author,
            subject,
            &["commit", "-q", "--allow-empty", "-m", subject],
        )
    }

    fn merge(&mut self, author: &'static str, branch: &str) -> Result<()> {
        let subject = format!("Merge branch '{branch}'");
        self.record(
            author,
            &subject,
            &["merge", "-q", "--no-ff", "-m", &subject, branch],
        )
    }

    fn rows(&self) -> Vec<String> {
        self.commits
            .iter()
            .rev()
            .map(|commit| {
                format!(
                    "{}\t{}\t{}\tMar 2024",
                    &commit.hash[..7],
                    commit.subject,
                    commit.author
                )
            })
            .collect()
    }
}

fn run(command: &mut Command) -> Result<String> {
    let output = command
        .current_dir(PROJECT)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .context("Git could not run")?;
    ensure!(
        output.status.success(),
        "{command:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn git(args: &[&str]) -> Result<String> {
    run(Command::new("git").args(args))
}

fn repository() -> Result<History> {
    let mut history = History::default();
    git(&["init", "-q", "--initial-branch=main"])?;
    history.commit(FIRST_AUTHOR, "Start the fixture project")?;
    history.commit(SECOND_AUTHOR, "Add the parser")?;
    git(&["switch", "-q", "--create", "faster-parser"])?;
    history.commit(FIRST_AUTHOR, "Parse each line once")?;
    history.commit(
        FIRST_AUTHOR,
        "-n keeps \"quoted\" | barred subjects as written",
    )?;
    git(&["switch", "-q", "main"])?;
    history.commit(SECOND_AUTHOR, "Describe the file format")?;
    history.merge(FIRST_AUTHOR, "faster-parser")?;
    git(&["switch", "-q", "--create", "review"])?;
    history.commit(SECOND_AUTHOR, "Try a smaller buffer")?;
    git(&["update-ref", "refs/remotes/origin/review", "HEAD"])?;
    git(&["switch", "-q", "main"])?;
    git(&["branch", "-q", "-D", "review"])?;
    git(&["switch", "-q", "--create", "configuration"])?;
    history.commit(
        FIRST_AUTHOR,
        "Read the configuration from the folder it is asked about, and say which file was read when that fails",
    )?;
    git(&["switch", "-q", "main"])?;
    history.commit(SECOND_AUTHOR, "Release the first version")?;
    Ok(history)
}

fn row(index: usize) -> Target {
    Target::vessel_part(&format!("commit-{index}"))
}

fn rows(seen: &Seen) -> Option<Vec<String>> {
    seen.label(&row(0))?;
    Some(
        (0..)
            .map_while(|index| seen.label(&row(index)).map(str::to_owned))
            .collect(),
    )
}

fn committing(subject: &str) -> String {
    format!(
        "git -C {PROJECT} -c user.name='{TERMINAL_AUTHOR}' -c user.email=author@example.invalid commit -q --allow-empty -m '{subject}'"
    )
}

fn tops(native: &Native, subject: &str) -> Result<Vec<String>> {
    let listed = format!("\t{subject}\t{TERMINAL_AUTHOR}\t");
    native.observe(&format!("the commit {subject:?} at the top"), |seen| {
        rows(seen).filter(|rows| rows[0].contains(&listed))
    })
}

fn maximize_or_restore(native: &Native, terminal: &Terminal) -> Result<()> {
    native.hover(&Target::name(&RenameTarget::Vessel {
        id: terminal.placement().clone(),
    }))?;
    native.click(&Target::maximize_panel(terminal.placement()))
}

fn checks(trace: &Path) -> Result<usize> {
    let traced = match fs::read_to_string(trace) {
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        traced => traced?,
    };
    Ok(traced
        .lines()
        .filter(|line| line.ends_with("show-ref --head"))
        .count())
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let terminal = Terminal::first(native)?;
    let (_, before) = native
        .document()?
        .context("The layout document is missing")?;
    let Some(history) = cases.make(native, Case::Draws, |native| {
        let history = repository()?;
        open_picker(native, &terminal)?;
        let named = native.observe("Git graph in the picker", |seen| {
            seen.label(&Target::create_manifest(TYPE))
                .map(str::to_owned)
        })?;
        native.click(&Target::create_manifest(TYPE))?;
        made(native, &before, TYPE, |_| row(0))?;
        let drawn = native.observe("the commit list", rows)?;
        native.keep("commit-list", &native.window_look()?)?;
        let verdict = Verdict::new()
            .expect("the picker offers Git graph by its name", named == "Git graph")
            .expect(
                "every commit of every branch and remote is listed, newest first, with its short hash, subject, author and date",
                drawn == history.rows(),
            )
            .observed("drawn", drawn);
        Ok((verdict?, Some(history)))
    })?
    else {
        return Ok(());
    };
    cases.check(native, Case::Follows, |native| {
        terminal.line(native, &committing(WHILE_SHOWN))?;
        let followed = tops(native, WHILE_SHOWN);
        let head = git(&["rev-parse", "--short=7", "HEAD"])?;
        Ok(Verdict::new().expect(
            "a commit made in a terminal appears at the top of the list with nothing done in the app",
            followed.is_ok_and(|rows| {
                rows[0].starts_with(&head) && rows[1..] == history.rows()
            }),
        ))
    })?;
    cases.check(native, Case::Hidden, |native| {
        let trace = Path::new(HOME).join("git-trace");
        fs::write(
            Path::new(HOME).join(".gitconfig"),
            format!(
                "[trace2]\n\tnormalTarget = {}\n\tnormalBrief = true\n",
                trace.display()
            ),
        )?;
        hold(PAST_TWO_GRAPH_CHECKS)?;
        let shown = checks(&trace)?;
        maximize_or_restore(native, &terminal)?;
        native.observe("the graph out of sight", |seen| {
            (!seen.shows(&row(0))).then_some(())
        })?;
        hold(PAST_ONE_GRAPH_CHECK)?;
        let hidden = checks(&trace)?;
        terminal.line(native, &committing(WHILE_HIDDEN))?;
        hold(PAST_TWO_GRAPH_CHECKS)?;
        let committed = checks(&trace)?;
        maximize_or_restore(native, &terminal)?;
        let caught_up = tops(native, WHILE_HIDDEN);
        Verdict::new()
            .expect("a graph on screen checks its folder by itself", shown > 0)
            .expect(
                "a hidden graph runs no Git, even after a commit",
                committed == hidden,
            )
            .expect(
                "the list catches up when the graph is shown again",
                caught_up.is_ok(),
            )
            .observed(
                "checks while shown, once hidden and after a commit",
                [shown, hidden, committed],
            )
    })?;
    cases.check(native, Case::Damaged, |native| {
        let damaged = Path::new(PROJECT).join(".git/refs/heads/damaged");
        fs::write(&damaged, format!("{}\n", "1".repeat(40)))?;
        hold(PAST_TWO_GRAPH_CHECKS)?;
        let while_damaged = native.observe("the list of a damaged repository", rows)?;
        let author = format!("user.name={TERMINAL_AUTHOR}");
        let commit = git(&[
            "-c",
            &author,
            "-c",
            "user.email=author@example.invalid",
            "commit-tree",
            "-p",
            "HEAD",
            "-m",
            WHILE_DAMAGED,
            "HEAD^{tree}",
        ])?;
        git(&["update-ref", "refs/heads/later", &commit])?;
        let followed = tops(native, WHILE_DAMAGED);
        fs::remove_file(&damaged)?;
        Verdict::new()
            .expect(
                "a damaged branch leaves the list as it was",
                while_damaged[0].contains(WHILE_HIDDEN)
                    && while_damaged.len() == history.commits.len() + 2,
            )
            .expect(
                "a commit on another branch of the damaged repository appears",
                followed.is_ok(),
            )
            .observed("while damaged", while_damaged)
    })?;
    cases.check(native, Case::NotARepository, |native| {
        let repository = Path::new(PROJECT).join(".git");
        let aside = Path::new(HOME).join("repository-aside");
        fs::rename(&repository, &aside)?;
        let said = native.observe("Git's words for a plain folder", |seen| {
            seen.label(&Target::vessel_part("note"))
                .filter(|said| said.contains("not a git repository"))
                .map(str::to_owned)
        });
        fs::rename(&aside, &repository)?;
        let listed = history.commits.len() + 3;
        let returned = native.observe("the list again", |seen| {
            rows(seen).filter(|rows| rows.len() == listed)
        });
        Ok(Verdict::new()
            .expect(
                "a folder that is not a repository shows Git's own words",
                said.is_ok(),
            )
            .expect(
                "the list comes back once the folder is a repository again",
                returned.is_ok(),
            ))
    })
}

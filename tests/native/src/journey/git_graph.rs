use super::vessel_packages::{made, open_picker};
use super::{Cases, Verdict, cases};
use crate::inspection::Target;
use crate::native::{Native, Terminal};
use crate::sandbox::PROJECT;
use anyhow::{Context as _, Result, ensure};
use std::process::Command;

cases! {
    Draws => "the-graph-draws-the-commits-of-its-voyages-folder",
}

pub const CONTROL: Case = Case::Draws;

const TYPE: &str = "git-graph";
const FIRST_AUTHOR: &str = "Fixture Author";
const SECOND_AUTHOR: &str = "Second Author";
const MARCH_2024: u32 = 1_709_283_600;
const DAY: u32 = 86_400;

struct Commit {
    hash: String,
    subject: String,
    author: &'static str,
    day: u32,
}

#[derive(Default)]
struct History {
    commits: Vec<Commit>,
}

impl History {
    fn record(&mut self, author: &'static str, subject: &str, args: &[&str]) -> Result<()> {
        let day = u32::try_from(self.commits.len())? + 1;
        let date = format!("{} +0000", MARCH_2024 + (day - 1) * DAY);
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
            day,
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
                    "{}\t{}\t{}\tMar {}",
                    &commit.hash[..7],
                    commit.subject,
                    commit.author,
                    commit.day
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

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let terminal = Terminal::first(native)?;
    let (_, before) = native
        .document()?
        .context("The layout document is missing")?;
    cases.check(native, Case::Draws, |native| {
        let history = repository()?;
        open_picker(native, &terminal)?;
        let named = native.observe("Git graph in the picker", |seen| {
            seen.label(&Target::create_manifest(TYPE))
                .map(str::to_owned)
        })?;
        native.click(&Target::create_manifest(TYPE))?;
        made(native, &before, TYPE, |_| row(0))?;
        let drawn = native.observe("the commit list", |seen| {
            seen.label(&row(0))?;
            Some(
                (0..)
                    .map_while(|index| seen.label(&row(index)).map(str::to_owned))
                    .collect::<Vec<_>>(),
            )
        })?;
        native.keep("commit-list", &native.window_look()?)?;
        Verdict::new()
            .expect("the picker offers Git graph by its name", named == "Git graph")
            .expect(
                "every commit of every branch and remote is listed, newest first, with its short hash, subject, author and date",
                drawn == history.rows(),
            )
            .observed("drawn", drawn)
    })
}

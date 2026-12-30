use super::{COUNTER, Scene, label, run};
use gpui::{AsyncApp, point, px};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use voyager_contract::inspection::{Frame, Role};

const TWO_CHECKS: Duration = Duration::from_millis(3500);

fn shows_the_shipped_graph(scene: &Scene) {
    let folder = scene.root.join(COUNTER.folder);
    for file in crate::shipped::files() {
        if let Some(name) = file.path.strip_prefix("vessels/git-graph/") {
            fs::write(folder.join(name), file.bytes).unwrap();
        }
    }
}

fn shows_the_watched_graph(scene: &Scene) {
    shows_the_shipped_graph(scene);
    let root = scene.root.display();
    let watcher = scene.root.join("git.sh");
    fs::write(
        &watcher,
        format!(
            r#"echo "$1" >> '{root}/asked'
git "$@" > '{root}/printed.'$$
code=$?
if [ "$1" = log ]; then
  : > '{root}/computed'
  while [ -e '{root}/hold' ]; do sleep 0.05; done
fi
cat '{root}/printed.'$$
rm '{root}/printed.'$$
exit $code
"#
        ),
    )
    .unwrap();
    let main = scene.root.join(COUNTER.folder).join("main.js");
    let shipped = fs::read_to_string(&main).unwrap();
    let import = shipped
        .lines()
        .find(|line| line.ends_with("from \"vessel\";"))
        .unwrap();
    let renamed =
        import
            .replacen(" read,", " read as run,", 1)
            .replacen(" read }", " read as run }", 1);
    assert_ne!(renamed, import, "the graph no longer imports read");
    let watched = shipped.replace(
        import,
        &format!(
            "{renamed}\nconst read = (_, args, where) => run(\"sh\", [\"{}\", ...args], where);",
            watcher.display()
        ),
    );
    let counted = watched.replacen(
        ".child(this.body(cx))",
        ".child(this.body(cx)).child(mark(\"draws\", String((this.draws = (this.draws ?? 0) + 1))))",
        1,
    );
    assert_ne!(counted, watched, "the graph no longer draws its body");
    fs::write(main, counted).unwrap();
}

fn asked(scene: &Scene) -> Vec<String> {
    let all = fs::read_to_string(scene.root.join("asked")).unwrap_or_default();
    all.lines().map(str::to_owned).collect()
}

fn seconds_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn git(repository: &Path, seconds: u64, args: &[&str]) -> String {
    let date = format!("{seconds} +0000");
    let output = Command::new("git")
        .arg("-C")
        .arg(repository)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Fixture Author")
        .env("GIT_AUTHOR_EMAIL", "author@example.invalid")
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_NAME", "Fixture Author")
        .env("GIT_COMMITTER_EMAIL", "author@example.invalid")
        .env("GIT_COMMITTER_DATE", &date)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn commit(repository: &Path, seconds: u64, subject: &str) {
    git(
        repository,
        seconds,
        &["commit", "-q", "--allow-empty", "-m", subject],
    );
}

fn damage_a_branch(repository: &Path) {
    let branch = repository.join(".git/refs/heads/damaged");
    fs::write(branch, format!("{}\n", "1".repeat(40))).unwrap();
}

fn column(frame: &Frame, at: usize) -> Vec<&str> {
    (0..)
        .map_while(|row| label(frame, Role::VesselPart, &format!("commit-{row}")))
        .filter_map(|row| row.split('\t').nth(at))
        .collect()
}

const SUBJECT: usize = 1;
const AGE: usize = 3;

async fn reads_as(scene: &Scene, cx: &mut AsyncApp, expected: &[&str]) {
    scene
        .until(cx, &format!("the ages reading {expected:?}"), |frame| {
            column(frame, AGE) == expected
        })
        .await;
}

async fn lists(scene: &Scene, cx: &mut AsyncApp, expected: &[&str]) -> Frame {
    scene
        .until(cx, &format!("the graph listing {expected:?}"), |frame| {
            column(frame, SUBJECT) == expected
        })
        .await
}

fn top_row(frame: &Frame) -> Option<(usize, &str)> {
    frame
        .elements
        .iter()
        .filter(|element| element.role == Role::VesselPart)
        .filter_map(|element| {
            let row = element.key.strip_prefix("commit-")?.parse().ok()?;
            Some((row, element.label.as_deref()?.split('\t').nth(SUBJECT)?))
        })
        .min()
}

async fn passes(scene: &Scene, cx: &mut AsyncApp, time: Duration) -> Frame {
    let began = Instant::now();
    loop {
        let frame = scene.until(cx, "the next frame", |_| true).await;
        if began.elapsed() >= time {
            return frame;
        }
    }
}

fn hide(scene: &Scene, cx: &mut AsyncApp, hidden: bool) {
    scene.stage.update(cx, |stage, cx| {
        stage.hidden = hidden;
        cx.notify();
    });
}

fn reads(scene: &Scene, folder: &Path) {
    let data = serde_json::json!({"name": "Git graph", "data": {"folder": folder}});
    scene.save_json(COUNTER.folder, &data.to_string());
}

fn repository(path: &Path) {
    let status = Command::new("git")
        .args(["init", "-q"])
        .arg(path)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .status()
        .unwrap();
    assert!(status.success());
}

fn running_in(folder: &Path) -> bool {
    fs::read_dir("/proc").unwrap().any(|process| {
        let cwd = process.unwrap().path().join("cwd");
        fs::read_link(cwd).is_ok_and(|cwd| cwd == folder)
    })
}

fn note(frame: &Frame) -> Option<&str> {
    label(frame, Role::VesselPart, "note")
}

async fn says(scene: &Scene, cx: &mut AsyncApp, words: &str) -> Frame {
    scene
        .until(cx, &format!("the graph saying {words}"), |frame| {
            note(frame).is_some_and(|said| said.contains(words))
        })
        .await
}

async fn offers(scene: &Scene, cx: &mut AsyncApp, button: &str) -> Frame {
    scene
        .until(cx, &format!("the graph offering {button}"), |frame| {
            frame
                .elements
                .iter()
                .any(|element| element.role == Role::VesselPart && element.key == button)
        })
        .await
}

#[test]
fn the_git_graph_says_why_it_has_no_commits_to_list() {
    run("graph-words", &[COUNTER], async |scene, cx| {
        shows_the_shipped_graph(&scene);
        says(&scene, cx, "not a git repository").await;
        let empty = scene.root.join("empty");
        repository(&empty);
        reads(&scene, &empty);
        says(&scene, cx, "No commits yet").await;
        let gone = scene.root.join("gone");
        reads(&scene, &gone);
        let frame = says(&scene, cx, "does not exist").await;
        let words = format!("The folder {} does not exist", gone.display());
        assert_eq!(note(&frame), Some(words.as_str()));
    });
}

#[test]
fn the_git_graph_cancels_a_read_that_does_not_end_and_reads_again() {
    run("graph-cancel", &[COUNTER], async |scene, cx| {
        let stuck = scene.root.canonicalize().unwrap().join("stuck");
        repository(&stuck);
        fs::remove_file(stuck.join(".git/config")).unwrap();
        let fifo = Command::new("mkfifo")
            .arg(stuck.join(".git/config"))
            .status()
            .unwrap();
        assert!(fifo.success());
        shows_the_shipped_graph(&scene);
        reads(&scene, &stuck);
        says(&scene, cx, "Reading Git").await;
        let frame = offers(&scene, cx, "cancel").await;
        scene
            .until(cx, "Git waiting on the repository", |_| running_in(&stuck))
            .await;
        scene.press(cx, &frame, Role::VesselPart, "cancel");
        scene.until(cx, "Git ending", |_| !running_in(&stuck)).await;
        let frame = offers(&scene, cx, "read-again").await;
        assert_eq!(note(&frame), None);
        scene.press(cx, &frame, Role::VesselPart, "read-again");
        says(&scene, cx, "Reading Git").await;
    });
}

#[test]
fn an_age_is_drawn_again_without_reading_git_and_not_more_than_once_a_minute() {
    run("graph-ages", &[COUNTER], async |scene, cx| {
        let aging = scene.root.join("aging");
        repository(&aging);
        let began = seconds_now();
        commit(&aging, began - 56, "a minute old first");
        commit(&aging, began - 50, "a minute old second");
        shows_the_watched_graph(&scene);
        reads(&scene, &aging);
        reads_as(&scene, cx, &["now", "now"]).await;
        reads_as(&scene, cx, &["now", "1m"]).await;
        while seconds_now() < began + 14 {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
        }
        let frame = scene.until(cx, "the next frame", |_| true).await;
        assert_eq!(column(&frame, AGE), ["now", "1m"]);
        assert_eq!(
            asked(&scene).iter().filter(|read| *read == "log").count(),
            1
        );
    });
}

#[test]
fn the_git_graph_lists_what_changes_by_itself() {
    run("graph-changes", &[COUNTER], async |scene, cx| {
        let folder = scene.root.join("later");
        fs::create_dir(&folder).unwrap();
        shows_the_shipped_graph(&scene);
        reads(&scene, &folder);
        says(&scene, cx, "not a git repository").await;
        repository(&folder);
        says(&scene, cx, "No commits yet").await;
        commit(&folder, seconds_now(), "the first commit");
        lists(&scene, cx, &["the first commit"]).await;
        commit(&folder, seconds_now(), "the second commit");
        lists(&scene, cx, &["the second commit", "the first commit"]).await;
        fs::remove_dir_all(&folder).unwrap();
        says(&scene, cx, "does not exist").await;
        fs::create_dir(&folder).unwrap();
        repository(&folder);
        says(&scene, cx, "No commits yet").await;
    });
}

fn object(repository: &Path, revision: &str) -> PathBuf {
    let hash = git(repository, seconds_now(), &["rev-parse", revision]);
    let (folder, name) = hash.split_at(2);
    repository.join(".git/objects").join(folder).join(name)
}

#[test]
fn the_git_graph_reads_a_failed_list_again_and_keeps_its_words_still() {
    run("graph-retry", &[COUNTER], async |scene, cx| {
        let folder = scene.root.join("broken");
        repository(&folder);
        commit(&folder, seconds_now(), "one");
        commit(&folder, seconds_now(), "two");
        let parent = object(&folder, "HEAD~1");
        let aside = scene.root.join("aside");
        fs::rename(&parent, &aside).unwrap();
        shows_the_watched_graph(&scene);
        reads(&scene, &folder);
        let failed = says(&scene, cx, "Could not read").await;
        let words = note(&failed).unwrap().to_owned();
        let lists_asked = || asked(&scene).iter().filter(|read| *read == "log").count();
        let before = lists_asked();
        let began = Instant::now();
        while began.elapsed() < TWO_CHECKS {
            let frame = scene.until(cx, "the next frame", |_| true).await;
            assert_eq!(note(&frame), Some(words.as_str()));
        }
        assert!(lists_asked() > before, "the failed list was not read again");
        fs::rename(&aside, &parent).unwrap();
        lists(&scene, cx, &["two", "one"]).await;
    });
}

#[test]
fn a_hidden_git_graph_runs_no_git_and_catches_up_when_shown() {
    run("graph-hidden", &[COUNTER], async |scene, cx| {
        let folder = scene.root.join("quiet");
        repository(&folder);
        commit(&folder, seconds_now(), "before hiding");
        shows_the_watched_graph(&scene);
        reads(&scene, &folder);
        lists(&scene, cx, &["before hiding"]).await;
        hide(&scene, cx, true);
        passes(&scene, cx, Duration::from_millis(300)).await;
        let before = asked(&scene);
        assert!(!before.is_empty(), "the graph's Git was not watched");
        commit(&folder, seconds_now(), "while hidden");
        passes(&scene, cx, TWO_CHECKS).await;
        assert_eq!(asked(&scene), before);
        hide(&scene, cx, false);
        lists(&scene, cx, &["while hidden", "before hiding"]).await;
    });
}

#[test]
fn the_git_graph_keeps_its_list_while_it_reads_again_and_loses_no_change() {
    run("graph-again", &[COUNTER], async |scene, cx| {
        let folder = scene.root.join("busy");
        repository(&folder);
        commit(&folder, seconds_now(), "one");
        shows_the_watched_graph(&scene);
        reads(&scene, &folder);
        lists(&scene, cx, &["one"]).await;
        let computed = scene.root.join("computed");
        fs::remove_file(&computed).unwrap();
        fs::write(scene.root.join("hold"), "").unwrap();
        commit(&folder, seconds_now(), "two");
        scene
            .until(cx, "the list being read again", |_| computed.exists())
            .await;
        let before = asked(&scene);
        let frame = passes(&scene, cx, TWO_CHECKS).await;
        assert_eq!(asked(&scene), before, "Git was asked while a read ran");
        assert_eq!(column(&frame, SUBJECT), ["one"]);
        assert_eq!(note(&frame), None);
        commit(&folder, seconds_now(), "three");
        fs::remove_file(scene.root.join("hold")).unwrap();
        lists(&scene, cx, &["three", "two", "one"]).await;
    });
}

#[test]
fn after_cancel_the_git_graph_reads_nothing_until_read_again() {
    run("graph-stopped", &[COUNTER], async |scene, cx| {
        let folder = scene.root.join("stopped");
        repository(&folder);
        commit(&folder, seconds_now(), "one");
        fs::write(scene.root.join("hold"), "").unwrap();
        shows_the_watched_graph(&scene);
        reads(&scene, &folder);
        scene
            .until(cx, "the list being read", |_| {
                scene.root.join("computed").exists()
            })
            .await;
        let frame = offers(&scene, cx, "cancel").await;
        scene.press(cx, &frame, Role::VesselPart, "cancel");
        offers(&scene, cx, "read-again").await;
        fs::remove_file(scene.root.join("hold")).unwrap();
        let before = asked(&scene);
        commit(&folder, seconds_now(), "two");
        let frame = passes(&scene, cx, TWO_CHECKS).await;
        assert_eq!(asked(&scene), before);
        assert_eq!(column(&frame, SUBJECT), Vec::<&str>::new());
        scene.press(cx, &frame, Role::VesselPart, "read-again");
        lists(&scene, cx, &["two", "one"]).await;
    });
}

#[test]
fn the_git_graph_stays_scrolled_where_it_is_when_it_reads_again() {
    run("graph-scroll", &[COUNTER], async |scene, cx| {
        let folder = scene.root.join("long");
        repository(&folder);
        let began = seconds_now() - 100;
        for number in 0..60 {
            commit(&folder, began + number, &format!("commit {number}"));
        }
        shows_the_shipped_graph(&scene);
        reads(&scene, &folder);
        scene
            .until(cx, "the long list", |frame| {
                top_row(frame) == Some((0, "commit 59"))
            })
            .await;
        scene.scroll(cx, point(px(200.), px(300.)), -480.);
        let frame = scene
            .until(cx, "the list scrolling down", |frame| {
                top_row(frame).is_some_and(|(row, _)| row >= 10)
            })
            .await;
        let (row, subject) = top_row(&frame).unwrap();
        commit(&folder, seconds_now(), "the newest");
        let frame = scene
            .until(cx, "the rows moving down by one", |frame| {
                top_row(frame).is_some_and(|(_, shown)| shown != subject)
            })
            .await;
        assert_eq!(top_row(&frame).map(|(row, _)| row), Some(row));
    });
}

#[test]
fn the_git_graph_lists_a_commit_made_on_no_branch() {
    run("graph-detached", &[COUNTER], async |scene, cx| {
        let folder = scene.root.join("detached");
        repository(&folder);
        commit(&folder, seconds_now(), "on a branch");
        shows_the_shipped_graph(&scene);
        reads(&scene, &folder);
        lists(&scene, cx, &["on a branch"]).await;
        git(&folder, seconds_now(), &["switch", "-q", "--detach"]);
        commit(&folder, seconds_now(), "on no branch");
        lists(&scene, cx, &["on no branch", "on a branch"]).await;
    });
}

#[test]
fn a_damaged_branch_holds_back_neither_the_ages_nor_a_later_change() {
    run("graph-damaged", &[COUNTER], async |scene, cx| {
        let folder = scene.root.join("damaged");
        repository(&folder);
        let began = seconds_now();
        commit(&folder, began - 52, "one");
        damage_a_branch(&folder);
        shows_the_shipped_graph(&scene);
        reads(&scene, &folder);
        reads_as(&scene, cx, &["now"]).await;
        reads_as(&scene, cx, &["1m"]).await;
        let tree = ["commit-tree", "-p", "HEAD", "-m", "two", "HEAD^{tree}"];
        let two = git(&folder, began, &tree);
        git(
            &folder,
            seconds_now(),
            &["update-ref", "refs/heads/later", &two],
        );
        lists(&scene, cx, &["two", "one"]).await;
    });
}

#[test]
fn the_git_graph_draws_nothing_again_while_what_it_shows_is_the_same() {
    run("graph-still", &[COUNTER], async |scene, cx| {
        let [damaged, empty, plain] =
            ["damaged", "empty", "plain"].map(|name| scene.root.join(name));
        repository(&damaged);
        commit(&damaged, seconds_now() - 3600, "one");
        damage_a_branch(&damaged);
        repository(&empty);
        fs::create_dir(&plain).unwrap();
        shows_the_watched_graph(&scene);
        for (folder, shows) in [
            (damaged, "one"),
            (empty, "No commits yet"),
            (plain, "not a git repository"),
        ] {
            let shown = |frame: &Frame| {
                let words = column(frame, SUBJECT).join(" ") + note(frame).unwrap_or_default();
                let draws = label(frame, Role::VesselPart, "draws").map(str::to_owned);
                (words, draws)
            };
            reads(&scene, &folder);
            let first = scene
                .until(cx, &format!("the graph showing {shows}"), |frame| {
                    shown(frame).0.contains(shows)
                })
                .await;
            let before = asked(&scene);
            let began = Instant::now();
            while began.elapsed() < TWO_CHECKS {
                let frame = scene.until(cx, "the next frame", |_| true).await;
                assert_eq!(shown(&frame), shown(&first));
            }
            let since = &asked(&scene)[before.len()..];
            assert!(since.iter().any(|read| read == "log"), "{shows}: {since:?}");
        }
    });
}

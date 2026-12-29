use super::{COUNTER, Scene, label, run};
use gpui::AsyncApp;
use std::{
    fs,
    path::Path,
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use voyager_contract::inspection::{Frame, Role};

const IMPORTED: &str = "output, read } from \"vessel\";";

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
    let watcher = scene.root.join("git.sh");
    let asked = scene.root.join("asked");
    fs::write(
        &watcher,
        format!("echo \"$1\" >> '{}'\nexec git \"$@\"\n", asked.display()),
    )
    .unwrap();
    let main = scene.root.join(COUNTER.folder).join("main.js");
    let shipped = fs::read_to_string(&main).unwrap();
    let watched = shipped.replace(
        IMPORTED,
        &format!(
            "output, read as run }} from \"vessel\";\n\
             const read = (_, args, where) => run(\"sh\", [\"{}\", ...args], where);",
            watcher.display()
        ),
    );
    assert_ne!(watched, shipped, "the graph's import of read moved");
    fs::write(main, watched).unwrap();
}

fn asked(scene: &Scene, command: &str) -> usize {
    fs::read_to_string(scene.root.join("asked"))
        .map_or(0, |all| all.lines().filter(|line| *line == command).count())
}

fn seconds_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn commit(repository: &Path, seconds: u64, subject: &str) {
    let date = format!("{seconds} +0000");
    let status = Command::new("git")
        .arg("-C")
        .arg(repository)
        .args(["commit", "-q", "--allow-empty", "-m", subject])
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Fixture Author")
        .env("GIT_AUTHOR_EMAIL", "author@example.invalid")
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_NAME", "Fixture Author")
        .env("GIT_COMMITTER_EMAIL", "author@example.invalid")
        .env("GIT_COMMITTER_DATE", &date)
        .status()
        .unwrap();
    assert!(status.success());
}

fn ages(frame: &Frame) -> Vec<&str> {
    (0..)
        .map_while(|row| label(frame, Role::VesselPart, &format!("commit-{row}")))
        .filter_map(|row| row.rsplit('\t').next())
        .collect()
}

async fn reads_as(scene: &Scene, cx: &mut AsyncApp, expected: &[&str]) {
    scene
        .until(cx, &format!("the ages reading {expected:?}"), |frame| {
            ages(frame) == expected
        })
        .await;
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
        assert_eq!(ages(&frame), ["now", "1m"]);
        assert_eq!(asked(&scene, "log"), 1);
    });
}

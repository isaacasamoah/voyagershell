use super::{COUNTER, Scene, label, run};
use gpui::AsyncApp;
use std::{fs, path::Path, process::Command};
use voyager_contract::inspection::{Frame, Role};

fn shows_the_shipped_graph(scene: &Scene) {
    let folder = scene.root.join(COUNTER.folder);
    for file in crate::shipped::files() {
        if let Some(name) = file.path.strip_prefix("vessels/git-graph/") {
            fs::write(folder.join(name), file.bytes).unwrap();
        }
    }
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

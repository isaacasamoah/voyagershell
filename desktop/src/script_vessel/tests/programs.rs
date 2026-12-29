use super::{COUNTER, PATIENCE, Scene, Script, run};
use gpui::AsyncApp;
use std::{
    fs,
    time::{Duration, Instant},
};
use voyager_contract::inspection::Role;

const CALLS: &str = "import { cancel, folder, output, read } from 'vessel';";
const SAID: &str = "${this.said ?? 'waiting'}";
const CLICK: &str = "this.count += 1; if (this.id) cancel(this.id); cx.notify();";

fn reading(init: &'static str) -> Script {
    Script {
        word: SAID,
        top: CALLS,
        init,
        click: CLICK,
        ..COUNTER
    }
}

fn asking(program: &str, args: &str, then: &str) -> Script {
    let init = format!(
        "const id = read('{program}', {args}, folder());
         cx.spawn(async (cx) => {{
           const {{ output: text, error, end }} = await output(id);
           this.said = {then};
           cx.notify();
         }});"
    );
    reading(init.leak())
}

fn sleeping() -> Script {
    reading("read('sh', ['-c', 'echo $$ > pid; exec sleep 100'], folder());")
}

async fn started(scene: &Scene, cx: &mut AsyncApp) -> String {
    let written = scene.root.join("pid");
    scene
        .until(cx, "the program writing its id", |_| {
            fs::read_to_string(&written).is_ok_and(|pid| pid.ends_with('\n'))
        })
        .await;
    let pid = fs::read_to_string(&written).unwrap().trim().to_owned();
    assert!(alive(&pid), "the program is not running");
    pid
}

fn alive(pid: &str) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        let state = stat.rsplit(')').next().unwrap().trim_start();
        !state.starts_with(['Z', 'X'])
    })
}

async fn stops(scene: &Scene, cx: &mut AsyncApp, pid: &str) {
    scene.until(cx, "the program ending", |_| !alive(pid)).await;
}

#[test]
fn a_script_reads_a_program_in_its_vessels_folder() {
    let script = asking(
        "sh",
        "['-c', 'basename \"$(pwd)\"; echo why >&2; exit 4']",
        "`${text.trim()} ${error.trim()} ${end.state} ${end.code}`",
    );
    run("reads", &[script], async |scene, cx| {
        let folder = scene.root.file_name().unwrap().to_str().unwrap().to_owned();
        scene
            .shows(cx, "counter", &format!("{folder} why exited 4 0"))
            .await;
    });
}

#[test]
fn every_one_of_44146_lines_of_a_read_arrives() {
    let script = asking(
        "seq",
        "['44146']",
        "`${text.split('\\n').length - 1} ${text.split('\\n')[44145]}`",
    );
    run("lines", &[script], async |scene, cx| {
        scene.shows(cx, "counter", "44146 44146 0").await;
    });
}

#[test]
fn a_program_that_cannot_start_answers_the_output_with_why() {
    let script = asking(
        "no-such-program",
        "[]",
        "`${end.state}: ${end.why}${text}${error}`",
    );
    run("absent", &[script], async |scene, cx| {
        let said = "not-started: No program named no-such-program is on your PATH 0";
        scene.shows(cx, "counter", said).await;
    });
}

#[test]
fn an_id_that_read_never_returned_rejects() {
    let script = reading(
        "cx.spawn(async (cx) => {
           try {
             await output('read-7');
             this.said = 'answered';
           } catch (thrown) {
             this.said = thrown.message;
           }
           cx.notify();
         });",
    );
    run("unknown-id", &[script], async |scene, cx| {
        let said = "`vessel.output`: No output waits under read-7 0";
        scene.shows(cx, "counter", said).await;
    });
}

#[test]
fn a_script_that_waits_for_a_read_still_answers_a_click() {
    let script = asking(
        "sh",
        "['-c', 'i=0; while [ ! -e go ] && [ $i -lt 200 ]; do sleep 0.05; i=$((i+1)); done']",
        "end.state",
    );
    run("waiting", &[script], async |scene, cx| {
        let frame = scene.shows(cx, "counter", "waiting 0").await;
        scene.press(cx, &frame, Role::VesselPart, "counter-press");
        scene.shows(cx, "counter", "waiting 1").await;
        fs::write(scene.root.join("go"), "").unwrap();
        scene.shows(cx, "counter", "exited 1").await;
    });
}

#[test]
fn a_cancelled_read_answers_the_script_that_waits_for_it() {
    let script = reading(
        "this.id = read('sh', ['-c', 'echo $$ > pid; echo so far; exec sleep 100'], folder());
         cx.spawn(async (cx) => {
           const { output: text, end } = await output(this.id);
           this.said = `${text.trim()}, ${end.state}: ${end.why}`;
           cx.notify();
         });",
    );
    run("cancel", &[script], async |scene, cx| {
        let pid = started(&scene, cx).await;
        let frame = scene.shows(cx, "counter", "waiting 0").await;
        scene.press(cx, &frame, Role::VesselPart, "counter-press");
        scene
            .shows(cx, "counter", "so far, stopped: Cancelled 1")
            .await;
        stops(&scene, cx, &pid).await;
    });
}

#[test]
fn a_closed_vessel_stops_its_read() {
    run("closed", &[sleeping()], async |scene, cx| {
        let pid = started(&scene, cx).await;
        scene.stage.update(cx, |stage, cx| {
            stage.vessels.clear();
            cx.notify();
        });
        stops(&scene, cx, &pid).await;
    });
}

#[test]
fn a_saved_edit_stops_the_read_of_the_version_it_replaces() {
    run("edited", &[sleeping()], async |scene, cx| {
        let pid = started(&scene, cx).await;
        scene.save(Script {
            word: "two",
            ..COUNTER
        });
        scene.shows(cx, "counter", "two").await;
        stops(&scene, cx, &pid).await;
    });
}

#[test]
fn a_version_that_cannot_start_stops_its_read() {
    let failing = Script {
        render: "const end = Date.now() + 700; while (Date.now() < end);
                 throw Error('broken on purpose');",
        ..sleeping()
    };
    run("candidate", &[COUNTER], async move |scene, cx| {
        scene.shows(cx, "counter", "one").await;
        scene.save(failing);
        scene.says(cx, "counter", "broken on purpose").await;
        let written = fs::read_to_string(scene.root.join("pid")).unwrap();
        stops(&scene, cx, written.trim()).await;
    });
}

#[test]
fn quitting_the_app_stops_every_read() {
    run("quit", &[sleeping()], async |scene, cx| {
        let pid = started(&scene, cx).await;
        cx.update(|cx| cx.shutdown());
        let asked = Instant::now();
        while alive(&pid) {
            assert!(asked.elapsed() < PATIENCE, "the program outlived the app");
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
    });
}

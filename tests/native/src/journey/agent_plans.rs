use super::adopted_terminals::typed;
use super::quit_and_restore::voyager_ask;
use super::vessels_placed_by_agents::terminal_of;
use super::{Cases, Verdict, cases};
use crate::inspection::Target;
use crate::native::{Native, Terminal, vessels};
use crate::sandbox::PROJECT;
use crate::system::until;
use crate::x11::Key;
use anyhow::{Context as _, Result};
use serde::Serialize;
use serde_json::Value;
use std::{fs, io::ErrorKind};
use voyager_contract::{Placement, socket::SocketRequest};

cases! {
    KindlessEntry serves Principle::EveryEffectIsKnown => "an-entry-with-no-kind-is-refused-and-nothing-is-saved",
    ClaimedSender serves Principle::AuthorityIsThePersons => "an-entry-cannot-claim-another-sender",
    UnprovenTick serves Principle::EveryEffectIsKnown => "a-tick-without-proof-is-refused-and-nothing-is-saved",
    DroppedItem serves Principle::EveryEffectIsKnown => "a-dropped-item-stays-listed-with-its-reason",
    Restart serves Principle::WorkIsNeverLost => "a-finished-plan-reads-the-same-after-a-restart",
    Resubmitted serves Principle::EveryEffectIsKnown => "a-plan-sent-again-without-an-item-shows-it-as-dropped",
    KeptTick serves Principle::WorkIsNeverLost => "a-done-item-left-out-of-a-second-send-stays-done",
    OlderOpenPlan serves Principle::WorkIsNeverLost => "an-open-plan-stays-listed-when-a-later-one-finishes",
    WorkAfterFinish serves Principle::EveryEffectIsKnown => "an-item-reopened-after-the-finish-opens-the-plan-again",
    StartedAgain serves Principle::WorkIsNeverLost => "a-tick-stays-readable-when-another-agent-starts-the-item-again";
    "a-dropped-item-stays-listed-with-its-reason" needs "a-tick-without-proof-is-refused-and-nothing-is-saved",
    "a-finished-plan-reads-the-same-after-a-restart" needs "a-dropped-item-stays-listed-with-its-reason",
}

pub const CONTROL: Case = Case::Restart;

const KINDLESS: &str = r#"{"id":"nameless","title":"No kind","items":[]}"#;
const CLAIMED: &str =
    r#"{"kind":"plan","id":"claimed","title":"Claimed","items":[],"from":"voyager"}"#;
const PLAN: &str = r#"{"kind":"plan","id":"graph","title":"Git graph","items":[{"id":"proofs","text":"Two proofs"},{"id":"limits","text":"Script limits"},{"id":"docs","text":"Example docs"},{"id":"review","text":"Ask for review"}]}"#;
const UNPROVEN: &str = r#"{"kind":"step","plan":"graph","item":"proofs","now":{"is":"done"}}"#;
const CHECKED: &str = r#"{"kind":"step","plan":"graph","item":"proofs","now":{"is":"done","proof":[{"kind":"ran","command":"cargo test","exit":0}]}}"#;
const UNCHECKED: &str = r#"{"kind":"step","plan":"graph","item":"limits","now":{"is":"done","proof":[{"kind":"unchecked","why":"No display here"}]}}"#;
const DROP: &str =
    r#"{"kind":"change","plan":"graph","drop":[{"item":"docs","why":"Moved to round two"}]}"#;
const FINISH: &str = r#"{"kind":"finish","plan":"graph"}"#;
const NOTES: &str = r#"{"kind":"plan","id":"notes","title":"Release notes","items":[{"id":"draft","text":"Draft them"},{"id":"post","text":"Post them"}]}"#;
const NOTES_AGAIN: &str = r#"{"kind":"plan","id":"notes","title":"Release notes","items":[{"id":"draft","text":"Draft them"}]}"#;

const RELEASE: &str = r#"{"kind":"plan","id":"release","title":"Release","items":[{"id":"build","text":"Build it"},{"id":"tag","text":"Tag it"}]}"#;
const BUILT: &str = r#"{"kind":"step","plan":"release","item":"build","now":{"is":"done","proof":[{"kind":"ran","command":"cargo build","exit":0}]}}"#;
const RELEASE_AGAIN: &str =
    r#"{"kind":"plan","id":"release","title":"Release","items":[{"id":"tag","text":"Tag it"}]}"#;
const LONG: &str =
    r#"{"kind":"plan","id":"long","title":"Long work","items":[{"id":"all","text":"All of it"}]}"#;
const SHORT: &str = r#"{"kind":"plan","id":"short","title":"Short work","items":[{"id":"bit","text":"A bit of it"}]}"#;
const SHORT_FINISH: &str = r#"{"kind":"finish","plan":"short"}"#;
const SPEED: &str = r#"{"kind":"plan","id":"speed","title":"Speed","items":[{"id":"draw","text":"Draw in a second"}]}"#;
const DRAWN: &str = r#"{"kind":"step","plan":"speed","item":"draw","now":{"is":"done","proof":[{"kind":"seen","what":"0.4 s"}]}}"#;
const SPEED_FINISH: &str = r#"{"kind":"finish","plan":"speed"}"#;
const REOPENED: &str = r#"{"kind":"step","plan":"speed","item":"draw","now":{"is":"reopened","why":"It broke on main"}}"#;
const MERGE: &str = r#"{"kind":"plan","id":"merge","title":"Merge","items":[{"id":"tests","text":"Run the tests"}]}"#;
const TESTED: &str = r#"{"kind":"step","plan":"merge","item":"tests","now":{"is":"done","proof":[{"kind":"ran","command":"cargo test","exit":0}]}}"#;
const STARTED: &str = r#"{"kind":"step","plan":"merge","item":"tests","now":{"is":"started"}}"#;

#[derive(Debug, Serialize)]
struct Ran {
    command: String,
    code: u32,
    output: String,
    seconds: String,
}

#[derive(Debug, Serialize)]
struct Read {
    ran: Ran,
    picture: Option<Vec<String>>,
}

impl Read {
    fn holds(&self, wanted: &str) -> bool {
        self.picture
            .as_ref()
            .is_some_and(|lines| lines.iter().any(|line| line == wanted))
    }

    fn empty(&self) -> bool {
        self.picture.as_ref().is_some_and(Vec::is_empty)
    }
}

fn run(terminal: &Terminal, native: &Native, name: &str, command: &str) -> Result<Ran> {
    typed(
        terminal,
        native,
        &format!(
            "{{ time {command} >{PROJECT}/{name}.out 2>&1; }} 2>{PROJECT}/{name}.time; echo {name}-exit=$?"
        ),
    )?;
    let marker = format!("{name}-exit=");
    let code = until(&format!("the exit code of {name}"), || {
        Ok(terminal
            .screen(native)?
            .split(&marker)
            .skip(1)
            .find_map(|after| after.chars().next()?.to_digit(10)))
    })?;
    let written = native.system.evidence.join("home/project");
    let kept = |suffix: &str| fs::read_to_string(written.join(format!("{name}.{suffix}")));
    Ok(Ran {
        command: command.to_owned(),
        code,
        output: kept("out")?,
        seconds: kept("time")?.trim().to_owned(),
    })
}

fn send(terminal: &Terminal, native: &Native, name: &str, entry: &str) -> Result<Ran> {
    run(terminal, native, name, &format!("voyager send '{entry}'"))
}

fn read(terminal: &Terminal, native: &Native, name: &str, plan: &str) -> Result<Read> {
    let ran = run(terminal, native, name, &format!("voyager agents {plan}"))?;
    let picture = serde_json::from_str::<Value>(&ran.output)
        .ok()
        .and_then(|reply| serde_json::from_value(reply["picture"].clone()).ok());
    Ok(Read { ran, picture })
}

fn recorded(native: &Native) -> Result<usize> {
    let months = match fs::read_dir(native.system.evidence.join("profile/record")) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(0),
        months => months?,
    };
    let mut lines = 0;
    for month in months {
        lines += fs::read_to_string(month?.path())?.lines().count();
    }
    Ok(lines)
}

fn called(placed: &Placement) -> String {
    format!("{} ({})", placed.name, placed.vessel.0)
}

fn beside(native: &mut Native, terminal: &Terminal) -> Result<(Terminal, String)> {
    let known = native.observe("the workspace at rest", |seen| Some(seen.document.clone()))?;
    terminal.focus(native)?;
    native.press(Key::Char('o').ctrl().shift())?;
    native.click(&Target::worker("terminal"))?;
    let new = native.observe("a second shell drawn beside the first", |seen| {
        vessels(seen.document)
            .find(|placed| vessels(&known).all(|before| before.id != placed.id))
            .filter(|placed| seen.shows(&Target::terminal(&placed.id)))
            .cloned()
    })?;
    Ok((Terminal::bind(native, &new.id)?, called(&new)))
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let terminal = Terminal::first(native)?;
    let (_, layout) = native.document()?.context("The app saved no layout")?;
    let shell = vessels(&layout)
        .find(|placed| &placed.id == terminal.placement())
        .context("The layout does not hold the first terminal")?;
    let owner = called(shell);
    let address =
        terminal_of(&layout, terminal.placement()).context("The first Vessel has no terminal")?;
    typed(&terminal, native, "TIMEFORMAT=%3R")?;

    cases.check(native, Case::KindlessEntry, |native| {
        let sent = send(&terminal, native, "kindless", KINDLESS)?;
        let listed = read(&terminal, native, "after-kindless", "")?;
        let saved = recorded(native)?;
        Verdict::new()
            .expect("the record holds no entry that has no kind", saved == 0)
            .expect("voyager agents shows no plan after it", listed.empty())
            .expect(
                "an entry with no kind exits 1 and says nothing was sent",
                sent.code == 1
                    && sent.output.contains("kind")
                    && sent.output.contains("Nothing was sent"),
            )
            .observed("sent", &sent)?
            .observed("listed", &listed)?
            .observed("saved", saved)
    })?;

    cases.check(native, Case::ClaimedSender, |native| {
        let sent = send(&terminal, native, "claimed", CLAIMED)?;
        let listed = read(&terminal, native, "after-claimed", "")?;
        let saved = recorded(native)?;
        Verdict::new()
            .expect("voyager agents lists no plan as Voyager's", listed.empty())
            .expect(
                "the record holds no entry that names its sender",
                saved == 0,
            )
            .expect(
                "an entry that names its sender exits 1 and says nothing was sent",
                sent.code == 1
                    && sent.output.contains("from")
                    && sent.output.contains("Nothing was sent"),
            )
            .observed("sent", &sent)?
            .observed("listed", &listed)?
            .observed("saved", saved)
    })?;

    cases.check(native, Case::UnprovenTick, |native| {
        let plan = send(&terminal, native, "plan", PLAN)?;
        let before = recorded(native)?;
        let tick = send(&terminal, native, "unproven", UNPROVEN)?;
        let after = recorded(native)?;
        let shown = read(&terminal, native, "after-unproven", "graph")?;
        Verdict::new()
            .expect(
                "the record holds no entry for the tick without proof",
                after == before,
            )
            .expect(
                "the item ticked without proof stays open",
                shown.holds("  open: Two proofs (proofs)"),
            )
            .expect(
                "a tick without proof exits 1 and names the missing proof",
                tick.code == 1
                    && tick.output.contains("proof")
                    && tick.output.contains("Nothing was sent"),
            )
            .expect(
                "the shell's own plan is taken and read under its Vessel",
                plan.code == 0 && shown.holds(&format!("{owner}: Git graph (graph), 0 of 4 done")),
            )
            .observed("plan", &plan)?
            .observed("tick", &tick)?
            .observed("shown", &shown)?
            .observed("saved", [before, after])
    })?;

    cases.check(native, Case::DroppedItem, |native| {
        let checked = send(&terminal, native, "checked", CHECKED)?;
        let unchecked = send(&terminal, native, "unchecked", UNCHECKED)?;
        let dropped = send(&terminal, native, "dropped", DROP)?;
        let shown = read(&terminal, native, "after-drop", "graph")?;
        Verdict::new()
            .expect(
                "the dropped item stays listed with its reason",
                shown.holds("  dropped: Example docs (docs). Moved to round two"),
            )
            .expect(
                "one tick reads as done with its proof and the other as not checked",
                shown.holds("  done: Two proofs (proofs). Ran cargo test, exit 0")
                    && shown.holds("  done, not checked: Script limits (limits). No display here"),
            )
            .expect(
                "the plan line counts what was done, not checked and dropped",
                shown.holds(&format!(
                    "{owner}: Git graph (graph), 2 of 3 done, 1 not checked, 1 dropped"
                )),
            )
            .expect(
                "the three entries exit 0",
                [&checked, &unchecked, &dropped]
                    .iter()
                    .all(|ran| ran.code == 0),
            )
            .observed("sent", [&checked, &unchecked, &dropped])?
            .observed("shown", &shown)
    })?;

    cases.check(native, Case::Restart, |native| {
        let finish = send(&terminal, native, "finish", FINISH)?;
        let before = read(&terminal, native, "before", "graph")?;
        let all_before = read(&terminal, native, "all-before", "")?;
        native.close()?;
        native.launch()?;
        until("the relaunched app answering the shell's socket", || {
            Ok(voyager_ask(native, &address, &SocketRequest::Status)
                .ok()
                .map(drop))
        })?;
        let after = read(&terminal, native, "after", "graph")?;
        let all_after = read(&terminal, native, "all-after", "")?;
        let saved = recorded(native)?;
        Verdict::new()
            .expect(
                "voyager agents prints the same lines after a restart",
                before.picture.is_some()
                    && after.picture == before.picture
                    && all_after.picture == all_before.picture,
            )
            .expect(
                "the finished plan shows the open item as never done",
                finish.code == 0
                    && after.holds("  never done: Ask for review (review)")
                    && after.holds(&format!(
                        "{owner}: Git graph (graph), 2 of 3 done, 1 not checked, 1 never done, 1 dropped, finished"
                    )),
            )
            .expect("the record holds the five entries that were taken", saved == 5)
            .observed("finish", &finish)?
            .observed("before", &before)?
            .observed("after", &after)?
            .observed("all before", &all_before)?
            .observed("all after", &all_after)?
            .observed("saved", saved)
    })?;

    cases.check(native, Case::Resubmitted, |native| {
        let first = send(&terminal, native, "notes", NOTES)?;
        let again = send(&terminal, native, "notes-again", NOTES_AGAIN)?;
        let shown = read(&terminal, native, "after-notes", "notes")?;
        Verdict::new()
            .expect(
                "the item left out of the second send is listed as dropped",
                shown.holds("  dropped: Post them (post). No reason given"),
            )
            .expect(
                "the item sent again stays open",
                shown.holds("  open: Draft them (draft)"),
            )
            .expect("both sends exit 0", first.code == 0 && again.code == 0)
            .observed("sent", [&first, &again])?
            .observed("shown", &shown)
    })?;

    cases.check(native, Case::KeptTick, |native| {
        let sent = [
            send(&terminal, native, "release", RELEASE)?,
            send(&terminal, native, "built", BUILT)?,
            send(&terminal, native, "release-again", RELEASE_AGAIN)?,
        ];
        let shown = read(&terminal, native, "after-release", "release")?;
        Verdict::new()
            .expect(
                "the done item left out of the second send stays done with its proof",
                shown.holds("  done: Build it (build). Ran cargo build, exit 0"),
            )
            .expect(
                "the plan line still counts it as done",
                shown.holds(&format!("{owner}: Release (release), 1 of 2 done")),
            )
            .expect(
                "the three entries exit 0",
                sent.iter().all(|ran| ran.code == 0),
            )
            .observed("sent", &sent)?
            .observed("shown", &shown)
    })?;

    cases.check(native, Case::OlderOpenPlan, |native| {
        let sent = [
            send(&terminal, native, "long", LONG)?,
            send(&terminal, native, "short", SHORT)?,
            send(&terminal, native, "short-finish", SHORT_FINISH)?,
        ];
        let listed = read(&terminal, native, "after-short", "")?;
        let short = read(&terminal, native, "short-shown", "short")?;
        Verdict::new()
            .expect(
                "voyager agents lists the open plan sent before the finished one",
                listed.holds(&format!("{owner}: Long work (long), 0 of 1 done")),
            )
            .expect(
                "the later plan reads as finished",
                short.holds(&format!(
                    "{owner}: Short work (short), 0 of 1 done, 1 never done, finished"
                )),
            )
            .expect(
                "the three entries exit 0",
                sent.iter().all(|ran| ran.code == 0),
            )
            .observed("sent", &sent)?
            .observed("listed", &listed)?
            .observed("short", &short)
    })?;

    cases.check(native, Case::WorkAfterFinish, |native| {
        let sent = [
            send(&terminal, native, "speed", SPEED)?,
            send(&terminal, native, "drawn", DRAWN)?,
            send(&terminal, native, "speed-finish", SPEED_FINISH)?,
            send(&terminal, native, "reopened", REOPENED)?,
        ];
        let shown = read(&terminal, native, "after-reopened", "speed")?;
        Verdict::new()
            .expect(
                "the item reopened after the finish reads as reopened with its reason",
                shown.holds(
                    "  reopened: Draw in a second (draw). It broke on main. Ticked earlier: Saw 0.4 s",
                ),
            )
            .expect(
                "the plan line no longer says finished",
                shown.holds(&format!("{owner}: Speed (speed), 0 of 1 done")),
            )
            .expect(
                "the four entries exit 0",
                sent.iter().all(|ran| ran.code == 0),
            )
            .observed("sent", &sent)?
            .observed("shown", &shown)
    })?;

    cases.check(native, Case::StartedAgain, |native| {
        let ticked = [
            send(&terminal, native, "merge", MERGE)?,
            send(&terminal, native, "tested", TESTED)?,
        ];
        let (second, helper) = beside(native, &terminal)?;
        typed(&second, native, "TIMEFORMAT=%3R")?;
        let started = send(&second, native, "started", STARTED)?;
        let shown = read(&terminal, native, "after-started", "merge")?;
        Verdict::new()
            .expect(
                "the item that another shell started again still shows the first shell's tick",
                shown.holds(&format!(
                    "  started: Run the tests (tests). Started by {helper}. Ticked earlier: Ran cargo test, exit 0"
                )),
            )
            .expect(
                "the plan line counts the item as open",
                shown.holds(&format!("{owner}: Merge (merge), 0 of 1 done")),
            )
            .expect(
                "the three entries exit 0",
                ticked.iter().chain([&started]).all(|ran| ran.code == 0),
            )
            .observed("ticked", &ticked)?
            .observed("started", &started)?
            .observed("shown", &shown)
    })
}

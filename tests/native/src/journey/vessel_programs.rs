use super::layout::born;
use super::vessel_packages::{made, open_picker};
use super::{Cases, Verdict, cases};
use crate::inspection::Target;
use crate::native::{Native, Seen, Terminal, fleets, vessels};
use crate::sandbox::PROJECT;
use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use voyager_contract::{Axis, Layout, PlacementId, RenameTarget, Split, VesselId};

cases! {
    Starts => "a-script-starts-a-program-and-lists-it-as-running",
    Survives serves Principle::ProgramsOutliveViews => "a-started-program-outlives-the-app-and-has-run-once",
    Shows serves Principle::AuthorityIsThePersons => "show-places-the-programs-terminal-and-a-typed-answer-ends-it",
    Opens => "open-terminal-opens-in-the-folder-beside-a-maximized-vessel",
    Forgets => "a-forgotten-program-leaves-the-list-after-its-end",
    Closing serves Principle::ProgramsOutliveViews => "closing-the-vessel-ends-its-reading-and-keeps-its-program";
    "a-started-program-outlives-the-app-and-has-run-once" needs "a-script-starts-a-program-and-lists-it-as-running",
    "show-places-the-programs-terminal-and-a-typed-answer-ends-it" needs "a-started-program-outlives-the-app-and-has-run-once",
    "open-terminal-opens-in-the-folder-beside-a-maximized-vessel" needs "show-places-the-programs-terminal-and-a-typed-answer-ends-it",
    "a-forgotten-program-leaves-the-list-after-its-end" needs "open-terminal-opens-in-the-folder-beside-a-maximized-vessel",
    "closing-the-vessel-ends-its-reading-and-keeps-its-program" needs "a-forgotten-program-leaves-the-list-after-its-end",
}

pub const CONTROL: Case = Case::Survives;

const TYPE: &str = "programs";

struct Scripted {
    vessel: VesselId,
    placement: PlacementId,
}

fn part(key: &str) -> Target {
    Target::vessel_part(key)
}

fn says(native: &Native, key: &str, words: &str) -> bool {
    native
        .observe(&format!("the script saying {words:?}"), |seen| {
            (seen.label(&part(key)) == Some(words)).then_some(())
        })
        .is_ok()
}

fn press(native: &Native, key: &str, answer: &str) -> bool {
    native.click(&part(key)).is_ok() && says(native, "said", answer)
}

fn written(name: &str) -> String {
    fs::read_to_string(Path::new(PROJECT).join(name)).unwrap_or_default()
}

fn layout(native: &Native) -> Result<Layout> {
    let (_, layout) = native
        .document()?
        .context("The layout document is missing")?;
    Ok(layout)
}

fn root(layout: &Layout, placement: &PlacementId) -> Option<Split> {
    let fleet =
        fleets(layout).find(|fleet| fleet.placements.iter().any(|item| &item.id == placement))?;
    fleet.root.clone()
}

fn leaf(split: &Split, wanted: &PlacementId) -> bool {
    matches!(split, Split::Leaf { placement } if placement == wanted)
}

fn beside(split: &Split, left: &PlacementId, right: &PlacementId) -> bool {
    match split {
        Split::Leaf { .. } => false,
        Split::Branch {
            axis,
            first,
            second,
            ..
        } => {
            (*axis == Axis::Horizontal && leaf(first, left) && leaf(second, right))
                || beside(first, left, right)
                || beside(second, left, right)
        }
    }
}

fn without(split: &Split, gone: &PlacementId) -> Option<Split> {
    match split {
        Split::Leaf { placement } => (placement != gone).then(|| split.clone()),
        Split::Branch {
            axis,
            share,
            first,
            second,
        } => match (without(first, gone), without(second, gone)) {
            (Some(first), Some(second)) => Some(Split::Branch {
                axis: *axis,
                share: *share,
                first: Box::new(first),
                second: Box::new(second),
            }),
            (first, second) => first.or(second),
        },
    }
}

fn placed(native: &Native, before: &Layout) -> Result<PlacementId> {
    native.observe("the new terminal drawn", |seen: &Seen| {
        let new = born(vessels(before), vessels(seen.document), |item| &item.id);
        let new = &new.first()?.id;
        seen.shows(&Target::terminal(new)).then(|| new.clone())
    })
}

fn started(native: &Native, vessel: &VesselId) -> Result<Vec<Value>> {
    let listed = native.system.rpc(
        "terminal.list",
        json!({"all":true, "labels":{"voyager-vessel": vessel.0}}),
    )?;
    Ok(listed["terminals"].as_array().cloned().unwrap_or_default())
}

fn live(native: &Native, vessel: &VesselId) -> Result<usize> {
    let listed = started(native, vessel)?;
    Ok(listed.iter().filter(|item| item["state"] == "live").count())
}

fn hover_name(native: &Native, placement: &PlacementId) -> Result<()> {
    native.hover(&Target::name(&RenameTarget::Vessel {
        id: placement.clone(),
    }))
}

fn alive(pid: &str) -> bool {
    !pid.is_empty() && Path::new("/proc").join(pid).join("cmdline").exists()
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let terminal = Terminal::first(native)?;
    let before = layout(native)?;
    let Some(script) = cases.make(native, Case::Starts, |native| {
        open_picker(native, &terminal)?;
        native.click(&Target::create_manifest(TYPE))?;
        let vessel = made(native, &before, TYPE, |_| part("programs"))?;
        let drawn = layout(native)?;
        let placement = vessels(&drawn)
            .find(|item| item.vessel == vessel)
            .map(|item| item.id.clone())
            .context("The script Vessel has no placement")?;
        let empty = says(native, "programs", "[] ended 0");
        let start = press(native, "start", "started running");
        let listed = says(native, "programs", "[running] ended 0");
        native.observe("the program's first line", |_| {
            (written("ran") == "ran\n").then_some(())
        })?;
        let running = live(native, &vessel)?;
        let verdict = Verdict::new()
            .expect("a new script Vessel lists no program", empty)
            .expect("start answers that the program is running", start)
            .expect("the script lists it as running", listed)
            .expect(
                "Core runs one program under the Vessel's label",
                running == 1,
            );
        Ok((verdict, Some(Scripted { vessel, placement })))
    })?
    else {
        return Ok(());
    };
    cases.check(native, Case::Survives, |native| {
        native.close()?;
        let kept = live(native, &script.vessel)?;
        native.launch()?;
        let listed = says(native, "programs", "[running] ended 0");
        native.keep_window("a-started-program-after-relaunch")?;
        Verdict::new()
            .expect("the program keeps running after the app quits", kept == 1)
            .expect("the script lists it as running after the relaunch", listed)
            .expect(
                "the program has run exactly once",
                written("ran") == "ran\n",
            )
            .observed("lines", written("ran"))
    })?;
    cases.check(native, Case::Shows, |native| {
        let before = layout(native)?;
        let shown = press(native, "show", "shown running");
        let new = placed(native, &before)?;
        let after = layout(native)?;
        let right = root(&after, &script.placement)
            .is_some_and(|split| beside(&split, &script.placement, &new));
        let program = Terminal::bind(native, &new)?;
        program.shows(native, "Continue?")?;
        native.type_text("stray")?;
        native.keep_window("show-placed-the-programs-terminal")?;
        program.line(native, "yes")?;
        let ended = says(native, "programs", "[exited] ended 1");
        Verdict::new()
            .expect("show answers that the program is running", shown)
            .expect("its terminal is placed to the right of the Vessel", right)
            .expect(
                "a typed answer ends it, and the script counts one end",
                ended,
            )
            .expect(
                "the shown terminal did not take the keyboard",
                written("answered") == "yes\n",
            )
            .observed("answered", written("answered"))
    })?;
    cases.check(native, Case::Opens, |native| {
        fs::create_dir_all(Path::new(PROJECT).join("notes"))?;
        hover_name(native, &script.placement)?;
        native.click(&Target::maximize_panel(&script.placement))?;
        native.observe("the first terminal out of sight", |seen| {
            (!seen.shows(&terminal.target())).then_some(())
        })?;
        let before = layout(native)?;
        let opened = press(native, "open", "opened");
        let new = placed(native, &before)?;
        let after = layout(native)?;
        let earlier = root(&before, &script.placement);
        let later = root(&after, &script.placement);
        let right = later
            .as_ref()
            .is_some_and(|split| beside(split, &script.placement, &new));
        let unmoved = later.as_ref().and_then(|split| without(split, &new)) == earlier;
        let program = Terminal::bind(native, &new)?;
        program.line(native, "echo folder=$(pwd)")?;
        let folder = program.printed(native, &format!("folder={PROJECT}/notes"))?;
        native.keep_window("open-terminal-beside-the-vessel")?;
        Verdict::new()
            .expect("openTerminal resolves", opened)
            .expect(
                "the terminal is drawn to the right of the maximized Vessel",
                right,
            )
            .expect("nothing else moves", unmoved)
            .expect("it is in the asked folder", folder)
            .observed("tree", json!({"before":earlier,"after":later}))
    })?;
    cases.check(native, Case::Forgets, |native| {
        let start = press(native, "start", "started running");
        let both = says(native, "programs", "[exited running] ended 1");
        let forgot = press(native, "forget", "forgot");
        let still = says(native, "programs", "[exited running] ended 1");
        let before = layout(native)?;
        let shown = press(native, "show", "shown running");
        let new = placed(native, &before)?;
        let program = Terminal::bind(native, &new)?;
        program.shows(native, "Continue?")?;
        program.line(native, "no")?;
        let gone = says(native, "programs", "[exited] ended 2");
        Ok(Verdict::new()
            .expect(
                "a second program starts beside the ended one",
                start && both && shown,
            )
            .expect("forget resolves", forgot)
            .expect("a forgotten program stays listed while it runs", still)
            .expect("it leaves the list once it has ended", gone))
    })?;
    cases.check(native, Case::Closing, |native| {
        let start = press(native, "start", "started running");
        let reading = press(native, "read", "reading");
        let pid = native.observe("the reading running", |_| {
            let pid = written("reading").trim().to_owned();
            alive(&pid).then_some(pid)
        })?;
        hover_name(native, &script.placement)?;
        native.click(&Target::close_panel(&script.placement))?;
        native.observe("the Vessel closed", |seen| {
            (!seen.shows(&part("programs"))).then_some(())
        })?;
        let ended = native
            .observe("the reading ended", |_| (!alive(&pid)).then_some(()))
            .is_ok();
        let running = live(native, &script.vessel)?;
        Ok(Verdict::new()
            .expect("a program and a reading both run", start && reading)
            .expect("closing the Vessel ends its reading", ended)
            .expect("its started program keeps running", running == 1))
    })
}

use super::manifest_vessel::TYPE;
use super::voyager_do::{Called, Voyager};
use super::{Cases, Verdict, cases};
use crate::inspection::Target;
use crate::native::{Native, Terminal, fleets, voyages};
use crate::sandbox::SECOND_PROJECT;
use crate::system::Identity;
use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use std::fs;
use voyager_contract::canvas::{Canvas, Node, Size};
use voyager_contract::{
    Action, ContentDestination, CoreTerminalId, FleetId, Layout, PlacementId, PlacementInsertion,
    PlacementOwner, Side, VesselId,
};

cases! {
    Created serves Principle::EveryEffectIsKnown => "voyager-creates-a-voyage-and-a-vessel-each-exactly-once",
    Folder => "the-new-voyages-shell-starts-in-the-voyages-folder",
    Applied serves Principle::WorkIsNeverLost => "voyagers-canvas-update-is-saved-exactly-as-proposed-and-changes-nothing-else",
    Drawn => "the-window-draws-the-updated-canvas-without-a-relaunch",
    Refused serves Principle::EveryEffectIsKnown => "selecting-a-missing-canvas-view-is-refused-and-changes-nothing",
    Inspected serves Principle::EveryEffectIsKnown => "a-canvas-update-applies-only-with-the-latest-inspected-version",
    Kept serves Principle::ProgramsOutliveViews => "canvas-updates-leave-every-shell-and-vessel-data-untouched",
    Quit => "quitting-leaves-core-running" setup,
    Reopened serves Principle::WorkIsNeverLost => "relaunch-draws-the-canvas-with-the-same-view-selected";
    "voyagers-canvas-update-is-saved-exactly-as-proposed-and-changes-nothing-else" needs "voyager-creates-a-voyage-and-a-vessel-each-exactly-once",
    "the-window-draws-the-updated-canvas-without-a-relaunch" needs "voyagers-canvas-update-is-saved-exactly-as-proposed-and-changes-nothing-else",
    "relaunch-draws-the-canvas-with-the-same-view-selected" needs "voyagers-canvas-update-is-saved-exactly-as-proposed-and-changes-nothing-else",
}

pub const CONTROL: Case = Case::Refused;

const VOYAGE: &str = "Stack trial";
const MARKER: &str = "STACK-$((6*7))";
const PRINTED: &str = "STACK-42";
const CHANGED: &str = "Layout changed";
const OUT_OF_RANGE: &str = "Canvas stack selection must name an existing child";
const ALTERNATE: u16 = 280;
const RESIZED: u16 = 300;

struct Trial {
    fleet: FleetId,
    placement: PlacementId,
    terminal: Terminal,
    address: CoreTerminalId,
}

struct Setup {
    terminal: Terminal,
    address: CoreTerminalId,
    content: VesselId,
    bytes: Vec<u8>,
    core: Identity,
}

struct Update {
    inspected: Value,
    called: Called,
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let voyager = Voyager::bound(native, "canvas-updates-by-voyager")?;
    let setup = cases.make(native, Case::Created, |native| create(native, &voyager))?;
    let Some(setup) = setup else {
        return Ok(());
    };
    cases.check(native, Case::Folder, |native| {
        let foreground = native
            .system
            .rpc("terminal.get", json!({"terminal":setup.address}))?["foreground"]["cwd"]
            .clone();
        Verdict::new()
            .expect(
                "Core reports the new Voyage's shell running in the folder the Voyage was made for",
                foreground.as_str() == Some(SECOND_PROJECT),
            )
            .observed("foreground", &foreground)
    })?;
    let original = document(native)?.1.canvas;
    let first_pixels = sidebar_pixels(&original);
    let first_edge = native.observe("the first view's sidebar toggle drawn", |seen| {
        seen.left_edge(&Target::SIDEBAR_TOGGLE)
    })?;
    let stack = stacked(&original, ALTERNATE);
    let applied = cases.make(native, Case::Applied, |native| {
        let proposed = selecting(&stack, 1);
        let earlier = document(native)?.1;
        let update = update(native, &voyager, &proposed)?;
        let current = document(native)?.1;
        let saved = current.canvas.clone();
        let rest = Layout {
            canvas: saved.clone(),
            ..earlier
        };
        native.keep_window("stack-selected")?;
        Ok((
            Verdict::new()
                .expect(
                    "the update to a stack showing its second view returned Applied",
                    update.called.status() == Some("applied"),
                )
                .expect(
                    "Core holds the canvas exactly as proposed, with the second view selected",
                    saved == proposed,
                )
                .expect(
                    "the applied update left the Vessels, Voyages, context and selected Voyage and Fleet as they were",
                    unchanged(&rest, &current),
                )
                .observed("proposed", &proposed)?
                .observed("saved", &saved)?
                .observed("called", &update.called)?,
            Some(proposed),
        ))
    })?;
    let Some(applied) = applied else {
        return Ok(());
    };
    cases.check(native, Case::Drawn, |native| {
        let expected = toggle_edge(&applied, first_pixels, first_edge);
        let edge = native
            .settle(
                "the sidebar toggle drawn where the applied view puts it",
                |seen| seen.left_edge(&Target::SIDEBAR_TOGGLE),
                |edge| is_near(Some(*edge), expected),
            )
            .or_else(|_| {
                native.observe("the sidebar toggle drawn after the update", |seen| {
                    seen.left_edge(&Target::SIDEBAR_TOGGLE)
                })
            })
            .ok();
        native.keep_window("stack-drawn")?;
        Verdict::new()
            .expect(
                "right after the update, with no relaunch, the window drew the second view, with the sidebar toggle where that view's sidebar width puts it",
                is_near(edge, expected),
            )
            .observed("toggleLeftEdge", json!({"firstView":first_edge,"expected":expected,"afterUpdate":edge}))
    })?;
    cases.check(native, Case::Refused, |native| {
        let (version, prior) = document(native)?;
        let update = update(native, &voyager, &selecting(&stack, 2))?;
        let (after, current) = document(native)?;
        native.keep_window("stack-refused")?;
        let message = update.called.message().to_owned();
        Verdict::new()
            .expect(
                "the update selecting a third view of a two-view stack was refused because that view does not exist",
                update.called.status() == Some("refused") && message.contains(OUT_OF_RANGE),
            )
            .expect(
                "the canvas, Vessels, Voyages, context and selected Voyage and Fleet are unchanged",
                unchanged(&prior, &current),
            )
            .expect("the layout's version did not move", after == version)
            .observed("message", &message)?
            .observed("version", json!({"before":version,"after":after}))?
            .observed("called", &update.called)
    })?;
    let reopened = cases.make(native, Case::Inspected, |native| {
        let proposed = selecting(&stacked(&document(native)?.1.canvas, RESIZED), 1);
        let fresh = update(native, &voyager, &proposed)?;
        let (version, prior) = document(native)?;
        let conflicting = stacked(&prior.canvas, ALTERNATE);
        let stale = replay(native, &voyager, &fresh.inspected, &conflicting)?;
        let (after, current) = document(native)?;
        native.keep_window("stack-stale")?;
        let message = stale.called.message().to_owned();
        let carried = Some(fresh.called.request["expectedVersion"].clone());
        let verdict = Verdict::new()
            .expect(
                "the update carried the version its inspect saw and returned Applied",
                carried.as_ref() == Some(&fresh.inspected) && fresh.called.status() == Some("applied"),
            )
            .expect(
                "Core holds that update's canvas",
                prior.canvas == proposed,
            )
            .expect(
                "the same update sent again with the version from before it was refused because the layout changed",
                stale.called.status() == Some("refused") && message.contains(CHANGED),
            )
            .expect(
                "the refused update changed nothing and the layout's version did not move",
                after == version && unchanged(&prior, &current),
            )
            .observed("inspected", &fresh.inspected)?
            .observed("carried", &carried)?
            .observed("message", &message)?
            .observed("version", json!({"before":version,"after":after}))?
            .observed("called", json!({"fresh":fresh.called,"stale":stale.called}))?;
        Ok((verdict, Some(proposed)))
    })?;
    let selected = reopened.unwrap_or(applied);
    cases.check(native, Case::Kept, |native| {
        let (_, layout) = document(native)?;
        let named = layout
            .vessels
            .iter()
            .any(|vessel| vessel.backend.as_ref() == Some(&setup.address));
        let shell = setup.terminal.program(native)?;
        let printed = setup.terminal.printed(native, PRINTED)?;
        let bytes = fs::read(content_file(native, &setup.content)).ok();
        let core = native.core()?.clone();
        Verdict::new()
            .expect(
                "the terminal Vessel still names the same Core terminal",
                named,
            )
            .expect(
                "that terminal runs the same shell, with the same pid and start time",
                shell.same,
            )
            .expect(
                "Core still holds the output printed before the updates",
                printed,
            )
            .expect(
                "the content Vessel's saved data has the same bytes",
                bytes.as_deref() == Some(setup.bytes.as_slice()),
            )
            .expect("the same Core serves the app", core == setup.core)
            .observed("shell", &shell)?
            .observed("terminal", &setup.address)
    })?;
    let quit = cases.make(native, Case::Quit, |native| {
        let before = document(native)?;
        native.close()?;
        let core = native.system.watch("server.status", json!({}));
        let verdict = Verdict::new()
            .expect("Core still answers after Quit", core.is_ok())
            .observed("core", core.ok())?;
        Ok((verdict, Some(before)))
    })?;
    let Some((version, before)) = quit else {
        return Ok(());
    };
    cases.check(native, Case::Reopened, |native| {
        native.launch()?;
        let reopened = native.settle(
            "the reopened layout",
            |seen| Some(seen.document.canvas.clone()),
            |canvas| *canvas == before.canvas,
        );
        let (after, layout) = document(native)?;
        let edge = native
            .observe("the sidebar toggle drawn after the relaunch", |seen| {
                seen.left_edge(&Target::SIDEBAR_TOGGLE)
            })
            .ok();
        let expected = toggle_edge(&before.canvas, first_pixels, first_edge);
        native.keep_window("stack-reopened")?;
        Verdict::new()
            .expect(
                "after Quit and relaunch, Core holds the same canvas with the stack's second view selected",
                layout.canvas == before.canvas && layout.canvas == selected,
            )
            .expect("the relaunch drew that canvas", reopened.is_ok())
            .expect(
                "the relaunch drew the second view, with the sidebar toggle where that view's sidebar width puts it",
                is_near(edge, expected),
            )
            .expect("the layout's version is the same", after == version)
            .observed("before", &before.canvas)?
            .observed("after", &layout.canvas)?
            .observed("toggleLeftEdge", json!({"firstView":first_edge,"expected":expected,"afterRelaunch":edge}))
    })
}

fn create(native: &mut Native, voyager: &Voyager) -> Result<(Verdict, Option<Setup>)> {
    let (_, before) = document(native)?;
    let action = Action::CreateVoyage {
        name: VOYAGE.into(),
        cwd: SECOND_PROJECT.into(),
    };
    let voyage_called = act(native, voyager, &action)?;
    let made = native
        .settle(
            "the new Voyage with its terminal started",
            |seen| {
                let voyage = voyages(seen.document).find(|voyage| {
                    voyage.name == VOYAGE && !before.voyages.iter().any(|old| old.id == voyage.id)
                })?;
                let fleet = voyage.fleets.first()?;
                let placement = fleet.placements.first()?;
                let started = seen
                    .document
                    .vessels
                    .iter()
                    .find(|vessel| vessel.id == placement.vessel)
                    .filter(|vessel| vessel.start_pending.is_none())
                    .and_then(|vessel| vessel.backend.clone());
                Some((
                    fleet.id.clone(),
                    placement.id.clone(),
                    voyage.cwd.clone(),
                    started,
                ))
            },
            |(_, _, _, started)| started.is_some(),
        )
        .ok();
    let saved = made.as_ref().and_then(|(_, _, cwd, _)| cwd.clone());
    let trial = match made {
        Some((fleet, placement, _, Some(address))) => Some(Trial {
            terminal: Terminal::bind(native, &placement)?,
            fleet,
            placement,
            address,
        }),
        _ => None,
    };
    native.keep_window("stack-voyage")?;
    let content = match &trial {
        Some(trial) => Some(create_content(native, voyager, trial)?),
        None => None,
    };
    let drawn = content.as_ref().and_then(|(_, drawn)| drawn.clone());
    let (_, now) = document(native)?;
    let voyages_made = voyages(&now)
        .filter(|voyage| {
            voyage.name == VOYAGE && !before.voyages.iter().any(|old| old.id == voyage.id)
        })
        .count();
    let flags_made = now
        .vessels
        .iter()
        .filter(|vessel| {
            vessel.type_id == TYPE && !before.vessels.iter().any(|old| old.id == vessel.id)
        })
        .count();
    let requests = [
        Some(voyage_called.answer()["requestId"].clone()),
        content
            .as_ref()
            .map(|(called, _)| called.answer()["requestId"].clone()),
    ];
    let own_requests = matches!(
        &requests,
        [Some(voyage), Some(vessel)]
            if voyage.as_str().is_some_and(|id| !id.is_empty()) && voyage != vessel
    );
    let verdict = Verdict::new()
        .expect(
            "Voyager's create-voyage call through its voyager command returned Applied",
            voyage_called.applied(),
        )
        .expect(
            "Core holds one new Voyage saved in the folder Voyager named, with its terminal started",
            saved.as_deref() == Some(SECOND_PROJECT) && trial.is_some(),
        )
        .expect(
            "Voyager's create-vessel call through its voyager command returned Applied",
            content.as_ref().is_some_and(|(called, _)| called.applied()),
        )
        .expect(
            "the new Fleet holds its terminal and the new flag Vessel, and the window draws the flag",
            drawn.as_ref().is_some_and(|(_, placed)| *placed == 2),
        )
        .expect(
            "each of the two requests took effect once, with its own request id: one new Voyage and one new flag Vessel",
            voyages_made == 1 && flags_made == 1 && own_requests,
        )
        .observed("saved", &saved)?
        .observed("drawn", &drawn)?
        .observed(
            "made",
            json!({"voyagesMade":voyages_made,"flagsMade":flags_made,"ownRequests":own_requests}),
        )?
        .observed(
            "called",
            json!({"voyage":voyage_called,"vessel":content.as_ref().map(|(called, _)| called)}),
        )?;
    let (Some(trial), Some((content, _))) = (trial, drawn) else {
        return Ok((verdict, None));
    };
    let setup = finish(native, trial, content)?;
    Ok((verdict, Some(setup)))
}

type Made = (Called, Option<(VesselId, usize)>);

fn create_content(native: &mut Native, voyager: &Voyager, trial: &Trial) -> Result<Made> {
    let (_, before) = document(native)?;
    let action = Action::CreateVessel {
        type_id: TYPE.into(),
        destination: ContentDestination::Placement {
            owner: PlacementOwner::Fleet {
                id: trial.fleet.clone(),
            },
            insertion: PlacementInsertion::Beside {
                id: trial.placement.clone(),
                side: Side::Right,
            },
        },
        launch: None,
    };
    let called = act(native, voyager, &action)?;
    let drawn = native
        .observe("the new flag Vessel drawn in the trial Fleet", |seen| {
            let fleet = fleets(seen.document).find(|fleet| fleet.id == trial.fleet)?;
            let vessel = fleet.placements.iter().find_map(|placement| {
                seen.document.vessels.iter().find(|vessel| {
                    vessel.id == placement.vessel
                        && vessel.type_id == TYPE
                        && !before.vessels.iter().any(|old| old.id == vessel.id)
                })
            })?;
            seen.shows(&Target::manifest_state(&vessel.id))
                .then(|| (vessel.id.clone(), fleet.placements.len()))
        })
        .ok();
    native.keep_window("stack-content")?;
    Ok((called, drawn))
}

fn finish(native: &mut Native, trial: Trial, content: VesselId) -> Result<Setup> {
    native.click(&Target::manifest_action(&content, "flip"))?;
    native.observe("the flag Vessel's state after its action", |seen| {
        seen.label(&Target::manifest_state(&content))
            .filter(|label| label.contains("revision 1"))
            .map(|_| ())
    })?;
    let bytes = fs::read(content_file(native, &content))
        .context("The flag Vessel saved no data after its action")?;
    trial.terminal.line(native, &format!("echo {MARKER}"))?;
    trial.terminal.shows(native, PRINTED)?;
    let core = native.core()?.clone();
    Ok(Setup {
        terminal: trial.terminal,
        address: trial.address,
        content,
        bytes,
        core,
    })
}

fn act(native: &Native, voyager: &Voyager, action: &Action) -> Result<Called> {
    let inspected = voyager.inspect(native)?;
    voyager.workspace(native, inspected.version(), serde_json::to_value(action)?)
}

fn stacked(canvas: &Canvas, pixels: u16) -> Canvas {
    let root = match &canvas.root {
        Node::Stack { children, .. } => children[0].clone(),
        root => root.clone(),
    };
    let mut alternate = root.clone();
    if let Node::Row { children, .. } = &mut alternate
        && let Some(Node::Block { size, .. }) = children.first_mut()
    {
        *size = Size::Fixed { pixels };
    }
    Canvas {
        root: Node::Stack {
            size: Size::Fill,
            selected: 0,
            children: vec![root, alternate],
        },
        ..canvas.clone()
    }
}

fn sidebar_pixels(canvas: &Canvas) -> Option<u16> {
    let view = match &canvas.root {
        Node::Stack {
            selected, children, ..
        } => children.get(usize::from(*selected))?,
        root => root,
    };
    let Node::Row { children, .. } = view else {
        return None;
    };
    match children.first()? {
        Node::Block {
            size: Size::Fixed { pixels },
            ..
        } => Some(*pixels),
        _ => None,
    }
}

fn toggle_edge(canvas: &Canvas, first_pixels: Option<u16>, first_edge: f32) -> Option<f32> {
    sidebar_pixels(canvas)
        .zip(first_pixels)
        .map(|(shown, first)| first_edge + f32::from(shown) - f32::from(first))
}

fn is_near(edge: Option<f32>, expected: Option<f32>) -> bool {
    edge.zip(expected)
        .is_some_and(|(edge, expected)| (edge - expected).abs() < 1.0)
}

fn selecting(canvas: &Canvas, view: u16) -> Canvas {
    let mut chosen = canvas.clone();
    if let Node::Stack { selected, .. } = &mut chosen.root {
        *selected = view;
    }
    chosen
}

fn update(native: &Native, voyager: &Voyager, canvas: &Canvas) -> Result<Update> {
    let inspected = voyager.inspect(native)?.version().clone();
    replay(native, voyager, &inspected, canvas)
}

fn replay(native: &Native, voyager: &Voyager, version: &Value, canvas: &Canvas) -> Result<Update> {
    let called = voyager.workspace(
        native,
        version,
        serde_json::to_value(Action::UpdateCanvas {
            canvas: canvas.clone(),
        })?,
    )?;
    Ok(Update {
        inspected: version.clone(),
        called,
    })
}

fn unchanged(prior: &Layout, current: &Layout) -> bool {
    current.canvas == prior.canvas
        && current.vessels == prior.vessels
        && current.voyages == prior.voyages
        && current.context == prior.context
        && current.selected_voyage == prior.selected_voyage
        && current.selected_fleet == prior.selected_fleet
}

fn content_file(native: &Native, content: &VesselId) -> std::path::PathBuf {
    native.profile_path(&format!("data/{}.json", content.0))
}

fn document(native: &Native) -> Result<(u64, Layout)> {
    native.document()?.context("The layout document is missing")
}

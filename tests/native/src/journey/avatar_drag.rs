use super::layout::{avatar_bounds, avatar_on_dock};
use super::{Case as _, Cases, Verdict, cases};
use crate::core_relay::{Watched, watched_since};
use crate::inspection::{Target, contains, region};
use crate::native::{
    DOCK_FOLLOW_MARGIN, DRAG_REST, Elapsed, GRAB_AFTER_SWITCH, Held, LOOK, Moved, Native,
    PRINT_AT_REST, SIGHT_MOVES, Seen, Sight, Stopwatch, Terminal, Wheel, changed, fleets, hold,
    now_millis, voyages,
};
use crate::stall::{self, Samples, Span};
use crate::system::{PATIENCE, poll};
use crate::x11::{Geometry, Pixels};
use anyhow::{Context as _, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::f32::consts::TAU;
use std::fs;
use voyager_contract::{Context as Scope, FleetId, PlacementId, RenameTarget};

cases! {
    CaughtUp serves Principle::ResponsiveAtAnyLoad => "the-pane-draws-new-output-only-after-the-avatar-rests-120-ms",
    Kept serves Principle::WorkIsNeverLost => "output-printed-during-a-drag-is-all-kept-in-scrollback-in-order",
    Throughput serves Principle::WorkIsNeverLost => "a-drag-does-not-slow-a-fast-printing-program",
    Idle serves Principle::ResponsiveAtAnyLoad => "the-held-avatar-follows-the-pointer-with-nothing-running",
    Streaming serves Principle::ResponsiveAtAnyLoad => "the-held-avatar-follows-the-pointer-over-8-streaming-terminals",
    Fleets serves Principle::ResponsiveAtAnyLoad => "the-held-avatar-follows-the-pointer-with-streams-in-hidden-fleets",
    AfterSwitch serves Principle::ResponsiveAtAnyLoad => "a-grab-within-50-ms-of-a-fleet-click-follows-the-pointer",
    DropAfterSwitch serves Principle::ResponsiveAtAnyLoad => "a-drag-across-a-fleet-switch-docks-only-on-the-new-fleet",
    Docks serves Principle::ResponsiveAtAnyLoad => "a-drag-over-streaming-terminals-docks-on-the-vessel-where-it-ends",
}

pub const CONTROL: Case = Case::CaughtUp;
pub const FOLLOWED: &str = "in at least 19 of 20 looks while the pointer moved, the held avatar was drawn where the pointer had been within the last 400 ms";
const TRAIL_MS: u64 = 400;
const SEARCHED_MS: u64 = 1_000;
pub const WATCH: &str = "watch:doc.set";

const SEGMENT: usize = 25;
const LAP: usize = 150;
const AFTER: usize = 3;
const HELD_SEGMENTS: usize = 150;
const APPROACH: usize = 50;
const LAPS: usize = 900;
const CENTRE: (f32, f32) = (1000., 540.);
const REACH: (f32, f32) = (330., 230.);
const KEPT_BYTES: usize = 5 << 20;
const STAIRS: u16 = 160;
const FAST_BYTES: usize = 8 << 20;
const RUNS: usize = 4;
const VISIBLE_STREAMS: usize = 8;
const HIDDEN_FLEETS: usize = 3;
const STREAMS_PER_HIDDEN_FLEET: usize = 4;
const SCROLL_CLICKS: usize = 2;
const SCROLL_PAGES: usize = 80;
const STAIRS_DONE: &str = "stairs-42";
const STREAM: &str = r#"while :; do seq -f $'\e[32mCompiling\e[0m crate-%g v0.1.0 (/voyager/home/project/crates/core) \e[2mwarning: unused variable\e[0m' 1 2000; done"#;

#[derive(PartialEq)]
struct Orbit {
    centre: (f32, f32),
    reach: (f32, f32),
    start: (i16, i16),
    clear: Geometry,
    resting: Geometry,
}

impl Orbit {
    fn around(native: &Native, area: &Target) -> Result<Self> {
        native.observe("the avatar and the terminal it circles", |seen| {
            let avatar = region(seen.frame, &avatar_bounds(seen)?);
            let area = region(seen.frame, &area.find(seen.frame)?.bounds);
            let reach = (f32::from(area.width) / 10., f32::from(area.height) / 10.);
            let centre = (
                f32::from(area.x) + f32::from(area.width) * 0.75,
                f32::from(area.y) + f32::from(area.height) * 0.7,
            );
            let side = |reach: f32, size: u16| reach + f32::from(size) * 1.5;
            let (wide, tall) = (side(reach.0, avatar.width), side(reach.1, avatar.height));
            Some(Self {
                centre,
                reach,
                start: centre_of(avatar),
                clear: Geometry {
                    x: (centre.0 - wide) as i16,
                    y: (centre.1 - tall) as i16,
                    width: (2. * wide) as u16,
                    height: (2. * tall) as u16,
                },
                resting: Geometry {
                    x: avatar.x - i16::try_from(avatar.width / 2).unwrap_or(i16::MAX),
                    y: avatar.y - i16::try_from(avatar.height / 2).unwrap_or(i16::MAX),
                    width: avatar.width.saturating_mul(2),
                    height: avatar.height.saturating_mul(2),
                },
            })
        })
    }

    fn at(&self, step: usize) -> (i16, i16) {
        let turn = TAU * (step % LAP) as f32 / LAP as f32;
        (
            (self.centre.0 + self.reach.0 * turn.sin()).round() as i16,
            (self.centre.1 + self.reach.1 * turn.cos()).round() as i16,
        )
    }

    fn approach(&self) -> Vec<(i16, i16)> {
        line(self.start, self.at(0))
    }

    fn segment(&self, index: usize) -> Vec<(i16, i16)> {
        (index * SEGMENT..(index + 1) * SEGMENT)
            .map(|step| self.at(step))
            .collect()
    }

    fn look(&self, native: &Native, terminal: &Terminal) -> Result<Pixels> {
        let mut look = terminal.look(native)?;
        look.mask(self.clear);
        look.mask(self.resting);
        Ok(look)
    }
}

fn centre_of(area: Geometry) -> (i16, i16) {
    (
        area.x + i16::try_from(area.width / 2).unwrap_or(i16::MAX),
        area.y + i16::try_from(area.height / 2).unwrap_or(i16::MAX),
    )
}

fn line(from: (i16, i16), to: (i16, i16)) -> Vec<(i16, i16)> {
    (1..=APPROACH)
        .map(|step| {
            let part = |from: i16, to: i16| {
                (f32::from(from)
                    + (f32::from(to) - f32::from(from)) * step as f32 / APPROACH as f32)
                    .round() as i16
            };
            (part(from.0, to.0), part(from.1, to.1))
        })
        .collect()
}

fn longest_pause(moves: &[Moved]) -> u64 {
    moves
        .windows(2)
        .map(|pair| pair[1].at_ms.saturating_sub(pair[0].at_ms))
        .max()
        .unwrap_or_default()
}

fn under_rest(pause: u64) -> bool {
    u128::from(pause) < DRAG_REST.within().as_millis()
}

fn stairs(terminal: &Terminal, native: &Native) -> Result<(u16, String)> {
    let columns = terminal.columns(native)?;
    let count = STAIRS.min(columns.saturating_sub(2));
    ensure!(
        count > 10,
        "The terminal is {columns} columns wide, too narrow for the staircase"
    );
    let pad = KEPT_BYTES / usize::from(count) / 3;
    let command = format!(
        "printf '\\e[H\\e[2J\\e[3J'; sleep 5; p=$(printf '\\e[m%.0s' {{1..{pad}}}); b=$(printf '#%.0s' {{1..{count}}}); printf '\\e[H\\e[2J\\e[3J\\n'; for i in {{1..{count}}}; do printf '%s%s\\n' \"$p\" \"${{b:0:i}}\"; sleep 0.02; done; echo; echo stairs-$((6*7)); echo"
    );
    Ok((count, command))
}

#[derive(Serialize)]
struct Drag {
    moves: Vec<Moved>,
    segments: usize,
    longest_pause_ms: u64,
    pane_changed_while_moving: bool,
    core_changed_while_moving: bool,
}

struct Printer<B: Fn(&str) -> bool, D: Fn(&str) -> bool> {
    name: &'static str,
    begun: B,
    done: D,
}

#[derive(Clone, Copy, PartialEq)]
enum Judged {
    PaneWhileHeld,
    AfterTheDrag,
}

fn staircase() -> Printer<impl Fn(&str) -> bool, impl Fn(&str) -> bool> {
    Printer {
        name: "staircase",
        begun: |screen: &str| {
            screen
                .lines()
                .any(|line| line.trim_start().starts_with('#'))
        },
        done: stairs_done,
    }
}

fn circle_through<'a>(
    native: &'a Native,
    terminal: &Terminal,
    orbit: &Orbit,
    printer: &Printer<impl Fn(&str) -> bool, impl Fn(&str) -> bool>,
    judged: Judged,
) -> Result<(Held<'a>, Drag, Pixels)> {
    terminal.settled(native, "the terminal before the drag", |_| true)?;
    let frozen = orbit.look(native, terminal)?;
    let first_screen = terminal.screen(native)?;
    ensure!(
        !(printer.begun)(&first_screen),
        "The {} began before the drag, so this run cannot judge the hold; rerun it",
        printer.name
    );
    let mut held = native.hold(&Target::AVATAR)?;
    let mut path = orbit.approach();
    path.extend((0..HELD_SEGMENTS).flat_map(|index| orbit.segment(index)));
    let moves = held.glide(&path)?;
    let look = orbit.look(native, terminal)?;
    let looked_ms = now_millis().saturating_sub(moves.last().map_or(0, |last| last.at_ms));
    let screen = terminal.screen(native)?;
    let longest_pause_ms = longest_pause(&moves);
    ensure!(
        under_rest(longest_pause_ms),
        "The fixture paused the pointer {longest_pause_ms} ms between moves, at or past the 120 ms rest, so this run cannot judge the hold; rerun it"
    );
    ensure!(
        judged == Judged::AfterTheDrag || under_rest(looked_ms),
        "The fixture looked {looked_ms} ms after the last move, at or past the 120 ms rest, so this run cannot judge the pane while the hold lived; rerun it"
    );
    ensure!(
        (printer.done)(&screen),
        "The {} did not finish within the drag, so this run cannot judge the hold; rerun it",
        printer.name
    );
    let drag = Drag {
        moves,
        segments: HELD_SEGMENTS,
        longest_pause_ms,
        pane_changed_while_moving: changed(&frozen, &look).is_some(),
        core_changed_while_moving: screen != first_screen,
    };
    Ok((held, drag, frozen))
}

fn rested(
    native: &Native,
    terminal: &Terminal,
    orbit: &Orbit,
    frozen: &Pixels,
) -> Result<Option<u64>> {
    poll(PATIENCE, LOOK, true, || {
        let look = orbit.look(native, terminal)?;
        Ok(changed(frozen, &look).map(|_| now_millis()))
    })
}

fn stairs_done(screen: &str) -> bool {
    screen.contains(STAIRS_DONE)
}

fn caught_up(native: &mut Native, terminal: &Terminal) -> Result<Verdict> {
    let native: &Native = native;
    let (_, command) = stairs(terminal, native)?;
    let orbit = Orbit::around(native, &terminal.target())?;
    terminal.line(native, &command)?;
    let (held, drag, frozen) = circle_through(
        native,
        terminal,
        &orbit,
        &staircase(),
        Judged::PaneWhileHeld,
    )?;
    let shown = rested(native, terminal, &orbit, &frozen)?;
    let rested_at = drag.moves.last().map_or(0, |last| last.at_ms);
    let delay = shown.map(|shown| shown.saturating_sub(rested_at));
    let look = orbit.look(native, terminal)?;
    native.keep(
        "the-pane-draws-new-output-only-after-the-avatar-rests-120-ms",
        &look,
    )?;
    held.release()?;
    Verdict::new()
        .expect(
            "the staircase printed in Core while the avatar moved",
            drag.core_changed_while_moving,
        )
        .expect(
            "the pane stayed as drawn while the avatar moved",
            !drag.pane_changed_while_moving,
        )
        .expect(
            "with the avatar held still, the pane drew the program's output",
            shown.is_some(),
        )
        .expect(
            "the pane drew it only after the pointer had rested 120 ms",
            delay.is_some_and(|delay| !under_rest(delay)),
        )
        .observed("rest to drawn ms", delay)?
        .observed("drag", &drag)
}

#[derive(Serialize)]
struct Page {
    widths: Vec<Option<u16>>,
    unknown: usize,
    broken: Option<(u16, u16)>,
}

fn steps(widths: &[Option<u16>], count: u16) -> (Vec<u16>, Option<(u16, u16)>) {
    let mut seen = Vec::new();
    let mut broken = None;
    for pair in widths.windows(2) {
        let (Some(above), Some(below)) = (pair[0], pair[1]) else {
            continue;
        };
        if above == 0 || below == 0 || above > count || below > count {
            continue;
        }
        if below == above + 1 {
            seen.extend([above, below]);
        } else if broken.is_none() {
            broken = Some((above, below));
        }
    }
    (seen, broken)
}

fn kept(native: &mut Native, terminal: &Terminal) -> Result<Verdict> {
    let native: &Native = native;
    let (count, command) = stairs(terminal, native)?;
    let orbit = Orbit::around(native, &terminal.target())?;
    terminal.line(native, &command)?;
    let (held, drag, frozen) =
        circle_through(native, terminal, &orbit, &staircase(), Judged::AfterTheDrag)?;
    held.release()?;
    rested(native, terminal, &orbit, &frozen)?;
    let mut pages = Vec::new();
    let mut found = vec![false; usize::from(count) + 1];
    let mut previous: Option<Vec<Option<u16>>> = None;
    for _ in 0..SCROLL_PAGES {
        terminal.settled(native, "the scrolled terminal", |_| true)?;
        let widths = terminal.widths(native, None)?;
        if previous.as_ref() == Some(&widths) {
            break;
        }
        let (seen, broken) = steps(&widths, count);
        for width in seen {
            found[usize::from(width)] = true;
        }
        pages.push(Page {
            unknown: widths.iter().filter(|width| width.is_none()).count(),
            widths: widths.clone(),
            broken,
        });
        previous = Some(widths);
        native.wheel(&terminal.target(), Wheel::Up, SCROLL_CLICKS)?;
    }
    let missing: Vec<usize> = (1..=usize::from(count))
        .filter(|row| !found[*row])
        .collect();
    let broken: Vec<(u16, u16)> = pages.iter().filter_map(|page| page.broken).collect();
    let unknown: usize = pages.iter().map(|page| page.unknown).sum();
    native.keep_window("drag-kept")?;
    let record = native.system.evidence.join("drag-kept.json");
    fs::write(&record, serde_json::to_vec(&json!({"pages":pages}))?)?;
    Verdict::new()
        .expect(
            "the staircase printed in Core while the avatar moved",
            drag.core_changed_while_moving,
        )
        .expect(
            "the pane's scrollback holds every staircase row, each read clear of the avatar on some page",
            missing.is_empty(),
        )
        .expect(
            "every scrollback page shows the staircase rows in order",
            broken.is_empty(),
        )
        .observed("rows", count)?
        .observed("bytes", KEPT_BYTES)?
        .observed("missing", &missing)?
        .observed("unknown readings", unknown)?
        .observed("broken", &broken)?
        .observed("pages", pages.len())
}

fn rate(screen: &str) -> Option<(u64, u64)> {
    screen.lines().rev().find_map(|line| {
        let rest = line.trim().strip_prefix("rate-")?.strip_suffix("-done")?;
        let (start, end) = rest.split_once('-')?;
        Some((start.parse().ok()?, end.parse().ok()?))
    })
}

#[derive(Serialize)]
struct Run {
    dragged: bool,
    start: u64,
    millis: u64,
    within_drag: bool,
}

fn fast(terminal: &Terminal, native: &Native, orbit: &Orbit, dragged: bool) -> Result<Run> {
    let command = format!(
        "printf '\\e[H\\e[2J\\e[3J'; sleep 5; s=$(date +%s%3N); yes {} | head -c {FAST_BYTES}; e=$(date +%s%3N); echo; echo rate-$s-$e-done",
        "x".repeat(99)
    );
    let before = rate(&terminal.screen(native)?);
    let reported = |screen: &str| rate(screen).filter(|reported| Some(*reported) != before);
    terminal.line(native, &command)?;
    let printer = Printer {
        name: "fast printer",
        begun: |screen: &str| reported(screen).is_some(),
        done: |screen: &str| reported(screen).is_some(),
    };
    let (moves, screen) = if dragged {
        let (held, drag, _) =
            circle_through(native, terminal, orbit, &printer, Judged::AfterTheDrag)?;
        held.release()?;
        (drag.moves, terminal.screen(native)?)
    } else {
        hold(PRINT_AT_REST)?;
        (Vec::new(), terminal.screen(native)?)
    };
    let (start, end) = reported(&screen).context(
        "The fast printer did not finish within the wait, so this run cannot judge it; rerun it",
    )?;
    let within_drag = match (moves.first(), moves.last()) {
        (Some(first), Some(last)) => {
            ensure!(
                first.at_ms <= start,
                "The fast printer started {} ms before the drag's first move, so this run did not print during a drag; rerun it",
                first.at_ms - start
            );
            end <= last.at_ms
        }
        _ => false,
    };
    Ok(Run {
        dragged,
        start,
        millis: end.saturating_sub(start),
        within_drag,
    })
}

fn median(values: &mut [u64]) -> u64 {
    values.sort_unstable();
    values.get(values.len() / 2).copied().unwrap_or_default()
}

fn throughput(native: &mut Native, terminal: &Terminal) -> Result<Verdict> {
    let native: &Native = native;
    let orbit = Orbit::around(native, &terminal.target())?;
    let load_at_start = load();
    let probe = stall::Probe::start()?;
    let mut runs = Vec::new();
    for _ in 0..RUNS {
        runs.push(fast(terminal, native, &orbit, false)?);
        runs.push(fast(terminal, native, &orbit, true)?);
    }
    let stalls = probe.stop()?;
    let load_at_end = load();
    let millis = |dragged: bool| -> Vec<u64> {
        runs.iter()
            .filter(|run| run.dragged == dragged)
            .map(|run| run.millis)
            .collect()
    };
    let judged = Bands::of(&millis(true), &millis(false));
    let record = json!({
        "loadAtStart": load_at_start,
        "loadAtEnd": load_at_end,
        "restMedianMs": judged.rest_median,
        "restBandMs": [judged.fastest, judged.slowest],
        "noiseMs": judged.noise(),
        "dragMedianMs": judged.drag_median,
        "runs": runs,
    });
    fs::write(
        native.system.evidence.join("throughput.json"),
        serde_json::to_vec(&record)?,
    )?;
    let spans = |dragged: bool| -> Vec<Span> {
        runs.iter()
            .filter(|run| run.dragged == dragged)
            .map(|run| stalls.at_epoch_millis(run.start, run.start + run.millis))
            .collect()
    };
    let samples = Samples::judged(spans(true)).against(spans(false));
    Verdict::new()
        .expect(
            "every dragged run printed while the avatar moved",
            runs.iter()
                .filter(|run| run.dragged)
                .all(|run| run.within_drag),
        )
        .expect_timed(
            "the fast printer's median time during a drag is within the noise band of its times at rest",
            &stalls,
            &samples,
            within_band,
        )
        .observed("load at start", &load_at_start)?
        .observed("load at end", &load_at_end)?
        .observed("bytes", FAST_BYTES)?
        .observed("rest median ms", judged.rest_median)?
        .observed("rest band ms", [judged.fastest, judged.slowest])?
        .observed("noise ms", judged.noise())?
        .observed("drag median ms", judged.drag_median)?
        .observed("runs", &runs)
}

struct Bands {
    fastest: u64,
    slowest: u64,
    rest_median: u64,
    drag_median: u64,
}

fn within_band(drag: &[Elapsed], rest: &[Elapsed]) -> bool {
    let millis =
        |took: &[Elapsed]| -> Vec<u64> { took.iter().map(|took| took.micros() / 1_000).collect() };
    Bands::of(&millis(drag), &millis(rest)).held()
}

impl Bands {
    fn of(drag: &[u64], rest: &[u64]) -> Self {
        let (mut rest, mut drag) = (rest.to_vec(), drag.to_vec());
        Self {
            fastest: rest.iter().copied().min().unwrap_or_default(),
            slowest: rest.iter().copied().max().unwrap_or_default(),
            rest_median: median(&mut rest),
            drag_median: median(&mut drag),
        }
    }

    fn noise(&self) -> u64 {
        self.slowest - self.fastest
    }

    fn held(&self) -> bool {
        self.drag_median <= self.slowest + self.noise()
    }
}

fn load() -> Vec<String> {
    fs::read_to_string("/proc/loadavg")
        .unwrap_or_default()
        .split_whitespace()
        .take(3)
        .map(str::to_owned)
        .collect()
}

fn path(native: &Native) -> Result<Vec<(i16, i16)>> {
    let (from, scale) = native.observe("the avatar at rest and the window scale", |seen| {
        Some((
            centre_of(region(seen.frame, &avatar_bounds(seen)?)),
            seen.frame.window.scale,
        ))
    })?;
    Ok(glide_path(from, scale))
}

fn glide_path(from: (i16, i16), scale: f32) -> Vec<(i16, i16)> {
    let scaled = |(x, y): (f32, f32)| ((x * scale).round() as i16, (y * scale).round() as i16);
    let start = scaled((CENTRE.0, CENTRE.1 + REACH.1));
    let laps = (0..LAPS).map(|step| {
        let turn = step as f32 / LAPS as f32;
        scaled((
            CENTRE.0 + REACH.0 * (2. * TAU * turn).sin(),
            CENTRE.1 + REACH.1 * (3. * TAU * turn).cos(),
        ))
    });
    line(from, start).into_iter().chain(laps).collect()
}

fn running(native: &Native) -> Result<usize> {
    let listed = native.system.watch("terminal.list", json!({"all":true}))?;
    Ok(listed["terminals"].as_array().map_or(0, |terminals| {
        terminals
            .iter()
            .filter(|terminal| {
                terminal["state"] != "finished"
                    && terminal["name"]
                        .as_str()
                        .is_some_and(|name| name.starts_with("load-"))
            })
            .count()
    }))
}

fn start(native: &Native, name: &str, fleet: &FleetId) -> Result<()> {
    let label = format!("voyager.place=fleet:{}", fleet.0);
    native
        .system
        .execute(
            "hc",
            &[
                "run",
                "--bg",
                "--no-notify",
                "--name",
                name,
                "--label",
                &label,
                "bash",
                "-c",
                STREAM,
            ],
            None,
        )
        .map(drop)
}

fn show(native: &Native, fleet: &FleetId) -> Result<()> {
    native.click(&Target::name(&RenameTarget::Fleet { id: fleet.clone() }))?;
    native.observe("the Fleet shown", |seen| {
        (seen.document.selected_fleet.as_ref() == Some(fleet)).then_some(())
    })
}

fn create_fleet(native: &Native, home: &FleetId) -> Result<FleetId> {
    show(native, home)?;
    let (_, layout) = native.document()?.context("Missing saved layout")?;
    let voyage = voyages(&layout)
        .next()
        .map(|voyage| voyage.id.clone())
        .context("The layout has no Voyage")?;
    let known: Vec<FleetId> = fleets(&layout).map(|fleet| fleet.id.clone()).collect();
    native.click(&Target::create_fleet(&voyage))?;
    native.click(&Target::worker("terminal"))?;
    native.observe("the created Fleet in the saved layout", |seen| {
        fleets(seen.document)
            .find(|fleet| !known.contains(&fleet.id))
            .map(|fleet| fleet.id.clone())
    })
}

fn follows(native: &mut Native, case: Case, expected: usize) -> Result<Verdict> {
    let native: &Native = native;
    let planned = path(native)?;
    let end = *planned.last().context("The glide has no points")?;
    let load = running(native)?;
    let mut held = native.hold(&Target::AVATAR)?;
    let (moves, sights) = held.glide_seen(&planned)?;
    let followed = held
        .until("the held avatar under the pointer", |seen| {
            drawn_under(seen, end).then_some(())
        })
        .is_ok();
    held.release()?;
    native.keep_window(&format!("drag-{}", case.name()))?;
    let track = Track::after(APPROACH / SIGHT_MOVES, &sights);
    Verdict::new()
        .expect(
            "while held, the avatar is drawn under the pointer at the end of the glide",
            followed,
        )
        .expect(FOLLOWED, track.followed())
        .expect(
            "the case's load programs were running when the glide began",
            load == expected,
        )
        .observed("moves", moves.len())?
        .observed("longest pause ms", longest_pause(&moves))?
        .observed("track", &track)?
        .observed("running", Value::from(load))
}

#[derive(Serialize)]
struct Track {
    looks: usize,
    followed: usize,
    behind_ms: Vec<u64>,
}

impl Track {
    fn followed(&self) -> bool {
        self.looks > 0 && self.followed * 20 >= self.looks * 19
    }

    fn after(approach: usize, sights: &[Sight]) -> Self {
        let judged = approach..sights.len();
        let looks = judged.len();
        let mut behind_ms: Vec<u64> = judged
            .filter_map(|index| behind(&sights[..=index]))
            .collect();
        behind_ms.sort_unstable();
        Self {
            looks,
            followed: behind_ms.partition_point(|behind| *behind <= TRAIL_MS),
            behind_ms,
        }
    }
}

fn behind(sights: &[Sight]) -> Option<u64> {
    let now = sights.last()?;
    let avatar = now.avatar?;
    let (x, y) = centre_of(avatar);
    let nearest = sights
        .iter()
        .filter(|sight| now.at_ms - sight.at_ms <= SEARCHED_MS)
        .min_by_key(|sight| {
            let (across, down) = (
                i32::from(x) - i32::from(sight.pointer.0),
                i32::from(y) - i32::from(sight.pointer.1),
            );
            across * across + down * down
        })?;
    contains(avatar, nearest.pointer).then_some(now.at_ms - nearest.at_ms)
}

fn drawn_under(seen: &Seen, end: (i16, i16)) -> bool {
    avatar_bounds(seen).is_some_and(|bounds| {
        let drawn = region(seen.frame, &bounds);
        i16::try_from(drawn.width)
            .ok()
            .zip(i16::try_from(drawn.height).ok())
            .is_some_and(|(width, height)| {
                drawn.x <= end.0
                    && end.0 <= drawn.x + width
                    && drawn.y <= end.1
                    && end.1 <= drawn.y + height
            })
    })
}

fn switch_and_grab<'a>(native: &'a Native, onto: &FleetId) -> Result<(Held<'a>, Stopwatch)> {
    let clicked = Stopwatch::start();
    native.click(&Target::name(&RenameTarget::Fleet { id: onto.clone() }))?;
    let held = native.hold(&Target::AVATAR)?;
    Ok((held, clicked))
}

fn grabbed_in_time(clicked: Stopwatch, pressed: Stopwatch) -> Result<()> {
    let gap = clicked.until(pressed);
    ensure!(
        gap.within(GRAB_AFTER_SWITCH),
        "The grab came {} ms after the Fleet click, past the 50 ms this case needs, so it cannot judge a grab during the switch; rerun it",
        serde_json::to_value(gap)?
    );
    Ok(())
}

fn avatar_place(native: &Native) -> Result<(i16, i16)> {
    native.observe("the avatar's place", |seen| {
        Some(centre_of(region(seen.frame, &avatar_bounds(seen)?)))
    })
}

fn after_switch(native: &mut Native, away: &FleetId, home: &FleetId) -> Result<Verdict> {
    let native: &Native = native;
    show(native, away)?;
    let planned = path(native)?;
    let end = *planned.last().context("The glide has no points")?;
    let (mut held, clicked) = switch_and_grab(native, home)?;
    let pressed = Stopwatch::start();
    held.glide(&planned)?;
    let followed = held
        .until("the held avatar under the pointer", |seen| {
            drawn_under(seen, end).then_some(())
        })
        .is_ok();
    held.release()?;
    native.keep_window("drag-after-switch")?;
    grabbed_in_time(clicked, pressed)?;
    Verdict::new()
        .expect(
            "a grab pressed within 50 ms of a Fleet click follows the pointer to the end of the glide",
            followed,
        )
        .observed("click to press ms", clicked.until(pressed))
}

fn widest_vessel(
    native: &Native,
    fleet: &FleetId,
    other_than: Option<&PlacementId>,
) -> Result<(PlacementId, (i16, i16))> {
    native.observe("the widest Vessel of the shown Fleet", |seen| {
        (seen.document.selected_fleet.as_ref() == Some(fleet)).then_some(())?;
        let widest = seen
            .frame
            .elements
            .iter()
            .filter(|element| {
                element.role == voyager_contract::inspection::Role::Terminal
                    && other_than.is_none_or(|other| element.key != other.0)
            })
            .max_by(|left, right| left.bounds.width.total_cmp(&right.bounds.width))?;
        Some((
            PlacementId(widest.key.clone()),
            centre_of(region(seen.frame, &widest.bounds)),
        ))
    })
}

fn drop_after_switch(native: &mut Native, away: &FleetId, home: &FleetId) -> Result<Verdict> {
    let native: &Native = native;
    show(native, home)?;
    let docked_now = native
        .document()?
        .and_then(|(_, layout)| match layout.context {
            Scope::Vessel { id } => Some(id),
            _ => None,
        });
    let (fresh, fresh_at) = widest_vessel(native, home, docked_now.as_ref())?;
    show(native, away)?;
    let (mut held, clicked) = switch_and_grab(native, home)?;
    let pressed = Stopwatch::start();
    held.glide(&line(avatar_place(native)?, fresh_at))?;
    let carried = held
        .until("the new Fleet shown under the held avatar", |seen| {
            (seen.document.selected_fleet.as_ref() == Some(home) && drawn_under(seen, fresh_at))
                .then_some(())
        })
        .is_ok();
    let dropped = now_millis();
    held.release()?;
    if !carried {
        grabbed_in_time(clicked, pressed)?;
        return Verdict::new()
            .expect(
                "the grab was not lost: the avatar pressed as the Fleet switched followed the pointer onto the new Fleet",
                carried,
            )
            .observed("click to press ms", clicked.until(pressed))?
            .observed(
                "new Fleet selected",
                native
                    .document()?
                    .is_some_and(|(_, layout)| layout.selected_fleet.as_ref() == Some(home)),
            );
    }
    let docked_new = native
        .observe("the avatar docked on the new Fleet's Vessel", |seen| {
            docked_on(&seen.document.context, avatar_on_dock(seen), &fresh).then_some(())
        })
        .is_ok();
    grabbed_in_time(clicked, pressed)?;
    poll(PATIENCE, LOOK, true, || {
        let saves = watched_since(&native.system.evidence, dropped)?;
        Ok(
            (!saves.is_empty() && saves.iter().all(|save| save.replied_at_ms.is_some()))
                .then_some(()),
        )
    })?
    .context("The first drop's saves never all had their replies from Core")?;
    hold(DOCK_FOLLOW_MARGIN)?;
    let settled = now_millis();
    let (stale, stale_at) = widest_vessel(native, home, Some(&fresh))?;
    let switched = now_millis();
    let (mut held, clicked_again) = switch_and_grab(native, away)?;
    let pressed_again = Stopwatch::start();
    held.glide(&line(avatar_place(native)?, stale_at))?;
    let carried_again = held
        .until("the other Fleet shown under the held avatar", |seen| {
            (seen.document.selected_fleet.as_ref() == Some(away) && drawn_under(seen, stale_at))
                .then_some(())
        })
        .is_ok();
    held.release()?;
    let landed = native.observe("the drop settled on the other Fleet", |seen| {
        (seen.document.selected_fleet.as_ref() == Some(away)).then(|| seen.document.context.clone())
    });
    let saves = watched_since(&native.system.evidence, dropped)?;
    let late: Vec<&Watched> = saves
        .iter()
        .filter(|save| settled < save.asked_at_ms && save.asked_at_ms <= switched)
        .collect();
    let landed = landed.with_context(|| {
        format!(
            "The second drop never settled on the other Fleet; saves Core was asked for after the first drop: {}",
            serde_json::to_string(&saves).unwrap_or_default()
        )
    })?;
    native.keep_window("drag-drop-after-switch")?;
    grabbed_in_time(clicked_again, pressed_again)?;
    Verdict::new()
        .expect(
            "the held avatar followed both drags through their Fleet switch",
            carried && carried_again,
        )
        .expect(
            "a drag that began as the Fleet switched docks on a Vessel only the new Fleet shows",
            docked_new,
        )
        .expect(
            "a drop where a Vessel of the old Fleet was does not dock on that Vessel",
            !matches!(&landed, Scope::Vessel { id } if *id == stale),
        )
        .observed("saves after the first drop", &saves)?
        .observed("saves asked between the wait and the second click", &late)?
        .observed(
            "click to press ms",
            [clicked.until(pressed), clicked_again.until(pressed_again)],
        )
}

fn docks(native: &mut Native, streaming: &Terminal) -> Result<Verdict> {
    let native: &Native = native;
    let orbit = Orbit::around(native, &streaming.target())?;
    let (aimed, onto) = native.observe("the widest other Vessel to dock on", |seen| {
        let widest = seen
            .frame
            .elements
            .iter()
            .filter(|element| {
                element.role == voyager_contract::inspection::Role::Terminal
                    && element.key != streaming.placement().0
            })
            .max_by(|left, right| left.bounds.width.total_cmp(&right.bounds.width))?;
        Some((
            PlacementId(widest.key.clone()),
            centre_of(region(seen.frame, &widest.bounds)),
        ))
    })?;
    let mut held = native.hold(&Target::AVATAR)?;
    held.glide(&orbit.approach())?;
    let frozen = orbit.look(native, streaming)?;
    for segment in 0..AFTER {
        held.glide(&orbit.segment(segment))?;
    }
    held.glide(&line(orbit.at(AFTER * SEGMENT), onto))?;
    held.release()?;
    let landed = native
        .observe("the avatar docked on the Vessel", |seen| {
            docked_on(&seen.document.context, avatar_on_dock(seen), &aimed).then_some(())
        })
        .is_ok();
    let redrawn = rested(native, streaming, &orbit, &frozen)?.is_some();
    native.keep_window("drag-docks")?;
    Ok(Verdict::new()
        .expect(
            "a drag over streaming terminals that ends on a Vessel docks the avatar there",
            landed,
        )
        .expect(
            "once the drag ended, a streaming terminal drew its current output",
            redrawn,
        ))
}

fn docked_on(context: &Scope, on_dock: bool, placement: &PlacementId) -> bool {
    on_dock && matches!(context, Scope::Vessel { id } if id == placement)
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let terminal = Terminal::first(native)?;
    let (_, layout) = native.document()?.context("Missing saved layout")?;
    let home = fleets(&layout)
        .next()
        .map(|fleet| fleet.id.clone())
        .context("The layout has no Fleet")?;
    cases.check(native, Case::CaughtUp, |native| {
        caught_up(native, &terminal)
    })?;
    cases.check(native, Case::Kept, |native| kept(native, &terminal))?;
    cases.check(native, Case::Throughput, |native| {
        throughput(native, &terminal)
    })?;
    let mut hidden = Vec::new();
    for _ in 0..HIDDEN_FLEETS {
        hidden.push(create_fleet(native, &home)?);
    }
    show(native, &home)?;
    cases.check(native, Case::Idle, |native| follows(native, Case::Idle, 0))?;
    for index in 0..VISIBLE_STREAMS {
        start(native, &format!("load-visible-{index}"), &home)?;
    }
    native.observe("the streaming Vessels drawn", |seen| {
        (seen
            .frame
            .elements
            .iter()
            .filter(|element| element.role == voyager_contract::inspection::Role::Terminal)
            .count()
            > VISIBLE_STREAMS)
            .then_some(())
    })?;
    cases.check(native, Case::Streaming, |native| {
        follows(native, Case::Streaming, VISIBLE_STREAMS)
    })?;
    for (fleet, id) in hidden.iter().enumerate() {
        for index in 0..STREAMS_PER_HIDDEN_FLEET {
            start(native, &format!("load-hidden-{fleet}-{index}"), id)?;
        }
    }
    show(native, &home)?;
    let loaded = VISIBLE_STREAMS + HIDDEN_FLEETS * STREAMS_PER_HIDDEN_FLEET;
    cases.check(native, Case::Fleets, |native| {
        follows(native, Case::Fleets, loaded)
    })?;
    cases.check(native, Case::AfterSwitch, |native| {
        after_switch(native, &hidden[0], &home)
    })?;
    cases.check(native, Case::DropAfterSwitch, |native| {
        drop_after_switch(native, &hidden[0], &home)
    })?;
    show(native, &home)?;
    let placement = native.observe("a streaming Vessel's placement", |seen| {
        fleets(seen.document)
            .find(|fleet| fleet.id == home)?
            .placements
            .iter()
            .find(|placed| &placed.id != terminal.placement())
            .map(|placed| placed.id.clone())
    })?;
    let streamer = Terminal::bind(native, &placement)?;
    cases.check(native, Case::Docks, |native| docks(native, &streamer))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trailing(lag_ms: u64) -> Track {
        let path = glide_path((222, 292), 2.);
        let step_ms = 4;
        let sights: Vec<Sight> = (0..path.len())
            .step_by(SIGHT_MOVES)
            .map(|index| {
                let (x, y) = path[index.saturating_sub(lag_ms as usize / step_ms)];
                Sight {
                    at_ms: (index * step_ms) as u64,
                    pointer: path[index],
                    avatar: Some(Geometry {
                        x: x - 94,
                        y: y - 94,
                        width: 188,
                        height: 188,
                    }),
                }
            })
            .collect();
        Track::after(APPROACH / SIGHT_MOVES, &sights)
    }

    #[test]
    fn an_avatar_a_steady_380_ms_behind_the_pointer_follows_it_and_one_440_ms_behind_does_not() {
        for lag_ms in (0..=380).step_by(20) {
            let track = trailing(lag_ms);
            assert_eq!(track.followed, track.looks, "{lag_ms} ms behind");
        }
        assert!(!trailing(440).followed());
    }

    #[test]
    fn a_stall_in_one_rest_run_does_not_excuse_a_slow_drag() {
        let drags = [400, 400, 400, 400];
        let rests = [300, 320, 330, 340];
        let at = |first: u64, took: &[u64]| -> Vec<(u64, u64)> {
            took.iter()
                .enumerate()
                .map(|(index, took)| {
                    let from = first + index as u64 * 2_000;
                    (from, from + took)
                })
                .collect()
        };
        let (_, drag) = stall::sampled(&[], &at(1_000, &drags));
        let (stalled, rest) = stall::sampled(&[(50, 250)], &at(0, &rests));
        let samples = Samples::judged(drag).against(rest);
        assert_eq!(
            stall::judge(&stalled, &samples, within_band).outcome(),
            stall::Outcome::Missed
        );
    }

    #[test]
    fn a_drop_counts_only_when_the_avatar_docks_on_the_aimed_vessel() {
        let aimed = PlacementId("aimed".into());
        let vessel = |id: &str| Scope::Vessel {
            id: PlacementId(id.into()),
        };
        assert!(docked_on(&vessel("aimed"), true, &aimed));
        assert!(!docked_on(&vessel("beside"), true, &aimed));
        assert!(!docked_on(
            &Scope::Fleet {
                id: FleetId("fleet".into())
            },
            true,
            &aimed
        ));
        assert!(!docked_on(&vessel("aimed"), false, &aimed));
    }
}

use super::{Cases, Verdict, cases};
use crate::inspection::Target;
use crate::native::{
    CANVAS_REFRESH, Lines, Native, Stopwatch, Terminal, Wheel, after_entry, clock, epoch_millis,
    hold, pid, quote, state, vessels,
};
use crate::probe::SCROLL_LINES;
use crate::system::{Identity, until};
use crate::x11::{Key, Pixels};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::fs;
use voyager_contract::RenameTarget;

cases! {
    NormalHistory => "wheel-up-shows-earlier-output-and-wheel-down-returns-to-live-output",
    Arrows => "wheel-in-a-full-screen-program-without-mouse-mode-sends-arrow-keys",
    Mouse => "wheel-in-a-full-screen-program-with-mouse-mode-sends-wheel-reports",
    ReattachedHistory => "after-a-relaunch-the-terminal-redraws-its-screen-and-keeps-scrollback",
    ForeignExit => "a-program-outside-the-app-exiting-leaves-the-layout-unchanged",
    ExitCloses => "an-exited-shell-is-saved-closed-within-one-3-s-canvas-refresh",
}

pub const CONTROL: Case = Case::NormalHistory;

fn position(value: &Value) -> Result<i64> {
    value["position"]
        .as_i64()
        .context("Missing observed position")
}

fn received(value: &Value, input: &str) -> Result<u64> {
    value[input]
        .as_u64()
        .with_context(|| format!("Missing count of {input} that moved the probe"))
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let terminal = Terminal::first(native)?;
    terminal.focus(native)?;
    let start = terminal.settled(native, "prompt", |look| !Lines::of(look).is_empty())?;
    let prompt = Lines::of(&start);
    cases.check(native, Case::NormalHistory, |native| {
        terminal.line(native, "printf 'HISTORY-%03d\\n' {1..120}")?;
        terminal.shows(native, "HISTORY-120")?;
        let live = terminal.settled(native, "history-live", |look| {
            look != &start && Lines::of(look).ends_like(&prompt)
        })?;
        history(native, &terminal, "history", &live, Verdict::new())
    })?;
    let executable = std::env::current_exe()?;
    let encodings = [
        (
            Case::Arrows,
            "arrows",
            "keys",
            "wheel",
            "the program received cursor keys and no wheel reports",
        ),
        (
            Case::Mouse,
            "mouse",
            "wheel",
            "keys",
            "the program received wheel reports and no cursor keys",
        ),
    ];
    for (case, mode, sent, withheld, encoded) in encodings {
        cases.check(native, case, |native| {
            let path = native.system.evidence.join(format!("{mode}-state.json"));
            terminal.line(
                native,
                &format!("{} probe {} {mode}", quote(&executable)?, quote(&path)?),
            )?;
            until("native Rust terminal probe", || {
                Ok(path.exists().then_some(()))
            })?;
            let initial = state(&path)?;
            let identity = Identity::read(pid(&initial)?)?;
            let before = terminal.settled(native, &format!("{mode}-before"), |look| {
                Lines::of(look).count() == SCROLL_LINES + 1
            })?;
            let start = Lines::of(&before);
            terminal.wheel(native, Wheel::Up)?;
            let (up, upper) = terminal.settled_with(
                native,
                &format!("{mode}-up"),
                || state(&path),
                |up, look| moved(&start, &Lines::of(look), &initial, up),
            )?;
            let raised = Lines::of(&upper);
            terminal.wheel(native, Wheel::Down)?;
            let (down, lower) = terminal.settled_with(
                native,
                &format!("{mode}-down"),
                || state(&path),
                |down, look| moved(&Lines::of(look), &raised, down, &up),
            )?;
            let lowered = Lines::of(&lower);
            identity.verify()?;
            ensure!(
                pid(&up)? == identity.pid && pid(&down)? == identity.pid,
                "Probe identity changed"
            );
            let verdict = Verdict::new()
                .expect(
                    "wheel up moved the program up",
                    position(&up)? < position(&initial)?,
                )
                .expect(
                    "wheel down moved the program back down",
                    position(&down)? > position(&up)?,
                )
                .expect(
                    "wheel up draws the program's lines as many rows lower as the program moved",
                    moved(&start, &raised, &initial, &up),
                )
                .expect(
                    "wheel down draws the program's lines as many rows higher as the program moved",
                    moved(&lowered, &raised, &down, &up),
                )
                .expect(
                    encoded,
                    received(&down, sent)? > 0 && received(&down, withheld)? == 0,
                )
                .observed("initial", &initial)?
                .observed("up", &up)?
                .observed("down", &down)?
                .observed("lines before", &start)?
                .observed("lines after wheel up", &raised)?
                .observed("lines after wheel down", &lowered)?
                .observed("identity", &identity)?;
            native.press(Key::Char('q'))?;
            until("probe exit", || {
                Ok(state(&path)?["ended"].as_bool().filter(|ended| *ended))
            })?;
            terminal.same_program(native)?;
            Ok(verdict)
        })?;
    }
    cases.check(native, Case::ReattachedHistory, |native| {
        let ready = terminal.settled(native, "reattached-ready", |look| {
            Lines::of(look).ends_like(&prompt)
        })?;
        terminal.line(native, "printf 'REATTACH-%03d\\n' {1..60}")?;
        terminal.shows(native, "REATTACH-060")?;
        let kept = terminal.settled(native, "reattached-before", |look| {
            look != &ready && Lines::of(look).ends_like(&prompt)
        })?;
        let drawn = Lines::of(&kept);
        native.close()?;
        terminal.same_program(native)?;
        native.launch()?;
        terminal.focus(native)?;
        let live = terminal.settled(native, "reattached-live", |look| Lines::of(look) == drawn)?;
        let reattached = Lines::of(&live);
        let verdict = Verdict::new()
            .expect(
                "after the relaunch, the live screen draws the lines it drew before",
                !drawn.is_empty() && reattached == drawn,
            )
            .observed("lines before the relaunch", &drawn)?
            .observed("lines after the relaunch", &reattached)?;
        let verdict = history(native, &terminal, "reattached", &live, verdict)?;
        terminal.same_program(native)?;
        Ok(verdict)
    })?;
    cases.check(native, Case::ForeignExit, |native| {
        let (before, earlier) = native.document()?.context("Missing saved layout")?;
        terminal.line(
            native,
            "hc run --no-parent --no-notify --name voyager-foreign /usr/bin/true",
        )?;
        let address = until("the foreign program's exit", || {
            let listed = native
                .system
                .watch("terminal.list", json!({"all":true}))?;
            Ok(listed["terminals"].as_array().and_then(|terminals| {
                terminals
                    .iter()
                    .find(|item| item["name"] == "voyager-foreign" && item["state"] == "finished")
                    .and_then(|item| item["address"].as_str().map(str::to_owned))
            }))
        })?;
        hold(CANVAS_REFRESH)?;
        let (after, layout) = native.document()?.context("Missing saved layout")?;
        let shown = native.observe("the placed terminal after a foreign exit", |seen| {
            Some(seen.shows(&terminal.target()))
        })?;
        native.keep_window("a-program-outside-the-app-exiting-leaves-the-layout-unchanged")?;
        Verdict::new()
            .expect(
                "a program outside the app exiting in the same Core session leaves the saved layout unchanged",
                after == before,
            )
            .expect(
                "the placed terminal stays shown with no new Vessel",
                shown && vessels(&layout).count() == vessels(&earlier).count(),
            )
            .observed("foreign terminal", address)?
            .observed("layout versions", [before, after])
    })?;
    cases.check(native, Case::ExitCloses, |native| {
        let (before, _) = native.document()?.context("Missing saved layout")?;
        let ticks = native.system.evidence.join("exit-ticks");
        fs::create_dir_all(&ticks)?;
        let folder = quote(&ticks)?;
        fs::write(
            native.system.evidence.join("home").join("tick"),
            format!(
                "i=0\nuntil [ -e {folder}/stop ]; do\n  i=$((i+1))\n  date +%s%N > {folder}/at-$i\n  mkdir -p {folder}/tick-$i\n  cd {folder}/tick-$i\n  sleep 0.05\ndone\nexit\n"
            ),
        )?;
        terminal.line(native, ". ~/tick")?;
        let name = Target::name(&RenameTarget::Vessel {
            id: terminal.placement().clone(),
        });
        let tick = native.observe("a canvas observation of the ticking shell", |seen| {
            seen.label(&name).and_then(tick_of)
        })?;
        fs::write(ticks.join("stop"), "")?;
        let stopped = Stopwatch::start();
        let saved = until("a newer saved layout after the exit", || {
            Ok(native
                .document()?
                .is_some_and(|(version, _)| version > before)
                .then(clock))
        })?;
        let saved_after = stopped.lap();
        native.observe("the exited shell's Vessel closed", |seen| {
            (!seen.shows(&terminal.target()) && seen.version > before).then_some(())
        })?;
        let delay = stopped.lap();
        native.keep_window("an-exited-shell-is-saved-closed-within-one-3-s-canvas-refresh")?;
        let entered: u64 = fs::read_to_string(ticks.join(format!("at-{tick}")))?
            .trim()
            .parse()
            .context("The ticking shell's entry time")?;
        let next_refresh = after_entry(entered, CANVAS_REFRESH);
        let margin = i128::from(epoch_millis(next_refresh)?) - i128::from(epoch_millis(saved)?);
        Verdict::new()
            .expect(
                "the exited shell's Vessel is saved closed before the canvas's next 3 s observation could start",
                saved < next_refresh,
            )
            .observed("observed tick", tick)?
            .observed("refresh margin ms", margin)?
            .observed("exit to saved ms", saved_after)?
            .observed("exit to closed ms", delay)
    })
}

fn tick_of(label: &str) -> Option<u64> {
    label
        .split(" · ")
        .find_map(|part| part.strip_prefix("tick-")?.parse().ok())
}

fn moved(from: &Lines, to: &Lines, before: &Value, after: &Value) -> bool {
    let rows = position(before)
        .and_then(|before| Ok(before - position(after)?))
        .ok()
        .and_then(|rows| usize::try_from(rows).ok())
        .filter(|rows| *rows > 0);
    rows.is_some() && from.lowered(to) == rows
}

fn history(
    native: &Native,
    terminal: &Terminal,
    name: &str,
    live: &Pixels,
    verdict: Verdict,
) -> Result<Verdict> {
    let drawn = Lines::of(live);
    terminal.wheel(native, Wheel::Up)?;
    let earlier = terminal.settled(native, &format!("{name}-up"), |look| {
        drawn.lowered_below_history(&Lines::of(look))
    })?;
    let scrolled = Lines::of(&earlier);
    terminal.wheel(native, Wheel::Down)?;
    let restored = terminal.settled(native, &format!("{name}-down"), |look| look == live)?;
    verdict
        .expect(
            "wheel up draws the live screen's lines lower, below earlier history",
            drawn.lowered_below_history(&scrolled),
        )
        .expect(
            "wheel down returns to the live screen and its lines",
            !drawn.is_empty() && &restored == live,
        )
        .observed("live lines", &drawn)?
        .observed("lines after wheel up", &scrolled)?
        .observed("lines after wheel down", Lines::of(&restored))
}

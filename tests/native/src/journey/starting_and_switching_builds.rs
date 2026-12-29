use super::adopted_terminals::{address, bound_to, fleet_of};
use super::{Cases, Verdict, cases};
use crate::native::{Build, Linked, Native, STAND_IN_LINE, Terminal};
use crate::request_relay::vessel_socket;
use crate::sandbox::{CORE, HOME, LOGIN_PATH, RUNTIME};
use crate::system::until;
use anyhow::{Context as _, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::net::UnixStream;
use std::path::Path;
use voyager_contract::PlacementId;
use voyager_contract::layout_document::DOCUMENT;
use voyager_contract::place;

cases! {
    StartsInstalledBuild => "voyager-start-launches-only-the-installed-build" setup,
    SecondStartFocuses serves Principle::ProgramsOutliveViews => "a-second-voyager-start-focuses-the-running-app-and-launches-nothing",
    UpdateAndRestart serves Principle::ProgramsOutliveViews => "updating-to-a-second-build-keeps-every-program-and-the-voyage",
    Rollback serves Principle::ProgramsOutliveViews => "rollback-returns-to-the-first-build-and-keeps-every-program",
    FailedBuildReturns serves Principle::ProgramsOutliveViews => "a-build-that-fails-to-start-returns-to-the-current-build",
    CoreOnlyWhereInstalled => "starts-with-core-only-where-the-installer-put-it",
    HcRunFindsVoyager serves Principle::AgnosticOfAgentAndWorkflow => "a-program-started-with-hc-run-finds-voyager-by-name";
    "rollback-returns-to-the-first-build-and-keeps-every-program" needs "updating-to-a-second-build-keeps-every-program-and-the-voyage",
    "a-build-that-fails-to-start-returns-to-the-current-build" needs "rollback-returns-to-the-first-build-and-keeps-every-program",
}

pub const CONTROL: Case = Case::FailedBuildReturns;
pub const CORE_CONTROL: (&str, Case) = (
    "starting-and-switching-builds-core",
    Case::CoreOnlyWhereInstalled,
);

const INSTALLED_CORE: &str = "/voyager/home/.local/bin/herdr-core";
const DESKTOP_PATH: &str = "/usr/bin:/bin";
const COMMAND_LINK: &str = "/voyager/home/.local/bin/voyager";
const OWN_COMMAND: &str = "a voyager of the person's own";
const NOT_LINKED: &str = "~/.local/bin/voyager was not linked: a file is already there";
const ASKER: &str = "asker";
const ASKS: &str = r#"until [ -e "$HOME/ask" ]; do sleep 0.1; done
part="$HOME/answer.part"
mkdir "$part"
command -v voyager > "$part/name"
readlink -f "$(command -v voyager)" > "$part/runs"
printf %s "$PATH" > "$part/path"
voyager status > "$part/status" 2> "$part/refusal"
printf %s "$?" > "$part/code"
mv "$part" "$HOME/answer"
exec sleep infinity"#;

fn is_command_of(path: &Path, build: &Linked) -> bool {
    path.ends_with(Path::new("builds").join(&build.name).join("voyager"))
}

#[derive(Serialize)]
struct Answer {
    path: String,
    name: String,
    runs: String,
    code: String,
    status: String,
    refusal: String,
}

impl Answer {
    fn ran(&self, build: &Linked) -> bool {
        self.name == COMMAND_LINK && is_command_of(Path::new(&self.runs), build)
    }

    fn shows_workspace(&self, counting: &PlacementId, asker: &PlacementId) -> bool {
        let Ok(status) = serde_json::from_str::<Value>(&self.status) else {
            return false;
        };
        let lines: Vec<&str> = status["picture"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let line_of = |placement: &PlacementId| {
            let named = format!("({})", placement.0);
            lines.iter().find(|line| line.contains(&named))
        };
        self.code == "0"
            && line_of(counting).is_some()
            && line_of(asker).is_some_and(|line| line.ends_with(", you"))
    }
}

fn ask(native: &Native) -> Result<Option<Answer>> {
    let asked = Path::new(HOME).join("ask");
    native.system.act(json!({"input":"ask","path":asked}), || {
        Ok(fs::write(&asked, "")?)
    })?;
    let folder = Path::new(HOME).join("answer");
    if native
        .watch(|_| Ok(folder.is_dir().then_some(())))?
        .is_none()
    {
        return Ok(None);
    }
    let read = |name: &str| -> Result<String> {
        Ok(fs::read_to_string(folder.join(name))?.trim().to_owned())
    };
    Ok(Some(Answer {
        path: read("path")?,
        name: read("name")?,
        runs: read("runs")?,
        code: read("code")?,
        status: read("status")?,
        refusal: read("refusal")?,
    }))
}

fn put_own_command(native: &Native) -> Result<()> {
    let written = Path::new(HOME).join("own-voyager");
    native
        .system
        .act(json!({"input":"write","path":COMMAND_LINK}), || {
            let command = Path::new(COMMAND_LINK);
            fs::create_dir_all(command.parent().context("The command has no folder")?)?;
            fs::write(&written, OWN_COMMAND)?;
            Ok(fs::rename(&written, command)?)
        })
}

fn vessel_socket_ready(native: &Native, address: &str) -> Result<()> {
    let socket = vessel_socket(Path::new(RUNTIME), &native.system.session, address);
    until("the program's Vessel socket to answer", || {
        Ok(UnixStream::connect(&socket).is_ok().then_some(()))
    })
}

fn core_connections(installed: &str) -> Vec<Vec<String>> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| fs::read(entry.path().join("cmdline")).ok())
        .map(|raw| {
            raw.split(|byte| *byte == 0)
                .filter(|part| !part.is_empty())
                .map(|part| String::from_utf8_lossy(part).into_owned())
                .collect::<Vec<_>>()
        })
        .filter(|argv| {
            argv.first().is_some_and(|program| program == installed)
                && argv.get(1).is_some_and(|verb| verb == "connect")
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Serialize)]
struct Quiet {
    terminals: Vec<Value>,
    layout: Value,
}

pub(super) fn holds(linked: &Option<Linked>, sha256: &str) -> bool {
    linked
        .as_ref()
        .is_some_and(|linked| linked.sha256.as_deref() == Some(sha256))
}

pub(super) fn runs(native: &Native, sha256: &str) -> bool {
    native.running() && native.candidate.sha256 == sha256
}

pub(super) fn selected(native: &Native) -> Result<Option<String>> {
    Ok(native
        .document()?
        .and_then(|(_, layout)| layout.selected_voyage)
        .map(|voyage| voyage.0))
}

pub(super) fn count(terminal: &Terminal, native: &Native) -> Result<Option<u64>> {
    Ok(terminal
        .screen(native)?
        .lines()
        .filter_map(|line| line.trim().strip_prefix("count ")?.parse().ok())
        .max())
}

pub(super) fn climbed(
    terminal: &Terminal,
    native: &Native,
    from: Option<u64>,
) -> Result<Option<u64>> {
    let Some(from) = from else {
        return Ok(None);
    };
    native.watch(|native| Ok(count(terminal, native)?.filter(|now| *now >= from + 2)))
}

fn quiet(native: &Native) -> Result<Quiet> {
    let listed = native.system.watch("terminal.list", json!({"all":true}))?;
    let mut terminals: Vec<Value> = listed["terminals"]
        .as_array()
        .context("Core listed no terminals")?
        .iter()
        .map(|terminal| {
            json!({"address":terminal["address"],"state":terminal["state"],"pid":terminal["pid"]})
        })
        .collect();
    terminals.sort_by_key(|terminal| terminal["address"].to_string());
    let layout = native.system.watch("doc.get", json!({"name":DOCUMENT}))?;
    Ok(Quiet {
        terminals,
        layout: json!({"version":layout["version"],"value":layout["value"]}),
    })
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let first = native.install_sha256(Build::First)?;
    let second = native.install_sha256(Build::Second)?;
    let terminal = cases.make(native, Case::StartsInstalledBuild, |native| {
        let ran = native.install_start()?;
        let links = native.install_links()?;
        let running = runs(native, &first);
        let shown = running && native.verify().is_ok();
        let terminal = if running {
            Some(Terminal::counting(native)?)
        } else {
            None
        };
        let program = terminal
            .as_ref()
            .map(|terminal| terminal.program(native))
            .transpose()?;
        let counting = match &terminal {
            Some(terminal) => climbed(terminal, native, Some(0))?,
            None => None,
        };
        let verdict = Verdict::new()
            .expect("voyager start exited 0", ran.code == Some(0))
            .expect(
                "voyager start launched the installed build and nothing else",
                ran.launched_only(&first),
            )
            .expect(
                "current names the installed build, and no previous or next build is set",
                holds(&links.current, &first) && links.previous.is_none() && links.next.is_none(),
            )
            .expect("the running app is the installed build", running)
            .expect("the app's window is shown with the session's title", shown)
            .expect(
                "the program in the counting terminal is live under Core",
                program.as_ref().is_some_and(|program| {
                    program.same && program.state.as_deref() == Some("live")
                }),
            )
            .expect(
                "the counter that the profile's first shell starts is printing",
                counting.is_some(),
            )
            .observed("start", &ran)?
            .observed("links", &links)?
            .observed("program", &program)?
            .observed("counter", counting)?;
        Ok((verdict, terminal))
    })?;
    let Some(terminal) = terminal else {
        return Ok(());
    };
    cases.check(native, Case::SecondStartFocuses, |native| {
        let counted = count(&terminal, native)?;
        let viewer = native.candidate()?.clone();
        let (ran, activations) = native.activated_by(|native| native.install_start())?;
        let same = native.candidate().ok() == Some(&viewer) && native.verify().is_ok();
        let climbing = climbed(&terminal, native, counted)?;
        Verdict::new()
            .expect(
                "the counter in the counting terminal kept climbing across the second start",
                climbing.is_some(),
            )
            .expect("the second voyager start exited 0", ran.code == Some(0))
            .expect("it launched no build", ran.launched.is_empty())
            .expect(
                "no second app process runs from the install",
                ran.strays.is_empty(),
            )
            .expect(
                "the app that was running is the same process with the same window",
                same,
            )
            .expect(
                "the running app asked to activate its window",
                !activations.is_empty(),
            )
            .observed("counter", json!({"before":counted,"after":climbing}))?
            .observed("start", &ran)?
            .observed("activations", &activations)
    })?;
    cases.check(native, Case::UpdateAndRestart, |native| {
        let counted = count(&terminal, native)?;
        let voyage = selected(native)?;
        let roster = native.live_terminals()?;
        let program = terminal.program(native)?;
        let update = native.install_update(Build::Second)?;
        let staged = native.install_links()?;
        native.close()?;
        let ran = native.install_start()?;
        let links = native.install_links()?;
        let running = runs(native, &second);
        let voyage_after = selected(native)?;
        let program_after = terminal.program(native)?;
        let roster_after = native.live_terminals()?;
        let climbing = climbed(&terminal, native, counted)?;
        let by_name = fs::canonicalize(COMMAND_LINK).ok();
        Verdict::new()
            .expect(
                "the counter in the counting terminal kept climbing across the switch",
                climbing.is_some(),
            )
            .expect(
                "voyager update --from exited 0 and staged the second build as next",
                update.code == Some(0) && holds(&staged.next, &second),
            )
            .expect(
                "voyager start exited 0 and launched the second build and nothing else",
                ran.code == Some(0) && ran.launched_only(&second),
            )
            .expect(
                "current names the second build, previous the first, and next is gone",
                holds(&links.current, &second)
                    && holds(&links.previous, &first)
                    && links.next.is_none(),
            )
            .expect("the running app is the second build", running)
            .expect(
                "the second build has the same Voyage selected",
                voyage.is_some() && voyage == voyage_after,
            )
            .expect(
                "the counting terminal runs the same live program, with the same pid",
                program_after.same
                    && program_after.pid == program.pid
                    && program_after.state.as_deref() == Some("live"),
            )
            .expect("Core lists the same live terminals", roster_after == roster)
            .expect(
                "~/.local/bin/voyager runs the second build after the switch",
                holds(&links.current, &second)
                    && by_name
                        .as_deref()
                        .zip(links.current.as_ref())
                        .is_some_and(|(runs, build)| is_command_of(runs, build)),
            )
            .observed("counter", json!({"before":counted,"after":climbing}))?
            .observed("update", &update)?
            .observed("start", &ran)?
            .observed("links", json!({"staged":staged,"after":links}))?
            .observed("command", &by_name)?
            .observed("voyage", json!({"before":voyage,"after":voyage_after}))?
            .observed("program", json!({"before":program,"after":program_after}))?
            .observed("roster", json!({"before":roster,"after":roster_after}))
    })?;
    cases.check(native, Case::Rollback, |native| {
        let counted = count(&terminal, native)?;
        let voyage = selected(native)?;
        let roster = native.live_terminals()?;
        let program = terminal.program(native)?;
        let rollback = native.install_rollback()?;
        let staged = native.install_links()?;
        native.close()?;
        let ran = native.install_start()?;
        let links = native.install_links()?;
        let voyage_after = selected(native)?;
        let program_after = terminal.program(native)?;
        let roster_after = native.live_terminals()?;
        let climbing = climbed(&terminal, native, counted)?;
        Verdict::new()
            .expect(
                "the counter in the counting terminal kept climbing across the switch",
                climbing.is_some(),
            )
            .expect(
                "voyager rollback exited 0 and staged the first build as next",
                rollback.code == Some(0) && holds(&staged.next, &first),
            )
            .expect(
                "voyager start exited 0 and launched the first build and nothing else",
                ran.code == Some(0) && ran.launched_only(&first),
            )
            .expect(
                "current names the first build, previous the second, and next is gone",
                holds(&links.current, &first)
                    && holds(&links.previous, &second)
                    && links.next.is_none(),
            )
            .expect("the running app is the first build", runs(native, &first))
            .expect(
                "the first build has the same Voyage selected",
                voyage.is_some() && voyage == voyage_after,
            )
            .expect(
                "the counting terminal runs the same live program, with the same pid",
                program_after.same
                    && program_after.pid == program.pid
                    && program_after.state.as_deref() == Some("live"),
            )
            .expect("Core lists the same live terminals", roster_after == roster)
            .observed("counter", json!({"before":counted,"after":climbing}))?
            .observed("rollback", &rollback)?
            .observed("start", &ran)?
            .observed("links", json!({"staged":staged,"after":links}))?
            .observed("voyage", json!({"before":voyage,"after":voyage_after}))?
            .observed("program", json!({"before":program,"after":program_after}))?
            .observed("roster", json!({"before":roster,"after":roster_after}))
    })?;
    cases.check(native, Case::FailedBuildReturns, |native| {
        let counted = count(&terminal, native)?;
        native.close()?;
        let update = native.install_update(Build::StandIn)?;
        let stand_in = native.install_sha256(Build::StandIn)?;
        let staged = native.install_links()?;
        let back = staged
            .current
            .as_ref()
            .and_then(|linked| linked.sha256.clone())
            .context("No current build to return to before the failed start")?;
        let previous = staged
            .previous
            .as_ref()
            .and_then(|linked| linked.sha256.clone())
            .context("No previous build before the failed start")?;
        let before = quiet(native)?;
        let (ran, seen) = native.install_start_watching(quiet)?;
        ensure!(
            !seen.is_empty(),
            "The verifier read Core no time before the previous build was ready"
        );
        let changed: Vec<&Quiet> = seen.iter().filter(|seen| **seen != before).collect();
        let links = native.install_links()?;
        let log = ran.log_of(&stand_in);
        let reported = log.is_some_and(|log| {
            ran.stdout.contains(&log.display().to_string())
                && fs::read_to_string(log).is_ok_and(|text| text.contains(STAND_IN_LINE))
        });
        let climbing = climbed(&terminal, native, counted)?;
        Verdict::new()
            .expect(
                "the counter in the counting terminal kept climbing across the switch",
                climbing.is_some(),
            )
            .expect(
                "voyager update --from exited 0 and staged the stand-in as next",
                update.code == Some(0) && holds(&staged.next, &stand_in),
            )
            .expect("voyager start exited 0", ran.code == Some(0))
            .expect(
                "start launched the stand-in, then the build that was current before",
                ran.launched.len() == 2
                    && ran.log_of(&stand_in).is_some()
                    && ran.log_of(&back).is_some(),
            )
            .expect(
                "current names the build that was current before, and next is gone",
                holds(&links.current, &back) && links.next.is_none(),
            )
            .expect(
                "previous still names the build it named before the failed start",
                holds(&links.previous, &previous),
            )
            .expect(
                "start printed the stand-in's log, which holds the stand-in's output",
                reported,
            )
            .expect("the running app is the build that was current before", runs(native, &back))
            .expect(
                "Core's terminals and the layout document did not change before the previous build was ready",
                changed.is_empty(),
            )
            .observed("counter", json!({"before":counted,"after":climbing}))?
            .observed("update", &update)?
            .observed("start", &ran)?
            .observed("links", json!({"staged":staged,"after":links}))?
            .observed("before", &before)?
            .observed("reads", seen.len())?
            .observed("changed", &changed)
    })?;
    cases.check(native, Case::CoreOnlyWhereInstalled, |native| {
        native.close()?;
        fs::create_dir_all(
            std::path::Path::new(INSTALLED_CORE)
                .parent()
                .context("The installed Core has no folder")?,
        )?;
        fs::copy(crate::sandbox::CORE, INSTALLED_CORE)?;
        native.install_path = Some(DESKTOP_PATH.into());
        let started = native.install_start();
        native.install_path = None;
        let ran = started?;
        let connected = core_connections(INSTALLED_CORE);
        Verdict::new()
            .expect("voyager start exited 0", ran.code == Some(0))
            .expect("start launched one app, and it is running", ran.launched.len() == 1 && native.running())
            .expect(
                "the app reached Core through the copy in ~/.local/bin, with a PATH that lacks that folder",
                !connected.is_empty(),
            )
            .observed("path", DESKTOP_PATH)?
            .observed("core", INSTALLED_CORE)?
            .observed("connections", &connected)?
            .observed("start", &ran)
    })?;
    cases.check(native, Case::HcRunFindsVoyager, |native| {
        let (_, layout) = native.document()?.context("The app saved no layout")?;
        let fleet = fleet_of(&layout, terminal.placement())
            .context("No Fleet holds the counting terminal")?;
        let label = format!("{}=fleet:{}", place::LABEL, fleet.0);
        native.system.execute(
            CORE,
            &[
                "run", "--bg", "--name", ASKER, "--label", &label, "bash", "-c", ASKS,
            ],
            None,
        )?;
        let asker = address(native, ASKER)?;
        let placed = until("the program placed as a Vessel", || {
            Ok(native
                .document()?
                .and_then(|(_, layout)| bound_to(&layout, &asker)))
        })?
        .id;
        vessel_socket_ready(native, &asker)?;
        let current = native
            .install_links()?
            .current
            .context("The install has no current build")?;
        let sha256 = current
            .sha256
            .clone()
            .context("The current build has no hash")?;
        let answer = ask(native)?;
        native.close()?;
        put_own_command(native)?;
        let ran = native.install_start()?;
        let kept = fs::symlink_metadata(COMMAND_LINK)?.is_file()
            && fs::read_to_string(COMMAND_LINK)? == OWN_COMMAND;
        let told = ran
            .log_of(&sha256)
            .is_some_and(|log| fs::read_to_string(log).is_ok_and(|text| text.contains(NOT_LINKED)));
        Verdict::new()
            .expect(
                "the program that hc run started has the login's PATH, with ~/.local/bin and no build folder",
                answer.as_ref().is_some_and(|answer| answer.path == LOGIN_PATH),
            )
            .expect(
                "in that program, voyager by name is the link in ~/.local/bin and runs the current build",
                answer.as_ref().is_some_and(|answer| answer.ran(&current)),
            )
            .expect(
                "voyager status run by name exits 0 and shows the workspace with the program marked as you",
                answer
                    .as_ref()
                    .is_some_and(|answer| answer.shows_workspace(terminal.placement(), &placed)),
            )
            .expect(
                "with a file of the person's own at ~/.local/bin/voyager, voyager start runs the current build",
                ran.code == Some(0) && ran.launched_only(&sha256) && runs(native, &sha256),
            )
            .expect("that start leaves the person's file unchanged", kept)
            .expect("the start log says why ~/.local/bin/voyager was not linked", told)
            .observed("placement", &placed)?
            .observed("answer", &answer)?
            .observed("start", &ran)
    })
}

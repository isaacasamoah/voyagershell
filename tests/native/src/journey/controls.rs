use super::{Case, Journey};
use crate::diagnosis::Failure;
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Patched {
    Candidate,
    Second,
}

#[derive(Clone, Copy)]
enum Run<C: 'static> {
    Whole,
    Picking(&'static [C]),
}

#[derive(Clone, Copy)]
pub struct Control<C: 'static> {
    patch: &'static str,
    build: Patched,
    run: Run<C>,
    case: C,
    detail: &'static [&'static str],
}

impl<C: Case> Control<C> {
    pub const fn of(patch: &'static str, case: C) -> Self {
        Self {
            patch,
            build: Patched::Candidate,
            run: Run::Whole,
            case,
            detail: &[],
        }
    }

    pub const fn on(self, detail: &'static [&'static str]) -> Self {
        Self { detail, ..self }
    }

    pub const fn picking(self, cases: &'static [C]) -> Self {
        Self {
            run: Run::Picking(cases),
            ..self
        }
    }

    pub const fn on_second_build(self) -> Self {
        Self {
            build: Patched::Second,
            ..self
        }
    }
}

pub type Controls<C> = &'static [Control<C>];

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Registered {
    pub patch: String,
    pub build: Patched,
    pub picked: Vec<String>,
    pub case: String,
    pub detail: Vec<String>,
}

impl Registered {
    pub fn name(&self) -> &str {
        patch_name(&self.patch)
    }

    pub fn runs_as(&self) -> String {
        if self.picked.is_empty() {
            "the whole journey, with no --case".to_owned()
        } else {
            format!("--case {}", self.picked.join(","))
        }
    }
}

fn patch_name(patch: &str) -> &str {
    Path::new(patch)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(patch)
}

fn register<C: Case>(row: &Control<C>) -> Registered {
    Registered {
        patch: format!("tests/native/controls/{}.patch", row.patch),
        build: row.build,
        picked: match row.run {
            Run::Whole => Vec::new(),
            Run::Picking(cases) => cases.iter().map(|case| case.name().to_owned()).collect(),
        },
        case: row.case.name().to_owned(),
        detail: row.detail.iter().map(|text| (*text).to_owned()).collect(),
    }
}

pub fn registered<C: Case>(rows: Controls<C>) -> Vec<Registered> {
    rows.iter().map(register).collect()
}

pub fn find(journey: Journey, patch: &str, cases: &[String]) -> Result<Registered> {
    let named: Vec<Registered> = journey
        .controls()
        .into_iter()
        .filter(|row| row.name() == patch_name(patch))
        .collect();
    let mut asked: Vec<&str> = cases.iter().map(String::as_str).collect();
    asked.sort_unstable();
    let matching = |row: &Registered| {
        let mut picked: Vec<&str> = row.picked.iter().map(String::as_str).collect();
        picked.sort_unstable();
        picked == asked
    };
    if let Some(row) = named.iter().find(|row| matching(row)) {
        return Ok(row.clone());
    }
    if named.is_empty() {
        bail!(
            "The {} journey has no control {}; its patches are {}",
            journey.name(),
            patch_name(patch),
            journey
                .controls()
                .iter()
                .map(Registered::name)
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    bail!(
        "The control {} runs as {}, not as {}",
        patch_name(patch),
        named
            .iter()
            .map(Registered::runs_as)
            .collect::<Vec<_>>()
            .join(" or "),
        if cases.is_empty() {
            "the whole journey".to_owned()
        } else {
            format!("--case {}", cases.join(","))
        }
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    Caught,
    Passed,
    AnotherCase,
    Fixture,
    MissingText,
    ProductDown,
    Inconclusive,
}

#[cfg(test)]
impl Verdict {
    pub const ALL: [Verdict; 7] = [
        Verdict::Caught,
        Verdict::Passed,
        Verdict::AnotherCase,
        Verdict::Fixture,
        Verdict::MissingText,
        Verdict::ProductDown,
        Verdict::Inconclusive,
    ];
}

#[derive(Clone, Copy, Debug)]
pub struct Observed<'a> {
    result: Option<&'a str>,
    check: Option<&'a str>,
    blame: Option<&'a str>,
    kind: Option<Failure>,
    detail: Option<&'a str>,
}

impl<'a> Observed<'a> {
    pub fn of(checks: &'a Value) -> Self {
        let first = &checks["firstFailingCheck"];
        Self {
            result: checks["runtimeResult"].as_str(),
            check: first["check"].as_str(),
            blame: first["blame"].as_str(),
            kind: serde_json::from_value(first["kind"].clone()).ok(),
            detail: first["detail"].as_str(),
        }
    }
}

pub fn judge(row: &Registered, observed: &Observed) -> Verdict {
    match (observed.result, observed.blame, observed.kind) {
        (Some("passed"), _, _) => Verdict::Passed,
        (Some("failed"), Some("product"), Some(Failure::Down)) => Verdict::ProductDown,
        (Some("failed"), Some("product"), Some(_)) if observed.check != Some(row.case.as_str()) => {
            Verdict::AnotherCase
        }
        (Some("failed"), Some("product"), Some(_)) => {
            let detail = observed.detail.unwrap_or_default();
            if row.detail.is_empty() || row.detail.iter().any(|text| detail.contains(text)) {
                Verdict::Caught
            } else {
                Verdict::MissingText
            }
        }
        (_, Some("fixture"), _) => Verdict::Fixture,
        _ => Verdict::Inconclusive,
    }
}

pub fn record(row: &Registered, verdict: Verdict) -> Value {
    json!({"patch":row.patch,"case":row.case,"detail":row.detail,"caught":verdict == Verdict::Caught,"verdict":verdict})
}

pub(super) fn adopted_terminals() -> Controls<super::adopted_terminals::Case> {
    use super::adopted_terminals as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("adopted-terminals", j::CONTROL),
        Control::of("focus-names-selected-fleet", K::FocusCommandPrintsDock).on(&["voyager focus prints a focus reply that names the Vessel the avatar is docked on, by id and by path"]),
        Control::of("adopted-terminals-ended-in-view", K::EndedAdoptedRemoved).on(&["the program that ended in view is gone from its Fleet and the layout"]),
        Control::of("adopted-terminals-ended-away", K::EndedAdoptedRemoved).on(&["the program leaves the layout while the other Fleet is still shown"]),
        Control::of("focus-hook-voyagers-rules", K::FocusHookNamesDock).on(&[
            "the hook gave the agent, which is not Voyager, neither Voyager's session line nor its reply marker",
        ]),
    ];
    ROWS
}

pub(super) fn vessels_placed_by_agents() -> Controls<super::vessels_placed_by_agents::Case> {
    use super::vessels_placed_by_agents as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("vessels-placed-by-agents", j::CONTROL).on(&["voyager do workspace applied create-vessel beside a placement from that Vessel and exited 0"]),
        Control::of("agent-resize", K::AgentResizeRefused),
            Control::of("agent-plain", K::AgentStartsPlain)
                .on(&["the saved agent's launch is exactly codex"]),
            Control::of("agent-person-plain", K::PersonKeepsTableDefault)
                .on(&["with a Codex entry that names no permissions"]),
            Control::of("agent-keeps-maximize-clears", K::AgentSplitKeepsMaximize),
            Control::of("agent-voyager-keeps", K::VoyagerSplitClearsMaximize),
            Control::of("agent-keep-hides-piece", K::NewPieceShowsAfterUnmaximize),
    ];
    ROWS
}

pub(super) fn voyager_agent_switch() -> Controls<super::voyager_agent_switch::Case> {
    use super::voyager_agent_switch as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("voyager-agent-switch", j::CONTROL).on(&["the model received the rules sentence and the approved text naming that transcript"]),
        Control::of("voyager-agent-switch-late-capture", K::CodexToClaude).on(&["Claude's first message is the approved text and names that rollout"]),
            Control::of("voyager-agent-switch-not-found", K::MissingTranscript).on(&["the status line on screen says Voyager is on Claude but Codex's transcript was not found, and where it looked"]),
            Control::of("voyager-agent-switch-repeats", K::SentOnce).on(&["the saved record held no handoff once the first start was confirmed"]),
            Control::of("voyager-agent-switch-notice-fades", K::MissingTranscript).on(&["the status line on screen says Voyager is on Claude but Codex's transcript was not found, and where it looked"]),
    ];
    ROWS
}

pub(super) fn splits_and_arrangements() -> Controls<super::splits_and_arrangements::Case> {
    use super::splits_and_arrangements as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("splits-and-arrangements", j::CONTROL)
            .on(&["all three terminals are drawn where they were before maximize"]),
        Control::of("layouts-load", K::LayoutSaveLoadThenHome)
            .on(&["after Load Focus the Fleet's tree is the saved tree"]),
    ];
    ROWS
}

pub(super) fn avatar_drag() -> Controls<super::avatar_drag::Case> {
    use super::avatar_drag as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("avatar-drag", j::CONTROL),
        Control::of("avatar-drag-late", K::Idle)
            .picking(&[K::Idle])
            .on(&[j::FOLLOWED]),
        Control::of("avatar-drag-late", K::Streaming)
            .picking(&[K::Streaming])
            .on(&[j::FOLLOWED]),
        Control::of("avatar-drag-late", K::Fleets)
            .picking(&[K::Fleets])
            .on(&[j::FOLLOWED]),
    ];
    ROWS
}

pub(super) fn canvas_updates_by_voyager() -> Controls<super::canvas_updates_by_voyager::Case> {
    use super::canvas_updates_by_voyager as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("canvas-updates-by-voyager", j::CONTROL),
        Control::of("canvas-updates-by-voyager-created", K::Created),
            Control::of("canvas-updates-by-voyager-folder", K::Folder),
            Control::of("canvas-updates-by-voyager-applied", K::Applied),
            Control::of("canvas-updates-by-voyager-drawn", K::Drawn).on(&["right after the update, with no relaunch, the window drew the second view, with the sidebar toggle where that view's sidebar width puts it"]),
            Control::of("canvas-updates-by-voyager-inspected", K::Inspected),
            Control::of("canvas-updates-by-voyager-kept", K::Applied).on(&["the applied update left the Vessels, Voyages, context and selected Voyage and Fleet as they were"]),
            Control::of("canvas-updates-by-voyager-reopened", K::Reopened).picking(&[K::Reopened]),
            Control::of("canvas-updates-by-voyager-untouched", K::Applied),
            Control::of("canvas-updates-by-voyager-once", K::Created).on(&["each of the two requests took effect once, with its own request id: one new Voyage and one new flag Vessel"]),
    ];
    ROWS
}

pub(super) fn chat() -> Controls<super::chat::Case> {
    use super::chat as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("chat", j::CONTROL).on(&["while the answer streams, no part of it is drawn, and the chat shows Thinking and Send"]),
        Control::of("chat-follow", K::ScrollAndFollow).on(&["a long answer is drawn at the end of the chat, with the first message scrolled out of view"]),
            Control::of("chat-reply-marker", K::SendMessage).on(&["Voyager's answer is drawn once below the message, with Send drawn again"]),
            Control::of("rename-keeps-keyboard", K::RenameWhileVoyagerWorks).on(&["the Fleet's saved name is the typed name while Voyager's turn is still in progress"]),
            Control::of("chat-look-open", K::OpenChatLook).on(&["the composer's outline is drawn in a colour other than the one around it"]),
            Control::of("chat-look-long", K::LongAnswerLook).on(&["the margin at the left of the long answer's lines is the panel's colour"]),
            Control::of("chat-look-collapsed", K::CollapsedChatLook).on(&["with the sidebar collapsed the margin at the left of the chat is the panel's colour, so the shell behind it does not show"]),
            Control::of("chat-look-failed", K::FailedTurnLook).on(&["the failure's long error wraps onto more lines than the message that asked for it"]),
            Control::of("chat-copy", K::CopyFromChatBox).picking(&[K::CopyFromChatBox]).on(&["another X client reads exactly the selected word from the clipboard"]),
    ];
    ROWS
}

pub(super) fn voyager_on_claude() -> Controls<super::voyager_on_claude::Case> {
    use super::voyager_on_claude as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("voyager-on-claude", j::CONTROL)
            .on(&["Claude asks before running a command whose other half is not voyager"]),
        Control::of(j::ALLOW_CONTROL.0, j::ALLOW_CONTROL.1).on(&[
            "the stand-in called voyager status and then the rename, by the form the case names",
        ]),
    ];
    ROWS
}

pub(super) fn voyager_on_codex() -> Controls<super::voyager_on_codex::Case> {
    use super::voyager_on_codex as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("voyager-on-codex", j::CONTROL),
        Control::of(j::CHAT_HOLD_CONTROL.0, j::CHAT_HOLD_CONTROL.1),
        Control::of("voyager-on-codex-dock", K::DockNote),
        Control::of("voyager-on-codex-voice", K::ChatSteers),
        Control::of("voyager-on-codex-voice", K::SpokenReachesVoyager)
            .picking(&[K::SpokenReachesVoyager]),
        Control::of("voyager-on-codex-interrupt", K::SpeechStopsTheSpokenTurn),
    ];
    ROWS
}

pub(super) fn agents_list_and_exits() -> Controls<super::agents_list_and_exits::Case> {
    use super::agents_list_and_exits as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("agents-list-and-exits", j::CONTROL),
        Control::of(
            "agents-list-and-exits-unreported-idle",
            K::SilentProgramIsUnknown,
        )
        .on(&["the Agents row of an agent that never reported shows no status word"]),
        Control::of(
            "agents-list-and-exits-reported-decays",
            K::ReportStaysUntilReplaced,
        )
        .on(&["the row keeps showing Working for 3 s while the agent stays silent"]),
        Control::of(
            "agents-list-and-exits-report-sticks",
            K::ReportStaysUntilReplaced,
        )
        .on(&["the agent's next report, Idle, takes the place of Working in the row"]),
    ];
    ROWS
}

pub(super) fn starting_and_switching_builds() -> Controls<super::starting_and_switching_builds::Case>
{
    use super::starting_and_switching_builds as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("starting-and-switching-builds", j::CONTROL),
        Control::of(j::CORE_CONTROL.0, j::CORE_CONTROL.1).on(&["the app reached Core through the copy in ~/.local/bin, with a PATH that lacks that folder"]),
            Control::of("starting-and-switching-builds-installed", K::StartsInstalledBuild),
            Control::of("starting-and-switching-builds-update", K::UpdateAndRestart),
            Control::of("starting-and-switching-builds-focus", K::SecondStartFocuses),
            Control::of("starting-and-switching-builds-rollback", K::FailedBuildReturns).on(&["previous still names the build it named before the failed start"]),
            Control::of("starting-and-switching-builds-counter", K::UpdateAndRestart).on(&["the counter in the counting terminal kept climbing across the switch"]),
            Control::of("starting-and-switching-builds-link", K::HcRunFindsVoyager).picking(&[K::HcRunFindsVoyager]).on(&["in that program, voyager by name is the link in ~/.local/bin and runs the current build"]),
    ];
    ROWS
}

pub(super) fn home_and_vessel_creation() -> Controls<super::home_and_vessel_creation::Case> {
    use super::home_and_vessel_creation as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("home-and-vessel-creation", j::CONTROL).on(&["the Vessel created during the Home preparation is drawn with its terminal"]),
        Control::of("avatar-home-prepare", K::CreatedDuringAvatarHomeClickIsDrawn).on(&["a click on the avatar that the app accepted and drew, with the app prepared before it, opened the Home Vessels through terminal.attach"]),
            Control::of("home-notice-dropped", K::HomeClickThenCreateDrawsTheVessel).on(&["the Vessel created right after a click on Home from a Fleet view is drawn with its terminal"]),
            Control::of("home-terminal-every-load", K::FreshProfileStartsHomeWithOneTerminal).on(&["a fresh profile's Home Fleet holds exactly one terminal Vessel"]),
    ];
    ROWS
}

pub(super) fn terminal_input() -> Controls<super::terminal_input::Case> {
    use super::terminal_input as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("terminal-input", j::CONTROL)
            .on(&["another X client reads exactly COPYβ界 from the clipboard"]),
        Control::of("frame-stall", K::TypingEcho)
                .on(&["19 in 20 timed keys were echoed in under 60 ms"]),
            Control::of("typed-keys-echo-within-60-ms-and-never-past-100-ms-late", K::TypingEcho)
                .picking(&[K::TypingEcho])
                .on(&["19 in 20 timed keys were echoed in under 60 ms"]),
            Control::of("typed-keys-echo-within-60-ms-and-never-past-100-ms-own-cpu", K::TypingEcho)
                .picking(&[K::TypingEcho])
                .on(&["19 in 20 timed keys were echoed in under 60 ms"]),
            Control::of("terminal-input-pointer", K::PointerReachesOnlyTheVesselUnderIt)
                .picking(&[K::PointerReachesOnlyTheVesselUnderIt])
                .on(&["the click that focused the terminal beside the flag Vessel left it at revision 0 with raised false"]),
    ];
    ROWS
}

pub(super) fn layout_from_a_newer_build() -> Controls<super::layout_from_a_newer_build::Case> {
    use super::layout_from_a_newer_build as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[Control::of("layout-from-a-newer-build", j::CONTROL)];
    ROWS
}

pub(super) fn unreadable_layout() -> Controls<super::unreadable_layout::Case> {
    use super::unreadable_layout as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[Control::of("unreadable-layout", j::CONTROL)];
    ROWS
}

pub(super) fn layout_needing_a_newer_build() -> Controls<super::layout_needing_a_newer_build::Case>
{
    use super::layout_needing_a_newer_build as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[Control::of("layout-needing-a-newer-build", j::CONTROL)];
    ROWS
}

pub(super) fn vessel_packages() -> Controls<super::vessel_packages::Case> {
    use super::vessel_packages as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("vessel-packages", j::CONTROL),
        Control::of("vessel-packages-removed", K::Restored).on(&["the removal left the layout and the Vessel's saved data as they were"]),
            Control::of("vessel-packages-restored", K::Restored).on(&["after a relaunch the Vessel is still placed and draws the state it had, revision 1 with raised true"]),
    ];
    ROWS
}

pub(super) fn vessel_script() -> Controls<super::vessel_script::Case> {
    use super::vessel_script as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("vessel-script", j::CONTROL)
            .on(&["a saved edit appeared with nothing done in the app"]),
        Control::of("vessel-script-broken-replaces", K::BrokenEdit)
            .on(&["the last good version stayed drawn and its button still counted"]),
        Control::of("vessel-script-limits", K::StuckScript).on(&[
            "the endless loop was stopped with its reason and a Reload button inside the Vessel",
        ]),
        Control::of("vessel-script-focus-unbound", K::Popover)
            .picking(&[K::Popover])
            .on(&["the terminal ran the line typed after the popover opened"]),
        Control::of("vessel-script-field-focus", K::Search)
            .picking(&[K::Search])
            .on(&["the terminal ran the line typed after the search Vessel was saved"]),
        Control::of("vessel-script-frame-focus", K::Press)
            .picking(&[K::Press])
            .on(&["the field heard the key typed after the press"]),
        Control::of("vessel-script-canvas-kept", K::Unchanged)
            .picking(&[K::Unchanged])
            .on(&["the script Vessel kept its rows while the terminal beside it printed"]),
        Control::of("vessel-script-package-change-unseen", K::PackageRemoved)
            .picking(&[K::PackageRemoved])
            .on(&[
                "the open Vessel stopped drawing its script and said that its type isn't installed",
            ]),
        Control::of("vessel-script-closed-keeps-view", K::Closing)
            .on(&["reopening the closed Vessel started its script again from 0"]),
    ];
    ROWS
}

pub(super) fn vessel_programs() -> Controls<super::vessel_programs::Case> {
    use super::vessel_programs as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("vessel-programs", j::CONTROL).on(&["the program has run exactly once"]),
        Control::of("vessel-programs-forget-does-nothing", K::Forgets)
            .on(&["it leaves the list once it has ended"]),
        Control::of("vessel-programs-reading-kept", K::Closing)
            .on(&["closing the Vessel ends its reading"]),
        Control::of("vessel-programs-moves-the-person", K::Stays)
            .on(&["the person stays in the Fleet they went to"]),
    ];
    ROWS
}

pub(super) fn git_graph() -> Controls<super::git_graph::Case> {
    use super::git_graph as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("git-graph", j::CONTROL)
            .on(&["every commit of every branch and remote is listed, newest first, with its short hash, subject, author and date"]),
        Control::of("git-graph-check-always-same", K::Follows).on(&[
            "a commit made in a terminal appears at the top of the list with nothing done in the app",
        ]),
        Control::of("git-graph-always-visible", K::Hidden)
            .on(&["a hidden graph runs no Git, even after a commit"]),
    ];
    ROWS
}

pub(super) fn core_failures_and_refusals() -> Controls<super::core_failures_and_refusals::Case> {
    use super::core_failures_and_refusals as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("core-failures-and-refusals", j::CONTROL)
            .on(&["the status line says Refused and gives the owner's reason"]),
        Control::of("core-failures-and-refusals-close-refused", K::CloseRefusedChangesNothing)
            .picking(&[K::CloseRefusedChangesNothing])
            .on(&["the refused close left the saved layout and its version exactly as they were before the click"]),
    ];
    ROWS
}

pub(super) fn portals() -> Controls<super::portals::Case> {
    use super::portals as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("portals", j::CONTROL).on(&["the Portal column stays shown on every Fleet"]),
        Control::of("avatar-click-portal", K::PortalStaysInItsVoyage).on(&["a click on the parked avatar changed nothing, the new Voyage stayed selected and the Portal was not drawn"]),
            Control::of("avatar-click-portal", K::AvatarClickBesideHiddenPortalsChangesNothing).picking(&[K::AvatarClickBesideHiddenPortalsChangesNothing]).on(&["after a click on the avatar the column stayed hidden and the Portal was not drawn"]),
            Control::of("vessel-socket-arranged-only", K::ClosedPortalKeepsTheVoyagerCommand).on(&["voyager status from the closed Portal's shell exits 0"]),
    ];
    ROWS
}

pub(super) fn profile_theme() -> Controls<super::profile_theme::Case> {
    use super::profile_theme as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[Control::of("profile-theme", j::CONTROL)];
    ROWS
}

pub(super) fn profile_updates() -> Controls<super::profile_updates::Case> {
    use super::profile_updates as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("profile-updates", j::CONTROL),
        Control::of("profile-updates-kept-edit", K::KeptEditDraws)
            .on(&["the workspace is drawn although a kept first-party file cannot load"]),
        Control::of("profile-updates-script-edit", K::LiveScriptEdit)
            .on(&["the window draws the status line of the edited script while the app runs"]),
        Control::of("profile-updates-edited-package", K::EditedPackage)
            .on(&["the edited package gets no new file"]),
        Control::of("profile-updates-own-vessel", K::TheirOwn)
            .on(&["the picker still offers the Vessel the person made"]),
        Control::of(
            "profile-updates-failed-standard",
            K::FailedStandardStaysNamed,
        ),
    ];
    ROWS
}

pub(super) fn quit_and_restore() -> Controls<super::quit_and_restore::Case> {
    use super::quit_and_restore as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("quit-and-restore", j::CONTROL).on(&["Core lists the same live terminals after the relaunch"]),
        Control::of("voyager-home-portal", K::VoyagerStartsAtLaunch).on(&["the saved Voyager Vessel holds that terminal and has no placement in any Fleet or Portal"]),
            Control::of("voyager-portal-drop-rebinds", K::VoyagerKeptThroughThePortalRemoval).on(&["the same Voyager program runs: same terminal, same process and same launch line"]),
    ];
    ROWS
}

pub(super) fn release_update() -> Controls<super::release_update::Case> {
    use super::release_update as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("release-update", j::CONTROL),
        Control::of("release-update-checksum", K::BadChecksum),
            Control::of("release-update-refusal", K::SourceBuild).on_second_build().on(&["voyager update from the source build exited 1 and printed only the source-build refusal"]),
            Control::of("release-update-source", K::SourceBuild).on_second_build(),
            Control::of("release-update-card", K::CardClear),
            Control::of("release-update-card-drag", K::CardClear),
            Control::of("release-update-card-order", K::CardClear),
            Control::of("release-update-rollback", K::RollbackHolds).picking(&[K::RollbackHolds]).on(&["past its first check the first build staged nothing and downloaded nothing"]),
    ];
    ROWS
}

pub(super) fn terminal_scrolling_and_exit() -> Controls<super::terminal_scrolling_and_exit::Case> {
    use super::terminal_scrolling_and_exit as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[Control::of("terminal-scrolling-and-exit", j::CONTROL)
        .on(&["wheel up draws the live screen's lines lower, below earlier history"])];
    ROWS
}

pub(super) fn settings() -> Controls<super::settings::Case> {
    use super::settings as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("settings", j::CONTROL),
        Control::of("settings-hand-written", K::HandWritten).on(&["only the agent changed, with talk over and the file's layout kept"]),
        Control::of("settings-last-good", K::BrokenHandEdit).on(&["Claude stays marked as chosen"]),
            Control::of("restart-waits", K::RestartWaits).on(&["the dialog said the restart waits and offered Cancel restart", "Voyager finished that turn before its terminal ended"]),
            Control::of("restart-only-voyager", K::RestartStopsOnlyVoyager).on(&["the Terminal Vessel started before the restart still runs its own program"]),
            Control::of("restart-resumes", K::RestartResumes).on(&["the same conversation is kept and the new screen resumes it"]),
            Control::of("settings-broken-start", K::BrokenStart).on(&["Voyager starts on Claude, the last good choice, under the new Core, where the defaults give Codex"]),
            Control::of("settings-bad-entry-start", K::BadEntryStart).on(&["the status line on screen says Voyager didn't start, gives the entry's reason and says what to do", "the status line holds no Debug text"]),
    ];
    ROWS
}

pub(super) fn slow_core_terminal_list() -> Controls<super::slow_core_terminal_list::Case> {
    use super::slow_core_terminal_list as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("slow-core-terminal-list", j::CONTROL).on(&["the exited shell's Vessel was saved closed in under half of the hold on Core's terminal list replies"]),
    ];
    ROWS
}

pub(super) fn slow_core_save() -> Controls<super::slow_core_save::Case> {
    use super::slow_core_save as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[Control::of("slow-core-save", j::CONTROL).on(&[
        "the inspect was answered before Core's held reply to the Fleet's save was released",
    ])];
    ROWS
}

pub(super) fn docking_and_keyboard_focus() -> Controls<super::docking_and_keyboard_focus::Case> {
    use super::docking_and_keyboard_focus as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("docking-and-keyboard-focus", j::CONTROL).on(&["the canvas focus returned to the docked Vessel"]),
        Control::of("docking-and-keyboard-focus-home", K::DockHomeKeepsKeyboard).on(&["the canvas focus stayed on the Home Vessel the user had clicked"]),
            Control::of("voyager-status-and-do-calls-finish-within-50-ms-on-one-connection", K::ToolCallRoundTrip).on(&["each counted voyager status and voyager do call made one connection, wrote one request line and read one reply line on the Vessel socket"]),
            Control::of("voyager-status-and-do-calls-finish-within-50-ms-on-one-connection-slow", K::ToolCallRoundTrip).on(&["19 in 20 voyager status calls finished in under 50 ms"]),
            Control::of("a-dock-sends-voyager-nothing-within-2-s-by-default", K::DockWithNoChosenBehaviourAddsNoModelWork).on(&["Voyager's terminal heard no new line in the 2 s after the docks"]),
            Control::of("avatar-click-home", K::AvatarClickAtHomeOpensHome).on(&["a click on the avatar at home showed the Home view"]),
            Control::of("avatar-click-wait", K::AvatarClickWhileDockingHomeIsHeld).on(&["the click made while the dock waited was kept and opened the Home view once the reply landed"]),
            Control::of("dock-home-view", K::DockHomeKeepsKeyboard).on(&["a dock home from the Fleet view left the view where it was"]),
            Control::of("docking-and-keyboard-focus-home-drawn", K::DockHomeKeepsKeyboard).picking(&[K::DockTakesKeyboard, K::DockHomeKeepsKeyboard]).on(&["the new Home Vessel drawn"]),
            Control::of("avatar-click-away", K::AvatarClickAwayChangesNothing).on(&["a click on the avatar docked away from home sent no request for the window"]),
            Control::of("avatar-click-parked", K::AvatarClickParkedReturnsToDock).on(&["a click on the parked avatar showed the docked shell's Fleet with the shell drawn"]),
    ];
    ROWS
}

pub(super) fn starting_agents_from_a_terminal()
-> Controls<super::starting_agents_from_a_terminal::Case> {
    use super::starting_agents_from_a_terminal as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("starting-agents-from-a-terminal", j::CONTROL),
        Control::of(
            "starting-agents-from-a-terminal-created",
            K::CreatedAgentSitsBesideTheRetainedShell,
        )
        .on(&[
            "the agent is the new Program's foreground child, with the table's default arguments",
        ]),
    ];
    ROWS
}

pub(super) fn voice() -> Controls<super::voice::Case> {
    use super::voice as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("voice", j::CONTROL),
        Control::of("voice-turn", K::TurnWaitsForTheSentence),
        Control::of("voice-handoff", K::SmallTalkIsSent)
            .on(&["previous reply still playing after "]),
        Control::of("voice-speak", K::TypedReplyIsSilent)
            .picking(&[K::ReplyIsSpoken, K::TypedReplyIsSilent]),
        Control::of("voice-first-paragraph", K::ReplyIsSpoken).picking(&[K::ReplyIsSpoken]),
        Control::of("voice-hearing", K::RequestsAreWrittenDown)
            .picking(&[K::RequestsAreWrittenDown]),
        Control::of("voice-source-by-marker", K::SmallTalkIsSent)
            .on(&["previous reply still playing after "]),
        Control::of("voice-room", K::RoomSoundIsNeverATurn),
        Control::of("voice-quiet", K::QuietVoiceIsATurn),
        Control::of("voice-floor-wait", K::SmallTalkIsSent)
            .on(&["previous reply still playing after "]),
        Control::of("voice-click-cuts", K::ClickOffLetsTheReplyFinish),
        Control::of("voice-mic-reopens", K::ClickOffKeepsTheMicrophoneClosed),
        Control::of("voice-sentences", K::AutoKeepsTheMicrophonePaused),
        Control::of("voice-sentences", K::LongReplyIsClear).picking(&[K::LongReplyIsClear]),
        Control::of("voice-comma", K::LongSentenceSplitsAtAComma),
        Control::of("voice-limit", K::LongSentenceIsCutAtTheLimit),
        Control::of("voice-numbers", K::NumbersAreSpokenAsWords),
        Control::of("voice-streams", K::LongReplyWaitsOnlyForRendering),
        Control::of("voice-hearing-cap", K::BackstopPieceIsWrittenWhole).on(&[
            "the 60 s piece is written down whole: most words of every sentence in it, in order",
        ]),
        Control::of("voice-hearing-backlog", K::PausedRequestIsTwoMessages),
        Control::of("voice-escape", K::RestStopsTheRunningTurn),
        Control::of("voice-escape-read", K::EscapeReadCatchesABlockedVoyager),
        Control::of("voice-queued-credit", K::QueuedRestGetsBothReplies),
        Control::of("voice-ack-drop", K::SmallTalkIsSent),
        Control::of("voice-sent-first", K::RequestSaysSentAfterTheSend),
        Control::of("voice-sent-on-refusal", K::RefusalIsInTheChat),
        Control::of("voice-kept-clip", K::BadClipIsRenderedAgain),
        Control::of("voice-trim-late", K::AcknowledgementIsPrompt),
        Control::of("voice-talk-over-auto", K::AutoKeepsTheMicrophonePaused),
        Control::of("voice-engine-cache", K::EngineMemoryStaysFlat),
        Control::of(
            "voice-pieces-whole",
            K::PausesBetweenSentencesReachVoyagerWhole,
        ),
        Control::of("voice-pieces-no-marker", K::UnheardPieceIsMarked),
        Control::of("voice-click-current", K::ClickMidPieceSendsEveryWord),
    ];
    ROWS
}

pub(super) fn voice_talk_over() -> Controls<super::voice_talk_over::Case> {
    use super::voice_talk_over as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("voice-talk-over", j::CONTROL),
        Control::of("voice-no-cut", K::CutReplyStaysStopped),
        Control::of("voice-cut-unsent", K::BackchannelIsSent),
        Control::of("voice-cut-off", K::WordsAreANewTurn),
        Control::of("voice-ack-listens", K::SpeechDuringTheAcknowledgement),
    ];
    ROWS
}

pub(super) fn close_and_reopen_voyages() -> Controls<super::close_and_reopen_voyages::Case> {
    use super::close_and_reopen_voyages as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[Control::of("close-and-reopen-voyages", j::CONTROL)
        .on(&["every program of the closed Voyage stopped"])];
    ROWS
}

pub(super) fn agent_plans() -> Controls<super::agent_plans::Case> {
    use super::agent_plans as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("agent-plans", j::CONTROL)
            .on(&["voyager agents prints the same lines after a restart"]),
        Control::of("agent-plans-kindless", K::KindlessEntry)
            .on(&["the record holds no entry that has no kind"]),
        Control::of("agent-plans-claimed-sender", K::ClaimedSender)
            .on(&["voyager agents lists no plan as Voyager's"]),
        Control::of("agent-plans-unproven-tick", K::UnprovenTick)
            .on(&["the record holds no entry for the tick without proof"]),
        Control::of("agent-plans-drop-removes", K::DroppedItem)
            .on(&["the dropped item stays listed with its reason"]),
        Control::of("agent-plans-replaced", K::Resubmitted)
            .on(&["the item left out of the second send is listed as dropped"]),
        Control::of("agent-plans-tick-dropped", K::KeptTick)
            .on(&["the done item left out of the second send stays done with its proof"]),
        Control::of("agent-plans-newest-only", K::OlderOpenPlan)
            .on(&["voyager agents lists the open plan sent before the finished one"]),
        Control::of("agent-plans-stays-finished", K::WorkAfterFinish)
            .on(&["the item reopened after the finish reads as reopened with its reason"]),
        Control::of("agent-plans-tick-erased", K::StartedAgain)
            .picking(&[K::StartedAgain])
            .on(&["the item that another shell started again still shows the first shell's tick"]),
    ];
    ROWS
}

pub(super) fn missing_voyager_command() -> Controls<super::missing_voyager_command::Case> {
    use super::missing_voyager_command as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[Control::of("missing-voyager-command", j::CONTROL)];
    ROWS
}

pub(super) fn workspace() -> Controls<super::workspace::Case> {
    use super::workspace as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[
        Control::of("workspace", j::CONTROL).on(&["the saved name is the typed text"]),
        Control::of("workspace-empty-name-silent", K::RenameEmpty).on(&["the status line says a name is required"]),
        Control::of("a-docked-avatar-holds-still-at-rest-and-after-tab-bar-drops", K::RestsWherePut).on(&["a drop on the empty Fleet tab bar left the avatar docked on the Vessel, at the same bounds and pixels"]),
            Control::of("folder-at-once", K::FolderAtOnce).on(&["no header or footer says unavailable while the new Vessel opens"]),
            Control::of("other-views-park-the-avatar-and-return-it-to-its-vessel-unchanged", K::ViewsLeaveAvatarPut).on(&["switching Fleet, opening Home and switching Voyage left the dock on the Vessel"]),
            Control::of("other-views-park-the-avatar-and-return-it-to-its-vessel-unchanged-parked", K::ViewsLeaveAvatarPut).on(&["while the second Fleet is shown, the avatar is drawn at the parked size with its centre inside the status row"]),
    ];
    ROWS
}

pub(super) fn worktrees() -> Controls<super::worktrees::Case> {
    use super::worktrees as j;
    type K = j::Case;
    const ROWS: Controls<K> = &[Control::of("worktrees", j::CONTROL)
        .on(&["the dialog stays open and says a live process uses the checkout"])];
    ROWS
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnosis::Findings;
    use crate::journey::{Outcomes, Selection};
    use crate::native::Cause;
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::PathBuf;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
    }

    fn rows() -> Vec<(Journey, Registered)> {
        Journey::ALL
            .iter()
            .flat_map(|journey| journey.controls().into_iter().map(|row| (*journey, row)))
            .collect()
    }

    fn row(journey: Journey, patch: &str) -> Registered {
        journey
            .controls()
            .into_iter()
            .find(|row| row.name() == patch)
            .expect("the row is registered")
    }

    fn sources(folder: &Path, found: &mut String) {
        for entry in fs::read_dir(folder).expect("the source folder reads") {
            let path = entry.expect("the entry reads").path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && !path.ends_with("journey/controls.rs")
            {
                found.push_str(&fs::read_to_string(&path).expect("the source reads"));
            }
        }
    }

    #[test]
    fn each_control_failure_text_is_in_the_verifier_source() {
        let mut source = String::new();
        sources(&root().join("src"), &mut source);
        let mut missing = Vec::new();
        for (journey, row) in rows() {
            for text in row.detail.iter().filter(|text| !source.contains(*text)) {
                missing.push(format!("{} of {}: {text}", row.patch, journey.name()));
            }
        }
        assert!(
            missing.is_empty(),
            "expected text no verifier source holds:\n{}",
            missing.join("\n")
        );
    }

    #[test]
    fn every_journey_registers_its_own_control_first() {
        for journey in Journey::ALL {
            let rows = journey.controls();
            let first = rows.first().expect("a journey registers a control");
            assert_eq!(
                first.patch,
                format!("tests/native/controls/{}.patch", journey.name())
            );
        }
    }

    #[test]
    fn a_patch_and_its_run_register_one_control() {
        let mut seen = BTreeSet::new();
        for (journey, row) in rows() {
            assert!(
                seen.insert((row.patch.clone(), row.picked.clone())),
                "{} registers {} with the same run twice",
                journey.name(),
                row.patch
            );
        }
    }

    #[test]
    fn a_picked_run_reaches_the_case_it_must_fail() {
        for (journey, row) in rows().into_iter().filter(|(_, row)| !row.picked.is_empty()) {
            let selection = journey
                .select(&row.picked)
                .expect("the picked cases select");
            assert!(
                selection.picked.contains(&row.case.as_str()),
                "{} picks {:?} but fails {:?}",
                row.patch,
                row.picked,
                row.case
            );
        }
    }

    #[test]
    fn every_control_patch_file_is_registered() {
        let registered: BTreeSet<String> = rows().into_iter().map(|(_, row)| row.patch).collect();
        let files: BTreeSet<String> = fs::read_dir(root().join("controls"))
            .expect("the controls folder reads")
            .map(|entry| entry.expect("the entry reads").file_name())
            .map(|name| format!("tests/native/controls/{}", name.to_string_lossy()))
            .filter(|path| path.ends_with(".patch"))
            .collect();
        for file in &files {
            assert!(registered.contains(file), "{file} is not registered");
        }
    }

    #[test]
    fn the_listing_prints_each_control_with_its_case_and_text() {
        let listing = Journey::listing();
        let find = |name: &str| {
            listing
                .as_array()
                .and_then(|all| all.iter().find(|entry| entry["journey"] == name))
                .expect("the journey is listed")
        };
        let scrolling = find("terminal-scrolling-and-exit");
        let controls = scrolling["controls"]
            .as_array()
            .expect("the controls are listed");
        assert_eq!(controls.len(), 1);
        assert_eq!(
            controls[0]["case"],
            "wheel-up-shows-earlier-output-and-wheel-down-returns-to-live-output"
        );
        assert_eq!(
            controls[0]["patch"],
            "tests/native/controls/terminal-scrolling-and-exit.patch"
        );
        assert_eq!(
            controls[0]["detail"],
            json!(["wheel up draws the live screen's lines lower, below earlier history"])
        );
        assert!(scrolling.get("control").is_none() && scrolling.get("moreControls").is_none());
    }

    fn failed(check: &str, blame: &str, kind: Option<Failure>, detail: &str) -> Value {
        json!({"runtimeResult":"failed","firstFailingCheck":{"check":check,"blame":blame,"kind":kind,"detail":detail}})
    }

    fn unmet(check: &str, detail: &str) -> Value {
        failed(
            check,
            "product",
            Some(Failure::Expectation),
            &format!("The product did not meet the expectation: {detail}"),
        )
    }

    fn silent(row: Registered) -> Registered {
        Registered {
            detail: Vec::new(),
            ..row
        }
    }

    fn judged(row: &Registered, checks: &Value) -> Verdict {
        judge(row, &Observed::of(checks))
    }

    #[test]
    fn a_run_that_fails_the_rows_case_with_the_rows_text_is_caught() {
        let row = row(
            Journey::TerminalInput,
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late",
        );
        let checks = unmet(&row.case, &row.detail[0]);
        assert_eq!(judged(&row, &checks), Verdict::Caught);
        let recorded = record(&row, Verdict::Caught);
        assert_eq!(recorded["caught"], true);
        assert_eq!(recorded["verdict"], "caught");
        assert_eq!(recorded["case"], row.case);
        assert_eq!(recorded["detail"], json!(row.detail));
        assert_eq!(
            recorded["patch"],
            "tests/native/controls/typed-keys-echo-within-60-ms-and-never-past-100-ms-late.patch"
        );
    }

    #[test]
    fn a_run_that_fails_another_case_is_not_caught() {
        let row = row(
            Journey::TerminalInput,
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late",
        );
        let checks = unmet("another-case", &row.detail[0]);
        assert_eq!(judged(&row, &checks), Verdict::AnotherCase);
        assert_eq!(record(&row, Verdict::AnotherCase)["caught"], false);
    }

    #[test]
    fn a_failure_blamed_on_the_fixture_is_not_caught() {
        let row = row(
            Journey::TerminalInput,
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late",
        );
        let checks = failed(&row.case, "fixture", None, &row.detail[0]);
        assert_eq!(judged(&row, &checks), Verdict::Fixture);
    }

    #[test]
    fn a_failure_without_the_rows_text_is_not_caught() {
        let row = row(
            Journey::TerminalInput,
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late",
        );
        let checks = unmet(&row.case, "something else failed");
        assert_eq!(judged(&row, &checks), Verdict::MissingText);
    }

    #[test]
    fn a_run_that_passes_is_not_caught() {
        let row = row(
            Journey::TerminalInput,
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late",
        );
        let checks = json!({"runtimeResult":"passed","firstFailingCheck":null});
        assert_eq!(judged(&row, &checks), Verdict::Passed);
    }

    #[test]
    fn any_one_of_a_rows_texts_catches_it() {
        let row = row(Journey::Settings, "restart-waits");
        assert!(row.detail.len() > 1);
        for text in &row.detail {
            let checks = unmet(&row.case, text);
            assert_eq!(judged(&row, &checks), Verdict::Caught, "{text}");
        }
    }

    #[test]
    fn a_row_with_no_text_is_caught_by_its_case_failing_as_the_product() {
        let row = silent(row(
            Journey::TerminalScrollingAndExit,
            "terminal-scrolling-and-exit",
        ));
        let checks = unmet(&row.case, "any detail at all");
        assert_eq!(judged(&row, &checks), Verdict::Caught);
        let raised = failed(
            &row.case,
            "product",
            Some(Failure::Raised),
            "the candidate never showed the line",
        );
        assert_eq!(judged(&row, &raised), Verdict::Caught);
    }

    #[test]
    fn a_run_the_machine_stalled_or_that_left_no_verdict_is_inconclusive() {
        let row = row(
            Journey::TerminalInput,
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late",
        );
        let stalled = json!({"runtimeResult":"inconclusive","firstFailingCheck":{"check":row.case,"blame":"host","detail":"stalled"}});
        assert_eq!(judged(&row, &stalled), Verdict::Inconclusive);
        assert_eq!(judged(&row, &json!({})), Verdict::Inconclusive);
    }

    #[test]
    fn an_inconclusive_run_is_not_caught_even_when_it_blames_the_product_on_the_rows_case() {
        let row = row(
            Journey::TerminalInput,
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late",
        );
        let mut checks = unmet(&row.case, &row.detail[0]);
        checks["runtimeResult"] = json!("inconclusive");
        assert_eq!(judged(&row, &checks), Verdict::Inconclusive);
        assert_eq!(judged(&silent(row), &checks), Verdict::Inconclusive);
    }

    #[test]
    fn a_failure_that_names_no_kind_is_not_caught() {
        let row = silent(row(
            Journey::TerminalInput,
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late",
        ));
        let checks = failed(&row.case, "product", None, "any detail at all");
        assert_eq!(judged(&row, &checks), Verdict::Inconclusive);
    }

    fn recorded(journey: Journey, cause: &Cause) -> Value {
        let outcomes = Outcomes::new(journey, PathBuf::from("unsaved"), Selection::full(journey));
        let first = Findings {
            cause: Some(cause),
            outcomes: &outcomes,
            recording_error: None,
            cleanup_errors: &[],
            identity_changed: false,
        }
        .first_failing_check();
        json!({"runtimeResult":"failed","firstFailingCheck":first})
    }

    #[test]
    fn a_product_that_exited_stopped_responding_or_lost_core_is_not_caught() {
        let journey = Journey::TerminalInput;
        let row = row(
            journey,
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late",
        );
        for detail in [
            "candidate exited unexpectedly: signal 11",
            "candidate stopped responding: timed out",
            "candidate is stopped and cannot respond",
            "Core exited while the candidate was running",
        ] {
            let mut checks = recorded(journey, &Cause::Down(detail.to_owned()));
            checks["firstFailingCheck"]["check"] = json!(row.case);
            for row in [silent(row.clone()), row.clone()] {
                assert_eq!(judged(&row, &checks), Verdict::ProductDown, "{detail}");
            }
        }
        let down = record(&row, Verdict::ProductDown);
        assert_eq!(down["caught"], false);
        assert_eq!(down["verdict"], "product-down");
    }

    #[test]
    fn a_defect_the_case_raised_is_a_failure_of_the_case_it_interrupted() {
        let journey = Journey::TerminalInput;
        let row = silent(row(
            journey,
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late",
        ));
        let cause = Cause::Product("the shell did not echo the typed text".to_owned());
        let mut checks = recorded(journey, &cause);
        assert_eq!(judged(&row, &checks), Verdict::AnotherCase);
        checks["firstFailingCheck"]["check"] = json!(row.case);
        assert_eq!(judged(&row, &checks), Verdict::Caught);
    }

    #[test]
    fn a_control_is_found_by_its_patch_and_the_cases_it_runs() {
        let whole = find(Journey::TerminalInput, "frame-stall", &[]).expect("the whole run");
        assert!(whole.picked.is_empty());
        let named = find(
            Journey::TerminalInput,
            "tests/native/controls/typed-keys-echo-within-60-ms-and-never-past-100-ms-late.patch",
            std::slice::from_ref(&whole.case),
        )
        .expect("the picked run");
        assert_eq!(
            named.name(),
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late"
        );
        assert_eq!(named.picked, std::slice::from_ref(&named.case));
    }

    #[test]
    fn a_control_run_with_other_cases_than_its_row_is_refused() {
        let picked = row(
            Journey::TerminalInput,
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late",
        );
        let refusal = find(
            Journey::TerminalInput,
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late",
            &[],
        )
        .unwrap_err()
        .to_string();
        assert!(
            refusal
                .contains("typed-keys-echo-within-60-ms-and-never-past-100-ms-late runs as --case")
                && refusal.contains("not as the whole journey"),
            "{refusal}"
        );
        let other = find(
            Journey::TerminalInput,
            "typed-keys-echo-within-60-ms-and-never-past-100-ms-late",
            &["another-case".to_owned()],
        )
        .unwrap_err()
        .to_string();
        assert!(other.contains(&picked.picked.join(",")), "{other}");
        let whole = row(Journey::TerminalInput, "frame-stall");
        let refusal = find(Journey::TerminalInput, "frame-stall", &[whole.case])
            .unwrap_err()
            .to_string();
        assert!(
            refusal.contains("the whole journey, with no --case"),
            "{refusal}"
        );
    }

    #[test]
    fn a_patch_the_journey_does_not_register_is_refused() {
        let refusal = find(Journey::TerminalInput, "workspace", &[])
            .unwrap_err()
            .to_string();
        assert!(
            refusal.contains("has no control workspace") && refusal.contains("frame-stall"),
            "{refusal}"
        );
    }

    #[test]
    fn a_patch_registered_twice_in_a_journey_is_told_apart_by_its_cases() {
        let both: Vec<_> = Journey::Portals
            .controls()
            .into_iter()
            .filter(|row| row.name() == "avatar-click-portal")
            .collect();
        assert_eq!(both.len(), 2);
        for row in &both {
            let found = find(Journey::Portals, "avatar-click-portal", &row.picked)
                .expect("each run is found");
            assert_eq!(&found, row);
        }
    }
}

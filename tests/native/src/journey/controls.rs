use super::Case;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Patched {
    Candidate,
    Second,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum Basis {
    #[serde(rename = "recorded")]
    Recorded,
    #[serde(rename = "predicted, not run")]
    Predicted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Expect {
    Text(&'static [&'static str]),
    Unrecorded,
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
    basis: Basis,
    expect: Expect,
}

impl<C: Case> Control<C> {
    pub const fn of(patch: &'static str, case: C) -> Self {
        Self {
            patch,
            build: Patched::Candidate,
            run: Run::Whole,
            case,
            basis: Basis::Recorded,
            expect: Expect::Unrecorded,
        }
    }

    pub const fn on(self, text: &'static [&'static str]) -> Self {
        Self {
            expect: Expect::Text(text),
            ..self
        }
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

    pub const fn predicted(self) -> Self {
        Self {
            basis: Basis::Predicted,
            ..self
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Registered {
    pub patch: String,
    pub build: Patched,
    pub picked: Vec<&'static str>,
    pub case: &'static str,
    pub basis: Basis,
    pub expect: Expect,
}

pub fn registered<C: Case>(rows: &[Control<C>]) -> Vec<Registered> {
    rows.iter()
        .map(|row| Registered {
            patch: format!("tests/native/controls/{}.patch", row.patch),
            build: row.build,
            picked: match row.run {
                Run::Whole => Vec::new(),
                Run::Picking(cases) => cases.iter().map(|case| case.name()).collect(),
            },
            case: row.case.name(),
            basis: row.basis,
            expect: row.expect,
        })
        .collect()
}

pub(super) fn adopt_by_label() -> &'static [Control<super::adopt_by_label::Case>] {
    use super::adopt_by_label as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[Control::of("adopt-by-label", j::CONTROL)];
    ROWS
}

pub(super) fn agent_split() -> &'static [Control<super::agent_split::Case>] {
    use super::agent_split as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("agent-split", j::CONTROL),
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

pub(super) fn agent_switch() -> &'static [Control<super::agent_switch::Case>] {
    use super::agent_switch as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("agent-switch", j::CONTROL),
        Control::of("agent-switch-late-capture", K::CodexToClaude).on(&["Claude's first message is the approved text and names that rollout"]),
        Control::of("agent-switch-not-found", K::MissingTranscript).on(&["the status line on screen says Voyager is on Claude but Codex's transcript was not found, and where it looked"]),
        Control::of("agent-switch-repeats", K::SentOnce).on(&["the saved record held no handoff once the first start was confirmed"]),
        Control::of("agent-switch-notice-fades", K::MissingTranscript).on(&["the status line on screen says Voyager is on Claude but Codex's transcript was not found, and where it looked"]),
    ];
    ROWS
}

pub(super) fn arrangement() -> &'static [Control<super::arrangement::Case>] {
    use super::arrangement as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("arrangement", j::CONTROL)
            .on(&["all three terminals are drawn where they were before maximize"]),
        Control::of("layouts-load", K::LayoutSaveLoadThenHome)
            .on(&["after Load Focus the Fleet's tree is the saved tree"]),
    ];
    ROWS
}

pub(super) fn avatar_drag() -> &'static [Control<super::avatar_drag::Case>] {
    use super::avatar_drag as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[Control::of("avatar-drag", j::CONTROL)];
    ROWS
}

pub(super) fn canvas_stack() -> &'static [Control<super::canvas_stack::Case>] {
    use super::canvas_stack as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("canvas-stack", j::CONTROL),
        Control::of("canvas-stack-created", K::Created),
        Control::of("canvas-stack-folder", K::Folder),
        Control::of("canvas-stack-applied", K::Applied),
        Control::of("canvas-stack-inspected", K::Inspected),
        Control::of("canvas-stack-kept", K::Applied),
        Control::of("canvas-stack-reopened", K::Reopened),
        Control::of("canvas-stack-untouched", K::Applied),
        Control::of("canvas-stack-once", K::Created),
    ];
    ROWS
}

pub(super) fn chat() -> &'static [Control<super::chat::Case>] {
    use super::chat as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("chat", j::CONTROL).on(&["while the answer streams, no part of it is drawn, and the chat shows Thinking and Send"]),
        Control::of("chat-follow", K::ScrollAndFollow).on(&["a long answer is drawn at the end of the chat, with the first message scrolled out of view"]),
        Control::of("rename-keeps-keyboard", K::RenameWhileVoyagerWorks).on(&["the Fleet's saved name is the typed name while Voyager's turn is still in progress"]),
    ];
    ROWS
}

pub(super) fn claude_voyager() -> &'static [Control<super::claude_voyager::Case>] {
    use super::claude_voyager as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("claude-voyager", j::CONTROL),
        Control::of(j::ALLOW_CONTROL.0, j::ALLOW_CONTROL.1),
    ];
    ROWS
}

pub(super) fn codex_voyager() -> &'static [Control<super::codex_voyager::Case>] {
    use super::codex_voyager as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("codex-voyager", j::CONTROL),
        Control::of(j::CHAT_HOLD_CONTROL.0, j::CHAT_HOLD_CONTROL.1),
        Control::of("codex-voyager-dock", K::DockNote),
        Control::of("codex-voyager-voice", K::ChatSteers),
        Control::of("codex-voyager-voice", K::SpokenReachesVoyager)
            .picking(&[K::SpokenReachesVoyager]),
        Control::of("codex-voyager-interrupt", K::SpeechStopsTheSpokenTurn).predicted(),
    ];
    ROWS
}

pub(super) fn core_events() -> &'static [Control<super::core_events::Case>] {
    use super::core_events as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("core-events", j::CONTROL),
        Control::of("core-events-unreported-idle", K::SilentProgramIsUnknown)
            .on(&["the Agents row of an agent that never reported shows no status word"]),
        Control::of("core-events-reported-decays", K::ReportStaysUntilReplaced)
            .on(&["the row keeps showing Working for 3 s while the agent stays silent"]),
    ];
    ROWS
}

pub(super) fn daily_start() -> &'static [Control<super::daily_start::Case>] {
    use super::daily_start as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("daily-start", j::CONTROL),
        Control::of(j::CORE_CONTROL.0, j::CORE_CONTROL.1),
        Control::of("daily-start-installed", K::StartsInstalledBuild).predicted(),
        Control::of("daily-start-update", K::UpdateAndRestart).predicted(),
        Control::of("daily-start-focus", K::SecondStartFocuses),
        Control::of("daily-start-rollback", K::FailedBuildReturns),
        Control::of("daily-start-counter", K::UpdateAndRestart),
    ];
    ROWS
}

pub(super) fn home_create() -> &'static [Control<super::home_create::Case>] {
    use super::home_create as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("home-create", j::CONTROL),
        Control::of("avatar-home-prepare", K::CreatedDuringAvatarHomeClickIsDrawn).on(&["a click on the avatar that the app accepted and drew, with the app prepared before it, opened the Home Vessels through terminal.attach"]),
        Control::of("home-notice-dropped", K::HomeClickThenCreateDrawsTheVessel).predicted().on(&["the Vessel created right after a click on Home from a Fleet view is drawn with its terminal"]),
        Control::of("home-terminal-every-load", K::FreshProfileStartsHomeWithOneTerminal).on(&["a fresh profile's Home Fleet holds exactly one terminal Vessel"]),
    ];
    ROWS
}

pub(super) fn input() -> &'static [Control<super::input::Case>] {
    use super::input as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("terminal-input", j::CONTROL)
            .on(&["another X client reads exactly COPYβ界 from the clipboard"]),
        Control::of("frame-stall", K::TypingEcho)
            .on(&["19 in 20 timed keys were echoed in under 60 ms"]),
    ];
    ROWS
}

pub(super) fn layout_compat() -> &'static [Control<super::layout_compat::Case>] {
    use super::layout_compat as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[Control::of("layout-compat", j::CONTROL)];
    ROWS
}

pub(super) fn layout_corrupt() -> &'static [Control<super::layout_corrupt::Case>] {
    use super::layout_corrupt as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[Control::of("layout-corrupt", j::CONTROL)];
    ROWS
}

pub(super) fn layout_refused() -> &'static [Control<super::layout_refused::Case>] {
    use super::layout_refused as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[Control::of("layout-refused", j::CONTROL)];
    ROWS
}

pub(super) fn manifest_vessel() -> &'static [Control<super::manifest_vessel::Case>] {
    use super::manifest_vessel as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[Control::of("manifest-vessel", j::CONTROL)];
    ROWS
}

pub(super) fn outcomes() -> &'static [Control<super::outcomes::Case>] {
    use super::outcomes as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[Control::of("outcomes", j::CONTROL)];
    ROWS
}

pub(super) fn portals() -> &'static [Control<super::portals::Case>] {
    use super::portals as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("portals", j::CONTROL).on(&["the Portal column stays shown on every Fleet"]),
        Control::of("avatar-click-portal", K::PortalStaysInItsVoyage).predicted().on(&["a click on the parked avatar changed nothing, the new Voyage stayed selected and the Portal was not drawn"]),
        Control::of("avatar-click-portal", K::AvatarClickBesideHiddenPortalsChangesNothing).picking(&[K::AvatarClickBesideHiddenPortalsChangesNothing]).predicted().on(&["after a click on the avatar the column stayed hidden and the Portal was not drawn"]),
        Control::of("vessel-socket-arranged-only", K::ClosedPortalKeepsTheVoyagerCommand).on(&["voyager status from the closed Portal's shell exits 0"]),
    ];
    ROWS
}

pub(super) fn profile() -> &'static [Control<super::profile::Case>] {
    use super::profile as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[Control::of("profile", j::CONTROL)];
    ROWS
}

pub(super) fn profile_updates() -> &'static [Control<super::profile_updates::Case>] {
    use super::profile_updates as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("profile-updates", j::CONTROL),
        Control::of("profile-updates-kept-edit", K::KeptEditDraws),
        Control::of(
            "profile-updates-failed-standard",
            K::FailedStandardStaysNamed,
        ),
    ];
    ROWS
}

pub(super) fn quit_restore() -> &'static [Control<super::quit_restore::Case>] {
    use super::quit_restore as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("quit-restore", j::CONTROL).on(&["Core lists the same live terminals after the relaunch"]),
        Control::of("voyager-home-portal", K::VoyagerStartsAtLaunch).on(&["the saved Voyager Vessel holds that terminal and has no placement in any Fleet or Portal"]),
        Control::of("voyager-portal-drop-rebinds", K::VoyagerKeptThroughThePortalRemoval).on(&["the same Voyager program runs: same terminal, same process and same launch line"]),
    ];
    ROWS
}

pub(super) fn release_update() -> &'static [Control<super::release_update::Case>] {
    use super::release_update as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("release-update", j::CONTROL),
        Control::of("release-update-checksum", K::BadChecksum),
        Control::of("release-update-refusal", K::SourceBuild).on_second_build(),
        Control::of("release-update-source", K::SourceBuild).on_second_build(),
        Control::of("release-update-card", K::CardClear),
        Control::of("release-update-card-drag", K::CardClear),
        Control::of("release-update-card-order", K::CardClear),
    ];
    ROWS
}

pub(super) fn scrolling() -> &'static [Control<super::scrolling::Case>] {
    use super::scrolling as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[Control::of("terminal-scrolling", j::CONTROL)
        .on(&["wheel up draws the live screen's lines lower, below earlier history"])];
    ROWS
}

pub(super) fn settings() -> &'static [Control<super::settings::Case>] {
    use super::settings as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("settings", j::CONTROL),
        Control::of("settings-last-good", K::BrokenHandEdit).on(&["Claude stays marked as chosen"]),
        Control::of("restart-waits", K::RestartWaits).on(&["the dialog said the restart waits and offered Cancel restart", "Voyager finished that turn before its terminal ended"]),
        Control::of("restart-only-voyager", K::RestartStopsOnlyVoyager).on(&["the Terminal Vessel started before the restart still runs its own program"]),
        Control::of("restart-resumes", K::RestartResumes).on(&["the same conversation is kept and the new screen resumes it"]),
        Control::of("settings-broken-start", K::BrokenStart).on(&["Voyager starts on Claude, the last good choice, under the new Core, where the defaults give Codex"]),
        Control::of("settings-bad-entry-start", K::BadEntryStart).on(&["the status line on screen says Voyager didn't start, gives the entry's reason and says what to do", "the status line holds no Debug text"]),
    ];
    ROWS
}

pub(super) fn slow_list() -> &'static [Control<super::slow_list::Case>] {
    use super::slow_list as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[Control::of("slow-list", j::CONTROL)];
    ROWS
}

pub(super) fn slow_save() -> &'static [Control<super::slow_save::Case>] {
    use super::slow_save as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[Control::of("slow-save", j::CONTROL)];
    ROWS
}

pub(super) fn socket_dock() -> &'static [Control<super::socket_dock::Case>] {
    use super::socket_dock as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("socket-dock", j::CONTROL),
        Control::of("socket-dock-home", K::DockHomeKeepsKeyboard).on(&["the canvas focus stayed on the Home Vessel the user had clicked"]),
        Control::of("tool-call-round-trip", K::ToolCallRoundTrip).on(&["each counted voyager status and voyager do call made one connection, wrote one request line and read one reply line on the Vessel socket"]),
        Control::of("tool-call-round-trip-slow", K::ToolCallRoundTrip).on(&["19 in 20 voyager status calls and 19 in 20 voyager do calls finished in under 50 ms"]),
        Control::of("dock-with-no-chosen-behaviour-adds-no-model-work", K::DockWithNoChosenBehaviourAddsNoModelWork).on(&["Voyager's terminal heard no new line in the 2 s after the docks"]),
        Control::of("avatar-click-home", K::AvatarClickAtHomeOpensHome).on(&["a click on the avatar at home showed the Home view"]),
        Control::of("avatar-click-wait", K::AvatarClickWhileDockingHomeIsHeld).predicted().on(&["the click made while the dock waited was kept and opened the Home view once the reply landed"]),
        Control::of("dock-home-view", K::DockHomeKeepsKeyboard).predicted().on(&["a dock home from the Fleet view left the view where it was"]),
        Control::of("avatar-click-away", K::AvatarClickAwayChangesNothing).predicted().on(&["a click on the avatar docked away from home sent no request for the window"]),
        Control::of("avatar-click-parked", K::AvatarClickParkedReturnsToDock).predicted().on(&["a click on the parked avatar showed the docked shell's Fleet with the shell drawn"]),
    ];
    ROWS
}

pub(super) fn terminal_agent() -> &'static [Control<super::terminal_agent::Case>] {
    use super::terminal_agent as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("terminal-agent", j::CONTROL),
        Control::of(
            "terminal-agent-created",
            K::CreatedAgentSitsBesideTheRetainedShell,
        ),
    ];
    ROWS
}

pub(super) fn voice() -> &'static [Control<super::voice::Case>] {
    use super::voice as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("voice", j::CONTROL),
        Control::of("voice-turn", K::TurnWaitsForTheSentence),
        Control::of("voice-handoff", K::SmallTalkIsSent)
            .on(&["previous reply still playing after "]),
        Control::of("voice-speak", K::TypedReplyIsSilent)
            .picking(&[K::ReplyIsSpoken, K::TypedReplyIsSilent]),
        Control::of("voice-first-paragraph", K::ReplyIsSpoken),
        Control::of("voice-hearing", K::RequestsAreWrittenDown),
        Control::of("voice-reply-marker", K::AutoKeepsTheMicrophonePaused),
        Control::of("voice-reply-marker", K::ReplyIsSpoken).picking(&[K::ReplyIsSpoken]),
        Control::of("voice-room", K::RoomSoundIsNeverATurn),
        Control::of("voice-quiet", K::QuietVoiceIsATurn),
        Control::of("voice-floor-wait", K::TurnWaitsForTheSentence)
            .predicted()
            .on(&["previous reply still playing after "]),
        Control::of("voice-click-cuts", K::ClickOffLetsTheReplyFinish),
        Control::of("voice-mic-reopens", K::ClickOffKeepsTheMicrophoneClosed),
        Control::of("voice-sentences", K::AutoKeepsTheMicrophonePaused),
        Control::of("voice-sentences", K::LongReplyIsClear).picking(&[K::LongReplyIsClear]),
        Control::of("voice-comma", K::LongSentenceSplitsAtAComma),
        Control::of("voice-limit", K::LongSentenceIsCutAtTheLimit),
        Control::of("voice-numbers", K::NumbersAreSpokenAsWords),
        Control::of("voice-streams", K::LongReplyWaitsOnlyForRendering),
        Control::of("voice-hearing-cap", K::BackstopPieceIsWrittenWhole),
        Control::of("voice-hearing-backlog", K::PausedRequestIsTwoMessages),
        Control::of("voice-escape", K::RestStopsTheRunningTurn),
        Control::of("voice-escape-read", K::EscapeReadCatchesABlockedVoyager),
        Control::of("voice-queued-credit", K::QueuedRestGetsBothReplies),
        Control::of("voice-ack-drop", K::SmallTalkIsSent),
        Control::of("voice-sent-first", K::RequestSaysSentAfterTheSend),
        Control::of("voice-sent-on-refusal", K::RefusalIsInTheChat),
        Control::of("voice-kept-clip", K::SmallTalkIsSent),
        Control::of("voice-trim-late", K::AcknowledgementIsPrompt),
        Control::of("voice-talk-over-auto", K::AutoKeepsTheMicrophonePaused),
        Control::of("voice-engine-cache", K::EngineMemoryStaysFlat).predicted(),
        Control::of("voice-pieces-whole", K::UnheardPieceIsMarked).predicted(),
        Control::of("voice-pieces-no-marker", K::UnheardPieceIsMarked).predicted(),
        Control::of("voice-click-current", K::ClickMidPieceSendsEveryWord).predicted(),
    ];
    ROWS
}

pub(super) fn voice_talk_over() -> &'static [Control<super::voice_talk_over::Case>] {
    use super::voice_talk_over as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("voice-talk-over", j::CONTROL),
        Control::of("voice-no-cut", K::CutReplyStaysStopped),
        Control::of("voice-cut-unsent", K::BackchannelIsSent),
        Control::of("voice-cut-off", K::WordsAreANewTurn),
        Control::of("voice-ack-listens", K::SpeechDuringTheAcknowledgement),
    ];
    ROWS
}

pub(super) fn voyage_close() -> &'static [Control<super::voyage_close::Case>] {
    use super::voyage_close as j;
    type K = j::Case;
    const ROWS: &[Control<K>] =
        &[Control::of("voyage-close", j::CONTROL)
            .on(&["every program of the closed Voyage stopped"])];
    ROWS
}

pub(super) fn voyager_command() -> &'static [Control<super::voyager_command::Case>] {
    use super::voyager_command as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[Control::of("voyager-command", j::CONTROL)];
    ROWS
}

pub(super) fn workspace() -> &'static [Control<super::workspace::Case>] {
    use super::workspace as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[
        Control::of("workspace", j::CONTROL).on(&["the saved name is the typed text"]),
        Control::of("rests-where-put", K::RestsWherePut).on(&["a drop on the empty Fleet tab bar left the avatar docked on the Vessel, at the same bounds and pixels"]),
        Control::of("folder-at-once", K::FolderAtOnce).on(&["no header or footer says unavailable while the new Vessel opens"]),
        Control::of("views-leave-avatar-put", K::ViewsLeaveAvatarPut).on(&["switching Fleet, opening Home and switching Voyage left the dock on the Vessel"]),
        Control::of("views-leave-avatar-put-parked", K::ViewsLeaveAvatarPut).on(&["while the second Fleet is shown, the avatar is drawn at the parked size with its centre inside the status row"]),
    ];
    ROWS
}

pub(super) fn worktrees() -> &'static [Control<super::worktrees::Case>] {
    use super::worktrees as j;
    type K = j::Case;
    const ROWS: &[Control<K>] = &[Control::of("worktrees", j::CONTROL)
        .on(&["the dialog stays open and says a live process uses the checkout"])];
    ROWS
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::journey::Journey;
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::{Path, PathBuf};

    const ORPHANS: &[&str] = &[
        "voice.before-adapter",
        "voice-click-cuts.before-adapter",
        "voice-mic-reopens.before-adapter",
        "voice-streams.before-adapter",
        "voice-join-blocked.before-voyager-adapter",
        "voice-join-escape.before-voyager-adapter",
    ];

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
    }

    fn rows() -> Vec<(Journey, Registered)> {
        Journey::ALL
            .iter()
            .flat_map(|journey| journey.controls().into_iter().map(|row| (*journey, row)))
            .collect()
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
            let names: Vec<String> = row.picked.iter().map(|name| (*name).to_owned()).collect();
            let selection = journey.select(&names).expect("the picked cases select");
            assert!(
                selection.picked.contains(&row.case),
                "{} picks {:?} but fails {}",
                row.patch,
                row.picked,
                row.case
            );
        }
    }

    #[test]
    fn each_control_failure_text_is_in_the_verifier_source() {
        let mut source = String::new();
        sources(&root().join("src"), &mut source);
        let mut missing = Vec::new();
        for (journey, row) in rows() {
            if let Expect::Text(texts) = row.expect {
                for text in texts.iter().filter(|text| !source.contains(**text)) {
                    missing.push(format!("{} of {}: {text}", row.patch, journey.name()));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "expected text no verifier source holds:\n{}",
            missing.join("\n")
        );
    }

    #[test]
    fn every_control_patch_file_is_registered_or_an_orphan() {
        let registered: BTreeSet<String> = rows().into_iter().map(|(_, row)| row.patch).collect();
        let orphans: BTreeSet<String> = ORPHANS
            .iter()
            .map(|name| format!("tests/native/controls/{name}.patch"))
            .collect();
        let files: BTreeSet<String> = fs::read_dir(root().join("controls"))
            .expect("the controls folder reads")
            .map(|entry| entry.expect("the entry reads").file_name())
            .map(|name| format!("tests/native/controls/{}", name.to_string_lossy()))
            .filter(|path| path.ends_with(".patch"))
            .collect();
        for file in &files {
            assert!(
                registered.contains(file) || orphans.contains(file),
                "{file} is neither registered nor an orphan"
            );
        }
        for orphan in &orphans {
            assert!(files.contains(orphan), "{orphan} is listed but gone");
            assert!(!registered.contains(orphan), "{orphan} is also registered");
        }
    }

    #[test]
    fn the_listing_prints_each_control_with_its_case_and_basis() {
        let listing = Journey::listing();
        let find = |name: &str| {
            listing
                .as_array()
                .and_then(|all| all.iter().find(|entry| entry["journey"] == name))
                .expect("the journey is listed")
        };
        let scrolling = find("terminal-scrolling");
        assert_eq!(scrolling["control"]["case"], "normal-history");
        assert_eq!(
            scrolling["control"]["patch"],
            "tests/native/controls/terminal-scrolling.patch"
        );
        assert_eq!(scrolling["control"]["basis"], "recorded");
        assert!(
            scrolling["moreControls"]
                .as_array()
                .is_some_and(Vec::is_empty)
        );
        let dock = find("socket-dock");
        let predicted = dock["moreControls"]
            .as_array()
            .and_then(|more| {
                more.iter()
                    .find(|row| row["case"] == "avatar-click-away-changes-nothing")
            })
            .expect("the avatar click row is listed");
        assert_eq!(predicted["basis"], "predicted, not run");
        assert!(
            dock["moreControls"][0]["expect"].is_object()
                || dock["moreControls"][0]["expect"] == "unrecorded"
        );
    }
}

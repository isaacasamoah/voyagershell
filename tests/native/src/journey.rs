mod adopted_terminals;
mod agent_plans;
mod agents_list_and_exits;
mod avatar_drag;
mod canvas_updates_by_voyager;
mod chat;
mod close_and_reopen_voyages;
pub(crate) mod controls;
mod core_failures_and_refusals;
mod docking_and_keyboard_focus;
mod git_graph;
mod home_and_vessel_creation;
mod layout;
mod layout_from_a_newer_build;
mod layout_needing_a_newer_build;
mod missing_voyager_command;
mod portals;
mod profile_theme;
mod profile_updates;
mod quit_and_restore;
mod release_update;
mod settings;
mod slow_core_save;
mod slow_core_terminal_list;
mod splits_and_arrangements;
mod starting_agents_from_a_terminal;
mod starting_and_switching_builds;
mod terminal_input;
mod terminal_scrolling_and_exit;
mod unreadable_layout;
mod vessel_packages;
mod vessel_programs;
mod vessel_script;
mod vessels_placed_by_agents;
mod voice;
mod voice_talk_over;
mod voyager_agent_switch;
mod voyager_do;
mod voyager_on_claude;
mod voyager_on_codex;
mod workspace;
mod worktrees;

use crate::diagnosis::Failure;
use crate::lifecycle::Event;
use crate::native::{Native, Sidebar, TalkOver};
use crate::stall;
use crate::system::save;
use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::marker::PhantomData;
use std::path::PathBuf;

pub trait Case: Copy + 'static {
    const NAMES: &'static [&'static str];
    const SETUP: &'static [&'static str];
    const NEEDS: &'static [(&'static str, &'static str)];
    const SERVES: &'static [&'static [::voyager_principles::Principle]];
    fn name(self) -> &'static str;
}

macro_rules! cases {
    (@setup setup $name:literal) => {
        $name
    };
    ($($variant:ident $(serves $(Principle::$principle:ident)|+)? => $name:literal $($setup:ident)?),+ $(,)? $(; $($later:literal needs $earlier:literal),+ $(,)?)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum Case {
            $($variant),+
        }

        impl crate::journey::Case for Case {
            const NAMES: &'static [&'static str] = &[$($name),+];
            const SETUP: &'static [&'static str] = &[$($($crate::journey::cases!(@setup $setup $name),)?)+];
            const NEEDS: &'static [(&'static str, &'static str)] = &[$($(($later, $earlier),)+)?];
            const SERVES: &'static [&'static [::voyager_principles::Principle]] = &[$(&[$($(::voyager_principles::Principle::$principle),+)?]),+];

            fn name(self) -> &'static str {
                match self {
                    $(Case::$variant => $name),+
                }
            }
        }
    };
}
pub(crate) use cases;

macro_rules! journeys {
    ($(
        $variant:ident => $name:literal in $module:ident,
        sidebar: $sidebar:expr,
        window: $window:expr
    );+ $(;)?) => {
        #[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
        pub enum Journey {
            $(#[serde(rename = $name)] $variant),+
        }

        impl Journey {
            pub const ALL: &'static [Journey] = &[$(Journey::$variant),+];

            pub fn name(self) -> &'static str {
                match self {
                    $(Journey::$variant => $name),+
                }
            }

            pub fn cases(self) -> &'static [&'static str] {
                match self {
                    $(Journey::$variant => <$module::Case as Case>::NAMES),+
                }
            }

            pub fn setup(self) -> &'static [&'static str] {
                match self {
                    $(Journey::$variant => <$module::Case as Case>::SETUP),+
                }
            }

            pub fn needs(self) -> &'static [(&'static str, &'static str)] {
                match self {
                    $(Journey::$variant => <$module::Case as Case>::NEEDS),+
                }
            }

            pub fn serves(self) -> &'static [&'static [::voyager_principles::Principle]] {
                match self {
                    $(Journey::$variant => <$module::Case as Case>::SERVES),+
                }
            }

            pub fn controls(self) -> Vec<controls::Registered> {
                match self {
                    $(Journey::$variant => controls::registered(controls::$module())),+
                }
            }

            pub fn source(self) -> &'static str {
                match self {
                    $(Journey::$variant => concat!("tests/native/src/journey/", stringify!($module), ".rs")),+
                }
            }

            pub fn sidebar(self) -> Option<Sidebar> {
                match self {
                    $(Journey::$variant => $sidebar),+
                }
            }

            pub fn window(self) -> Option<(u16, u16)> {
                match self {
                    $(Journey::$variant => $window),+
                }
            }

            pub fn drive(self, native: &mut Native, outcomes: &mut Outcomes) -> Result<()> {
                match self {
                    $(Journey::$variant => {
                        $module::drive(native, &mut Cases::<$module::Case>::over(outcomes))
                    }),+
                }
            }
        }
    };
}

journeys! {
    TerminalScrollingAndExit => "terminal-scrolling-and-exit" in terminal_scrolling_and_exit, sidebar: None, window: None;
    Workspace => "workspace" in workspace, sidebar: Some(Sidebar::Open), window: Some((1180, 1000));
    QuitAndRestore => "quit-and-restore" in quit_and_restore, sidebar: None, window: None;
    CloseAndReopenVoyages => "close-and-reopen-voyages" in close_and_reopen_voyages, sidebar: Some(Sidebar::Open), window: Some((1180, 1000));
    SplitsAndArrangements => "splits-and-arrangements" in splits_and_arrangements, sidebar: Some(Sidebar::Open), window: None;
    Portals => "portals" in portals, sidebar: Some(Sidebar::Open), window: Some((1800, 1000));
    Chat => "chat" in chat, sidebar: Some(Sidebar::Open), window: Some((1180, 1000));
    TerminalInput => "terminal-input" in terminal_input, sidebar: None, window: None;
    ProfileTheme => "profile-theme" in profile_theme, sidebar: None, window: None;
    ProfileUpdates => "profile-updates" in profile_updates, sidebar: None, window: None;
    LayoutFromANewerBuild => "layout-from-a-newer-build" in layout_from_a_newer_build, sidebar: Some(Sidebar::Open), window: Some((1180, 1000));
    LayoutNeedingANewerBuild => "layout-needing-a-newer-build" in layout_needing_a_newer_build, sidebar: None, window: None;
    UnreadableLayout => "unreadable-layout" in unreadable_layout, sidebar: None, window: None;
    SlowCoreSave => "slow-core-save" in slow_core_save, sidebar: Some(Sidebar::Open), window: Some((1180, 1000));
    CoreFailuresAndRefusals => "core-failures-and-refusals" in core_failures_and_refusals, sidebar: Some(Sidebar::Open), window: Some((1180, 1000));
    AgentsListAndExits => "agents-list-and-exits" in agents_list_and_exits, sidebar: None, window: None;
    SlowCoreTerminalList => "slow-core-terminal-list" in slow_core_terminal_list, sidebar: Some(Sidebar::Open), window: Some((1180, 1000));
    AdoptedTerminals => "adopted-terminals" in adopted_terminals, sidebar: Some(Sidebar::Open), window: Some((1800, 1000));
    DockingAndKeyboardFocus => "docking-and-keyboard-focus" in docking_and_keyboard_focus, sidebar: Some(Sidebar::Open), window: Some((1180, 1000));
    VesselsPlacedByAgents => "vessels-placed-by-agents" in vessels_placed_by_agents, sidebar: Some(Sidebar::Open), window: Some((1800, 1000));
    StartingAgentsFromATerminal => "starting-agents-from-a-terminal" in starting_agents_from_a_terminal, sidebar: Some(Sidebar::Open), window: Some((1800, 1000));
    HomeAndVesselCreation => "home-and-vessel-creation" in home_and_vessel_creation, sidebar: Some(Sidebar::Open), window: Some((1180, 1000));
    Worktrees => "worktrees" in worktrees, sidebar: Some(Sidebar::Open), window: Some((1180, 1000));
    VesselPackages => "vessel-packages" in vessel_packages, sidebar: Some(Sidebar::Open), window: Some((1180, 1000));
    VesselScript => "vessel-script" in vessel_script, sidebar: Some(Sidebar::Open), window: Some((1180, 1000));
    VesselPrograms => "vessel-programs" in vessel_programs, sidebar: Some(Sidebar::Open), window: Some((1450, 940));
    GitGraph => "git-graph" in git_graph, sidebar: Some(Sidebar::Open), window: Some((1450, 940));
    CanvasUpdatesByVoyager => "canvas-updates-by-voyager" in canvas_updates_by_voyager, sidebar: Some(Sidebar::Open), window: Some((1180, 1000));
    Voice => "voice" in voice, sidebar: Some(Sidebar::Open), window: Some((1180, 1000));
    MissingVoyagerCommand => "missing-voyager-command" in missing_voyager_command, sidebar: None, window: None;
    VoyagerOnCodex => "voyager-on-codex" in voyager_on_codex, sidebar: None, window: None;
    VoyagerOnClaude => "voyager-on-claude" in voyager_on_claude, sidebar: None, window: None;
    VoyagerAgentSwitch => "voyager-agent-switch" in voyager_agent_switch, sidebar: None, window: None;
    AvatarDrag => "avatar-drag" in avatar_drag, sidebar: Some(Sidebar::Open), window: Some((1800, 1000));
    VoiceTalkOver => "voice-talk-over" in voice_talk_over, sidebar: Some(Sidebar::Open), window: Some((1180, 1000));
    StartingAndSwitchingBuilds => "starting-and-switching-builds" in starting_and_switching_builds, sidebar: None, window: None;
    ReleaseUpdate => "release-update" in release_update, sidebar: None, window: None;
    Settings => "settings" in settings, sidebar: None, window: None;
    AgentPlans => "agent-plans" in agent_plans, sidebar: None, window: None;
}

impl Journey {
    pub fn names() -> Vec<&'static str> {
        Self::ALL.iter().map(|journey| journey.name()).collect()
    }

    pub fn parse(name: &str) -> Result<Self> {
        match Self::ALL.iter().find(|journey| journey.name() == name) {
            Some(journey) => Ok(*journey),
            None => bail!(
                "Journey {name} has not migrated to Rust; the native journeys are {}",
                Self::names().join(", ")
            ),
        }
    }

    pub fn beside_command(self) -> bool {
        !matches!(self, Self::MissingVoyagerCommand)
    }

    pub fn installs(self) -> Option<crate::native::InstallLayout> {
        match self {
            Self::StartingAndSwitchingBuilds => Some(crate::native::InstallLayout::Local),
            Self::ReleaseUpdate => Some(crate::native::InstallLayout::Release),
            _ => None,
        }
    }

    pub fn traces_tools(self) -> bool {
        matches!(self, Self::AvatarDrag)
    }

    pub fn select(self, names: &[String]) -> Result<Selection> {
        let cases = self.cases();
        let mut picked: Vec<&'static str> = Vec::new();
        for name in names {
            let Some(case) = cases.iter().find(|case| **case == name.as_str()) else {
                bail!(
                    "Case {name} is not a case of the {} journey; its cases are {}",
                    self.name(),
                    cases.join(", ")
                );
            };
            ensure!(!picked.contains(case), "Case {name} is named twice");
            picked.push(case);
        }
        if picked.is_empty() {
            return Ok(Selection::full(self));
        }
        let mut wanted: Vec<&'static str> = picked.clone();
        wanted.extend(self.setup());
        while let Some(earlier) = self
            .needs()
            .iter()
            .find(|(later, earlier)| wanted.contains(later) && !wanted.contains(earlier))
            .map(|(_, earlier)| *earlier)
        {
            wanted.push(earlier);
        }
        let ordered = |keep: &dyn Fn(&&'static str) -> bool| -> Vec<&'static str> {
            cases.iter().filter(|case| keep(case)).copied().collect()
        };
        let left_out = ordered(&|case| !wanted.contains(case));
        Ok(Selection {
            partial: !left_out.is_empty(),
            picked: ordered(&|case| picked.contains(case)),
            included: ordered(&|case| wanted.contains(case) && !picked.contains(case)),
            left_out,
        })
    }

    pub fn core_delay(self) -> Option<&'static str> {
        match self {
            Self::SlowCoreSave => Some(slow_core_save::HOLD),
            Self::CoreFailuresAndRefusals => Some(core_failures_and_refusals::HOLD),
            Self::SlowCoreTerminalList => Some(slow_core_terminal_list::HOLD),
            Self::HomeAndVesselCreation => Some(home_and_vessel_creation::HOLD),
            Self::DockingAndKeyboardFocus => Some(docking_and_keyboard_focus::HOLD),
            Self::AvatarDrag => Some(avatar_drag::WATCH),
            _ => None,
        }
    }

    pub fn talk_over(self) -> Option<TalkOver> {
        match self {
            Self::VoiceTalkOver => Some(TalkOver::On),
            _ => None,
        }
    }

    pub fn claude_home(self, picked: Vec<String>) -> Result<(Vec<String>, bool)> {
        match self {
            Self::VoyagerOnClaude => {
                let (cases, home) = voyager_on_claude::home(&picked)?;
                Ok((cases, home == voyager_on_claude::Home::DefaultMode))
            }
            _ => Ok((picked, false)),
        }
    }

    pub fn listing() -> Value {
        Self::ALL
            .iter()
            .map(|journey| {
                let external: Vec<_> = journey
                    .inputs()
                    .external
                    .iter()
                    .map(|input| json!({"input":input,"asksFor":input.asks_for()}))
                    .collect();
                json!({"journey":journey,"cases":journey.cases(),"setup":journey.setup(),"needs":journey.needs(),"externalInputs":external,"sidebar":journey.sidebar(),"smallestWindow":journey.window(),"coreDelay":journey.core_delay(),"talkOver":journey.talk_over(),"controls":journey.controls()})
            })
            .collect()
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Selection {
    partial: bool,
    picked: Vec<&'static str>,
    included: Vec<&'static str>,
    #[serde(rename = "leftOut")]
    left_out: Vec<&'static str>,
}

impl Selection {
    pub fn full(journey: Journey) -> Self {
        Self {
            partial: false,
            picked: journey.cases().to_vec(),
            included: Vec::new(),
            left_out: Vec::new(),
        }
    }

    pub fn summary(&self) -> Option<String> {
        self.partial.then(|| {
            let count = self.left_out.len();
            format!(
                "PARTIAL: {count} {} left out, not a journey pass. Left out: {}",
                if count == 1 { "case" } else { "cases" },
                self.left_out.join(", ")
            )
        })
    }
}

#[derive(Default, Serialize)]
pub struct Verdict {
    expectations: Vec<Expectation>,
    observed: Map<String, Value>,
}

#[derive(Serialize)]
struct Expectation {
    expected: &'static str,
    held: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    timed: Option<stall::Timed>,
}

impl Expectation {
    fn outcome(&self) -> stall::Outcome {
        match &self.timed {
            Some(timed) => timed.outcome(),
            None if self.held => stall::Outcome::Held,
            None => stall::Outcome::Missed,
        }
    }
}

impl Verdict {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn expect(mut self, expected: &'static str, held: bool) -> Self {
        self.expectations.push(Expectation {
            expected,
            held,
            timed: None,
        });
        self
    }

    pub fn expect_timed(
        mut self,
        expected: &'static str,
        stalls: &stall::Stalls,
        samples: &stall::Samples,
        holds: impl Fn(&[crate::native::Elapsed], &[crate::native::Elapsed]) -> bool,
    ) -> Self {
        let timed = stall::judge(stalls, samples, holds);
        self.expectations.push(Expectation {
            expected,
            held: timed.outcome() == stall::Outcome::Held,
            timed: Some(timed),
        });
        self
    }

    pub fn observed(mut self, name: &'static str, value: impl Serialize) -> Result<Self> {
        let value = serde_json::to_value(value)
            .with_context(|| format!("The observed value {name} cannot be recorded"))?;
        self.observed.insert(name.into(), value);
        Ok(self)
    }

    pub fn passed(&self) -> bool {
        !self.expectations.is_empty() && self.expectations.iter().all(|item| item.held)
    }

    pub fn first_unmet(&self) -> Option<&'static str> {
        self.first(stall::Outcome::Missed)
    }

    fn first_stalled(&self) -> Option<&Expectation> {
        self.expectations
            .iter()
            .find(|item| item.outcome() == stall::Outcome::HostStalled)
    }

    fn first(&self, outcome: stall::Outcome) -> Option<&'static str> {
        self.expectations
            .iter()
            .find(|item| item.outcome() == outcome)
            .map(|item| item.expected)
    }

    fn timed(&self) -> impl Iterator<Item = (&'static str, &stall::Timed)> {
        self.expectations
            .iter()
            .filter_map(|item| Some((item.expected, item.timed.as_ref()?)))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    Passed,
    Failed,
    Inconclusive,
    Interrupted,
    Skipped,
    LeftOut,
}

#[derive(Serialize)]
struct Outcome {
    case: &'static str,
    status: Status,
    #[serde(flatten)]
    verdict: Verdict,
}

pub struct Outcomes {
    cases: Vec<Outcome>,
    path: PathBuf,
    selection: Selection,
}

impl Outcomes {
    pub fn new(journey: Journey, path: PathBuf, selection: Selection) -> Self {
        let cases = journey
            .cases()
            .iter()
            .map(|case| Outcome {
                case,
                status: if selection.left_out.contains(case) {
                    Status::LeftOut
                } else {
                    Status::Skipped
                },
                verdict: Verdict::new(),
            })
            .collect();
        Self {
            cases,
            path,
            selection,
        }
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    pub fn passed(&self) -> bool {
        self.cases
            .iter()
            .all(|case| matches!(case.status, Status::Passed | Status::LeftOut))
    }

    pub fn unrun_message(&self, case: &str) -> String {
        if !self.selection.partial {
            return format!("The driver ended without running the declared case {case}");
        }
        let earlier: Vec<&str> = self
            .cases
            .iter()
            .take_while(|outcome| outcome.case != case)
            .filter(|outcome| outcome.status == Status::LeftOut)
            .map(|outcome| outcome.case)
            .collect();
        format!(
            "The picked case {case} did not run. It probably needs an earlier case that was left out ({}). Declare the dependency with needs in the journey, or pick that case too.",
            earlier.join(", ")
        )
    }

    pub fn unrun(&self) -> Option<&'static str> {
        let ended = |case: &Outcome| matches!(case.status, Status::Failed | Status::Interrupted);
        if self.cases.iter().any(ended) {
            return None;
        }
        self.next().map(|index| self.cases[index].case)
    }

    pub fn interrupted(&self) -> Option<&'static str> {
        self.cases
            .iter()
            .find(|case| case.status == Status::Interrupted)
            .map(|case| case.case)
    }

    pub fn first_failure(&self) -> Option<Value> {
        let failed = self
            .cases
            .iter()
            .find(|case| case.status == Status::Failed)?;
        let unmet = failed.verdict.first_unmet()?;
        Some(
            json!({"check":failed.case,"blame":"product","kind":Failure::Expectation,"detail":format!("The product did not meet the expectation: {unmet}"),"observed":failed.verdict.observed}),
        )
    }

    pub fn first_stall(&self) -> Option<Value> {
        let (case, stalled) = self.cases.iter().find_map(|case| {
            (case.status == Status::Inconclusive)
                .then(|| Some((case, case.verdict.first_stalled()?)))
                .flatten()
        })?;
        Some(
            json!({"check":case.case,"blame":"host","detail":format!("The machine stalled while the case timed the expectation: {}. Inside the late samples, tasks in the run waited for a CPU while other processes on the machine used it, for long enough to cover the miss, so the run proves nothing about the product's speed. Rerun it on a quiet machine. Only a result from a quiet machine decides this case.", stalled.expected),"timed":stalled.timed,"observed":case.verdict.observed}),
        )
    }

    pub fn observation(&self) -> Event {
        if self.passed() {
            Event::Match
        } else if self.host_stalled() {
            Event::Unavailable
        } else {
            Event::Mismatch
        }
    }

    fn host_stalled(&self) -> bool {
        !self.failed()
            && self
                .cases
                .iter()
                .any(|case| case.status == Status::Inconclusive)
    }

    pub fn timed(&self) -> Value {
        Value::Array(
            self.cases
                .iter()
                .flat_map(|case| {
                    case.verdict.timed().map(|(expected, timed)| {
                        json!({"case":case.case,"expected":expected,"timed":timed})
                    })
                })
                .collect(),
        )
    }

    pub fn save(&self, error: Option<&str>) -> Result<()> {
        save(
            &self.path,
            &json!({"cases":self.cases,"selection":self.selection,"error":error}),
        )
    }

    fn failed(&self) -> bool {
        self.cases.iter().any(|case| case.status == Status::Failed)
    }

    fn next(&self) -> Option<usize> {
        self.cases
            .iter()
            .position(|outcome| outcome.status == Status::Skipped)
    }

    fn open(&self, case: &'static str) -> Result<Option<usize>> {
        ensure!(
            self.interrupted().is_none(),
            "Case {case} ran after an interrupted case"
        );
        if self.failed() {
            return Ok(None);
        }
        if self
            .cases
            .iter()
            .any(|outcome| outcome.case == case && outcome.status == Status::LeftOut)
        {
            return Ok(None);
        }
        match self.next() {
            Some(index) if self.cases[index].case == case => Ok(Some(index)),
            Some(index) => bail!(
                "Case {case} ran out of the declared order; {} comes next",
                self.cases[index].case
            ),
            None => bail!("Case {case} ran after every declared case had run"),
        }
    }

    fn close(&mut self, index: usize, verdict: Option<Verdict>) -> Result<()> {
        let outcome = &mut self.cases[index];
        outcome.status = match &verdict {
            Some(verdict) if verdict.passed() => Status::Passed,
            Some(verdict) if verdict.first_unmet().is_some() => Status::Failed,
            Some(verdict) if verdict.first_stalled().is_some() => Status::Inconclusive,
            _ => Status::Interrupted,
        };
        let judged = outcome.status != Status::Interrupted;
        if let Some(verdict) = verdict {
            outcome.verdict = verdict;
            ensure!(
                judged,
                "The case {} stated no expectation, so it judged nothing",
                outcome.case
            );
        }
        Ok(())
    }
}

pub struct Cases<'a, C: Case> {
    outcomes: &'a mut Outcomes,
    case: PhantomData<C>,
}

impl<'a, C: Case> Cases<'a, C> {
    fn over(outcomes: &'a mut Outcomes) -> Self {
        Self {
            outcomes,
            case: PhantomData,
        }
    }

    pub fn check(
        &mut self,
        native: &mut Native,
        case: C,
        run: impl FnOnce(&mut Native) -> Result<Verdict>,
    ) -> Result<()> {
        self.make(native, case, |native| Ok((run(native)?, Some(()))))
            .map(drop)
    }

    pub fn make<T>(
        &mut self,
        native: &mut Native,
        case: C,
        run: impl FnOnce(&mut Native) -> Result<(Verdict, Option<T>)>,
    ) -> Result<Option<T>> {
        let name = case.name();
        let Some(index) = self.outcomes.open(name)? else {
            return Ok(None);
        };
        native.system.record(json!({"event":"case","case":name}))?;
        let judged = run(native).and_then(|(verdict, made)| {
            ensure!(
                verdict.passed() || !native.halted(),
                "The candidate was not running when the case {name} judged it"
            );
            Ok((verdict, made))
        });
        let finished = match judged {
            Ok((verdict, made)) => {
                let passed = verdict.passed();
                self.outcomes
                    .close(index, Some(verdict))
                    .map(|()| made.filter(|_| passed))
            }
            Err(error) => self.outcomes.close(index, None).and(Err(error)),
        };
        let saved = self.outcomes.save(None);
        let made = finished?;
        match saved.and_then(|()| native.keep_window(&format!("case-{name}"))) {
            Err(error) if self.outcomes.failed() => native
                .system
                .record(json!({"event":"unkept","case":name,"error":format!("{error:#}")}))
                .map(|()| made),
            kept => kept.map(|()| made),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::Cause;
    use std::collections::BTreeSet;
    use std::path::Path;
    use std::process::Command;
    use voyager_principles::serves;

    const JOURNEY: Journey = Journey::TerminalScrollingAndExit;

    mod declared {
        cases! {
            Open => "open" setup,
            Judged => "judged",
            Seeded => "seeded" setup,
        }
    }

    #[test]
    fn setup_cases_are_declared_beside_their_names() {
        use declared::Case as Declared;
        assert_eq!(Declared::NAMES, ["open", "judged", "seeded"]);
        assert_eq!(Declared::SETUP, ["open", "seeded"]);
        let names = [Declared::Open, Declared::Judged, Declared::Seeded].map(Case::name);
        assert_eq!(names, Declared::NAMES);
    }

    fn outcomes() -> Outcomes {
        Outcomes::new(JOURNEY, PathBuf::from("unsaved"), Selection::full(JOURNEY))
    }

    fn judge(outcomes: &mut Outcomes, case: &'static str, verdict: Option<Verdict>) -> Result<()> {
        match outcomes.open(case)? {
            Some(index) => outcomes.close(index, verdict),
            None => Ok(()),
        }
    }

    fn held() -> Option<Verdict> {
        Some(Verdict::new().expect("it held", true))
    }

    fn statuses(outcomes: &Outcomes) -> Vec<String> {
        let saved = serde_json::to_value(&outcomes.cases).expect("serializable outcomes");
        saved
            .as_array()
            .expect("a list of cases")
            .iter()
            .map(|case| {
                format!(
                    "{}:{}",
                    case["case"].as_str().unwrap(),
                    case["status"].as_str().unwrap()
                )
            })
            .collect()
    }

    #[test]
    fn journey_names_and_case_names_are_unique() {
        let names: BTreeSet<_> = Journey::names().into_iter().collect();
        assert_eq!(names.len(), Journey::ALL.len());
        for journey in Journey::ALL {
            let cases: BTreeSet<_> = journey.cases().iter().collect();
            assert_eq!(cases.len(), journey.cases().len(), "{}", journey.name());
            assert_eq!(Journey::parse(journey.name()).unwrap(), *journey);
        }
        let refusal = Journey::parse("imaginary").unwrap_err().to_string();
        assert!(refusal.contains("imaginary") && refusal.contains(JOURNEY.name()));
    }

    #[test]
    fn only_the_talk_over_journey_launches_the_app_with_talk_over_on() {
        for journey in Journey::ALL {
            let wanted = (*journey == Journey::VoiceTalkOver).then_some(TalkOver::On);
            assert_eq!(journey.talk_over(), wanted, "{}", journey.name());
        }
        assert_eq!(
            (TalkOver::VARIABLE, TalkOver::On.value()),
            ("VOYAGER_VOICE_TALK_OVER", "on")
        );
    }

    #[test]
    fn every_control_patch_still_applies() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let patches = Journey::ALL
            .iter()
            .flat_map(|journey| journey.controls())
            .map(|row| row.patch);
        for patch in patches {
            let check = Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(["apply", "--check", &patch])
                .output()
                .expect("git runs");
            assert!(
                check.status.success(),
                "{patch} no longer applies: {}",
                String::from_utf8_lossy(&check.stderr)
            );
        }
    }

    #[test]
    fn a_verdict_without_expectations_does_not_pass() -> Result<()> {
        assert!(!Verdict::new().passed());
        assert!(!Verdict::new().observed("seen", 1)?.passed());
        assert!(Verdict::new().expect("it held", true).passed());
        Ok(())
    }

    #[test]
    fn a_case_without_expectations_is_a_journey_fault_not_a_product_failure() -> Result<()> {
        let mut outcomes = outcomes();
        let [first, second, ..] = JOURNEY.cases() else {
            bail!("The journey declares fewer than two cases");
        };
        let unjudged = Verdict::new().observed("seen", 1)?;
        let fault =
            judge(&mut outcomes, first, Some(unjudged)).expect_err("An unjudged case closed");
        assert!(fault.to_string().contains(first));
        assert_eq!(outcomes.interrupted(), Some(*first));
        assert!(outcomes.first_failure().is_none() && !outcomes.passed());
        assert_eq!(
            statuses(&outcomes)[..2],
            [format!("{first}:interrupted"), format!("{second}:skipped")]
        );
        Ok(())
    }

    #[test]
    fn an_observed_value_that_cannot_be_recorded_fails_the_case() {
        struct Unrecordable;
        impl Serialize for Unrecordable {
            fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
                Err(serde::ser::Error::custom("no shape"))
            }
        }
        let fault = Verdict::new()
            .expect("it held", true)
            .observed("seen", Unrecordable)
            .err()
            .expect("An unrecordable value was stored");
        assert!(format!("{fault:#}").contains("seen") && format!("{fault:#}").contains("no shape"));
    }

    #[test]
    fn a_journey_passes_only_when_every_declared_case_passed_in_order() -> Result<()> {
        let mut outcomes = outcomes();
        assert!(!outcomes.passed() && outcomes.first_failure().is_none());
        let [first, second, rest @ ..] = JOURNEY.cases() else {
            bail!("The journey declares fewer than two cases");
        };
        assert_eq!(outcomes.unrun(), Some(*first));
        assert!(judge(&mut outcomes, second, held()).is_err());
        judge(&mut outcomes, first, held())?;
        assert!(judge(&mut outcomes, first, held()).is_err());
        judge(&mut outcomes, second, held())?;
        assert!(!outcomes.passed());
        for case in rest {
            assert_eq!(outcomes.unrun(), Some(*case));
            judge(&mut outcomes, case, held())?;
        }
        assert!(outcomes.passed() && outcomes.unrun().is_none());
        assert!(judge(&mut outcomes, first, held()).is_err());
        Ok(())
    }

    fn picked(journey: Journey, names: &[&str]) -> Result<Selection> {
        journey.select(
            &names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn an_unknown_case_is_refused_naming_the_cases_of_the_journey() {
        let refusal = picked(Journey::DockingAndKeyboardFocus, &["no-such-case"])
            .unwrap_err()
            .to_string();
        assert!(refusal.contains("no-such-case") && refusal.contains("docking-and-keyboard-focus"));
        for case in Journey::DockingAndKeyboardFocus.cases() {
            assert!(refusal.contains(case), "{refusal}");
        }
    }

    #[test]
    fn no_pick_is_the_full_run_and_a_pick_that_covers_every_case_is_not_partial() -> Result<()> {
        let journey = Journey::DockingAndKeyboardFocus;
        assert!(!journey.select(&[])?.partial);
        let every: Vec<&str> = journey.cases().to_vec();
        let all = picked(journey, &every)?;
        assert!(!all.partial && all.left_out.is_empty());
        Ok(())
    }

    #[test]
    fn a_picked_case_pulls_in_the_case_it_needs_and_leaves_the_rest_out() -> Result<()> {
        let selection = picked(
            Journey::DockingAndKeyboardFocus,
            &["a-click-on-the-avatar-docked-on-a-fleet-changes-nothing"],
        )?;
        assert!(selection.partial);
        assert_eq!(
            selection.picked,
            ["a-click-on-the-avatar-docked-on-a-fleet-changes-nothing"]
        );
        assert_eq!(
            selection.included,
            [
                "a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard",
                "a-click-on-the-avatar-docked-home-shows-the-home-view"
            ]
        );
        assert_eq!(
            selection.left_out.len(),
            Journey::DockingAndKeyboardFocus.cases().len() - 3
        );
        assert!(
            !selection
                .left_out
                .contains(&"a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard")
        );
        Ok(())
    }

    #[test]
    fn a_case_that_uses_the_state_of_earlier_cases_pulls_them_in_when_picked_alone() -> Result<()> {
        let table: &[(Journey, &str, &[&str])] = &[
            (
                Journey::AgentPlans,
                "a-dropped-item-stays-listed-with-its-reason",
                &["a-tick-without-proof-is-refused-and-nothing-is-saved"],
            ),
            (
                Journey::AgentPlans,
                "a-finished-plan-reads-the-same-after-a-restart",
                &[
                    "a-tick-without-proof-is-refused-and-nothing-is-saved",
                    "a-dropped-item-stays-listed-with-its-reason",
                ],
            ),
            (
                Journey::Workspace,
                "a-new-vessel-shows-its-folder-and-branch-within-1-s",
                &["splitting-a-vessel-right-runs-a-new-shell-beside-it"],
            ),
            (
                Journey::Workspace,
                "dragging-the-avatar-onto-a-vessel-docks-it-there",
                &["splitting-a-vessel-right-runs-a-new-shell-beside-it"],
            ),
            (
                Journey::Workspace,
                "an-avatar-docked-on-a-fleet-floats-and-stays-sharp",
                &[
                    "splitting-a-vessel-right-runs-a-new-shell-beside-it",
                    "dragging-the-avatar-onto-a-vessel-docks-it-there",
                ],
            ),
            (
                Journey::Workspace,
                "the-compact-avatar-is-sharp-and-docks-back-on-the-vessel",
                &[
                    "splitting-a-vessel-right-runs-a-new-shell-beside-it",
                    "dragging-the-avatar-onto-a-vessel-docks-it-there",
                    "an-avatar-docked-on-a-fleet-floats-and-stays-sharp",
                ],
            ),
            (
                Journey::Workspace,
                "a-docked-avatar-holds-still-at-rest-and-after-tab-bar-drops",
                &[
                    "splitting-a-vessel-right-runs-a-new-shell-beside-it",
                    "dragging-the-avatar-onto-a-vessel-docks-it-there",
                    "an-avatar-docked-on-a-fleet-floats-and-stays-sharp",
                    "the-compact-avatar-is-sharp-and-docks-back-on-the-vessel",
                ],
            ),
            (
                Journey::Workspace,
                "creating-a-fleet-selects-a-new-fleet-2-with-one-vessel",
                &[
                    "splitting-a-vessel-right-runs-a-new-shell-beside-it",
                    "dragging-the-avatar-onto-a-vessel-docks-it-there",
                    "an-avatar-docked-on-a-fleet-floats-and-stays-sharp",
                    "the-compact-avatar-is-sharp-and-docks-back-on-the-vessel",
                ],
            ),
            (
                Journey::Workspace,
                "switching-fleets-keeps-the-avatar-docked-on-the-vessel",
                &[
                    "splitting-a-vessel-right-runs-a-new-shell-beside-it",
                    "dragging-the-avatar-onto-a-vessel-docks-it-there",
                    "an-avatar-docked-on-a-fleet-floats-and-stays-sharp",
                    "the-compact-avatar-is-sharp-and-docks-back-on-the-vessel",
                    "creating-a-fleet-selects-a-new-fleet-2-with-one-vessel",
                ],
            ),
            (
                Journey::Workspace,
                "a-fleet-tab-click-sends-keys-to-its-last-focused-vessel",
                &[
                    "splitting-a-vessel-right-runs-a-new-shell-beside-it",
                    "dragging-the-avatar-onto-a-vessel-docks-it-there",
                    "an-avatar-docked-on-a-fleet-floats-and-stays-sharp",
                    "the-compact-avatar-is-sharp-and-docks-back-on-the-vessel",
                    "creating-a-fleet-selects-a-new-fleet-2-with-one-vessel",
                    "switching-fleets-keeps-the-avatar-docked-on-the-vessel",
                ],
            ),
            (
                Journey::Workspace,
                "creating-a-voyage-opens-it-in-the-focused-terminals-folder",
                &[
                    "splitting-a-vessel-right-runs-a-new-shell-beside-it",
                    "dragging-the-avatar-onto-a-vessel-docks-it-there",
                    "an-avatar-docked-on-a-fleet-floats-and-stays-sharp",
                    "the-compact-avatar-is-sharp-and-docks-back-on-the-vessel",
                    "creating-a-fleet-selects-a-new-fleet-2-with-one-vessel",
                    "switching-fleets-keeps-the-avatar-docked-on-the-vessel",
                ],
            ),
            (
                Journey::Workspace,
                "switching-voyages-keeps-the-avatar-docked-on-the-vessel",
                &[
                    "splitting-a-vessel-right-runs-a-new-shell-beside-it",
                    "dragging-the-avatar-onto-a-vessel-docks-it-there",
                    "an-avatar-docked-on-a-fleet-floats-and-stays-sharp",
                    "the-compact-avatar-is-sharp-and-docks-back-on-the-vessel",
                    "creating-a-fleet-selects-a-new-fleet-2-with-one-vessel",
                    "switching-fleets-keeps-the-avatar-docked-on-the-vessel",
                    "creating-a-voyage-opens-it-in-the-focused-terminals-folder",
                ],
            ),
            (
                Journey::Workspace,
                "a-voyage-click-sends-keys-to-its-fleets-last-focused-vessel",
                &[
                    "splitting-a-vessel-right-runs-a-new-shell-beside-it",
                    "dragging-the-avatar-onto-a-vessel-docks-it-there",
                    "an-avatar-docked-on-a-fleet-floats-and-stays-sharp",
                    "the-compact-avatar-is-sharp-and-docks-back-on-the-vessel",
                    "creating-a-fleet-selects-a-new-fleet-2-with-one-vessel",
                    "switching-fleets-keeps-the-avatar-docked-on-the-vessel",
                    "creating-a-voyage-opens-it-in-the-focused-terminals-folder",
                    "switching-voyages-keeps-the-avatar-docked-on-the-vessel",
                ],
            ),
            (
                Journey::Workspace,
                "other-views-park-the-avatar-and-return-it-to-its-vessel-unchanged",
                &[
                    "splitting-a-vessel-right-runs-a-new-shell-beside-it",
                    "dragging-the-avatar-onto-a-vessel-docks-it-there",
                    "an-avatar-docked-on-a-fleet-floats-and-stays-sharp",
                    "the-compact-avatar-is-sharp-and-docks-back-on-the-vessel",
                    "creating-a-fleet-selects-a-new-fleet-2-with-one-vessel",
                    "switching-fleets-keeps-the-avatar-docked-on-the-vessel",
                    "creating-a-voyage-opens-it-in-the-focused-terminals-folder",
                    "switching-voyages-keeps-the-avatar-docked-on-the-vessel",
                ],
            ),
            (
                Journey::Workspace,
                "opening-a-fleet-with-only-an-agents-vessel-sends-keys-nowhere",
                &[
                    "splitting-a-vessel-right-runs-a-new-shell-beside-it",
                    "dragging-the-avatar-onto-a-vessel-docks-it-there",
                    "an-avatar-docked-on-a-fleet-floats-and-stays-sharp",
                    "the-compact-avatar-is-sharp-and-docks-back-on-the-vessel",
                    "creating-a-fleet-selects-a-new-fleet-2-with-one-vessel",
                    "switching-fleets-keeps-the-avatar-docked-on-the-vessel",
                    "creating-a-voyage-opens-it-in-the-focused-terminals-folder",
                    "switching-voyages-keeps-the-avatar-docked-on-the-vessel",
                ],
            ),
            (
                Journey::Workspace,
                "a-fleet-tab-click-leaves-keys-in-the-open-chat",
                &[
                    "splitting-a-vessel-right-runs-a-new-shell-beside-it",
                    "dragging-the-avatar-onto-a-vessel-docks-it-there",
                    "an-avatar-docked-on-a-fleet-floats-and-stays-sharp",
                    "the-compact-avatar-is-sharp-and-docks-back-on-the-vessel",
                    "creating-a-fleet-selects-a-new-fleet-2-with-one-vessel",
                    "switching-fleets-keeps-the-avatar-docked-on-the-vessel",
                    "creating-a-voyage-opens-it-in-the-focused-terminals-folder",
                    "switching-voyages-keeps-the-avatar-docked-on-the-vessel",
                ],
            ),
            (
                Journey::ReleaseUpdate,
                "a-source-build-refuses-release-updates-but-accepts-a-folder-update",
                &[
                    "a-staged-release-shows-a-restart-card-and-keeps-programs",
                    "pressing-restart-runs-the-newer-build-and-keeps-every-program",
                ],
            ),
            (
                Journey::ReleaseUpdate,
                "after-a-rollback-the-older-build-does-not-update-itself-again",
                &[
                    "a-staged-release-shows-a-restart-card-and-keeps-programs",
                    "pressing-restart-runs-the-newer-build-and-keeps-every-program",
                ],
            ),
            (
                Journey::DockingAndKeyboardFocus,
                "a-rename-from-voyager-leaves-the-keyboard-on-the-clicked-vessel",
                &["a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard"],
            ),
            (
                Journey::DockingAndKeyboardFocus,
                "a-second-dock-on-the-same-vessel-takes-the-keyboard-back",
                &[
                    "a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard",
                    "a-rename-from-voyager-leaves-the-keyboard-on-the-clicked-vessel",
                ],
            ),
            (
                Journey::DockingAndKeyboardFocus,
                "a-key-typed-50-ms-after-a-dock-reaches-the-docked-vessel",
                &["a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard"],
            ),
            (
                Journey::DockingAndKeyboardFocus,
                "docking-home-leaves-the-view-and-keyboard-where-they-were",
                &["a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard"],
            ),
            (
                Journey::DockingAndKeyboardFocus,
                "a-click-on-the-avatar-docked-home-shows-the-home-view",
                &["a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard"],
            ),
            (
                Journey::DockingAndKeyboardFocus,
                "an-avatar-click-made-mid-dock-home-opens-home-once-it-lands",
                &["a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard"],
            ),
            (
                Journey::DockingAndKeyboardFocus,
                "a-click-on-the-avatar-docked-on-a-fleet-changes-nothing",
                &[
                    "a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard",
                    "a-click-on-the-avatar-docked-home-shows-the-home-view",
                ],
            ),
            (
                Journey::DockingAndKeyboardFocus,
                "a-click-on-the-parked-avatar-shows-its-docked-vessel-again",
                &[
                    "a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard",
                    "a-click-on-the-avatar-docked-home-shows-the-home-view",
                ],
            ),
            (
                Journey::DockingAndKeyboardFocus,
                "voyager-can-create-and-maximize-a-vessel-and-another-vessel-is-refused",
                &["a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard"],
            ),
            (
                Journey::DockingAndKeyboardFocus,
                "voyager-status-and-do-calls-finish-within-50-ms-on-one-connection",
                &["a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard"],
            ),
            (
                Journey::DockingAndKeyboardFocus,
                "a-dock-sends-voyager-nothing-within-2-s-by-default",
                &["a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard"],
            ),
            (
                Journey::ProfileTheme,
                "a-second-build-opens-the-same-voyage-with-the-edited-theme",
                &["editing-the-theme-file-recolours-the-window-without-a-relaunch"],
            ),
            (
                Journey::ProfileTheme,
                "a-second-build-leaves-other-core-documents-unchanged",
                &[
                    "editing-the-theme-file-recolours-the-window-without-a-relaunch",
                    "a-second-build-opens-the-same-voyage-with-the-edited-theme",
                ],
            ),
            (
                Journey::Portals,
                "dragging-the-avatar-onto-a-portal-docks-it-at-full-size",
                &["the-portals-button-opens-a-terminal-portal-without-changing-the-fleet"],
            ),
            (
                Journey::Portals,
                "a-portal-stays-shown-with-the-same-shell-on-every-fleet",
                &[
                    "the-portals-button-opens-a-terminal-portal-without-changing-the-fleet",
                    "dragging-the-avatar-onto-a-portal-docks-it-at-full-size",
                ],
            ),
            (
                Journey::Portals,
                "a-portal-is-hidden-in-other-voyages-and-keeps-the-dock",
                &[
                    "the-portals-button-opens-a-terminal-portal-without-changing-the-fleet",
                    "dragging-the-avatar-onto-a-portal-docks-it-at-full-size",
                    "a-portal-stays-shown-with-the-same-shell-on-every-fleet",
                ],
            ),
            (
                Journey::Portals,
                "ctrl-alt-p-hides-the-portal-column-and-keeps-its-shell-running",
                &[
                    "the-portals-button-opens-a-terminal-portal-without-changing-the-fleet",
                    "dragging-the-avatar-onto-a-portal-docks-it-at-full-size",
                    "a-portal-stays-shown-with-the-same-shell-on-every-fleet",
                ],
            ),
            (
                Journey::Portals,
                "avatar-click-beside-hidden-portals-changes-nothing",
                &[
                    "the-portals-button-opens-a-terminal-portal-without-changing-the-fleet",
                    "dragging-the-avatar-onto-a-portal-docks-it-at-full-size",
                    "a-portal-stays-shown-with-the-same-shell-on-every-fleet",
                    "ctrl-alt-p-hides-the-portal-column-and-keeps-its-shell-running",
                ],
            ),
            (
                Journey::Portals,
                "the-portals-button-shows-the-hidden-portal-again",
                &[
                    "the-portals-button-opens-a-terminal-portal-without-changing-the-fleet",
                    "dragging-the-avatar-onto-a-portal-docks-it-at-full-size",
                    "a-portal-stays-shown-with-the-same-shell-on-every-fleet",
                    "ctrl-alt-p-hides-the-portal-column-and-keeps-its-shell-running",
                ],
            ),
            (
                Journey::Portals,
                "closing-a-portal-hides-it-and-keeps-its-shell-running",
                &[
                    "the-portals-button-opens-a-terminal-portal-without-changing-the-fleet",
                    "dragging-the-avatar-onto-a-portal-docks-it-at-full-size",
                    "a-portal-stays-shown-with-the-same-shell-on-every-fleet",
                    "ctrl-alt-p-hides-the-portal-column-and-keeps-its-shell-running",
                    "the-portals-button-shows-the-hidden-portal-again",
                ],
            ),
            (
                Journey::Portals,
                "the-voyager-command-still-works-in-a-closed-portals-shell",
                &[
                    "the-portals-button-opens-a-terminal-portal-without-changing-the-fleet",
                    "dragging-the-avatar-onto-a-portal-docks-it-at-full-size",
                    "a-portal-stays-shown-with-the-same-shell-on-every-fleet",
                    "ctrl-alt-p-hides-the-portal-column-and-keeps-its-shell-running",
                    "the-portals-button-shows-the-hidden-portal-again",
                    "closing-a-portal-hides-it-and-keeps-its-shell-running",
                ],
            ),
            (
                Journey::QuitAndRestore,
                "relaunching-reattaches-to-the-same-shells-with-their-earlier-output",
                &[
                    "launch-starts-exactly-one-voyager-with-a-fresh-session",
                    "quitting-the-app-leaves-core-and-every-shell-running",
                    "relaunch-rebinds-to-the-real-voyager-when-its-saved-terminal-is-wrong",
                    "an-ended-voyager-resumes-its-session-on-the-next-launch",
                ],
            ),
            (
                Journey::QuitAndRestore,
                "a-program-labelled-while-quit-appears-as-a-vessel-after-relaunch",
                &[
                    "launch-starts-exactly-one-voyager-with-a-fresh-session",
                    "quitting-the-app-leaves-core-and-every-shell-running",
                    "relaunching-reattaches-to-the-same-shells-with-their-earlier-output",
                    "relaunch-rebinds-to-the-real-voyager-when-its-saved-terminal-is-wrong",
                    "an-ended-voyager-resumes-its-session-on-the-next-launch",
                ],
            ),
            (
                Journey::QuitAndRestore,
                "relaunch-removes-the-old-voyager-home-portal-and-keeps-voyager-running",
                &[
                    "launch-starts-exactly-one-voyager-with-a-fresh-session",
                    "quitting-the-app-leaves-core-and-every-shell-running",
                    "relaunching-reattaches-to-the-same-shells-with-their-earlier-output",
                    "a-program-labelled-while-quit-appears-as-a-vessel-after-relaunch",
                    "relaunch-rebinds-to-the-real-voyager-when-its-saved-terminal-is-wrong",
                    "an-ended-voyager-resumes-its-session-on-the-next-launch",
                ],
            ),
            (
                Journey::Portals,
                "reopening-a-closed-portal-shows-the-same-running-shell",
                &[
                    "the-portals-button-opens-a-terminal-portal-without-changing-the-fleet",
                    "dragging-the-avatar-onto-a-portal-docks-it-at-full-size",
                    "a-portal-stays-shown-with-the-same-shell-on-every-fleet",
                    "ctrl-alt-p-hides-the-portal-column-and-keeps-its-shell-running",
                    "the-portals-button-shows-the-hidden-portal-again",
                    "closing-a-portal-hides-it-and-keeps-its-shell-running",
                ],
            ),
            (
                Journey::Portals,
                "relaunch-restores-the-portal-with-its-dock-and-shell",
                &[
                    "the-portals-button-opens-a-terminal-portal-without-changing-the-fleet",
                    "dragging-the-avatar-onto-a-portal-docks-it-at-full-size",
                    "a-portal-stays-shown-with-the-same-shell-on-every-fleet",
                    "ctrl-alt-p-hides-the-portal-column-and-keeps-its-shell-running",
                    "the-portals-button-shows-the-hidden-portal-again",
                    "closing-a-portal-hides-it-and-keeps-its-shell-running",
                    "reopening-a-closed-portal-shows-the-same-running-shell",
                ],
            ),
            (
                Journey::Chat,
                "the-open-chat-draws-messages-above-an-outlined-composer",
                &["opening-the-chat-shows-an-empty-composer-and-sends-nothing"],
            ),
            (
                Journey::Chat,
                "a-sent-message-reaches-voyager-once-and-its-answer-is-drawn-below",
                &["opening-the-chat-shows-an-empty-composer-and-sends-nothing"],
            ),
            (
                Journey::Chat,
                "a-long-answer-stays-inside-the-chat-with-a-clean-margin",
                &["opening-the-chat-shows-an-empty-composer-and-sends-nothing"],
            ),
            (
                Journey::Chat,
                "the-chat-follows-new-answers-and-the-wheel-scrolls-back",
                &[
                    "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
                    "a-sent-message-reaches-voyager-once-and-its-answer-is-drawn-below",
                ],
            ),
            (
                Journey::Chat,
                "a-streaming-answer-is-hidden-under-thinking-until-drawn-whole",
                &["opening-the-chat-shows-an-empty-composer-and-sends-nothing"],
            ),
            (
                Journey::Chat,
                "a-message-sent-mid-turn-reaches-voyager-and-gets-its-own-answer",
                &["opening-the-chat-shows-an-empty-composer-and-sends-nothing"],
            ),
            (
                Journey::Chat,
                "a-message-folded-into-the-running-turn-gets-one-answer-for-both",
                &["opening-the-chat-shows-an-empty-composer-and-sends-nothing"],
            ),
            (
                Journey::Chat,
                "beside-a-collapsed-sidebar-the-chat-fits-with-a-clean-margin",
                &["opening-the-chat-shows-an-empty-composer-and-sends-nothing"],
            ),
            (
                Journey::Chat,
                "collapsing-the-sidebar-or-reopening-the-chat-keeps-the-draft",
                &["opening-the-chat-shows-an-empty-composer-and-sends-nothing"],
            ),
            (
                Journey::Chat,
                "opening-home-keeps-the-chat-draft-and-the-dock-unchanged",
                &[
                    "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
                    "collapsing-the-sidebar-or-reopening-the-chat-keeps-the-draft",
                ],
            ),
            (
                Journey::Chat,
                "a-failed-turn-is-drawn-with-its-error-and-send-returns",
                &["opening-the-chat-shows-an-empty-composer-and-sends-nothing"],
            ),
            (
                Journey::Chat,
                "a-failed-turns-long-error-wraps-at-the-end-of-the-chat",
                &[
                    "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
                    "a-failed-turn-is-drawn-with-its-error-and-send-returns",
                ],
            ),
            (
                Journey::Chat,
                "renaming-a-fleet-mid-turn-saves-before-the-turn-ends-and-sends-voyager-nothing",
                &["opening-the-chat-shows-an-empty-composer-and-sends-nothing"],
            ),
            (
                Journey::Chat,
                "answers-to-lines-typed-in-voyagers-terminal-stay-out-of-the-chat",
                &[
                    "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
                    "a-sent-message-reaches-voyager-once-and-its-answer-is-drawn-below",
                ],
            ),
            (
                Journey::Chat,
                "voyager-peeking-another-fleet-leaves-the-selection-and-dock-unchanged",
                &["opening-the-chat-shows-an-empty-composer-and-sends-nothing"],
            ),
            (
                Journey::Chat,
                "copy-from-the-chat-box-puts-the-selection-on-the-clipboard",
                &["opening-the-chat-shows-an-empty-composer-and-sends-nothing"],
            ),
            (
                Journey::CanvasUpdatesByVoyager,
                "voyagers-canvas-update-is-saved-exactly-as-proposed-and-changes-nothing-else",
                &[
                    "voyager-creates-a-voyage-and-a-vessel-each-exactly-once",
                    "quitting-leaves-core-running",
                ],
            ),
            (
                Journey::CanvasUpdatesByVoyager,
                "the-window-draws-the-updated-canvas-without-a-relaunch",
                &[
                    "voyager-creates-a-voyage-and-a-vessel-each-exactly-once",
                    "voyagers-canvas-update-is-saved-exactly-as-proposed-and-changes-nothing-else",
                    "quitting-leaves-core-running",
                ],
            ),
            (
                Journey::CanvasUpdatesByVoyager,
                "relaunch-draws-the-canvas-with-the-same-view-selected",
                &[
                    "voyager-creates-a-voyage-and-a-vessel-each-exactly-once",
                    "voyagers-canvas-update-is-saved-exactly-as-proposed-and-changes-nothing-else",
                    "quitting-leaves-core-running",
                ],
            ),
            (
                Journey::VesselsPlacedByAgents,
                "voyager-can-resize-a-split-to-the-requested-share",
                &["a-misplaced-label-or-unknown-placement-adds-no-vessel"],
            ),
            (
                Journey::VesselsPlacedByAgents,
                "an-agent-other-than-voyager-is-refused-a-split-resize",
                &[
                    "a-misplaced-label-or-unknown-placement-adds-no-vessel",
                    "voyager-can-resize-a-split-to-the-requested-share",
                ],
            ),
            (
                Journey::VesselsPlacedByAgents,
                "an-agents-new-vessel-leaves-the-maximized-vessel-maximized",
                &[
                    "a-misplaced-label-or-unknown-placement-adds-no-vessel",
                    "voyager-can-resize-a-split-to-the-requested-share",
                ],
            ),
            (
                Journey::VesselsPlacedByAgents,
                "after-restore-the-agents-new-vessel-is-drawn-beside-the-maximized-one",
                &[
                    "a-misplaced-label-or-unknown-placement-adds-no-vessel",
                    "voyager-can-resize-a-split-to-the-requested-share",
                    "an-agents-new-vessel-leaves-the-maximized-vessel-maximized",
                ],
            ),
            (
                Journey::AgentsListAndExits,
                "an-agent-that-never-reported-shows-no-status-or-popover",
                &["the-agents-row-follows-the-foreground-program-within-1-s"],
            ),
            (
                Journey::AgentsListAndExits,
                "a-reported-working-status-stays-through-3-s-of-silence-until-the-agents-next-report",
                &["the-agents-row-follows-the-foreground-program-within-1-s"],
            ),
            (
                Journey::VesselsPlacedByAgents,
                "a-split-by-voyager-ends-the-maximize-and-draws-both-vessels",
                &[
                    "a-misplaced-label-or-unknown-placement-adds-no-vessel",
                    "voyager-can-resize-a-split-to-the-requested-share",
                ],
            ),
            (
                Journey::TerminalInput,
                "a-drag-released-over-another-terminal-leaves-its-older-selection-uncopied",
                &["input-reaches-one-terminal-while-another-floods"],
            ),
            (
                Journey::TerminalInput,
                "a-click-reaches-only-the-vessel-under-it-not-its-neighbour",
                &[
                    "a-drag-highlights-only-the-dragged-text",
                    "input-reaches-one-terminal-while-another-floods",
                ],
            ),
            (
                Journey::AdoptedTerminals,
                "a-fleet-the-voyager-command-created-holds-only-its-labelled-agent",
                &["the-voyager-command-creates-a-fleet-and-status-names-the-caller"],
            ),
            (
                Journey::AdoptedTerminals,
                "an-adopted-program-that-ends-in-or-out-of-view-leaves-its-fleet-and-starts-no-terminal",
                &[
                    "a-terminal-labelled-for-a-fleet-is-adopted-into-that-fleet",
                    "the-voyager-command-creates-a-fleet-and-status-names-the-caller",
                    "a-relaunch-restarts-the-persons-ended-terminal-as-a-fresh-shell",
                ],
            ),
            (
                Journey::SplitsAndArrangements,
                "loading-a-saved-arrangement-restores-a-closed-vessel-and-its-shell",
                &["split-below-stacks-a-new-shell-under-the-vessel"],
            ),
            (
                Journey::VoyagerOnCodex,
                "the-next-turn-tells-the-model-where-the-avatar-is-docked",
                &[
                    "rules-and-skills-reach-the-first-turn",
                    "a-voyager-command-the-codex-model-runs-acts-as-the-bound-voyager",
                ],
            ),
            (
                Journey::StartingAndSwitchingBuilds,
                "rollback-returns-to-the-first-build-and-keeps-every-program",
                &[
                    "voyager-start-launches-only-the-installed-build",
                    "updating-to-a-second-build-keeps-every-program-and-the-voyage",
                ],
            ),
            (
                Journey::StartingAndSwitchingBuilds,
                "a-build-that-fails-to-start-returns-to-the-current-build",
                &[
                    "voyager-start-launches-only-the-installed-build",
                    "updating-to-a-second-build-keeps-every-program-and-the-voyage",
                    "rollback-returns-to-the-first-build-and-keeps-every-program",
                ],
            ),
            (
                Journey::Settings,
                "a-broken-hand-edit-shows-its-error-and-keeps-the-last-good",
                &["choosing-an-agent-writes-the-file-and-stops-nothing"],
            ),
            (
                Journey::Settings,
                "restart-stops-only-voyager-and-starts-the-chosen-agent",
                &["restart-voyager-waits-for-the-running-turn-to-end"],
            ),
            (
                Journey::Settings,
                "restart-on-the-same-agent-resumes-the-same-conversation",
                &[
                    "restart-voyager-waits-for-the-running-turn-to-end",
                    "restart-stops-only-voyager-and-starts-the-chosen-agent",
                ],
            ),
            (
                Journey::VoyagerAgentSwitch,
                "switching-from-claude-to-codex-hands-over-claudes-transcript",
                &["switching-from-codex-to-claude-hands-over-codexs-rollout"],
            ),
            (
                Journey::VoyagerAgentSwitch,
                "a-missing-transcript-is-reported-to-the-person-and-the-new-agent",
                &[
                    "switching-from-codex-to-claude-hands-over-codexs-rollout",
                    "switching-from-claude-to-codex-hands-over-claudes-transcript",
                ],
            ),
            (
                Journey::VoyagerAgentSwitch,
                "the-handoff-is-sent-once-and-not-again-on-the-next-start",
                &["switching-from-codex-to-claude-hands-over-codexs-rollout"],
            ),
            (
                Journey::Settings,
                "a-file-broken-before-the-next-start-starts-the-last-good-agent",
                &[
                    "restart-voyager-waits-for-the-running-turn-to-end",
                    "restart-stops-only-voyager-and-starts-the-chosen-agent",
                ],
            ),
            (
                Journey::Settings,
                "a-voyager-entry-that-cannot-start-says-why-in-plain-words",
                &[
                    "restart-voyager-waits-for-the-running-turn-to-end",
                    "restart-stops-only-voyager-and-starts-the-chosen-agent",
                    "a-file-broken-before-the-next-start-starts-the-last-good-agent",
                ],
            ),
            (
                Journey::Voice,
                "small-talk-is-sent-to-voyager-and-says-sent",
                &[
                    "the-voice-engine-loads-and-the-control-reads-start-voice",
                    "the-app-binds-a-live-voyager-at-launch",
                    "a-run-on-sent-clip-in-the-cache-is-rendered-again-before-the-first-turn",
                ],
            ),
            (
                Journey::Voice,
                "only-the-spoken-turn-gets-a-spoken-reply",
                &[
                    "the-voice-engine-loads-and-the-control-reads-start-voice",
                    "the-app-binds-a-live-voyager-at-launch",
                    "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
                ],
            ),
            (
                Journey::Voice,
                "a-sentence-over-25-words-splits-at-its-last-comma",
                &[
                    "the-voice-engine-loads-and-the-control-reads-start-voice",
                    "the-app-binds-a-live-voyager-at-launch",
                    "a-long-reply-is-heard-with-at-most-10-percent-word-errors",
                ],
            ),
            (
                Journey::Voice,
                "a-comma-free-sentence-over-25-words-is-cut-at-25-words",
                &[
                    "the-voice-engine-loads-and-the-control-reads-start-voice",
                    "the-app-binds-a-live-voyager-at-launch",
                    "a-long-reply-is-heard-with-at-most-10-percent-word-errors",
                ],
            ),
            (
                Journey::Voice,
                "numbers-are-spoken-as-words",
                &[
                    "the-voice-engine-loads-and-the-control-reads-start-voice",
                    "the-app-binds-a-live-voyager-at-launch",
                    "a-long-reply-is-heard-with-at-most-10-percent-word-errors",
                ],
            ),
            (
                Journey::Voice,
                "a-long-reply-pauses-at-most-700-ms-except-while-rendering",
                &[
                    "the-voice-engine-loads-and-the-control-reads-start-voice",
                    "the-app-binds-a-live-voyager-at-launch",
                    "a-long-reply-is-heard-with-at-most-10-percent-word-errors",
                ],
            ),
            (
                Journey::Voice,
                "a-request-to-a-gone-voyager-is-refused-aloud-and-in-chat",
                &[
                    "the-voice-engine-loads-and-the-control-reads-start-voice",
                    "the-app-binds-a-live-voyager-at-launch",
                    "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
                ],
            ),
            (
                Journey::Voice,
                "a-paused-request-reaches-voyager-as-two-messages-in-order",
                &[
                    "the-voice-engine-loads-and-the-control-reads-start-voice",
                    "the-app-binds-a-live-voyager-at-launch",
                    "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
                ],
            ),
            (
                Journey::Voice,
                "speech-resumed-mid-turn-stops-the-turn-and-gets-one-reply",
                &[
                    "the-voice-engine-loads-and-the-control-reads-start-voice",
                    "the-app-binds-a-live-voyager-at-launch",
                    "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
                ],
            ),
            (
                Journey::Voice,
                "speech-queued-behind-a-turn-escape-cannot-stop-gets-both-replies",
                &[
                    "the-voice-engine-loads-and-the-control-reads-start-voice",
                    "the-app-binds-a-live-voyager-at-launch",
                    "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
                ],
            ),
            (
                Journey::Voice,
                "speech-while-voyager-awaits-permission-sends-nothing-and-says-it-needs-you",
                &[
                    "the-voice-engine-loads-and-the-control-reads-start-voice",
                    "the-app-binds-a-live-voyager-at-launch",
                    "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
                ],
            ),
            (
                Journey::Voice,
                "an-unplaced-voyager-still-speaks-and-notes-its-reply-in-the-chat",
                &[
                    "the-voice-engine-loads-and-the-control-reads-start-voice",
                    "the-app-binds-a-live-voyager-at-launch",
                    "voyagers-whole-final-message-is-spoken-after-the-words-are-sent",
                ],
            ),
            (
                Journey::GitGraph,
                "a-commit-made-in-a-terminal-appears-by-itself",
                &["the-graph-draws-the-commits-of-its-voyages-folder"],
            ),
            (
                Journey::GitGraph,
                "a-hidden-graph-runs-no-git-and-catches-up-when-shown",
                &[
                    "the-graph-draws-the-commits-of-its-voyages-folder",
                    "a-commit-made-in-a-terminal-appears-by-itself",
                ],
            ),
            (
                Journey::GitGraph,
                "a-damaged-branch-hides-no-later-change",
                &[
                    "the-graph-draws-the-commits-of-its-voyages-folder",
                    "a-commit-made-in-a-terminal-appears-by-itself",
                    "a-hidden-graph-runs-no-git-and-catches-up-when-shown",
                ],
            ),
            (
                Journey::GitGraph,
                "a-folder-that-is-not-a-repository-shows-gits-own-words",
                &[
                    "the-graph-draws-the-commits-of-its-voyages-folder",
                    "a-commit-made-in-a-terminal-appears-by-itself",
                    "a-hidden-graph-runs-no-git-and-catches-up-when-shown",
                    "a-damaged-branch-hides-no-later-change",
                ],
            ),
            (
                Journey::VesselPrograms,
                "a-started-program-outlives-the-app-and-has-run-once",
                &["a-script-starts-a-program-and-lists-it-as-running"],
            ),
            (
                Journey::VesselPrograms,
                "show-places-the-programs-terminal-and-a-typed-answer-ends-it",
                &[
                    "a-script-starts-a-program-and-lists-it-as-running",
                    "a-started-program-outlives-the-app-and-has-run-once",
                ],
            ),
            (
                Journey::VesselPrograms,
                "open-terminal-opens-in-the-folder-beside-a-maximized-vessel",
                &[
                    "a-script-starts-a-program-and-lists-it-as-running",
                    "a-started-program-outlives-the-app-and-has-run-once",
                    "show-places-the-programs-terminal-and-a-typed-answer-ends-it",
                ],
            ),
            (
                Journey::VesselPrograms,
                "a-forgotten-program-leaves-the-list-after-its-end",
                &[
                    "a-script-starts-a-program-and-lists-it-as-running",
                    "a-started-program-outlives-the-app-and-has-run-once",
                    "show-places-the-programs-terminal-and-a-typed-answer-ends-it",
                    "open-terminal-opens-in-the-folder-beside-a-maximized-vessel",
                ],
            ),
            (
                Journey::VesselPrograms,
                "closing-the-vessel-ends-its-reading-and-keeps-its-program",
                &[
                    "a-script-starts-a-program-and-lists-it-as-running",
                    "a-started-program-outlives-the-app-and-has-run-once",
                    "show-places-the-programs-terminal-and-a-typed-answer-ends-it",
                    "open-terminal-opens-in-the-folder-beside-a-maximized-vessel",
                    "a-forgotten-program-leaves-the-list-after-its-end",
                ],
            ),
            (
                Journey::VesselPrograms,
                "open-terminal-leaves-the-person-in-the-fleet-they-went-to",
                &[
                    "a-script-starts-a-program-and-lists-it-as-running",
                    "a-started-program-outlives-the-app-and-has-run-once",
                    "show-places-the-programs-terminal-and-a-typed-answer-ends-it",
                    "open-terminal-opens-in-the-folder-beside-a-maximized-vessel",
                    "a-forgotten-program-leaves-the-list-after-its-end",
                ],
            ),
            (
                Journey::VesselPrograms,
                "show-brings-back-a-terminal-the-person-closed-in-a-portal",
                &[
                    "a-script-starts-a-program-and-lists-it-as-running",
                    "a-started-program-outlives-the-app-and-has-run-once",
                    "show-places-the-programs-terminal-and-a-typed-answer-ends-it",
                    "open-terminal-opens-in-the-folder-beside-a-maximized-vessel",
                    "a-forgotten-program-leaves-the-list-after-its-end",
                    "closing-the-vessel-ends-its-reading-and-keeps-its-program",
                ],
            ),
        ];
        for (journey, later, earlier) in table {
            let selection = picked(*journey, &[*later])?;
            assert_eq!(
                selection.included,
                *earlier,
                "{}: picking {later}",
                journey.name()
            );
            assert!(
                selection
                    .left_out
                    .iter()
                    .all(|case| !earlier.contains(case))
            );
        }
        for journey in Journey::ALL {
            for (later, _) in journey.needs() {
                assert!(
                    table
                        .iter()
                        .any(|(listed, name, _)| listed == journey && name == later),
                    "{}: the need of {later} has no row in the table",
                    journey.name()
                );
            }
        }
        Ok(())
    }

    #[test]
    fn a_partial_run_says_in_its_summary_that_it_is_not_a_journey_pass() -> Result<()> {
        let journey = Journey::DockingAndKeyboardFocus;
        let selection = picked(
            journey,
            &["a-click-on-the-avatar-docked-on-a-fleet-changes-nothing"],
        )?;
        let summary = selection.summary().expect("a partial run has a summary");
        assert!(
            summary.starts_with(&format!(
                "PARTIAL: {} cases left out, not a journey pass",
                selection.left_out.len()
            )),
            "{summary}"
        );
        for case in &selection.left_out {
            assert!(summary.contains(case), "{summary}");
        }
        for case in selection.picked.iter().chain(&selection.included) {
            assert!(!summary.contains(case), "{summary}");
        }
        assert_eq!(Selection::full(journey).summary(), None);
        let last = journey.cases().len() - 1;
        let almost = journey.cases()[..last].to_vec();
        let one_out = picked(journey, &almost)?;
        assert!(
            one_out.summary().is_some_and(
                |line| line.starts_with("PARTIAL: 1 case left out, not a journey pass")
            )
        );
        Ok(())
    }

    #[test]
    fn the_setup_cases_of_a_journey_run_when_another_case_is_picked_alone() -> Result<()> {
        let journey = Journey::VesselPackages;
        let setup = journey.setup();
        assert!(!setup.is_empty());
        let last = journey.cases().last().copied().unwrap();
        let selection = picked(journey, &[last])?;
        for case in setup {
            assert!(
                selection.picked.contains(case) || selection.included.contains(case),
                "{case}"
            );
            assert!(!selection.left_out.contains(case), "{case}");
        }
        Ok(())
    }

    #[test]
    fn every_declared_need_names_an_earlier_case_of_its_own_journey() {
        for journey in Journey::ALL {
            let cases = journey.cases();
            for (later, earlier) in journey.needs() {
                let later_at = cases.iter().position(|case| case == later);
                let earlier_at = cases.iter().position(|case| case == earlier);
                assert!(
                    matches!((later_at, earlier_at), (Some(l), Some(e)) if e < l),
                    "{}: {later} needs {earlier}",
                    journey.name()
                );
            }
        }
    }

    #[test]
    fn left_out_cases_are_skipped_in_order_and_the_partial_run_says_what_ran() -> Result<()> {
        let journey = Journey::DockingAndKeyboardFocus;
        let selection = picked(
            journey,
            &["a-key-typed-50-ms-after-a-dock-reaches-the-docked-vessel"],
        )?;
        let mut outcomes = Outcomes::new(journey, PathBuf::from("unsaved"), selection);
        for case in journey.cases() {
            judge(&mut outcomes, case, held())?;
        }
        assert!(outcomes.passed() && outcomes.unrun().is_none());
        let statuses = statuses(&outcomes);
        assert_eq!(
            statuses[0],
            "a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard:passed"
        );
        assert_eq!(
            statuses[1],
            "a-rename-from-voyager-leaves-the-keyboard-on-the-clicked-vessel:left-out"
        );
        assert_eq!(
            statuses[2],
            "a-second-dock-on-the-same-vessel-takes-the-keyboard-back:left-out"
        );
        assert_eq!(
            statuses[3],
            "a-key-typed-50-ms-after-a-dock-reaches-the-docked-vessel:passed"
        );
        let saved = serde_json::to_value(outcomes.selection())?;
        assert_eq!(saved["partial"], true);
        assert_eq!(
            saved["picked"],
            json!(["a-key-typed-50-ms-after-a-dock-reaches-the-docked-vessel"])
        );
        assert_eq!(
            saved["included"],
            json!(["a-dock-from-voyagers-terminal-gives-the-vessel-the-keyboard"])
        );
        assert_eq!(
            saved["leftOut"].as_array().map(Vec::len),
            Some(journey.cases().len() - 2)
        );
        Ok(())
    }

    #[test]
    fn a_picked_case_that_never_ran_is_named_with_the_earlier_cases_left_out() -> Result<()> {
        let journey = Journey::Workspace;
        let last = journey.cases().last().copied().unwrap();
        let selection = picked(journey, &[last])?;
        let outcomes = Outcomes::new(journey, PathBuf::from("unsaved"), selection);
        assert_eq!(outcomes.unrun(), Some(last));
        let message = outcomes.unrun_message(last);
        assert!(
            message.contains(last)
                && message.contains("splitting-a-vessel-right-runs-a-new-shell-beside-it"),
            "{message}"
        );
        assert!(!outcomes.passed());
        let full = Outcomes::new(journey, PathBuf::from("unsaved"), Selection::full(journey));
        assert!(full.unrun_message(last).contains("declared case"));
        Ok(())
    }

    #[test]
    fn a_failed_case_is_named_with_what_it_observed_and_ends_the_journey() -> Result<()> {
        let mut outcomes = outcomes();
        let [first, second, ..] = JOURNEY.cases() else {
            bail!("The journey declares fewer than two cases");
        };
        let verdict = Verdict::new()
            .expect("it held", true)
            .expect("the name is the typed text", false)
            .observed("after", "NATIVE FLEET")?;
        judge(&mut outcomes, first, Some(verdict))?;
        judge(&mut outcomes, second, held())?;
        assert_eq!(
            statuses(&outcomes)[..2],
            [format!("{first}:failed"), format!("{second}:skipped")]
        );
        assert!(outcomes.unrun().is_none());
        let failure = outcomes.first_failure().expect("a failed case");
        assert_eq!(failure["check"], *first);
        assert_eq!(failure["blame"], "product");
        assert_eq!(failure["kind"], "expectation");
        assert!(
            failure["detail"]
                .as_str()
                .is_some_and(|detail| detail.ends_with("the name is the typed text"))
        );
        assert_eq!(failure["observed"]["after"], "NATIVE FLEET");
        assert!(!outcomes.passed());
        Ok(())
    }

    fn echo_ceiling(stalls: &[(u64, u64)]) -> Verdict {
        let (stalls, keys) = stall::sampled(stalls, &[(100, 140), (1_000, 1_127)]);
        Verdict::new()
            .expect("the key reached cat", true)
            .expect_timed(
                "no timed key took over 100 ms to echo",
                &stalls,
                &stall::Samples::judged(keys),
                |took, _| {
                    took.iter()
                        .all(|took| took.within(crate::native::ECHO_CEILING))
                },
            )
    }

    #[test]
    fn a_timing_miss_inside_a_machine_stall_is_inconclusive_blamed_on_the_host() -> Result<()> {
        let mut outcomes = outcomes();
        let [first, second, ..] = JOURNEY.cases() else {
            bail!("The journey declares fewer than two cases");
        };
        judge(&mut outcomes, first, Some(echo_ceiling(&[(1_040, 1_070)])))?;
        judge(&mut outcomes, second, held())?;
        assert_eq!(
            statuses(&outcomes)[..2],
            [format!("{first}:inconclusive"), format!("{second}:passed")]
        );
        assert!(!outcomes.passed() && outcomes.host_stalled());
        assert!(outcomes.first_failure().is_none());
        let stall = outcomes.first_stall().expect("a stalled case");
        assert_eq!(stall["check"], *first);
        assert_eq!(stall["blame"], "host");
        assert!(
            stall["detail"]
                .as_str()
                .unwrap()
                .contains("Rerun it on a quiet machine")
        );
        assert_eq!(stall["timed"]["outcome"], "host-stalled");
        assert_eq!(stall["timed"]["overlapping"][0]["excusedMs"], 30.0);
        assert_eq!(outcomes.timed()[0]["case"], *first);
        Ok(())
    }

    fn run_verdict(outcomes: &Outcomes) -> Result<&'static str> {
        let mut gate = crate::lifecycle::Run::default();
        for event in [Event::Ready, Event::Dispatch, Event::Acknowledge] {
            gate.step(event)?;
        }
        gate.step(outcomes.observation())?;
        for event in [Event::Evidence, Event::Clean, Event::Finish] {
            gate.step(event)?;
        }
        Ok(gate.verdict())
    }

    #[test]
    fn a_run_whose_only_miss_was_a_machine_stall_ends_inconclusive_not_passed() -> Result<()> {
        let first = JOURNEY.cases()[0];
        let mut stalled = outcomes();
        judge(&mut stalled, first, Some(echo_ceiling(&[(1_040, 1_070)])))?;
        assert_eq!(run_verdict(&stalled)?, "inconclusive");
        let mut slow = outcomes();
        judge(&mut slow, first, Some(echo_ceiling(&[])))?;
        assert_eq!(run_verdict(&slow)?, "failed");
        Ok(())
    }

    #[test]
    fn a_stalled_case_beside_an_interrupted_one_is_never_green() -> Result<()> {
        let [first, second, ..] = JOURNEY.cases() else {
            bail!("The journey declares fewer than two cases");
        };
        let mut both = outcomes();
        judge(&mut both, first, Some(echo_ceiling(&[(1_040, 1_070)])))?;
        judge(&mut both, second, None)?;
        assert_ne!(run_verdict(&both)?, "passed");
        assert!(!both.passed());
        Ok(())
    }

    #[test]
    fn a_timing_miss_the_stalls_do_not_cover_fails_the_product() -> Result<()> {
        for stalls in [&[(1_040, 1_060)][..], &[(1_200, 1_600)][..]] {
            let mut outcomes = outcomes();
            let first = JOURNEY.cases()[0];
            judge(&mut outcomes, first, Some(echo_ceiling(stalls)))?;
            assert_eq!(statuses(&outcomes)[0], format!("{first}:failed"));
            assert!(!outcomes.host_stalled() && outcomes.first_stall().is_none());
            assert_eq!(outcomes.first_failure().unwrap()["blame"], "product");
        }
        Ok(())
    }

    #[test]
    fn a_product_miss_beside_a_stalled_timing_fails_the_product() -> Result<()> {
        let mut outcomes = outcomes();
        let first = JOURNEY.cases()[0];
        let verdict = echo_ceiling(&[(1_040, 1_070)]).expect("the line was drawn", false);
        judge(&mut outcomes, first, Some(verdict))?;
        assert_eq!(statuses(&outcomes)[0], format!("{first}:failed"));
        let failure = outcomes.first_failure().unwrap();
        assert_eq!(failure["blame"], "product");
        assert!(
            failure["detail"]
                .as_str()
                .unwrap()
                .ends_with("the line was drawn")
        );
        Ok(())
    }

    #[test]
    fn evidence_that_cannot_be_kept_after_a_failed_case_leaves_the_failure_standing() -> Result<()>
    {
        let mut native = crate::native::tests::native()?;
        let case = terminal_scrolling_and_exit::Case::NormalHistory;
        let mut check = |name: &str, held: bool| {
            let mut outcomes = Outcomes::new(
                JOURNEY,
                native.system.evidence.join(name),
                Selection::full(JOURNEY),
            );
            let verdict = Verdict::new().expect("wheel up shows earlier history", held);
            let checked = Cases::over(&mut outcomes).check(&mut native, case, |_| Ok(verdict));
            (checked, outcomes)
        };
        let (checked, outcomes) = check("failed.json", false);
        checked?;
        let failure = outcomes.first_failure().expect("a failed case");
        assert_eq!(failure["check"], case.name());
        assert_eq!(failure["blame"], "product");
        let (checked, outcomes) = check("passed.json", true);
        let unkept = checked.expect_err("A passed case lost its capture without an error");
        assert!(format!("{unkept:#}").contains("Missing display connection"));
        assert_eq!(statuses(&outcomes)[0], format!("{}:passed", case.name()));
        let ledger = std::fs::read_to_string(native.system.evidence.join("actions.jsonl"))?;
        let unkept: Vec<_> = ledger
            .lines()
            .filter(|line| line.contains(r#""event":"unkept""#))
            .collect();
        assert!(
            matches!(unkept[..], [line] if line.contains("Missing display connection")),
            "Only the failed case records the capture that it could not keep: {unkept:?}"
        );
        Ok(())
    }

    #[test]
    fn a_failed_verdict_about_a_stopped_candidate_is_a_hang() -> Result<()> {
        let mut native = crate::native::tests::stopped()?;
        let path = native.system.evidence.join("observations.json");
        let mut outcomes = Outcomes::new(JOURNEY, path, Selection::full(JOURNEY));
        let case = terminal_scrolling_and_exit::Case::NormalHistory;
        let verdict = Verdict::new().expect("wheel up shows earlier history", false);
        let hang = Cases::over(&mut outcomes)
            .check(&mut native, case, |_| Ok(verdict))
            .expect_err("A stopped candidate was judged by an expectation");
        assert_eq!(outcomes.interrupted(), Some(case.name()));
        assert!(outcomes.first_failure().is_none());
        let cause = native.diagnose(&hang);
        assert!(
            matches!(&cause, Cause::Down(detail) if detail.contains("stopped")),
            "A stopped candidate was not blamed on the product"
        );
        assert!(native.cleanup(true).is_empty());
        Ok(())
    }

    #[test]
    fn cases_after_an_interruption_stay_listed_as_skipped() -> Result<()> {
        let mut outcomes = outcomes();
        let [first, second, third, ..] = JOURNEY.cases() else {
            bail!("The journey declares fewer than three cases");
        };
        judge(&mut outcomes, first, held())?;
        judge(&mut outcomes, second, None)?;
        assert_eq!(outcomes.interrupted(), Some(*second));
        assert!(judge(&mut outcomes, third, held()).is_err());
        assert!(outcomes.unrun().is_none());
        let listed = statuses(&outcomes);
        assert_eq!(listed.len(), JOURNEY.cases().len());
        assert_eq!(
            listed[..2],
            [format!("{first}:passed"), format!("{second}:interrupted")]
        );
        assert!(listed[2..].iter().all(|case| case.ends_with(":skipped")));
        Ok(())
    }

    serves!(
        Principle::ChecksTellTheTruth,
        every_control_patch_still_applies
    );
}

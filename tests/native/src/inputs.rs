use crate::journey::Journey;
use anyhow::{Context as _, Result, ensure};
use serde::Serialize;
use std::path::Path;
use voyager_contract::layout_document::DOCUMENT;

pub const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures");

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fixture {
    ProfileFolder(&'static str),
    CoreDocument {
        name: &'static str,
        file: &'static str,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum External {
    SecondBuild,
    ReleaseBuild,
    Codex,
    Claude,
    VoiceEngine,
}

#[derive(Clone, Copy, Debug)]
pub struct Inputs {
    pub fixtures: &'static [Fixture],
    pub external: &'static [External],
}

impl Fixture {
    pub fn flag_name(self) -> &'static str {
        match self {
            Fixture::ProfileFolder(_) => "--profile-fixture",
            Fixture::CoreDocument { .. } => "--core-document",
        }
    }

    pub fn value(self, root: &Path) -> Result<String> {
        let (relative, found) = match self {
            Fixture::ProfileFolder(folder) => (folder, root.join(folder).is_dir()),
            Fixture::CoreDocument { file, .. } => (file, root.join(file).is_file()),
        };
        ensure!(
            found,
            "the committed fixture is missing: {relative} under {}",
            root.display()
        );
        let path = root.join(relative);
        let path = path
            .to_str()
            .with_context(|| format!("{} is not UTF-8", path.display()))?;
        Ok(match self {
            Fixture::ProfileFolder(_) => path.to_owned(),
            Fixture::CoreDocument { name, .. } => format!("{name}={path}"),
        })
    }
}

impl External {
    pub fn asks_for(self) -> &'static str {
        match self {
            External::SecondBuild => "--second-binary PATH and --second-sha256 HASH",
            External::ReleaseBuild => "a release build made with VOYAGER_RELEASE=1 as --binary",
            External::Codex => "--codex PACKAGE_FOLDER and --codex-sha256 HASH",
            External::Claude => "--claude PACKAGE_FOLDER and --claude-sha256 HASH",
            External::VoiceEngine => "--audio on and --voice-engine DIR",
        }
    }
}

const NONE: Inputs = Inputs {
    fixtures: &[],
    external: &[],
};

const fn fixtures(fixtures: &'static [Fixture]) -> Inputs {
    Inputs {
        fixtures,
        external: &[],
    }
}

const fn external(external: &'static [External]) -> Inputs {
    Inputs {
        fixtures: &[],
        external,
    }
}

impl Journey {
    pub fn inputs(self) -> Inputs {
        match self {
            Journey::ProfileTheme => Inputs {
                fixtures: &[
                    Fixture::ProfileFolder("profile-theme"),
                    Fixture::CoreDocument {
                        name: "voyager-verifier-probe",
                        file: "core-document/verifier-probe.json",
                    },
                ],
                external: &[External::SecondBuild],
            },
            Journey::ProfileUpdates => fixtures(&[Fixture::ProfileFolder("profile-updates")]),
            Journey::VesselScript => fixtures(&[Fixture::ProfileFolder("vessel-script")]),
            Journey::VesselPrograms => fixtures(&[Fixture::ProfileFolder("vessel-programs")]),
            Journey::VesselPackages
            | Journey::CanvasUpdatesByVoyager
            | Journey::CoreFailuresAndRefusals
            | Journey::TerminalInput => fixtures(&[Fixture::ProfileFolder("vessel-packages")]),
            Journey::LayoutFromANewerBuild => fixtures(&[Fixture::CoreDocument {
                name: DOCUMENT,
                file: "stored-layout-across-builds/newer-additions.json",
            }]),
            Journey::LayoutNeedingANewerBuild => fixtures(&[Fixture::CoreDocument {
                name: DOCUMENT,
                file: "stored-layout-across-builds/newer-min-reader.json",
            }]),
            Journey::UnreadableLayout => fixtures(&[Fixture::CoreDocument {
                name: DOCUMENT,
                file: "stored-layout-across-builds/corrupt.json",
            }]),
            Journey::Settings => Inputs {
                fixtures: &[Fixture::ProfileFolder("settings")],
                external: &[External::Codex],
            },
            Journey::StartingAndSwitchingBuilds => external(&[External::SecondBuild]),
            Journey::ReleaseUpdate => external(&[External::ReleaseBuild, External::SecondBuild]),
            Journey::Voice | Journey::VoiceTalkOver => external(&[External::VoiceEngine]),
            Journey::VoyagerOnCodex => external(&[External::Codex, External::VoiceEngine]),
            Journey::VoyagerAgentSwitch => external(&[External::Codex]),
            Journey::VoyagerOnClaude => external(&[External::Claude]),
            _ => NONE,
        }
    }
}

pub fn fill_committed(args: &mut Vec<String>, journey: Journey, root: &Path) -> Result<()> {
    for fixture in journey.inputs().fixtures {
        let flag = fixture.flag_name();
        if !args.iter().any(|arg| arg == flag) {
            args.extend([flag.to_owned(), fixture.value(root)?]);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn root() -> &'static Path {
        Path::new(FIXTURES)
    }

    fn filled(journey: Journey, given: &[&str]) -> Vec<String> {
        let mut args: Vec<String> = given.iter().map(|arg| (*arg).to_owned()).collect();
        fill_committed(&mut args, journey, root()).unwrap();
        args
    }

    fn after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        let at = args.iter().position(|arg| arg == flag)?;
        args.get(at + 1).map(String::as_str)
    }

    #[test]
    fn every_committed_fixture_a_journey_names_is_in_the_fixtures_folder() {
        for journey in Journey::ALL {
            for fixture in journey.inputs().fixtures {
                fixture
                    .value(root())
                    .unwrap_or_else(|error| panic!("{}: {error:#}", journey.name()));
            }
        }
    }

    #[test]
    fn a_missing_fixture_is_named_with_the_folder_that_lacks_it() {
        let reason = Fixture::ProfileFolder("profile-theme")
            .value(Path::new("/nowhere"))
            .unwrap_err()
            .to_string();
        assert!(reason.contains("profile-theme") && reason.contains("/nowhere"));
        let reason = Fixture::CoreDocument {
            name: DOCUMENT,
            file: "stored-layout-across-builds/corrupt.json",
        }
        .value(Path::new("/nowhere"))
        .unwrap_err()
        .to_string();
        assert!(reason.contains("stored-layout-across-builds/corrupt.json"));
    }

    #[test]
    fn no_journey_names_two_fixtures_for_one_flag() {
        for journey in Journey::ALL {
            let flags: Vec<_> = journey
                .inputs()
                .fixtures
                .iter()
                .map(|fixture| fixture.flag_name())
                .collect();
            let distinct: BTreeSet<_> = flags.iter().collect();
            assert_eq!(distinct.len(), flags.len(), "{}", journey.name());
        }
    }

    #[test]
    fn run_gives_each_journey_the_fixtures_it_needs_when_none_is_passed() {
        let profile = filled(Journey::ProfileTheme, &["--journey", "profile-theme"]);
        assert!(
            after(&profile, "--profile-fixture")
                .is_some_and(|path| path.ends_with("profile-theme"))
        );
        assert!(
            after(&profile, "--core-document")
                .is_some_and(|document| document.starts_with("voyager-verifier-probe=")
                    && document.ends_with("core-document/verifier-probe.json"))
        );
        let settings = filled(Journey::Settings, &[]);
        assert!(
            after(&settings, "--profile-fixture")
                .is_some_and(|path| path.ends_with("fixtures/settings"))
        );
        assert_eq!(after(&settings, "--core-document"), None);
        for (journey, file) in [
            (Journey::LayoutFromANewerBuild, "newer-additions.json"),
            (Journey::LayoutNeedingANewerBuild, "newer-min-reader.json"),
            (Journey::UnreadableLayout, "corrupt.json"),
        ] {
            let args = filled(journey, &[]);
            let document = after(&args, "--core-document").unwrap();
            assert!(
                document.starts_with(&format!("{DOCUMENT}="))
                    && document.ends_with(&format!("stored-layout-across-builds/{file}")),
                "{}: {document}",
                journey.name()
            );
            assert_eq!(after(&args, "--profile-fixture"), None);
        }
    }

    #[test]
    fn a_flag_the_caller_passes_wins_over_the_committed_fixture() {
        let given = [
            "--profile-fixture",
            "/elsewhere",
            "--core-document",
            "other=/x.json",
        ];
        let args = filled(Journey::ProfileTheme, &given);
        assert_eq!(args, given);
        let args = filled(Journey::ProfileTheme, &["--profile-fixture", "/elsewhere"]);
        assert_eq!(after(&args, "--profile-fixture"), Some("/elsewhere"));
        assert!(
            after(&args, "--core-document")
                .is_some_and(|document| document.starts_with("voyager-verifier-probe="))
        );
    }

    #[test]
    fn a_journey_with_no_committed_fixture_is_passed_nothing() {
        for journey in Journey::ALL
            .iter()
            .filter(|journey| journey.inputs().fixtures.is_empty())
        {
            assert_eq!(
                filled(*journey, &["--journey", journey.name()]),
                ["--journey", journey.name()]
            );
        }
    }

    #[test]
    fn the_listing_names_each_journeys_external_inputs() {
        let listing = Journey::listing();
        let inputs = |name: &str| -> Vec<String> {
            let entry = listing
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["journey"] == name)
                .unwrap();
            entry["externalInputs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|input| input["input"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(inputs("release-update"), ["release-build", "second-build"]);
        assert_eq!(inputs("settings"), ["codex"]);
        assert_eq!(inputs("voyager-on-claude"), ["claude"]);
        assert_eq!(inputs("voyager-on-codex"), ["codex", "voice-engine"]);
        assert_eq!(inputs("voice-talk-over"), ["voice-engine"]);
        assert_eq!(inputs("profile-theme"), ["second-build"]);
        assert!(inputs("terminal-scrolling-and-exit").is_empty());
        assert!(inputs("layout-from-a-newer-build").is_empty());
    }
}

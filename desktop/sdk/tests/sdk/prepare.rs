use crate::fixture::{Fixture, LINUX_AFTER, SHELL_BEFORE, sh};
use std::fs;
use std::thread;
use voyager_sdk::{Mode, Sdk};

fn refusal(sdk: &Sdk, mode: Mode) -> String {
    format!("{:#}", sdk.prepare(mode).unwrap_err())
}

#[test]
fn two_runs_that_overlap_after_an_interrupted_one_leave_one_complete_sdk() {
    let fixture = Fixture::empty(SHELL_BEFORE, LINUX_AFTER);
    fixture.with_sdk(|sdk| {
        assert_eq!(
            refusal(sdk, Mode::Check),
            "Native SDK is not prepared; run desktop/prepare-sdk"
        );
        let name = sdk.checkout().file_name().unwrap().to_str().unwrap();
        let interrupted = format!(".{name}.unfinished/.git");
        fs::create_dir_all(sdk.checkout().with_file_name(interrupted)).unwrap();
        thread::scope(|scope| {
            for run in [(); 2].map(|()| scope.spawn(|| sdk.prepare(Mode::Prepare))) {
                run.join().unwrap().unwrap();
            }
        });
        sdk.prepare(Mode::Check).unwrap();
        for (file, text) in [
            (sdk.checkout().join("notes.txt"), "two\n"),
            (sdk.linux_source().join("src/linux.rs"), LINUX_AFTER),
        ] {
            assert_eq!(fs::read_to_string(file).unwrap(), text);
        }
    });
}

#[test]
fn source_that_differs_from_the_pins_and_patches_is_refused_and_kept() {
    let fixture = Fixture::patched_with(SHELL_BEFORE, LINUX_AFTER);
    fixture.with_sdk(|sdk| {
        for (file, message) in [
            (
                sdk.checkout().join("notes.txt"),
                "Native SDK differs from the reviewed overlay patches",
            ),
            (
                sdk.checkout().join("extra.txt"),
                "Native SDK contains untracked source; preserving it unchanged",
            ),
            (
                sdk.linux_source().join("src/linux.rs"),
                "Preserving modified native Linux source",
            ),
            (
                fixture.archive(),
                "Native Linux source differs from the pinned archive",
            ),
        ] {
            let original = fs::read(&file).ok();
            fs::write(&file, "edited").unwrap();
            for mode in [Mode::Check, Mode::Prepare] {
                assert_eq!(refusal(sdk, mode), message);
                assert_eq!(fs::read_to_string(&file).unwrap(), "edited");
            }
            match original {
                Some(original) => fs::write(&file, original).unwrap(),
                None => fs::remove_file(&file).unwrap(),
            }
            sdk.prepare(Mode::Check).unwrap();
        }
        sh(sdk.checkout(), "git checkout -q .");
        let advice = format!("Delete {} and run", sdk.checkout().display());
        assert!(refusal(sdk, Mode::Prepare).contains(&advice));
    });
}

#[test]
fn configuration_from_older_patches_is_refreshed_and_any_other_is_kept() {
    let fixture = Fixture::patched_with(SHELL_BEFORE, LINUX_AFTER);
    fixture.with_sdk(|sdk| {
        let file = sdk.config_file();
        let current = fs::read_to_string(&file).unwrap();
        let name = sdk.checkout().file_name().unwrap().to_str().unwrap();
        fs::write(&file, current.replace(name, "older-checkout")).unwrap();
        assert!(refusal(sdk, Mode::Check).contains("prepared from an older patch list"));
        sdk.prepare(Mode::Prepare).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), current);

        let own = "[build]\njobs = 2\n";
        fs::write(&file, own).unwrap();
        for mode in [Mode::Check, Mode::Prepare] {
            assert!(refusal(sdk, mode).starts_with("Preserving existing Cargo configuration: "));
            assert_eq!(fs::read_to_string(&file).unwrap(), own);
        }
    });
}

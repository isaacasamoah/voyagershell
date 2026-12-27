use crate::fixture::{Fixture, SHELL_BEFORE, Start};
use std::fs;
use std::thread;
use voyager_sdk::Mode;

const UNRELATED: &str = "[build]\nrustflags = [\"-C\", \"target-cpu=native\"]\n";

#[test]
fn a_fresh_cache_is_prepared_and_then_passes_the_check() {
    let fixture = Fixture::new(Start::Empty);
    fixture.with_sdk(|sdk| {
        assert_eq!(
            sdk.prepare(Mode::Check).unwrap_err().to_string(),
            "Native SDK is not prepared; run desktop/prepare-sdk"
        );
        sdk.prepare(Mode::Prepare).unwrap();
        assert_eq!(
            fs::read_to_string(sdk.checkout().join("notes.txt")).unwrap(),
            "two\n"
        );
        assert_eq!(
            fs::read_to_string(sdk.linux_source().join("src/linux.rs")).unwrap(),
            "fn two() {}\n"
        );
        assert_eq!(
            fs::read_to_string(sdk.config_file()).unwrap(),
            fixture.expected_config(sdk)
        );
        sdk.prepare(Mode::Check).unwrap();
    });
}

#[test]
fn a_checkout_that_an_earlier_run_prepared_is_accepted_and_left_alone() {
    let fixture = Fixture::new(Start::Prepared);
    fixture.with_sdk(|sdk| {
        let before = fixture.cache_state();
        sdk.prepare(Mode::Check).unwrap();
        sdk.prepare(Mode::Prepare).unwrap();
        assert!(fixture.cache_state() == before);
    });
}

#[test]
fn a_checkout_cloned_but_not_yet_patched_is_patched() {
    let fixture = Fixture::new(Start::Prepared);
    fixture.with_sdk(|sdk| {
        fs::write(sdk.checkout().join("notes.txt"), "one\n").unwrap();
        fs::write(sdk.checkout().join("crates/shell/src/lib.rs"), SHELL_BEFORE).unwrap();
        assert!(sdk.prepare(Mode::Check).is_err());
        sdk.prepare(Mode::Prepare).unwrap();
        sdk.prepare(Mode::Check).unwrap();
    });
}

#[test]
fn two_runs_that_overlap_on_an_empty_cache_both_succeed() {
    let fixture = Fixture::new(Start::Empty);
    fixture.with_sdk(|sdk| {
        thread::scope(|scope| {
            let runs = [(); 2].map(|()| scope.spawn(|| sdk.prepare(Mode::Prepare)));
            for run in runs {
                run.join().unwrap().unwrap();
            }
        });
        sdk.prepare(Mode::Check).unwrap();
    });
}

#[test]
fn a_clone_that_was_interrupted_is_started_again() {
    let fixture = Fixture::new(Start::Empty);
    fixture.with_sdk(|sdk| {
        let name = sdk.checkout().file_name().unwrap().to_str().unwrap();
        let left = sdk.checkout().with_file_name(format!(".{name}.unfinished"));
        fs::create_dir_all(left.join(".git")).unwrap();
        sdk.prepare(Mode::Prepare).unwrap();
        assert!(!left.exists());
    });
}

#[test]
fn a_checkout_with_a_changed_or_an_untracked_file_is_refused() {
    let fixture = Fixture::new(Start::Prepared);
    fixture.with_sdk(|sdk| {
        for mode in [Mode::Check, Mode::Prepare] {
            let notes = sdk.checkout().join("notes.txt");
            fs::write(&notes, "three\n").unwrap();
            assert_eq!(
                sdk.prepare(mode).unwrap_err().to_string(),
                "Native SDK differs from the reviewed overlay patches"
            );
            fs::write(&notes, "two\n").unwrap();
            let extra = sdk.checkout().join("extra.txt");
            fs::write(&extra, "").unwrap();
            assert_eq!(
                sdk.prepare(mode).unwrap_err().to_string(),
                "Native SDK contains untracked source; preserving it unchanged"
            );
            fs::remove_file(&extra).unwrap();
        }
    });
}

#[test]
fn an_archive_whose_sha256_differs_from_the_pin_is_refused() {
    let fixture = Fixture::new(Start::Prepared);
    fs::write(fixture.archive(), "tampered").unwrap();
    fixture.with_sdk(|sdk| {
        assert_eq!(
            sdk.prepare(Mode::Check).unwrap_err().to_string(),
            "Native Linux source differs from the pinned archive"
        );
    });
}

#[test]
fn platform_source_is_refused_whether_a_file_changed_appeared_or_vanished() {
    for damage in ["changed", "appeared", "vanished"] {
        let fixture = Fixture::new(Start::Prepared);
        fixture.with_sdk(|sdk| {
            let source = sdk.linux_source().join("src/linux.rs");
            match damage {
                "changed" => fs::write(source, "more\n").unwrap(),
                "appeared" => fs::write(source.with_file_name("extra.txt"), "x\n").unwrap(),
                _ => fs::remove_file(source).unwrap(),
            }
            for mode in [Mode::Check, Mode::Prepare] {
                assert_eq!(
                    sdk.prepare(mode).unwrap_err().to_string(),
                    "Preserving modified native Linux source",
                    "{damage}"
                );
            }
        });
    }
}

#[test]
fn cargo_configuration_that_is_not_the_generated_one_is_refused_and_kept() {
    let fixture = Fixture::new(Start::Prepared);
    fixture.with_sdk(|sdk| {
        fs::write(sdk.config_file(), UNRELATED).unwrap();
        for mode in [Mode::Check, Mode::Prepare] {
            let error = sdk.prepare(mode).unwrap_err().to_string();
            assert!(
                error.starts_with("Preserving existing Cargo configuration: "),
                "{error}"
            );
            assert_eq!(fs::read_to_string(sdk.config_file()).unwrap(), UNRELATED);
        }
    });
}

#[test]
fn configuration_from_older_patches_fails_the_check_and_is_refreshed() {
    let fixture = Fixture::new(Start::Prepared);
    fixture.with_sdk(|sdk| {
        let current = fs::read_to_string(sdk.config_file()).unwrap();
        let name = sdk.checkout().file_name().unwrap().to_str().unwrap();
        fs::write(sdk.config_file(), current.replace(name, "older-checkout")).unwrap();
        let error = sdk.prepare(Mode::Check).unwrap_err().to_string();
        assert!(
            error.contains("points at an SDK prepared from an older patch list")
                && error.contains("Run desktop/prepare-sdk to refresh it."),
            "{error}"
        );
        sdk.prepare(Mode::Prepare).unwrap();
        assert_eq!(fs::read_to_string(sdk.config_file()).unwrap(), current);
    });
}

#[test]
fn missing_configuration_fails_the_check() {
    let fixture = Fixture::new(Start::Prepared);
    fixture.with_sdk(|sdk| {
        fs::remove_file(sdk.config_file()).unwrap();
        assert_eq!(
            sdk.prepare(Mode::Check).unwrap_err().to_string(),
            "Native SDK Cargo configuration is missing"
        );
    });
}

#[test]
fn a_missing_or_different_zig_and_a_missing_library_are_named() {
    let mut fixture = Fixture::new(Start::Prepared);
    fixture.host.path = "/nonexistent".into();
    fixture.with_sdk(|sdk| {
        let error = sdk.prepare(Mode::Check).unwrap_err().to_string();
        assert!(
            error.starts_with("Build toolchain: zig is not on PATH. ") && error.contains("0.0.0"),
            "{error}"
        );
    });
    let fixture = Fixture::new(Start::Prepared);
    fixture.pin_zig("9.9.9");
    fixture.with_sdk(|sdk| {
        let error = sdk.prepare(Mode::Check).unwrap_err().to_string();
        assert!(error.contains("zig is Zig 0.0.0, not 9.9.9"), "{error}");
    });
}

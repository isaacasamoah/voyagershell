use crate::fixture::{Fixture, SHELL_BEFORE};
use std::fs;

const ATTRIBUTES: [&str; 6] = [
    "#[test]\n    fn added() {}",
    "#[test]\n    pub fn added() {}",
    "#[test]\n    /// Says ] and #[ things.\n    fn added() {}",
    "#[gpui::test(iterations = [1, 2][0])]\n    async fn added() {}",
    "#[test]\n    #[doc = \"a ] b\"]\n    fn added() {}",
    "#[cfg_attr(all(), test)]\n    fn added() {}",
];

fn shell(tests: &str) -> String {
    format!("{SHELL_BEFORE}mod new {{\n    {tests}\n}}\n")
}

fn failure(fixture: &Fixture) -> String {
    fixture.with_sdk(|sdk| format!("{:#}", sdk.test(&mut Vec::new()).unwrap_err()))
}

fn success(fixture: &Fixture) -> String {
    let mut out = Vec::new();
    assert_eq!(fixture.with_sdk(|sdk| sdk.test(&mut out).unwrap()), 0);
    String::from_utf8(out).unwrap()
}

#[test]
fn an_added_test_that_ran_passes_however_it_is_written() {
    for attributes in ATTRIBUTES {
        let fixture = Fixture::patched_with(&shell(attributes), None);
        fixture.answer(&[("old::kept", "ok"), ("new::added", "ok")]);
        assert!(success(&fixture).contains("Patched SDK tests passed: 2, 0 ignored"));
    }
}

#[test]
fn an_added_test_that_is_compiled_out_fails_however_it_is_written() {
    for attributes in ATTRIBUTES {
        let fixture = Fixture::patched_with(&shell(attributes), None);
        fixture.answer(&[("old::kept", "ok")]);
        assert_eq!(
            failure(&fixture),
            "The patches add tests that the listing lacks: [\"new::added\"]",
            "{attributes}"
        );
    }
}

#[test]
fn a_test_of_the_same_name_in_another_module_does_not_stand_in() {
    let fixture = Fixture::patched_with(&shell(ATTRIBUTES[0]), None);
    fixture.answer(&[("old::kept", "ok"), ("other::added", "ok")]);
    assert_eq!(
        failure(&fixture),
        "The patches add tests that the listing lacks: [\"new::added\"]"
    );
}

#[test]
fn an_added_test_that_is_ignored_fails() {
    let fixture = Fixture::patched_with(&shell(ATTRIBUTES[0]), None);
    fixture.answer(&[("old::kept", "ok"), ("new::added", "ignored")]);
    assert_eq!(
        failure(&fixture),
        "These patched tests did not pass: [\"new::added\"]"
    );
}

#[test]
fn an_upstream_test_that_a_patch_ignores_fails_and_one_ignored_upstream_passes() {
    let after = SHELL_BEFORE.replace("fn kept", "#[ignore]\n    fn kept");
    let fixture = Fixture::patched_with(&after, None);
    fixture.answer(&[("old::kept", "ignored"), ("old::slow", "ignored, slow")]);
    assert_eq!(
        failure(&fixture),
        "These patched tests did not pass: [\"old::kept\"]"
    );
    fixture.answer(&[("old::kept", "ok"), ("old::slow", "ignored, slow")]);
    let shown = success(&fixture);
    assert!(
        shown.contains("Patched SDK tests passed: 1, 1 ignored upstream, 6 flaky skipped\n"),
        "{shown}"
    );
}

#[test]
fn a_test_added_inside_a_macro_is_refused() {
    let after = format!(
        "{SHELL_BEFORE}macro_rules! cases {{\n    () => {{\n        #[test]\n        fn hidden() {{}}\n    }};\n}}\n"
    );
    let fixture = Fixture::patched_with(&after, None);
    assert!(failure(&fixture).starts_with("The patches add tests inside a macro in lib.rs"));
}

#[test]
fn a_test_added_to_the_platform_source_is_refused() {
    let linux = "fn two() {}\n#[test]\nfn never_runs() {}\n";
    let fixture = Fixture::patched_with(SHELL_BEFORE, Some(linux));
    let error = failure(&fixture);
    assert!(
        error.starts_with("The patches add tests to gpui-pre-linux-0.0.0/src/linux.rs")
            && error.contains("never_runs"),
        "{error}"
    );
}

#[test]
fn a_run_of_the_wrong_features_or_a_removed_flaky_test_fails() {
    let fixture = Fixture::patched_with(SHELL_BEFORE, None);
    fixture.answer(&[("old::kept", "ok")]);
    success(&fixture);
    let calls = fs::read_to_string(fixture.answers().join("calls")).unwrap();
    assert!(
        calls.lines().count() == 3
            && calls.lines().all(|call| call.starts_with(
                "test --locked -p gpui-shell --no-default-features --features quickjs "
            )),
        "{calls}"
    );
    fs::write(fixture.answers().join("listed"), "old::kept: test\n").unwrap();
    assert!(failure(&fixture).starts_with("These known-flaky tests are gone, drop them: "));
}

#[test]
fn targets_of_older_checkouts_are_removed_and_the_rest_is_kept() {
    let fixture = Fixture::patched_with(SHELL_BEFORE, None);
    fixture.answer(&[("old::kept", "ok")]);
    let target = fixture.host.root.join("target");
    for name in ["sdk-older", "debug"] {
        fs::create_dir_all(target.join(name)).unwrap();
    }
    success(&fixture);
    assert!(!target.join("sdk-older").exists());
    assert!(target.join("debug").exists());
}

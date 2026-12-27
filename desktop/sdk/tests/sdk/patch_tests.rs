use crate::fixture::{Fixture, LINUX_AFTER, SHELL_BEFORE};

const WAYS_TO_WRITE_A_TEST: [&str; 5] = [
    "#[test]\n    fn added() {}",
    "#[test]\n    pub fn added() {}",
    "#[test]\n    /// Says ] and #[ things.\n    fn added() {}",
    "#[test]\n    #[doc = \"a ] b\"]\n    fn added() {}",
    "#[gpui::test(iterations = [1, 2][0])]\n    async fn added() {}",
];

fn failure(fixture: &Fixture) -> String {
    fixture.with_sdk(|sdk| format!("{:#}", sdk.test(&mut Vec::new()).unwrap_err()))
}

#[test]
fn an_added_test_that_did_not_run_fails_however_it_is_written() {
    for written in WAYS_TO_WRITE_A_TEST {
        let shell = format!("{SHELL_BEFORE}mod new {{\n    {written}\n}}\n");
        let fixture = Fixture::patched_with(&shell, LINUX_AFTER);
        fixture.answer(&[("old::kept", "ok"), ("other::added", "ok")]);
        assert_eq!(
            failure(&fixture),
            "The patches add tests that the listing lacks: [\"new::added\"]",
            "{written}"
        );
        fixture.answer(&[("old::kept", "ok"), ("new::added", "ignored")]);
        assert_eq!(
            failure(&fixture),
            "These patched tests did not pass: [\"new::added\"]",
            "{written}"
        );
    }
}

#[test]
fn a_test_that_a_patch_ignores_fails_and_one_ignored_upstream_is_counted_apart() {
    let shell = SHELL_BEFORE.replace("fn kept", "#[ignore]\n    fn kept");
    let fixture = Fixture::patched_with(&shell, LINUX_AFTER);
    fixture.answer(&[("old::kept", "ignored"), ("old::slow", "ignored, slow")]);
    assert_eq!(
        failure(&fixture),
        "These patched tests did not pass: [\"old::kept\"]"
    );
    fixture.answer(&[("old::kept", "ok"), ("old::slow", "ignored, slow")]);
    let mut out = Vec::new();
    assert_eq!(fixture.with_sdk(|sdk| sdk.test(&mut out).unwrap()), 0);
    let out = String::from_utf8(out).unwrap();
    assert!(
        out.contains("Patched SDK tests passed: 1, 1 ignored upstream, 6 flaky skipped\n"),
        "{out}"
    );
}

#[test]
fn a_test_added_to_the_platform_source_is_refused() {
    let linux = "fn two() {}\n#[test]\nfn never_runs() {}\n";
    let fixture = Fixture::patched_with(SHELL_BEFORE, linux);
    let error = failure(&fixture);
    assert!(
        error.contains("linux.patch adds a test, and this check runs only"),
        "{error}"
    );
}

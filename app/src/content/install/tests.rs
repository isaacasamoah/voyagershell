use super::*;
use std::time::SystemTime;

fn profile(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("voyager-install-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn ship<'a>(path: &'a str, bytes: &'a [u8]) -> Shipped<'a> {
    Shipped { path, bytes }
}

fn stamp(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

#[test]
fn a_file_is_judged_by_its_record_then_by_the_versions_shipped_before_records() {
    let (old, new) = (fingerprint(b"old"), fingerprint(b"new"));
    assert_eq!(classify(None, new, Some(old), false), Stance::Absent);
    assert_eq!(classify(Some(new), new, None, false), Stance::Current);
    assert_eq!(
        classify(Some(old), new, Some(old), false),
        Stance::Untouched
    );
    assert_eq!(classify(Some(old), new, None, true), Stance::Untouched);
    assert_eq!(classify(Some(old), new, None, false), Stance::Unrecorded);
    let mine = fingerprint(b"mine");
    assert_eq!(
        classify(Some(mine), new, Some(old), true),
        Stance::Edited { installed: old }
    );
}

#[test]
fn an_untouched_file_updates_and_an_edited_one_stays_active_with_a_diff() {
    let root = profile("update");
    install(&root, &[ship("a.js", b"a1\n"), ship("b.js", b"b1\n")]).unwrap();
    fs::write(root.join("b.js"), "b mine\n").unwrap();
    let notices = install(&root, &[ship("a.js", b"a2\n"), ship("b.js", b"b2\n")])
        .unwrap()
        .updates;
    assert_eq!(fs::read(root.join("a.js")).unwrap(), b"a2\n");
    assert_eq!(fs::read(root.join("b.js")).unwrap(), b"b mine\n");
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].path, "b.js");
    assert_eq!(notices[0].reason, Reason::Edited);
    assert!(notices[0].diff.contains("-b mine\n+b2\n"));
    assert_eq!(
        fs::read_to_string(&notices[0].diff_file).unwrap(),
        notices[0].diff
    );
    assert!(!root.join("b.js.edited").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_second_start_writes_nothing() {
    let root = profile("idempotent");
    let files = [ship("a.js", b"a1\n"), ship("b.js", b"b1\n")];
    install(&root, &files).unwrap();
    fs::write(root.join("b.js"), "mine\n").unwrap();
    let again = [ship("a.js", b"a2\n"), ship("b.js", b"b2\n")];
    install(&root, &again).unwrap();
    let paths = ["a.js", "b.js", "installed.json", "updates/b.js.diff"];
    let before = paths.map(|path| (fs::read(root.join(path)).unwrap(), stamp(&root.join(path))));
    let second = install(&root, &again).unwrap().updates;
    let after = paths.map(|path| (fs::read(root.join(path)).unwrap(), stamp(&root.join(path))));
    assert_eq!(before, after);
    assert_eq!(second.len(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_edit_with_no_record_is_kept_and_flagged_and_gets_no_record() {
    let root = profile("unrecorded");
    fs::write(root.join("a.js"), "mine\n").unwrap();
    let notices = install(&root, &[ship("a.js", b"a1\n")]).unwrap().updates;
    assert_eq!(fs::read(root.join("a.js")).unwrap(), b"mine\n");
    assert_eq!(notices[0].reason, Reason::Unrecorded);
    let record = fs::read_to_string(root.join(RECORD)).unwrap();
    assert!(!record.contains("a.js"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_edited_file_is_kept_whether_or_not_a_newer_version_ships() {
    let root = profile("kept");
    let files = [ship("a.js", b"a1\n"), ship("b.js", b"b1\n")];
    let first = install(&root, &files).unwrap();
    assert!(first.kept.is_empty());
    fs::write(root.join("a.js"), "a mine\n").unwrap();
    fs::write(root.join("b.js"), "b mine\n").unwrap();
    let same = install(&root, &files).unwrap();
    assert!(same.updates.is_empty());
    assert_eq!(same.kept, ["a.js", "b.js"]);
    let newer = install(&root, &[ship("a.js", b"a1\n"), ship("b.js", b"b2\n")]).unwrap();
    assert_eq!(newer.updates.len(), 1);
    assert_eq!(newer.updates[0].path, "b.js");
    assert_eq!(newer.kept, ["a.js", "b.js"]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_history_holds_the_versions_shipped_before_records() {
    let table = history();
    assert!(table.iter().all(|(path, _)| plain(path)));
    assert!(table.contains(&("canvas/AGENTS.md", 0x0ef4_64fd_ceb3_f66d)));
}

#[test]
fn an_unrecorded_file_equal_to_the_new_version_gets_its_record() {
    let root = profile("adopt");
    fs::write(root.join("a.js"), "a1\n").unwrap();
    assert_eq!(
        install(&root, &[ship("a.js", b"a1\n")]).unwrap(),
        Installed::default()
    );
    assert!(
        fs::read_to_string(root.join(RECORD))
            .unwrap()
            .contains("a.js")
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_dropped_file_is_deleted_only_when_untouched() {
    let root = profile("dropped");
    install(
        &root,
        &[
            ship("a.js", b"a\n"),
            ship("b.js", b"b\n"),
            ship("c.js", b"c\n"),
        ],
    )
    .unwrap();
    fs::write(root.join("b.js"), "mine\n").unwrap();
    install(&root, &[ship("c.js", b"c\n")]).unwrap();
    assert!(!root.join("a.js").exists());
    assert_eq!(fs::read(root.join("b.js")).unwrap(), b"mine\n");
    assert!(root.join("c.js").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_record_cannot_name_a_file_outside_the_profile() {
    let root = profile("escape");
    let outside = root.join("outside.txt");
    fs::write(&outside, "keep").unwrap();
    let inner = root.join("inner");
    fs::create_dir_all(&inner).unwrap();
    let hash = format!("{:016x}", fingerprint(b"keep"));
    fs::write(
        inner.join(RECORD),
        format!("{{\"version\":1,\"files\":{{\"../outside.txt\":\"{hash}\"}}}}"),
    )
    .unwrap();
    install(&inner, &[]).unwrap();
    assert!(outside.exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_file_changed_during_the_swap_is_put_back_and_kept() {
    let root = profile("race");
    let target = root.join("a.js");
    fs::write(&target, "edited a moment ago\n").unwrap();
    let swap = replace(&target, b"new\n", fingerprint(b"what was judged\n")).unwrap();
    assert_eq!(swap, Swap::Changed);
    assert_eq!(fs::read(&target).unwrap(), b"edited a moment ago\n");
    let strays = fs::read_dir(&root).unwrap().count();
    assert_eq!(strays, 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_history_of_versions_shipped_before_records_is_closed() {
    assert_eq!(history().len(), 244);
    assert_eq!(fingerprint(HISTORY.as_bytes()), 0x34c7_6367_3cdc_aaf6);
}

const PACKAGE: &str = "vessels/p";
const ASIDE: &str = "vessels/.p.removed";

fn ships<'a>(files: &[(&'a str, &'a str)]) -> Vec<Shipped<'a>> {
    files
        .iter()
        .map(|(path, text)| ship(path, text.as_bytes()))
        .collect()
}

fn held(root: &Path, path: &str) -> Option<String> {
    fs::read_to_string(root.join(path)).ok()
}

fn offered(installed: &Installed) -> Vec<(&str, Reason)> {
    installed
        .updates
        .iter()
        .map(|update| (update.path.as_str(), update.reason))
        .collect()
}

#[test]
fn an_untouched_package_updates_as_a_whole() {
    let root = profile("package-untouched");
    install(
        &root,
        &ships(&[("vessels/p/a.js", "a1\n"), ("vessels/p/b.js", "b1\n")]),
    )
    .unwrap();
    let newer = ships(&[("vessels/p/a.js", "a2\n"), ("vessels/p/c.js", "c1\n")]);
    assert_eq!(install(&root, &newer).unwrap(), Installed::default());
    assert_eq!(held(&root, "vessels/p/a.js").as_deref(), Some("a2\n"));
    assert_eq!(held(&root, "vessels/p/b.js"), None);
    assert_eq!(held(&root, "vessels/p/c.js").as_deref(), Some("c1\n"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn one_edited_file_holds_its_whole_package_until_the_edit_is_undone() {
    let root = profile("package-edited");
    let first = ships(&[
        ("vessels/p/a.js", "a1\n"),
        ("vessels/p/b.js", "b1\n"),
        ("vessels/p/old.js", "old\n"),
        ("vessels/q/a.js", "q1\n"),
    ]);
    install(&root, &first).unwrap();
    fs::write(root.join("vessels/p/a.js"), "mine\n").unwrap();
    let newer = ships(&[
        ("vessels/p/a.js", "a1\n"),
        ("vessels/p/b.js", "b2\n"),
        ("vessels/p/c.js", "c1\n"),
        ("vessels/q/a.js", "q2\n"),
    ]);
    for _ in 0..2 {
        let installed = install(&root, &newer).unwrap();
        assert_eq!(held(&root, "vessels/p/a.js").as_deref(), Some("mine\n"));
        assert_eq!(held(&root, "vessels/p/b.js").as_deref(), Some("b1\n"));
        assert_eq!(held(&root, "vessels/p/c.js"), None);
        assert_eq!(held(&root, "vessels/p/old.js").as_deref(), Some("old\n"));
        assert_eq!(held(&root, "vessels/q/a.js").as_deref(), Some("q2\n"));
        assert_eq!(installed.kept, ["vessels/p/a.js"]);
        assert_eq!(
            offered(&installed),
            [
                ("vessels/p/b.js", Reason::WithPackage),
                ("vessels/p/c.js", Reason::WithPackage),
            ]
        );
        let diff = |name: &str| held(&root, &format!("updates/vessels__p__{name}.diff")).unwrap();
        assert!(diff("b.js").contains("-b1\n+b2\n"));
        assert!(diff("c.js").contains("+c1\n"));
    }
    fs::write(root.join("vessels/p/a.js"), "a1\n").unwrap();
    assert_eq!(install(&root, &newer).unwrap(), Installed::default());
    assert_eq!(held(&root, "vessels/p/b.js").as_deref(), Some("b2\n"));
    assert_eq!(held(&root, "vessels/p/c.js").as_deref(), Some("c1\n"));
    assert_eq!(held(&root, "vessels/p/old.js"), None);
    assert_eq!(held(&root, "updates/vessels__p__b.js.diff"), None);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_edit_to_a_file_the_new_version_drops_holds_the_package() {
    let root = profile("package-dropped");
    let first = ships(&[("vessels/p/a.js", "a1\n"), ("vessels/p/old.js", "old\n")]);
    install(&root, &first).unwrap();
    fs::write(root.join("vessels/p/old.js"), "mine\n").unwrap();
    install(&root, &ships(&[("vessels/p/a.js", "a2\n")])).unwrap();
    assert_eq!(held(&root, "vessels/p/a.js").as_deref(), Some("a1\n"));
    assert_eq!(held(&root, "vessels/p/old.js").as_deref(), Some("mine\n"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_removed_package_stays_removed_and_updates_once_restored() {
    let root = profile("package-removed");
    let first = ships(&[("vessels/p/a.js", "a1\n"), ("vessels/p/old.js", "old\n")]);
    install(&root, &first).unwrap();
    fs::rename(root.join(PACKAGE), root.join(ASIDE)).unwrap();
    let newer = ships(&[("vessels/p/a.js", "a2\n"), ("vessels/p/c.js", "c1\n")]);
    for _ in 0..2 {
        assert_eq!(install(&root, &newer).unwrap(), Installed::default());
        assert!(!root.join(PACKAGE).exists());
    }
    assert_eq!(
        held(&root, "vessels/.p.removed/a.js").as_deref(),
        Some("a1\n")
    );
    fs::rename(root.join(ASIDE), root.join(PACKAGE)).unwrap();
    install(&root, &newer).unwrap();
    assert_eq!(held(&root, "vessels/p/a.js").as_deref(), Some("a2\n"));
    assert_eq!(held(&root, "vessels/p/c.js").as_deref(), Some("c1\n"));
    assert_eq!(held(&root, "vessels/p/old.js"), None);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_file_missing_from_a_package_is_written_again_only_when_nothing_in_it_is_edited() {
    let root = profile("package-missing");
    let first = ships(&[("vessels/p/a.js", "a1\n"), ("vessels/p/b.js", "b1\n")]);
    install(&root, &first).unwrap();
    fs::remove_file(root.join("vessels/p/b.js")).unwrap();
    install(&root, &first).unwrap();
    assert_eq!(held(&root, "vessels/p/b.js").as_deref(), Some("b1\n"));
    fs::write(root.join("vessels/p/a.js"), "mine\n").unwrap();
    fs::remove_file(root.join("vessels/p/b.js")).unwrap();
    assert!(install(&root, &first).unwrap().updates.is_empty());
    assert_eq!(held(&root, "vessels/p/b.js"), None);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_persons_own_package_under_a_shipped_name_gets_no_file_of_ours() {
    let root = profile("package-theirs");
    fs::create_dir_all(root.join(PACKAGE)).unwrap();
    fs::write(root.join("vessels/p/a.js"), "mine\n").unwrap();
    let files = ships(&[("vessels/p/a.js", "a1\n"), ("vessels/p/b.js", "b1\n")]);
    let installed = install(&root, &files).unwrap();
    assert_eq!(held(&root, "vessels/p/b.js"), None);
    assert_eq!(
        offered(&installed),
        [
            ("vessels/p/a.js", Reason::Unrecorded),
            ("vessels/p/b.js", Reason::WithPackage),
        ]
    );
    fs::remove_dir_all(root).unwrap();
}

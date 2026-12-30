use super::*;
use crate::alone::alone;
use std::time::SystemTime;

mod blocked;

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

type Files = BTreeMap<String, String>;

fn contents(folder: &Path) -> Files {
    fs::read_dir(folder)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            (name, fs::read_to_string(entry.path()).unwrap())
        })
        .collect()
}

fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten();
    entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

fn package_files(files: &[Shipped]) -> Files {
    files
        .iter()
        .filter_map(|file| {
            let name = file.path.strip_prefix(PACKAGE)?.strip_prefix('/')?;
            let text = String::from_utf8(file.bytes.to_vec()).unwrap();
            Some((name.to_owned(), text))
        })
        .collect()
}

const CUT_OFF: libc::c_int = 9;
const NOT_REFUSED: libc::c_int = 10;

#[cfg(target_arch = "x86_64")]
const MAKE_FOLDER: libc::c_long = libc::SYS_mkdir;
#[cfg(not(target_arch = "x86_64"))]
const MAKE_FOLDER: libc::c_long = libc::SYS_mkdirat;

extern "C" fn end_at_once(_: libc::c_int) {
    unsafe { libc::_exit(CUT_OFF) }
}

fn install_in_a_child(root: &Path, files: &[Shipped], prepare: impl FnOnce()) -> libc::c_int {
    let status = unsafe {
        let child = libc::fork();
        assert!(child >= 0);
        if child == 0 {
            prepare();
            let done = install(root, files).is_ok();
            libc::_exit(libc::c_int::from(!done));
        }
        let mut status = 0;
        assert_eq!(libc::waitpid(child, &mut status, 0), child);
        status
    };
    assert!(libc::WIFEXITED(status));
    libc::WEXITSTATUS(status)
}

fn files_end_at(bytes: u64, then: libc::sighandler_t) {
    let limit = libc::rlimit {
        rlim_cur: bytes,
        rlim_max: bytes,
    };
    unsafe {
        libc::signal(libc::SIGXFSZ, then);
        libc::setrlimit(libc::RLIMIT_FSIZE, &limit);
    }
}

fn cut_off(root: &Path, files: &[Shipped], bytes_of_a_file: u64) -> bool {
    let end = end_at_once as extern "C" fn(libc::c_int) as usize;
    let code = install_in_a_child(root, files, || files_end_at(bytes_of_a_file, end));
    assert!(code == 0 || code == CUT_OFF, "the install failed");
    code == CUT_OFF
}

fn at_call(call: libc::c_long, action: u32) {
    let step = |code: u32, otherwise: u8, value: u32| libc::sock_filter {
        code: code as u16,
        jt: 0,
        jf: otherwise,
        k: value,
    };
    let answer = libc::BPF_RET | libc::BPF_K;
    let mut steps = [
        step(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, 0, 0),
        step(libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K, 1, call as u32),
        step(answer, 0, action),
        step(answer, 0, libc::SECCOMP_RET_ALLOW),
    ];
    let filter = libc::sock_fprog {
        len: steps.len() as u16,
        filter: steps.as_mut_ptr(),
    };
    unsafe {
        let alone = libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
        let set = libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &filter);
        if (alone, set) != (0, 0) {
            libc::_exit(NOT_REFUSED);
        }
    }
}

#[test]
fn a_first_install_that_is_cut_off_leaves_whole_files_and_the_next_start_finishes_it() {
    alone(|| {
        let long = "b1\n".repeat(1000);
        let first = ships(&[
            ("vessels/p/a.js", "a1\n"),
            ("vessels/p/b.js", &long),
            ("vessels/p/old.js", "old\n"),
        ]);
        let newer = ships(&[("vessels/p/a.js", "a2\n"), ("vessels/p/c.js", "c1\n")]);
        for next in [&first, &newer] {
            for (bytes_of_a_file, placed) in [(10, None), (2000, Some("a1\n"))] {
                let root = profile("package-cut-off");
                assert!(cut_off(&root, &first, bytes_of_a_file));
                assert_eq!(held(&root, "vessels/p/a.js").as_deref(), placed);
                assert_eq!(held(&root, "vessels/p/b.js"), None);
                assert_eq!(install(&root, next).unwrap(), Installed::default());
                assert_eq!(contents(&root.join(PACKAGE)), package_files(next));
                fs::remove_dir_all(root).unwrap();
            }
        }
    });
}

#[test]
fn an_install_cut_off_before_a_packages_folder_is_made_does_not_leave_it_looking_removed() {
    alone(|| {
        let root = profile("package-cut-off-before");
        let files = ships(&[("vessels/p/a.js", "a1\n")]);
        let code = install_in_a_child(&root, &files, || {
            unsafe {
                libc::signal(
                    libc::SIGSYS,
                    end_at_once as extern "C" fn(libc::c_int) as usize,
                );
            }
            at_call(MAKE_FOLDER, libc::SECCOMP_RET_TRAP);
        });
        assert_eq!(code, CUT_OFF);
        assert!(!root.join("vessels").exists());
        assert_eq!(install(&root, &files).unwrap(), Installed::default());
        assert_eq!(contents(&root.join(PACKAGE)), package_files(&files));
        fs::remove_dir_all(root).unwrap();
    });
}

#[test]
fn a_new_file_does_not_replace_one_that_has_appeared_in_its_place() {
    let root = profile("appeared");
    let target = root.join("a.js");
    fs::write(&target, "mine\n").unwrap();
    write_new(&target, b"a1\n").unwrap();
    assert_eq!(
        contents(&root),
        BTreeMap::from([("a.js".into(), "mine\n".into())])
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_first_install_works_on_a_disk_without_hard_links_or_without_a_rename_that_never_replaces() {
    alone(|| {
        let files = ships(&[("vessels/p/a.js", "a1\n"), ("vessels/p/b.js", "b1\n")]);
        for (call, error) in [
            (libc::SYS_linkat, libc::EPERM),
            (libc::SYS_renameat2, libc::EINVAL),
        ] {
            let root = profile("package-disk");
            let code = install_in_a_child(&root, &files, || {
                at_call(call, libc::SECCOMP_RET_ERRNO | error as u32);
            });
            assert_eq!(code, 0, "call {call}");
            assert_eq!(contents(&root.join(PACKAGE)), package_files(&files));
            assert_eq!(recorded(&root).len(), 2);
            fs::remove_dir_all(root).unwrap();
        }
    });
}

#[derive(Debug, Eq, PartialEq)]
enum Place {
    Missing,
    Folder(Files),
    Link(PathBuf),
    File(String),
}

impl Place {
    fn at(path: &Path) -> Self {
        match fs::symlink_metadata(path) {
            Err(_) => Self::Missing,
            Ok(kind) if kind.is_symlink() => Self::Link(fs::read_link(path).unwrap()),
            Ok(kind) if kind.is_dir() => Self::Folder(contents(path)),
            Ok(_) => Self::File(fs::read_to_string(path).unwrap()),
        }
    }

    fn after_a_start(self, shipped: &Files, recorded: &BTreeSet<String>, aside: &Self) -> Self {
        let ours = |name: &String| shipped.contains_key(name) || recorded.contains(name);
        match self {
            Self::Missing if recorded.is_empty() && *aside == Self::Missing => {
                Self::Folder(shipped.clone())
            }
            Self::Folder(_) => {
                let mut files = self.whole_files();
                let edited = files
                    .iter()
                    .any(|(name, text)| ours(name) && text.starts_with(MINE));
                let their_own = !files.is_empty() && !files.keys().any(ours);
                if !edited && !their_own {
                    files.retain(|name, _| !ours(name));
                    files.extend(shipped.clone());
                }
                Self::Folder(files)
            }
            stays => stays,
        }
    }

    fn whole_files(self) -> Files {
        match self {
            Self::Folder(mut files) => {
                files.retain(|name, _| !name.ends_with(".installing"));
                files
            }
            _ => Files::new(),
        }
    }
}

const MINE: &str = "mine\n";

fn put_nowhere(place: &Path, kind: &str) {
    use std::os::unix::fs::symlink;
    match kind {
        "a link to nothing" => symlink("nothing", place).unwrap(),
        "a link to itself" => symlink(place, place).unwrap(),
        "a plain file" => fs::write(place, MINE).unwrap(),
        kind => panic!("{kind} is not made here"),
    }
}

const NOWHERE: [&str; 3] = ["a link to nothing", "a link to itself", "a plain file"];

#[test]
fn a_folder_a_person_made_under_a_shipped_name_stays_theirs() {
    let first = ships(&[("vessels/p/a.js", "a1\n"), ("vessels/p/b.js", "b1\n")]);
    let newer = ships(&[("vessels/p/a.js", "a2\n"), ("vessels/p/c.js", "c1\n")]);
    for removed_ours in [false, true] {
        let root = profile("package-own");
        if removed_ours {
            install(&root, &first).unwrap();
            fs::rename(root.join(PACKAGE), root.join(ASIDE)).unwrap();
        }
        fs::create_dir_all(root.join(PACKAGE)).unwrap();
        fs::write(root.join("vessels/p/manifest.json"), "mine\n").unwrap();
        for _ in 0..2 {
            let installed = install(&root, &newer).unwrap();
            assert_eq!(
                contents(&root.join(PACKAGE)),
                BTreeMap::from([("manifest.json".into(), "mine\n".into())])
            );
            assert_eq!(
                offered(&installed),
                [
                    ("vessels/p/a.js", Reason::WithPackage),
                    ("vessels/p/c.js", Reason::WithPackage),
                ]
            );
        }
        fs::rename(root.join(PACKAGE), root.join("theirs")).unwrap();
        if removed_ours {
            fs::rename(root.join(ASIDE), root.join(PACKAGE)).unwrap();
        }
        assert_eq!(install(&root, &newer).unwrap(), Installed::default());
        assert_eq!(contents(&root.join(PACKAGE)), package_files(&newer));
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn a_folder_of_a_persons_that_holds_only_a_nested_file_stays_theirs() {
    let root = profile("package-own-nested");
    let nested = root.join(PACKAGE).join("src");
    fs::create_dir_all(&nested).unwrap();
    fs::write(nested.join("view.vx"), MINE).unwrap();
    let files = ships(&[("vessels/p/a.js", "a1\n")]);
    let installed = install(&root, &files).unwrap();
    assert_eq!(names(&root.join(PACKAGE)), ["src"]);
    assert_eq!(names(&nested), ["view.vx"]);
    assert_eq!(
        offered(&installed),
        [("vessels/p/a.js", Reason::WithPackage)]
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_package_a_person_made_and_removed_leaves_its_place_free_to_restore_it() {
    let root = profile("package-own-removed");
    fs::create_dir_all(root.join(ASIDE)).unwrap();
    fs::write(root.join("vessels/.p.removed/manifest.json"), MINE).unwrap();
    let files = ships(&[("vessels/p/a.js", "a1\n")]);
    assert_eq!(install(&root, &files).unwrap(), Installed::default());
    assert_eq!(Place::at(&root.join(PACKAGE)), Place::Missing);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_empty_folder_under_a_shipped_name_gets_the_package() {
    let root = profile("package-empty");
    fs::create_dir_all(root.join(PACKAGE)).unwrap();
    let files = ships(&[("vessels/p/a.js", "a1\n")]);
    assert_eq!(install(&root, &files).unwrap(), Installed::default());
    assert_eq!(contents(&root.join(PACKAGE)), package_files(&files));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_link_that_points_nowhere_or_a_file_in_a_packages_place_stays_and_the_rest_is_installed() {
    let first = ships(&[("canvas/x.js", "x1\n"), ("vessels/p/a.js", "a1\n")]);
    let newer = ships(&[("canvas/x.js", "x2\n"), ("vessels/p/a.js", "a2\n")]);
    for kind in NOWHERE {
        for replaced_ours in [false, true] {
            let root = profile("package-nowhere");
            let place = root.join(PACKAGE);
            fs::create_dir_all(root.join("vessels")).unwrap();
            if replaced_ours {
                install(&root, &first).unwrap();
                fs::remove_dir_all(&place).unwrap();
            }
            put_nowhere(&place, kind);
            let put = Place::at(&place);
            for _ in 0..2 {
                let installed = install(&root, &newer).unwrap();
                assert_eq!(Place::at(&place), put);
                assert_eq!(held(&root, "canvas/x.js").as_deref(), Some("x2\n"));
                assert_eq!(
                    offered(&installed),
                    [("vessels/p/a.js", Reason::WithPackage)],
                    "{kind}"
                );
            }
            fs::remove_dir_all(root).unwrap();
        }
    }
}

struct Chance(u64);

impl Chance {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % limit
    }

    fn of<'a, T>(&mut self, choices: &'a [T]) -> &'a T {
        &choices[self.below(choices.len() as u64) as usize]
    }
}

fn recorded(root: &Path) -> BTreeSet<String> {
    let text = held(root, RECORD).unwrap_or_else(|| "{}".into());
    let record: serde_json::Value = serde_json::from_str(&text).unwrap();
    let files = record["files"].as_object().into_iter().flatten();
    files
        .filter_map(|(path, _)| Some(path.strip_prefix("vessels/p/")?.to_owned()))
        .collect()
}

#[test]
fn no_order_of_changes_and_starts_loses_an_edit_or_takes_over_a_persons_own_package() {
    const NAMES: [&str; 5] = ["a.js", "b.js", "c.js", "old.js", "own.js"];
    const ROUNDS: u64 = 400;
    let versions = [("old.js", 1), ("c.js", 2), ("old.js", 3)].map(|(last, version)| {
        Files::from([
            ("canvas/x.js".into(), "x\n".into()),
            ("vessels/p/a.js".into(), format!("a{version}\n").repeat(100)),
            ("vessels/p/b.js".into(), "b\n".repeat(300)),
            (
                format!("vessels/p/{last}"),
                format!("last{version}\n").repeat(500),
            ),
        ])
    });
    let versions = versions.each_ref().map(|files| {
        let files = files.iter().map(|(path, text)| ship(path, text.as_bytes()));
        files.collect::<Vec<_>>()
    });
    alone(|| {
        let mut chance = Chance(7);
        let mut cuts = 0;
        for round in 0..ROUNDS {
            let root = profile("package-orders");
            let (place, aside) = (root.join(PACKAGE), root.join(ASIDE));
            fs::create_dir_all(root.join("vessels")).unwrap();
            let mut trail = Vec::new();
            let mut version = &versions[0];
            let mut unfinished = false;
            for _ in 0..12 {
                let here = Place::at(&place);
                let folder = matches!(here, Place::Folder(_));
                match chance.below(8) {
                    0 | 1 if folder => {
                        let name = chance.of(&NAMES);
                        fs::write(place.join(name), format!("{MINE}{}", chance.below(3))).unwrap();
                        trail.push(format!("edit {name}"));
                    }
                    2 if folder => {
                        let name = chance.of(&NAMES);
                        let _ = fs::remove_file(place.join(name));
                        trail.push(format!("delete {name}"));
                    }
                    3 if here == Place::Missing && aside.exists() => {
                        fs::rename(&aside, &place).unwrap();
                        trail.push("restore".into());
                    }
                    3 if folder && aside.exists() => {
                        fs::remove_dir_all(&place).unwrap();
                        trail.push("delete the folder".into());
                    }
                    3 if folder => {
                        fs::rename(&place, &aside).unwrap();
                        trail.push("remove".into());
                    }
                    4 if here == Place::Missing && chance.below(2) == 0 => {
                        fs::create_dir(&place).unwrap();
                        fs::write(place.join("own.js"), MINE).unwrap();
                        trail.push("make a folder".into());
                    }
                    4 if here == Place::Missing => {
                        let kind = chance.of(&NOWHERE);
                        put_nowhere(&place, kind);
                        trail.push(format!("put {kind}"));
                    }
                    4 if !folder => {
                        fs::remove_file(&place).unwrap();
                        trail.push("take it away".into());
                    }
                    step => {
                        let recorded = recorded(&root);
                        let first = step > 4 && (unfinished || recorded.is_empty());
                        if !(first && unfinished) {
                            version = chance.of(&versions);
                        }
                        let removed = Place::at(&aside);
                        unfinished = first && cut_off(&root, version, chance.below(3500));
                        if !first {
                            install(&root, version).unwrap();
                        }
                        cuts += u64::from(unfinished);
                        let shipped = package_files(version);
                        let what = if unfinished { "cut off" } else { "start" };
                        trail.push(format!("{what} with {:?}", shipped.keys()));
                        assert_eq!(Place::at(&aside), removed, "round {round}: {trail:?}");
                        let after = Place::at(&place);
                        if !unfinished {
                            let expected = here.after_a_start(&shipped, &recorded, &removed);
                            assert_eq!(after, expected, "round {round}: {trail:?}");
                            assert_eq!(held(&root, "canvas/x.js").as_deref(), Some("x\n"));
                            let left = [names(&root), names(&root.join(UPDATES))].concat();
                            let left = left.iter().find(|name| name.ends_with(".installing"));
                            assert_eq!(left, None, "round {round}: {trail:?}");
                        } else if folder || here == Place::Missing {
                            let (before, after) = (here.whole_files(), after.whole_files());
                            let kept = before.iter().all(|file| after.get(file.0) == Some(file.1));
                            let whole = after.iter().all(|(name, text)| {
                                [before.get(name), shipped.get(name)].contains(&Some(text))
                            });
                            assert!(kept && whole, "round {round}: {trail:?}, {after:?}");
                        } else {
                            assert_eq!(after, here, "round {round}: {trail:?}");
                        }
                    }
                }
            }
            fs::remove_dir_all(root).unwrap();
        }
        assert!(cuts > ROUNDS / 4, "only {cuts} installs were cut off");
    });
}

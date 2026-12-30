use super::*;

fn allow(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn left_out(installed: &Installed) -> Vec<&str> {
    installed.left_out.keys().map(String::as_str).collect()
}

struct Blocked {
    what: &'static str,
    names: &'static str,
    block: fn(&Path),
    clear: fn(&Path),
}

#[test]
fn a_package_whose_place_cannot_be_made_is_left_out_and_installed_once_it_can_be() {
    let blocked = [
        Blocked {
            what: "vessels is a link to a folder that is not there",
            names: "vessels/p",
            block: |root| std::os::unix::fs::symlink("elsewhere", root.join("vessels")).unwrap(),
            clear: |root| fs::create_dir(root.join("elsewhere")).unwrap(),
        },
        Blocked {
            what: "vessels is a file",
            names: "vessels/p",
            block: |root| fs::write(root.join("vessels"), MINE).unwrap(),
            clear: |root| fs::remove_file(root.join("vessels")).unwrap(),
        },
        Blocked {
            what: "vessels takes no new folder",
            names: "vessels/p",
            block: |root| {
                fs::create_dir(root.join("vessels")).unwrap();
                allow(&root.join("vessels"), 0o500);
            },
            clear: |root| allow(&root.join("vessels"), 0o700),
        },
        Blocked {
            what: "an empty folder takes no new file",
            names: "vessels/p/a.js",
            block: |root| {
                fs::create_dir_all(root.join(PACKAGE)).unwrap();
                allow(&root.join(PACKAGE), 0o500);
            },
            clear: |root| fs::remove_dir(root.join(PACKAGE)).unwrap(),
        },
    ];
    let files = ships(&[("canvas/x.js", "x1\n"), ("vessels/p/a.js", "a1\n")]);
    for case in blocked {
        let root = profile("package-blocked");
        (case.block)(&root);
        for _ in 0..2 {
            let installed = install(&root, &files).unwrap();
            assert_eq!(held(&root, "canvas/x.js").as_deref(), Some("x1\n"));
            assert_eq!(left_out(&installed), [PACKAGE], "{}", case.what);
            let path = root.join(case.names).display().to_string();
            assert!(
                installed.left_out[PACKAGE].starts_with(&path),
                "{installed:?}"
            );
            assert_eq!(offered(&installed), [], "{}", case.what);
            assert_eq!(recorded(&root), BTreeSet::new(), "{}", case.what);
        }
        (case.clear)(&root);
        assert_eq!(install(&root, &files).unwrap(), Installed::default());
        assert_eq!(contents(&root.join(PACKAGE)), package_files(&files));
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn a_persons_own_folder_that_cannot_be_read_is_left_out_and_held_once_it_can_be() {
    let blocked = [
        Blocked {
            what: "their folder cannot be read",
            names: PACKAGE,
            block: |root| allow(&root.join(PACKAGE), 0),
            clear: |root| allow(&root.join(PACKAGE), 0o700),
        },
        Blocked {
            what: "the only subfolder cannot be read",
            names: "vessels/p/src",
            block: |root| allow(&root.join("vessels/p/src"), 0),
            clear: |root| allow(&root.join("vessels/p/src"), 0o700),
        },
        Blocked {
            what: "the differences cannot be saved",
            names: "updates",
            block: |root| fs::write(root.join(UPDATES), MINE).unwrap(),
            clear: |root| fs::remove_file(root.join(UPDATES)).unwrap(),
        },
    ];
    let files = ships(&[("canvas/x.js", "x1\n"), ("vessels/p/a.js", "a1\n")]);
    for case in blocked {
        let root = profile("package-own-blocked");
        let own = root.join("vessels/p/src/view.vx");
        fs::create_dir_all(own.parent().unwrap()).unwrap();
        fs::write(&own, MINE).unwrap();
        (case.block)(&root);
        for _ in 0..2 {
            let installed = install(&root, &files).unwrap();
            assert_eq!(held(&root, "canvas/x.js").as_deref(), Some("x1\n"));
            assert_eq!(left_out(&installed), [PACKAGE], "{}", case.what);
            let path = root.join(case.names).display().to_string();
            assert!(
                installed.left_out[PACKAGE].starts_with(&path),
                "{installed:?}"
            );
            assert_eq!(offered(&installed), [], "{}", case.what);
            assert_eq!(recorded(&root), BTreeSet::new(), "{}", case.what);
        }
        (case.clear)(&root);
        let installed = install(&root, &files).unwrap();
        assert_eq!(left_out(&installed), [""; 0], "{}", case.what);
        assert_eq!(
            offered(&installed),
            [("vessels/p/a.js", Reason::WithPackage)]
        );
        assert_eq!(names(&root.join(PACKAGE)), ["src"]);
        assert_eq!(fs::read_to_string(&own).unwrap(), MINE);
        fs::remove_dir_all(root).unwrap();
    }
}

struct Unreadable {
    what: &'static str,
    make: fn(&Path),
    reason: Reason,
}

#[test]
fn a_persons_own_files_are_held_beside_one_that_cannot_be_read() {
    let files = ships(&[("vessels/p/a.js", "a1\n"), ("vessels/p/b.js", "b1\n")]);
    let unreadable = [
        Unreadable {
            what: "subfolders",
            make: |place| {
                for name in ["d", "e", "f", "g", "h"] {
                    fs::create_dir(place.join(name)).unwrap();
                    allow(&place.join(name), 0);
                }
            },
            reason: Reason::WithPackage,
        },
        Unreadable {
            what: "a file of a shipped name",
            make: |place| {
                fs::write(place.join("a.js"), MINE).unwrap();
                allow(&place.join("a.js"), 0);
            },
            reason: Reason::Unrecorded,
        },
        Unreadable {
            what: "a folder of a shipped name",
            make: |place| fs::create_dir(place.join("a.js")).unwrap(),
            reason: Reason::Unrecorded,
        },
    ];
    for Unreadable { what, make, reason } in unreadable {
        let root = profile("package-own-partly");
        let place = root.join(PACKAGE);
        fs::create_dir_all(&place).unwrap();
        fs::write(place.join("manifest.json"), MINE).unwrap();
        make(&place);
        let before = names(&place);
        for _ in 0..2 {
            let installed = install(&root, &files).unwrap();
            assert_eq!(left_out(&installed), [""; 0], "{what}");
            let both = [
                ("vessels/p/a.js", reason),
                ("vessels/p/b.js", Reason::WithPackage),
            ];
            assert_eq!(offered(&installed), both, "{what}");
            assert_eq!(names(&place), before, "{what}");
        }
        for name in before.iter().filter(|name| place.join(name).is_dir()) {
            allow(&place.join(name), 0o700);
        }
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn an_installed_package_left_out_of_one_start_updates_once_it_can_be_read() {
    let first = ships(&[("vessels/p/a.js", "a1\n"), ("vessels/p/b.js", "b1\n")]);
    let newer = ships(&[("vessels/p/a.js", "a2\n"), ("vessels/p/b.js", "b2\n")]);
    let root = profile("package-left-out-once");
    install(&root, &first).unwrap();
    let before = recorded(&root);
    allow(&root.join(PACKAGE), 0);
    let installed = install(&root, &newer).unwrap();
    assert_eq!(left_out(&installed), [PACKAGE]);
    assert_eq!(recorded(&root), before);
    allow(&root.join(PACKAGE), 0o700);
    assert_eq!(contents(&root.join(PACKAGE)), package_files(&first));
    assert_eq!(install(&root, &newer).unwrap(), Installed::default());
    assert_eq!(contents(&root.join(PACKAGE)), package_files(&newer));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_installed_file_that_cannot_be_read_holds_its_package_until_it_can_be() {
    let first = ships(&[("vessels/p/a.js", "a1\n"), ("vessels/p/b.js", "b1\n")]);
    let newer = ships(&[("vessels/p/a.js", "a2\n"), ("vessels/p/b.js", "b2\n")]);
    let root = profile("package-unreadable");
    install(&root, &first).unwrap();
    allow(&root.join("vessels/p/a.js"), 0);
    let same = install(&root, &first).unwrap();
    assert_eq!((offered(&same), left_out(&same)), (vec![], vec![]));
    install(&root, &newer).unwrap();
    assert_eq!(held(&root, "vessels/p/b.js").as_deref(), Some("b1\n"));
    allow(&root.join("vessels/p/a.js"), 0o600);
    assert_eq!(held(&root, "vessels/p/a.js").as_deref(), Some("a1\n"));
    assert_eq!(install(&root, &newer).unwrap(), Installed::default());
    assert_eq!(contents(&root.join(PACKAGE)), package_files(&newer));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_package_that_does_not_fit_on_the_disk_is_left_out_and_finished_once_it_does() {
    alone(|| {
        let long = "b1\n".repeat(1000);
        let canvas = ships(&[("canvas/x.js", "x1\n")]);
        let files = ships(&[
            ("canvas/x.js", "x1\n"),
            ("vessels/p/a.js", "a1\n"),
            ("vessels/p/b.js", &long),
        ]);
        for bytes_of_a_file in [10, 2000] {
            let root = profile("package-full-disk");
            install(&root, &canvas).unwrap();
            let code = install_in_a_child(&root, &files, || {
                files_end_at(bytes_of_a_file, libc::SIG_IGN);
            });
            assert_eq!(code, 0, "{bytes_of_a_file}");
            let whole = package_files(&files);
            let placed = contents(&root.join(PACKAGE));
            assert!(placed.iter().all(|(name, text)| whole[name] == *text));
            let placed: BTreeSet<_> = placed.into_keys().collect();
            assert_eq!(recorded(&root), placed, "{bytes_of_a_file}");
            assert_eq!(install(&root, &files).unwrap(), Installed::default());
            assert_eq!(contents(&root.join(PACKAGE)), whole);
            fs::remove_dir_all(root).unwrap();
        }
    });
}

#[test]
fn a_record_that_cannot_be_saved_after_a_package_is_left_out_does_not_stop_the_start() {
    let first = ships(&[("canvas/x.js", "x1\n")]);
    let newer = ships(&[("canvas/x.js", "x2\n"), ("vessels/p/a.js", "a1\n")]);
    let root = profile("package-record-unsaved");
    install(&root, &first).unwrap();
    std::os::unix::fs::symlink("elsewhere", root.join("vessels")).unwrap();
    allow(&root, 0o500);
    let installed = install(&root, &newer).unwrap();
    assert_eq!(left_out(&installed), [RECORD, PACKAGE]);
    let named = format!("{}: ", root.join(RECORD).display());
    assert!(installed.left_out[RECORD].starts_with(&named));
    allow(&root, 0o700);
    fs::create_dir(root.join("elsewhere")).unwrap();
    assert_eq!(install(&root, &newer).unwrap(), Installed::default());
    assert_eq!(contents(&root.join(PACKAGE)), package_files(&newer));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn what_an_earlier_start_left_behind_does_not_stop_the_next_when_it_cannot_be_removed() {
    let files = ships(&[("canvas/x.js", "x1\n"), ("vessels/p/a.js", "a1\n")]);
    let root = profile("left-behind");
    install(&root, &files).unwrap();
    let updates = root.join(UPDATES);
    fs::create_dir(&updates).unwrap();
    for left in [
        "canvas/.x.js.installing",
        "vessels/p/.a.js.installing",
        "updates/vessels__p__a.js.diff",
        "updates/.canvas__x.js.diff.installing",
    ] {
        fs::write(root.join(left), "left").unwrap();
    }
    let folders = [root.join("canvas"), root.join(PACKAGE), updates];
    folders.iter().for_each(|folder| allow(folder, 0o500));
    assert_eq!(install(&root, &files).unwrap(), Installed::default());
    folders.iter().for_each(|folder| allow(folder, 0o700));
    assert_eq!(install(&root, &files).unwrap(), Installed::default());
    assert_eq!(names(&root.join(PACKAGE)), ["a.js"]);
    assert_eq!(names(&root.join("canvas")), ["x.js"]);
    assert_eq!(names(&root.join(UPDATES)), [""; 0]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_error_outside_a_package_names_its_file() {
    let root = profile("named");
    let path = root.join("canvas/x.js");
    fs::create_dir_all(&path).unwrap();
    let error = install(&root, &ships(&[("canvas/x.js", "x1\n")])).unwrap_err();
    let named = format!("{}: ", path.display());
    assert!(error.to_string().starts_with(&named), "{error}");
    fs::remove_dir_all(root).unwrap();
}

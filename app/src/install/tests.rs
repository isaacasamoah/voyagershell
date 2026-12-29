use super::*;
use crate::alone::{alone, executable};

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("voyager-install-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn source(root: &Path, label: &str, version_exit: u8) -> PathBuf {
    let folder = root.join(format!("source-{label}"));
    fs::create_dir_all(&folder).unwrap();
    let shell = folder.join(SHELL);
    executable(
        &shell,
        format!("#!/bin/sh\necho 'voyager-shell {label}'\nexit {version_exit}\n"),
    );
    fs::write(folder.join(COMMAND), format!("command {label}")).unwrap();
    folder
}

fn installed(scratch: &Scratch, names: &[&str]) -> Install {
    let install = Install::at(scratch.0.join("install"));
    for name in names {
        fs::create_dir_all(install.build(name)).unwrap();
    }
    install
}

fn links(install: &Install) -> [Option<String>; 3] {
    Link::ALL.map(|link| install.linked(link).unwrap())
}

fn builds(install: &Install) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(install.root().join(BUILDS))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn adding_from_a_folder_twice_stages_one_verified_build() {
    alone(|| {
        let scratch = Scratch::new("add");
        let install = Install::at(scratch.0.join("install"));
        let from = source(&scratch.0, "a", 0);
        let first = install.add_from(&from).unwrap();
        assert!(first.starts_with("local-") && first.len() == 14, "{first}");
        assert_eq!(install.stage(&first).unwrap(), Staged::Next(first.clone()));
        assert_eq!(install.add_from(&from).unwrap(), first);
        assert_eq!(install.stage(&first).unwrap(), Staged::Next(first.clone()));
        assert_eq!(builds(&install), std::slice::from_ref(&first));
        assert_eq!(links(&install), [None, None, Some(first.clone())]);
        assert_eq!(
            fs::read(install.build(&first).join(COMMAND)).unwrap(),
            b"command a"
        );
    });
}

#[test]
fn a_copy_that_differs_from_its_source_is_refused_and_leaves_next_alone() {
    alone(|| {
        let scratch = Scratch::new("mismatch");
        let install = Install::at(scratch.0.join("install"));
        let staged = install.add_from(&source(&scratch.0, "a", 0)).unwrap();
        install.stage(&staged).unwrap();
        let refusal = install
            .add_from_with(&source(&scratch.0, "b", 0), |from, to| {
                fs::copy(from, to)?;
                if to.ends_with(COMMAND) {
                    fs::write(to, "truncated")?;
                }
                Ok(())
            })
            .unwrap_err();
        assert!(refusal.contains("does not match its source"), "{refusal}");
        assert_eq!(builds(&install), std::slice::from_ref(&staged));
        assert_eq!(links(&install), [None, None, Some(staged)]);
    });
}

#[test]
fn a_build_whose_version_check_fails_is_refused() {
    alone(|| {
        let scratch = Scratch::new("version");
        let install = Install::at(scratch.0.join("install"));
        let refusal = install
            .add_from(&source(&scratch.0, "broken", 1))
            .unwrap_err();
        assert!(refusal.contains("--version failed"), "{refusal}");
        assert!(builds(&install).is_empty());
        assert_eq!(links(&install), [None, None, None]);
    });
}

#[test]
fn a_failed_rename_removes_the_partial_folder_and_leaves_next_alone() {
    alone(|| {
        let scratch = Scratch::new("rename");
        let install = Install::at(scratch.0.join("install"));
        let from = source(&scratch.0, "a", 0);
        let name = format!("local-{}", &digest(&from.join(SHELL)).unwrap()[..8]);
        fs::create_dir_all(install.root().join(BUILDS)).unwrap();
        fs::write(install.build(&name), "a file where the build folder goes").unwrap();
        let refusal = install.add_from(&from).unwrap_err();
        assert!(refusal.starts_with("Moving "), "{refusal}");
        assert_eq!(builds(&install), [name]);
        assert_eq!(links(&install), [None, None, None]);
    });
}

#[test]
fn applying_next_twice_converges_and_keeps_the_old_build_as_previous() {
    let scratch = Scratch::new("apply");
    let install = installed(&scratch, &["a", "b"]);
    install.stage("a").unwrap();
    assert_eq!(
        install.apply_next().unwrap().map(|switch| switch.to),
        Some("a".into())
    );
    assert_eq!(install.apply_next().unwrap(), None);
    assert_eq!(links(&install), [Some("a".into()), None, None]);
    install.stage("b").unwrap();
    install.point(Link::Previous, "a").unwrap();
    install.point(Link::Current, "b").unwrap();
    assert_eq!(
        install.apply_next().unwrap().map(|switch| switch.to),
        Some("b".into())
    );
    assert_eq!(
        links(&install),
        [Some("b".into()), Some("a".into()), None],
        "a crash after current moved still keeps a as previous"
    );
    assert_eq!(install.apply_next().unwrap(), None);
    assert_eq!(links(&install), [Some("b".into()), Some("a".into()), None]);
}

#[test]
fn rollback_twice_stages_the_previous_build_once() {
    let scratch = Scratch::new("rollback");
    let install = installed(&scratch, &["a", "b"]);
    assert!(install.rollback().is_err());
    install.stage("a").unwrap();
    install.apply_next().unwrap();
    install.stage("b").unwrap();
    install.apply_next().unwrap();
    for _ in 0..2 {
        assert_eq!(install.rollback().unwrap(), Staged::Next("a".into()));
        assert_eq!(
            links(&install),
            [Some("b".into()), Some("a".into()), Some("a".into())]
        );
    }
    install.apply_next().unwrap();
    assert_eq!(links(&install), [Some("a".into()), Some("b".into()), None]);
}

#[test]
fn staging_the_current_build_clears_next() {
    let scratch = Scratch::new("current");
    let install = installed(&scratch, &["a", "b"]);
    install.stage("a").unwrap();
    install.apply_next().unwrap();
    install.stage("b").unwrap();
    assert_eq!(
        install.stage("a").unwrap(),
        Staged::AlreadyCurrent("a".into())
    );
    assert_eq!(links(&install), [Some("a".into()), None, None]);
}

#[test]
fn a_failed_switch_falls_back_twice_and_keeps_the_build_before_for_rollback() {
    let scratch = Scratch::new("fall-back");
    let install = installed(&scratch, &["a", "b", "c"]);
    install.stage("a").unwrap();
    install.apply_next().unwrap();
    install.stage("b").unwrap();
    install.apply_next().unwrap();
    install.stage("c").unwrap();
    let switch = install.apply_next().unwrap().unwrap();
    assert_eq!(links(&install), [Some("c".into()), Some("b".into()), None]);
    for _ in 0..2 {
        assert_eq!(install.fall_back(&switch).unwrap(), "b");
        assert_eq!(links(&install), [Some("b".into()), Some("a".into()), None]);
    }
    assert_eq!(install.rollback().unwrap(), Staged::Next("a".into()));
}

#[test]
fn pruning_keeps_linked_and_running_builds_and_removes_partial_ones() {
    let scratch = Scratch::new("prune");
    let install = Install::at(scratch.0.join("install"));
    for name in ["a", "b", "c", "d", "e", "e.part"] {
        fs::create_dir_all(install.build(name)).unwrap();
    }
    install.stage("a").unwrap();
    install.apply_next().unwrap();
    install.stage("b").unwrap();
    install.apply_next().unwrap();
    install.stage("c").unwrap();
    let running = [install.build("d").join(SHELL)];
    for _ in 0..2 {
        install.prune(&running).unwrap();
        assert_eq!(builds(&install), ["a", "b", "c", "d"]);
    }
}

#[test]
fn locate_needs_a_builds_folder_and_a_current_link() {
    let scratch = Scratch::new("locate");
    let install = installed(&scratch, &["a"]);
    let executable = install.build("a").join(SHELL);
    assert_eq!(Install::locate(&executable), None);
    install.stage("a").unwrap();
    install.apply_next().unwrap();
    assert_eq!(Install::locate(&executable), Some(install.clone()));
    assert_eq!(
        Install::locate(&scratch.0.join("target/release").join(SHELL)),
        None
    );
}

#[test]
fn start_file_is_parsed_at_the_boundary() {
    let scratch = Scratch::new("start");
    let install = Install::at(scratch.0.clone());
    let write = |text: &str| fs::write(scratch.0.join(START), text).unwrap();
    write(r#"{"profile":"/home/friend/profile","session":"voyager-daily"}"#);
    assert_eq!(
        install.start().unwrap(),
        Start {
            profile: "/home/friend/profile".into(),
            session: "voyager-daily".into()
        }
    );
    for refused in [
        r#"{"profile":"relative","session":"voyager-daily"}"#,
        r#"{"profile":"/p","session":"daily"}"#,
        r#"{"profile":"/p","session":"voyager-Daily"}"#,
        r#"{"profile":"/p"}"#,
        r#"{"profile":"/p","session":"voyager-daily","extra":1}"#,
    ] {
        write(refused);
        assert!(install.start().is_err(), "{refused}");
    }
}

struct Home {
    home: PathBuf,
    install: Install,
    profile: PathBuf,
}

impl Home {
    fn lay_out(scratch: &Scratch) -> Self {
        let home = scratch.0.join("home");
        let data = home.join(".local/share");
        let install = Install::at(data.join("voyagershell"));
        let profile = data.join("voyagershell-profile");
        for build in ["0.1.0", "0.1.1"] {
            fs::create_dir_all(install.build(build)).unwrap();
            fs::write(install.build(build).join(SHELL), "shell").unwrap();
            fs::write(install.build(build).join(COMMAND), "command").unwrap();
        }
        symlink("builds/0.1.0", install.root().join("previous")).unwrap();
        symlink("builds/0.1.1", install.root().join("current")).unwrap();
        symlink("builds/0.1.1", install.root().join("next")).unwrap();
        fs::write(install.root().join(SKIPPED), "0.1.2").unwrap();
        fs::create_dir_all(install.root().join(LOGS)).unwrap();
        fs::write(install.root().join(LOGS).join("0.1.1-1.log"), "log").unwrap();
        fs::write(
            install.root().join(START),
            format!(
                r#"{{"profile": "{}", "session": "voyager-daily"}}"#,
                profile.display()
            ),
        )
        .unwrap();
        fs::create_dir_all(&profile).unwrap();
        fs::write(profile.join("layout.json"), "yours").unwrap();
        fs::create_dir_all(home.join(BIN)).unwrap();
        symlink(install.command(), home.join(BIN).join(COMMAND)).unwrap();
        fs::write(home.join(BIN).join("herdr-core"), "core").unwrap();
        fs::write(home.join(BIN).join("other"), "someone else's").unwrap();
        fs::create_dir_all(data.join("applications")).unwrap();
        fs::write(
            data.join("applications").join(LAUNCHER),
            format!(
                "[Desktop Entry]\nType=Application\nName=VoyagerShell\nExec={}/voyager start\nTerminal=false\n",
                home.join(BIN).display()
            ),
        )
        .unwrap();
        fs::write(data.join("applications/other.desktop"), "someone else's").unwrap();
        Self {
            home,
            install,
            profile,
        }
    }

    fn files(&self) -> Vec<String> {
        fn walk(folder: &Path, base: &Path, found: &mut Vec<String>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() && !path.is_symlink() {
                    walk(&path, base, found);
                } else {
                    found.push(path.strip_prefix(base).unwrap().display().to_string());
                }
            }
        }
        let mut found = Vec::new();
        walk(&self.home, &self.home, &mut found);
        found.sort();
        found
    }
}

#[test]
fn uninstalling_removes_what_install_sh_creates_and_nothing_else() {
    let scratch = Scratch::new("uninstall");
    let laid = Home::lay_out(&scratch);
    let done = laid.install.uninstall(&laid.home, &[]).unwrap();
    assert_eq!(
        laid.files(),
        [
            ".local/bin/herdr-core",
            ".local/bin/other",
            ".local/share/applications/other.desktop",
            ".local/share/voyagershell-profile/layout.json",
        ]
    );
    assert_eq!(done.profile, Some(laid.profile.clone()));
    assert!(done.kept.is_empty(), "{:?}", done.kept);
    let root = laid.install.root();
    let named =
        |paths: &[&Path]| -> Vec<PathBuf> { paths.iter().map(|path| path.to_path_buf()).collect() };
    assert_eq!(
        done.removed,
        named(&[
            &laid.home.join(BIN).join(COMMAND),
            &root.with_file_name("applications").join(LAUNCHER),
            &laid.install.build("0.1.0"),
            &laid.install.build("0.1.1"),
            &root.join("next"),
            &root.join("previous"),
            &root.join("current"),
            &root.join(START),
            &root.join(SKIPPED),
            &root.join(LOGS),
            root,
        ])
    );
}

#[test]
fn uninstalling_twice_removes_nothing_more() {
    let scratch = Scratch::new("uninstall-twice");
    let laid = Home::lay_out(&scratch);
    laid.install.uninstall(&laid.home, &[]).unwrap();
    let again = laid.install.uninstall(&laid.home, &[]).unwrap();
    assert_eq!(again, Uninstalled::default());
    assert!(laid.profile.join("layout.json").exists());
}

#[test]
fn uninstalling_keeps_what_it_did_not_install_and_says_so() {
    let scratch = Scratch::new("uninstall-kept");
    let laid = Home::lay_out(&scratch);
    let command = laid.home.join(BIN).join(COMMAND);
    fs::remove_file(&command).unwrap();
    fs::write(&command, "a voyager of your own").unwrap();
    let launcher = laid
        .install
        .root()
        .with_file_name("applications")
        .join(LAUNCHER);
    fs::write(&launcher, "[Desktop Entry]\nExec=/somewhere/else start\n").unwrap();
    let stray = laid.install.root().join("notes.txt");
    fs::write(&stray, "yours").unwrap();
    let done = laid.install.uninstall(&laid.home, &[]).unwrap();
    assert_eq!(
        done.kept,
        [command.clone(), launcher.clone(), stray.clone()]
    );
    for kept in [&command, &launcher, &stray] {
        assert!(kept.exists(), "{}", kept.display());
    }
    assert!(!laid.install.build("0.1.1").exists());
    assert!(!laid.install.root().join("current").exists());
}

#[test]
fn uninstalling_while_the_app_runs_from_the_install_removes_nothing() {
    let scratch = Scratch::new("uninstall-running");
    let laid = Home::lay_out(&scratch);
    let before = laid.files();
    let running = [laid.install.build("0.1.0").join(SHELL)];
    let error = laid.install.uninstall(&laid.home, &running).unwrap_err();
    assert!(
        error.contains("Quit it, then run voyager uninstall again"),
        "{error}"
    );
    assert_eq!(laid.files(), before);
    assert!(laid.install.root().join("current").exists());
    let elsewhere = [
        PathBuf::from("/usr/bin").join(SHELL),
        laid.install.build("0.1.0").join(COMMAND),
    ];
    laid.install.uninstall(&laid.home, &elsewhere).unwrap();
    assert!(!laid.install.root().exists());
}

struct Unlinked {
    _scratch: Scratch,
    home: PathBuf,
    install: Install,
    link: PathBuf,
}

impl Unlinked {
    fn lay_out(name: &str) -> Self {
        let scratch = Scratch::new(name);
        let install = installed(&scratch, &["a"]);
        fs::write(install.build("a").join(COMMAND), "command a").unwrap();
        install.stage("a").unwrap();
        install.apply_next().unwrap();
        let home = scratch.0.join("home");
        fs::create_dir_all(home.join(BIN)).unwrap();
        let link = home.join(BIN).join(COMMAND);
        Self {
            _scratch: scratch,
            home,
            install,
            link,
        }
    }

    fn link_command(&self) -> CommandLink {
        self.install.link_command(&self.home).unwrap()
    }
}

#[test]
fn linking_the_command_makes_a_link_that_follows_the_current_build() {
    let laid = Unlinked::lay_out("link-made");
    assert_eq!(laid.link_command(), CommandLink::Made);
    assert_eq!(fs::read_link(&laid.link).unwrap(), laid.install.command());
    assert_eq!(fs::read_to_string(&laid.link).unwrap(), "command a");
    fs::create_dir_all(laid.install.build("b")).unwrap();
    fs::write(laid.install.build("b").join(COMMAND), "command b").unwrap();
    laid.install.stage("b").unwrap();
    laid.install.apply_next().unwrap();
    assert_eq!(fs::read_to_string(&laid.link).unwrap(), "command b");
}

#[test]
fn linking_the_command_again_finds_it_already_ours() {
    let laid = Unlinked::lay_out("link-again");
    assert_eq!(laid.link_command(), CommandLink::Made);
    assert_eq!(laid.link_command(), CommandLink::AlreadyOurs);
    assert_eq!(fs::read_link(&laid.link).unwrap(), laid.install.command());
}

#[test]
fn linking_the_command_leaves_a_plain_file_alone() {
    let laid = Unlinked::lay_out("link-file");
    fs::write(&laid.link, "a voyager of your own").unwrap();
    assert_eq!(laid.link_command(), CommandLink::Taken);
    assert!(!laid.link.symlink_metadata().unwrap().is_symlink());
    assert_eq!(
        fs::read_to_string(&laid.link).unwrap(),
        "a voyager of your own"
    );
}

#[test]
fn linking_the_command_leaves_another_link_alone() {
    let laid = Unlinked::lay_out("link-other");
    let other = laid.home.join("my-voyager");
    fs::write(&other, "a voyager of your own").unwrap();
    symlink(&other, &laid.link).unwrap();
    assert_eq!(laid.link_command(), CommandLink::Taken);
    assert_eq!(fs::read_link(&laid.link).unwrap(), other);
}

#[test]
fn linking_the_command_leaves_a_dangling_link_alone() {
    let laid = Unlinked::lay_out("link-dangling");
    let gone = laid.home.join("unmounted/voyager");
    symlink(&gone, &laid.link).unwrap();
    assert_eq!(laid.link_command(), CommandLink::Taken);
    assert_eq!(fs::read_link(&laid.link).unwrap(), gone);
}

#[test]
fn linking_the_command_creates_the_folder_it_goes_in() {
    let laid = Unlinked::lay_out("link-folder");
    fs::remove_dir_all(laid.home.join(".local")).unwrap();
    assert_eq!(laid.link_command(), CommandLink::Made);
    assert_eq!(fs::read_link(&laid.link).unwrap(), laid.install.command());
}

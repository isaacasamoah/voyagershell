use super::*;
use crate::alone::{alone, executable};
use crate::install::{COMMAND, Choice, SHELL};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use voyager_principles::serves;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("voyager-release-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn install(&self) -> Install {
        Install::at(self.0.join("install"))
    }

    fn archive(&self, says: &str) -> (String, String) {
        let work = self.0.join(format!("pack-{says}"));
        let folder = work.join("voyagershell");
        fs::create_dir_all(&folder).unwrap();
        let shell = folder.join(SHELL);
        executable(
            &shell,
            format!("#!/bin/sh\necho 'voyager-shell {says}'\necho 'core: 0.1.18'\n"),
        );
        fs::write(folder.join(COMMAND), format!("command {says}")).unwrap();
        fs::write(folder.join("LICENSE"), "MIT").unwrap();
        let archive = self.0.join(format!("{says}.tar.gz"));
        let packed = Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(&work)
            .arg("voyagershell")
            .status()
            .unwrap();
        assert!(packed.success());
        (
            format!("file://{}", archive.display()),
            digest(&archive).unwrap(),
        )
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct StandIn {
    address: String,
    asked: Arc<Mutex<Vec<String>>>,
}

impl StandIn {
    fn serve(files: impl FnOnce(&str) -> Vec<(String, Vec<u8>)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let files = files(&address);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&asked);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else {
                    continue;
                };
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                    head.push(byte[0]);
                }
                let path = String::from_utf8_lossy(&head)
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .to_owned();
                let body = files
                    .iter()
                    .find(|(name, _)| *name == path)
                    .map(|(_, body)| body);
                log.lock().unwrap().push(path);
                let status = if body.is_some() {
                    "200 OK"
                } else {
                    "404 Not Found"
                };
                let body = body.map(Vec::as_slice).unwrap_or_default();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(body);
            }
        });
        Self { address, asked }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

fn manifest(version: &str, url: &str, sha256: &str) -> Manifest {
    Manifest {
        version: version.parse().unwrap(),
        core_min: None,
        notes: String::new(),
        archive: Archive {
            url: url.into(),
            sha256: sha256.into(),
        },
    }
}

fn links(install: &Install) -> [Option<String>; 3] {
    [Link::Current, Link::Previous, Link::Next].map(|link| install.linked(link).unwrap())
}

fn builds(install: &Install) -> Vec<String> {
    let mut names: Vec<String> = match fs::read_dir(install.root().join("builds")) {
        Ok(entries) => entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect(),
        Err(_) => Vec::new(),
    };
    names.sort();
    names
}

fn version(text: &str) -> Version {
    text.parse().unwrap()
}

fn this_core() -> Result<Version, String> {
    Ok(version("0.1.18"))
}

#[test]
fn a_published_manifest_parses_and_keeps_only_what_an_update_needs() {
    let published = serde_json::json!({
        "version": "0.1.1",
        "commit": "4aa675bc4aa675bc4aa675bc4aa675bc4aa675bc",
        "core_min": "0.1.18",
        "notes": "Faster scrolling.",
        "targets": {
            "linux-x86_64": {
                "url": "https://example.test/v0.1.1/voyagershell-linux-x86_64.tar.gz",
                "sha256": "AB".repeat(32),
            },
            "macos-aarch64": {"url": "elsewhere", "sha256": "none"},
        },
        "later": true,
    });
    assert_eq!(
        Manifest::parse(published.to_string().as_bytes()).unwrap(),
        Manifest {
            version: version("0.1.1"),
            core_min: Some(version("0.1.18")),
            notes: "Faster scrolling.".into(),
            archive: Archive {
                url: "https://example.test/v0.1.1/voyagershell-linux-x86_64.tar.gz".into(),
                sha256: "ab".repeat(32),
            },
        }
    );
}

#[test]
fn a_manifest_without_this_target_or_with_an_odd_field_is_refused() {
    let target = |url: &str, sha256: &str| serde_json::json!({"linux-x86_64": {"url": url, "sha256": sha256}});
    let cases = [
        (
            serde_json::json!({"version": "0.1.1", "targets": {}}),
            "no build for linux-x86_64",
        ),
        (
            serde_json::json!({"version": "0.1", "targets": target("u", &"a".repeat(64))}),
            "not a version",
        ),
        (
            serde_json::json!({"version": "0.1.1-rc.1", "targets": target("u", &"a".repeat(64))}),
            "not a version",
        ),
        (
            serde_json::json!({"version": "0.1.1", "targets": target("u", "abc")}),
            "64 hex",
        ),
        (
            serde_json::json!({"version": "0.1.1", "targets": target("", &"a".repeat(64))}),
            "url is empty",
        ),
        (
            serde_json::json!({"targets": target("u", &"a".repeat(64))}),
            "missing field `version`",
        ),
        (
            serde_json::json!({"version": "0.1.1", "core_min": "0.1", "targets": target("u", &"a".repeat(64))}),
            "core_min",
        ),
    ];
    for (published, reason) in cases {
        let refusal = Manifest::parse(published.to_string().as_bytes()).unwrap_err();
        assert!(refusal.contains(reason), "{published}: {refusal}");
    }
    assert!(Manifest::parse(b"<html>").is_err());
}

#[test]
fn versions_compare_by_number_not_by_text() {
    assert!(version("0.1.10") > version("0.1.9"));
    assert!(version("0.2.0") > version("0.1.99"));
    assert!(version("1.0.0") > version("0.9.9"));
    assert_eq!(version("0.1.0"), version("0.1.0"));
    assert_eq!(version("0.1.10").to_string(), "0.1.10");
    for odd in [
        "",
        "1",
        "0.1",
        "0.1.0.0",
        "v0.1.0",
        "0.1.x",
        "0.1.-1",
        "local-4aa675bc",
    ] {
        assert!(odd.parse::<Version>().is_err(), "{odd}");
    }
}

#[test]
fn the_releases_address_moves_only_in_a_release_build() {
    let elsewhere = Some("file:///srv/stand-in/".to_owned());
    assert_eq!(
        releases_for(true, elsewhere.clone()),
        "file:///srv/stand-in"
    );
    assert_eq!(releases_for(false, elsewhere), RELEASES);
    assert_eq!(releases_for(true, None), RELEASES);
    assert_eq!(releases_for(true, Some(String::new())), RELEASES);
    assert!(!release_build(), "the tests run as a source build");
}

#[test]
fn a_source_build_refuses_update_and_asks_a_serving_stand_in_nothing() {
    alone(|| {
        let scratch = Scratch::new("source");
        let install = scratch.install();
        let (url, sha256) = scratch.archive("0.1.0");
        stage(&install, &manifest("0.1.0", &url, &sha256), None, this_core).unwrap();
        install.apply_next().unwrap();
        let (url, sha256) = scratch.archive("0.1.1");
        let site = StandIn::serve(|address| {
            vec![
            (
                format!("/{MANIFEST}"),
                serde_json::json!({"version": "0.1.1", "targets": {"linux-x86_64": {"url": format!("{address}/{ARCHIVE}"), "sha256": sha256}}})
                    .to_string()
                    .into_bytes(),
            ),
            (
                format!("/{ARCHIVE}"),
                fs::read(url.trim_start_matches("file://")).unwrap(),
            ),
        ]
        });
        let before = (links(&install), builds(&install));
        assert_eq!(
            before,
            ([Some("0.1.0".into()), None, None], vec!["0.1.0".to_owned()])
        );
        assert_eq!(
        update_for(false, &install, || site.address.clone(), this_core),
        Err("This is a source build, so voyager update won't replace it with a release. Update it with git, or run voyager update --from a folder.".into())
    );
        assert_eq!((links(&install), builds(&install)), before);
        assert!(site.asked().is_empty(), "{:?}", site.asked());
        assert_eq!(
            update_for(true, &install, || site.address.clone(), this_core),
            Ok(Staged::Next("0.1.1".into()))
        );
        assert_eq!(
            site.asked(),
            [format!("/{MANIFEST}"), format!("/{ARCHIVE}")]
        );
        assert_eq!(
            links(&install),
            [Some("0.1.0".into()), None, Some("0.1.1".into())]
        );
    });
}

#[test]
fn a_source_build_still_stages_a_build_added_from_a_folder() {
    alone(|| {
        let scratch = Scratch::new("from");
        let install = scratch.install();
        scratch.archive("0.1.1");
        let name = install
            .add_from(&scratch.0.join("pack-0.1.1").join("voyagershell"))
            .unwrap();
        assert!(!release_build(), "the tests run as a source build");
        assert_eq!(install.stage(&name).unwrap(), Staged::Next(name.clone()));
        assert_eq!(links(&install), [None, None, Some(name)]);
    });
}

#[test]
fn a_newer_release_is_staged_once_and_an_update_run_twice_downloads_nothing_more() {
    alone(|| {
        let scratch = Scratch::new("newer");
        let install = scratch.install();
        let (url, sha256) = scratch.archive("0.1.1");
        let latest = manifest("0.1.1", &url, &sha256);
        assert_eq!(
            stage(&install, &latest, Some(version("0.1.0")), this_core).unwrap(),
            Staged::Next("0.1.1".into())
        );
        assert_eq!(builds(&install), ["0.1.1"]);
        assert_eq!(links(&install), [None, None, Some("0.1.1".into())]);
        assert_eq!(
            fs::read(install.build("0.1.1").join(COMMAND)).unwrap(),
            b"command 0.1.1"
        );
        assert!(install.build("0.1.1").join("LICENSE").is_file());
        assert!(!install.build("0.1.1").join(ARCHIVE).exists());
        fs::remove_file(url.trim_start_matches("file://")).unwrap();
        assert_eq!(
            stage(&install, &latest, Some(version("0.1.0")), this_core).unwrap(),
            Staged::AlreadyNext("0.1.1".into())
        );
        assert_eq!(builds(&install), ["0.1.1"]);
        assert_eq!(links(&install), [None, None, Some("0.1.1".into())]);
    });
}

#[test]
fn an_equal_or_older_release_stages_nothing_and_downloads_nothing() {
    let scratch = Scratch::new("older");
    let install = scratch.install();
    let nowhere = format!("file://{}/missing.tar.gz", scratch.0.display());
    let sha256 = "0".repeat(64);
    assert_eq!(
        stage(
            &install,
            &manifest("0.1.1", &nowhere, &sha256),
            Some(version("0.1.1")),
            this_core
        )
        .unwrap(),
        Staged::AlreadyCurrent("0.1.1".into())
    );
    assert_eq!(
        stage(
            &install,
            &manifest("0.1.0", &nowhere, &sha256),
            Some(version("0.1.1")),
            this_core
        )
        .unwrap(),
        Staged::Older {
            latest: "0.1.0".into(),
            current: "0.1.1".into()
        }
    );
    assert!(builds(&install).is_empty());
    assert_eq!(links(&install), [None, None, None]);
}

#[test]
fn a_checksum_mismatch_removes_the_download_and_leaves_next_alone() {
    alone(|| {
        let scratch = Scratch::new("checksum");
        let install = scratch.install();
        let (url, sha256) = scratch.archive("0.1.1");
        stage(&install, &manifest("0.1.1", &url, &sha256), None, this_core).unwrap();
        let (url, _) = scratch.archive("0.1.2");
        let refusal = stage(
            &install,
            &manifest("0.1.2", &url, &"0".repeat(64)),
            None,
            this_core,
        )
        .unwrap_err();
        assert!(refusal.contains("The download is damaged"), "{refusal}");
        assert_eq!(builds(&install), ["0.1.1"]);
        assert_eq!(links(&install), [None, None, Some("0.1.1".into())]);
    });
}

#[test]
fn a_failed_download_removes_the_partial_folder_and_leaves_next_alone() {
    alone(|| {
        let scratch = Scratch::new("download");
        let install = scratch.install();
        let (url, sha256) = scratch.archive("0.1.1");
        stage(&install, &manifest("0.1.1", &url, &sha256), None, this_core).unwrap();
        let nowhere = format!("file://{}/missing.tar.gz", scratch.0.display());
        let refusal = stage(
            &install,
            &manifest("0.1.2", &nowhere, &sha256),
            None,
            this_core,
        )
        .unwrap_err();
        assert!(refusal.contains("The download of"), "{refusal}");
        assert_eq!(builds(&install), ["0.1.1"]);
        assert_eq!(links(&install), [None, None, Some("0.1.1".into())]);
    });
}

#[test]
fn a_build_that_reports_another_version_is_refused() {
    alone(|| {
        let scratch = Scratch::new("says");
        let install = scratch.install();
        let (url, sha256) = scratch.archive("0.1.3");
        let refusal =
            stage(&install, &manifest("0.1.2", &url, &sha256), None, this_core).unwrap_err();
        assert!(refusal.contains("the manifest says 0.1.2"), "{refusal}");
        assert!(builds(&install).is_empty());
        assert_eq!(links(&install), [None, None, None]);
    });
}

#[test]
fn a_failed_rename_removes_the_partial_folder_and_leaves_next_alone() {
    alone(|| {
        let scratch = Scratch::new("rename");
        let install = scratch.install();
        let (url, sha256) = scratch.archive("0.1.2");
        fs::create_dir_all(install.root().join("builds")).unwrap();
        fs::write(install.build("0.1.2"), "a file where the build folder goes").unwrap();
        let refusal =
            stage(&install, &manifest("0.1.2", &url, &sha256), None, this_core).unwrap_err();
        assert!(refusal.starts_with("Moving "), "{refusal}");
        assert_eq!(builds(&install), ["0.1.2"]);
        assert_eq!(links(&install), [None, None, None]);
    });
}

#[test]
fn latest_reads_the_manifest_beside_the_archive() {
    let scratch = Scratch::new("latest");
    let site = scratch.0.join("site");
    fs::create_dir_all(&site).unwrap();
    fs::write(
        site.join(MANIFEST),
        serde_json::json!({"version": "0.1.1", "targets": {"linux-x86_64": {"url": "u", "sha256": "a".repeat(64)}}})
            .to_string(),
    )
    .unwrap();
    let releases = format!("file://{}", site.display());
    assert_eq!(latest(&releases).unwrap().version, version("0.1.1"));
    let refusal = latest(&format!("file://{}", scratch.0.display())).unwrap_err();
    assert!(refusal.starts_with("Cannot read file://"), "{refusal}");
}

fn located(scratch: &Scratch, folder: &str) -> PathBuf {
    let install = scratch.install();
    fs::create_dir_all(install.build(folder)).unwrap();
    install.stage(folder).unwrap();
    install.apply_next().unwrap();
    install.build(folder).join(SHELL)
}

#[test]
fn only_a_release_build_running_from_its_own_release_folder_checks() {
    let scratch = Scratch::new("checker");
    let running = version("0.1.0");
    let release = located(&scratch, "0.1.0");
    assert_eq!(
        checker_for(true, &release, running),
        Some(scratch.install())
    );
    assert_eq!(
        checker_for(false, &release, running),
        None,
        "a source build"
    );
    let local = located(&scratch, "local-4aa675bc");
    assert_eq!(checker_for(true, &local, running), None, "a local- build");
    let other = located(&scratch, "0.0.9");
    assert_eq!(
        checker_for(true, &other, running),
        None,
        "a folder that names another version"
    );
    let cargo = scratch.0.join("target").join("release").join(SHELL);
    assert_eq!(checker_for(true, &cargo, running), None, "a cargo build");
}

#[test]
fn the_app_offers_only_a_newer_release_and_never_itself() {
    alone(|| {
        let scratch = Scratch::new("offer");
        let install = scratch.install();
        let site = scratch.0.join("site");
        fs::create_dir_all(&site).unwrap();
        let publish = |version: &str, url: &str, sha256: &str| {
            fs::write(
            site.join(MANIFEST),
            serde_json::json!({"version": version, "notes": "Faster scrolling.", "targets": {"linux-x86_64": {"url": url, "sha256": sha256}}})
                .to_string(),
        )
        .unwrap();
        };
        let releases = format!("file://{}", site.display());
        let nowhere = format!("file://{}/missing.tar.gz", scratch.0.display());
        for version in ["0.1.0", "0.0.9"] {
            publish(version, &nowhere, &"0".repeat(64));
            assert_eq!(
                offer(&install, &releases, self::version("0.1.0"), this_core).unwrap(),
                None,
                "{version}"
            );
        }
        assert!(builds(&install).is_empty());
        let (url, sha256) = scratch.archive("0.1.1");
        publish("0.1.1", &url, &sha256);
        let offered = Offer {
            version: "0.1.1".into(),
            notes: "Faster scrolling.".into(),
        };
        for _ in 0..2 {
            assert_eq!(
                offer(&install, &releases, version("0.1.0"), this_core).unwrap(),
                Some(offered.clone())
            );
        }
        assert_eq!(links(&install), [None, None, Some("0.1.1".into())]);
    });
}

fn publish(scratch: &Scratch, version: &str, core_min: Option<&str>) -> String {
    let site = scratch.0.join("site");
    fs::create_dir_all(&site).unwrap();
    let (url, sha256) = scratch.archive(version);
    fs::write(
        site.join(MANIFEST),
        serde_json::json!({"version": version, "core_min": core_min, "targets": {"linux-x86_64": {"url": url, "sha256": sha256}}})
            .to_string(),
    )
    .unwrap();
    format!("file://{}", site.display())
}

fn offered(found: Result<Option<Offer>, String>) -> Option<String> {
    found.unwrap().map(|offer| offer.version)
}

fn updated_to_0_1_1(scratch: &Scratch) -> (Install, String) {
    let install = scratch.install();
    let releases = publish(scratch, "0.1.0", None);
    assert_eq!(
        update_for(true, &install, || releases.clone(), this_core),
        Ok(Staged::Next("0.1.0".into()))
    );
    install.apply_next().unwrap();
    let releases = publish(scratch, "0.1.1", None);
    assert_eq!(
        offered(offer(&install, &releases, version("0.1.0"), this_core)),
        Some("0.1.1".into())
    );
    install.apply_next().unwrap();
    (install, releases)
}

fn rolled_back(scratch: &Scratch) -> (Install, String) {
    let (install, releases) = updated_to_0_1_1(scratch);
    assert_eq!(install.rollback().unwrap(), Staged::Next("0.1.0".into()));
    assert_eq!(
        offered(offer(&install, &releases, version("0.1.1"), this_core)),
        None
    );
    assert_eq!(
        links(&install),
        [
            Some("0.1.1".into()),
            Some("0.1.0".into()),
            Some("0.1.0".into())
        ]
    );
    install.apply_next().unwrap();
    (install, releases)
}

#[test]
fn after_a_rollback_the_check_stages_nothing_until_a_release_newer_than_the_one_rolled_back_from() {
    alone(|| {
        let scratch = Scratch::new("rollback");
        let (install, releases) = rolled_back(&scratch);
        for _ in 0..2 {
            assert_eq!(
                offered(offer(&install, &releases, version("0.1.0"), this_core)),
                None
            );
        }
        assert_eq!(
            links(&install),
            [Some("0.1.0".into()), Some("0.1.1".into()), None]
        );
        assert_eq!(install.choice().unwrap(), Choice::Skipped(version("0.1.1")));
        let releases = publish(&scratch, "0.1.2", None);
        assert_eq!(
            offered(offer(&install, &releases, version("0.1.0"), this_core)),
            Some("0.1.2".into())
        );
        assert_eq!(
            links(&install),
            [
                Some("0.1.0".into()),
                Some("0.1.1".into()),
                Some("0.1.2".into())
            ]
        );
    });
}

#[test]
fn voyager_update_after_a_rollback_stages_the_build_rolled_back_from_again() {
    alone(|| {
        let scratch = Scratch::new("rollback-update");
        let (install, releases) = rolled_back(&scratch);
        assert_eq!(
            update_for(true, &install, || releases.clone(), this_core),
            Ok(Staged::Next("0.1.1".into()))
        );
        assert_eq!(install.choice().unwrap(), Choice::Newest);
        assert_eq!(
            offered(offer(&install, &releases, version("0.1.0"), this_core)),
            Some("0.1.1".into())
        );
    });
}

#[test]
fn after_a_failed_start_falls_back_the_check_stages_nothing_up_to_the_failed_build() {
    alone(|| {
        let scratch = Scratch::new("fall-back");
        let install = scratch.install();
        let releases = publish(&scratch, "0.1.0", None);
        update_for(true, &install, || releases.clone(), this_core).unwrap();
        install.apply_next().unwrap();
        let releases = publish(&scratch, "0.1.1", None);
        update_for(true, &install, || releases.clone(), this_core).unwrap();
        let switch = install.apply_next().unwrap().unwrap();
        assert_eq!(install.fall_back(&switch).unwrap(), "0.1.0");
        assert_eq!(
            offered(offer(&install, &releases, version("0.1.0"), this_core)),
            None
        );
        assert_eq!(links(&install), [Some("0.1.0".into()), None, None]);
    });
}

#[test]
fn a_release_that_needs_a_newer_core_is_refused_by_update_and_the_check_and_downloads_nothing() {
    alone(|| {
        let scratch = Scratch::new("core-min");
        let install = scratch.install();
        let releases = publish(&scratch, "0.1.0", None);
        update_for(true, &install, || releases.clone(), this_core).unwrap();
        install.apply_next().unwrap();
        let releases = publish(&scratch, "0.1.1", Some("0.1.19"));
        let older = || Ok(version("0.1.18"));
        let needs = "VoyagerShell 0.1.1 needs Herdr Core 0.1.19 or newer, and this Core is 0.1.18; nothing is staged.";
        let refusal = update_for(true, &install, || releases.clone(), older).unwrap_err();
        assert!(refusal.starts_with(needs), "{refusal}");
        let refusal = offer(&install, &releases, version("0.1.0"), older).unwrap_err();
        assert!(refusal.starts_with(needs), "{refusal}");
        let refusal = offer(&install, &releases, version("0.1.0"), || {
            Err("Cannot read the Herdr Core version: hc is missing".into())
        })
        .unwrap_err();
        assert!(
            refusal.starts_with("Cannot read the Herdr Core version"),
            "{refusal}"
        );
        assert_eq!(builds(&install), ["0.1.0"]);
        assert_eq!(links(&install), [Some("0.1.0".into()), None, None]);
        assert_eq!(
            offered(offer(&install, &releases, version("0.1.0"), || Ok(
                version("0.1.19")
            ))),
            Some("0.1.1".into())
        );
    });
}

#[test]
fn the_core_version_is_the_number_on_its_version_line() {
    assert_eq!(core_version("hc 0.1.23\n"), Ok(version("0.1.23")));
    assert_eq!(
        core_version("herdr-core 0.1.19-rc.1 (4aa675bc)\nmore\n"),
        Ok(version("0.1.19"))
    );
    for odd in ["", "hc", "hc unknown", "0.1.23"] {
        assert!(core_version(odd).is_err(), "{odd:?}");
    }
}

#[test]
fn the_relaunch_runs_start_once_and_only_after_the_old_process_has_exited() {
    alone(|| {
        let scratch = Scratch::new("relaunch");
        let marker = scratch.0.join("started");
        let command = scratch.0.join(COMMAND);
        executable(
            &command,
            format!("#!/bin/sh\necho \"$@\" >> '{}'\n", marker.display()),
        );
        let mut old = Command::new("sleep").arg("1").spawn().unwrap();
        let mut waiter = relaunch_after(old.id(), &command).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(
            !marker.exists(),
            "start ran while the old process was alive"
        );
        old.wait().unwrap();
        assert!(waiter.wait().unwrap().success());
        assert_eq!(fs::read_to_string(&marker).unwrap(), "start\n");
    });
}

serves!(
    Principle::ProgramsOutliveViews,
    a_build_that_reports_another_version_is_refused,
    a_checksum_mismatch_removes_the_download_and_leaves_next_alone,
    a_failed_download_removes_the_partial_folder_and_leaves_next_alone,
    a_release_that_needs_a_newer_core_is_refused_by_update_and_the_check_and_downloads_nothing,
    a_source_build_refuses_update_and_asks_a_serving_stand_in_nothing,
    after_a_failed_start_falls_back_the_check_stages_nothing_up_to_the_failed_build,
    after_a_rollback_the_check_stages_nothing_until_a_release_newer_than_the_one_rolled_back_from,
    only_a_release_build_running_from_its_own_release_folder_checks,
    the_app_offers_only_a_newer_release_and_never_itself,
    the_relaunch_runs_start_once_and_only_after_the_old_process_has_exited,
    voyager_update_after_a_rollback_stages_the_build_rolled_back_from_again
);

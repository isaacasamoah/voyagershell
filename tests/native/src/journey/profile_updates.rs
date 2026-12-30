use super::vessel_packages::open_picker;
use super::{Cases, Verdict, cases};
use crate::inspection::Target;
use crate::native::{Native, Terminal};
use crate::x11::Key;
use anyhow::{Result, ensure};
use serde_json::json;
use std::{collections::BTreeMap, fs, os::unix::fs::symlink, path::Path, time::SystemTime};

cases! {
    Untouched serves Principle::WorkIsNeverLost => "a-new-build-replaces-untouched-profile-files-and-draws-them",
    Edited serves Principle::WorkIsNeverLost => "a-new-build-leaves-every-edited-profile-file-byte-for-byte",
    Announced serves Principle::WorkIsNeverLost => "edited-files-are-announced-with-a-diff",
    Dropped serves Principle::WorkIsNeverLost => "a-dropped-file-is-deleted-only-when-untouched",
    EditedPackage serves Principle::WorkIsNeverLost => "an-edited-shipped-package-takes-no-file-of-the-new-build",
    SecondStart => "a-second-start-changes-no-profile-file",
    LiveScriptEdit serves Principle::WorkIsNeverLost => "editing-a-canvas-script-redraws-the-window-without-a-relaunch",
    TheirOwn serves Principle::WorkIsNeverLost => "a-vessel-the-person-made-under-a-shipped-name-stays-theirs",
    PointsNowhere serves Principle::WorkIsNeverLost => "a-link-that-points-nowhere-in-a-shipped-vessels-place-stays-and-the-app-starts",
    KeptEditDraws serves Principle::WorkIsNeverLost => "a-broken-kept-canvas-file-is-named-while-the-workspace-still-draws",
    FailedStandardStaysNamed serves Principle::WorkIsNeverLost => "when-the-shipped-canvas-also-fails-the-status-line-keeps-saying-so",
}

pub const CONTROL: Case = Case::Edited;

const OLD_GUIDE: &str = "canvas/AGENTS.md";
const OLD_NAVIGATION: &str = "canvas/navigation-view.js";
const EDITED_RECORDED: &str = "canvas/icons-LICENSE.txt";
const EDITED_UNRECORDED: &str = "canvas/icons-NOTICE.txt";
const RETIRED: &str = "canvas/retired.js";
const RETIRED_EDITED: &str = "canvas/retired-edited.js";
const KEPT_CANVAS: &str = "canvas/status.js";
const KEPT_CANVAS_BYTES: &[u8] = b"import \"retired_theme\";\n";
const BROKEN_AGAIN_BYTES: &[u8] = b"import \"retired_theme_again\";\n";
const SHIPPED_FAILED: &str = "The shipped canvas also failed: ";
const KEPT_LINE: &str = "Your edited file is kept: canvas/status.js";
const DIFF: &str = "updates/canvas__icons-LICENSE.txt.diff";
const EDITED_SCRIPT: &str = "vessels/git-graph/main.js";
const HELD_MANIFEST: &str = "vessels/git-graph/vessel.json";
const ADDED_SCRIPT: &str = "vessels/git-graph/commits.js";
const ADDED_DIFF: &str = "updates/vessels__git-graph__commits.js.diff";
const SHIPPED_TYPE: &str = "git-graph";
const SHIPPED_PACKAGE: &str = "vessels/git-graph";
const THEIR_MANIFEST: &str =
    include_str!("../../fixtures/vessel-packages/vessels/flag/manifest.json");
const THEIR_VIEW: &str = include_str!("../../fixtures/vessel-packages/vessels/flag/view.vx");
const THEIR_NAME: &str = "My graph";
const NOWHERE: &str = "/nowhere/git-graph";

const STATUS_LINE: &str = "return voyager_unbound() ?? \"\";";
const EDITED_STATUS_LINE: &str = "return \"Edited while running\";";
const EDITED_STATUS: &str = "Edited while running";

type Tree = BTreeMap<String, (Vec<u8>, SystemTime)>;

fn tree(native: &Native) -> Result<Tree> {
    let mut found = Tree::new();
    for root in ["canvas", "themes", "vessels", "updates", "installed.json"] {
        walk(&native.profile_path(""), Path::new(root), &mut found)?;
    }
    Ok(found)
}

fn walk(base: &Path, relative: &Path, found: &mut Tree) -> Result<()> {
    let path = base.join(relative);
    let Ok(meta) = fs::metadata(&path) else {
        return Ok(());
    };
    if meta.is_dir() {
        for entry in fs::read_dir(&path)? {
            walk(base, &relative.join(entry?.file_name()), found)?;
        }
    } else {
        found.insert(
            relative.to_string_lossy().into_owned(),
            (fs::read(&path)?, meta.modified()?),
        );
    }
    Ok(())
}

fn announced(native: &Native) -> Result<(bool, bool, bool)> {
    native.settle(
        "the notice for the edited profile files",
        |seen| {
            Some((
                seen.shows(&Target::profile_update(EDITED_RECORDED)),
                seen.shows(&Target::profile_update(EDITED_UNRECORDED)),
                seen.shows(&Target::profile_update(OLD_GUIDE)),
            ))
        },
        |(recorded, unrecorded, _)| *recorded && *unrecorded,
    )
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    cases.check(native, Case::Untouched, |native| {
        let guide = !native.seeded_intact(OLD_GUIDE)?;
        let navigation = !native.seeded_intact(OLD_NAVIGATION)?;
        native.context_click(&Target::HOME)?;
        let menu = native.observe("the Home menu with Stop session", |seen| {
            seen.shows(&Target::STOP_SESSION).then_some(())
        });
        Ok(Verdict::new()
            .expect(
                "an untouched file that matches its record is replaced",
                guide,
            )
            .expect(
                "an untouched file that matches a version shipped before records is replaced",
                navigation,
            )
            .expect("the Home menu offers Stop session", menu.is_ok()))
    })?;
    cases.check(native, Case::Edited, |native| {
        let recorded = native.seeded_intact(EDITED_RECORDED)?;
        let unrecorded = native.seeded_intact(EDITED_UNRECORDED)?;
        let retired = native.seeded_intact(RETIRED_EDITED)?;
        let aside = ["-edited", "-edited-2"].iter().any(|suffix| {
            native
                .profile_path(&format!("{EDITED_RECORDED}{suffix}"))
                .exists()
        });
        Ok(Verdict::new()
            .expect(
                "an edited file with a record is byte for byte as it was",
                recorded,
            )
            .expect(
                "an edited file with no record is byte for byte as it was",
                unrecorded,
            )
            .expect("an edited file the app no longer ships is kept", retired)
            .expect("no edited file is moved aside", !aside))
    })?;
    cases.check(native, Case::Announced, |native| {
        let (recorded, unrecorded, guide) = announced(native)?;
        let diff = fs::read_to_string(native.profile_path(DIFF)).unwrap_or_default();
        Verdict::new()
            .expect("the app announces the edited file with a record", recorded)
            .expect(
                "the app announces the edited file with no record",
                unrecorded,
            )
            .expect("the app does not announce the untouched file", !guide)
            .expect(
                "the diff file names the person's line and the new version",
                diff.contains("-My own licence note.\n") && diff.contains("(new version)"),
            )
            .observed("diff", diff)
    })?;
    cases.check(native, Case::Dropped, |native| {
        Ok(Verdict::new()
            .expect(
                "an untouched file the app no longer ships is deleted",
                !native.profile_path(RETIRED).exists(),
            )
            .expect(
                "an edited file the app no longer ships stays",
                native.profile_path(RETIRED_EDITED).exists(),
            ))
    })?;
    cases.check(native, Case::EditedPackage, |native| {
        let script = native.seeded_intact(EDITED_SCRIPT)?;
        let manifest = native.seeded_intact(HELD_MANIFEST)?;
        let added = native.profile_path(ADDED_SCRIPT).exists();
        let offered = fs::read_to_string(native.profile_path(ADDED_DIFF)).unwrap_or_default();
        Verdict::new()
            .expect(
                "the edited script of the shipped package is byte for byte as it was",
                script,
            )
            .expect(
                "an untouched file of the edited package is not replaced",
                manifest,
            )
            .expect("the edited package gets no new file", !added)
            .expect(
                "the new file is offered as a diff",
                offered.contains("(new version)") && offered.contains("+export const LOG"),
            )
            .observed("diff", offered)
    })?;
    cases.check(native, Case::SecondStart, |native| {
        let first = tree(native)?;
        native.close()?;
        native.launch()?;
        announced(native)?;
        let second = tree(native)?;
        let changed = first
            .iter()
            .filter(|(path, held)| second.get(*path) != Some(held))
            .map(|(path, _)| path.clone())
            .chain(
                second
                    .keys()
                    .filter(|path| !first.contains_key(*path))
                    .cloned(),
            )
            .collect::<Vec<_>>();
        Verdict::new()
            .expect(
                "no first-party profile file changes in content or time on a second start",
                changed.is_empty() && !first.is_empty(),
            )
            .observed("changed", json!(changed))?
            .observed("files", first.len())
    })?;
    cases.check(native, Case::LiveScriptEdit, |native| {
        let viewer = native.candidate()?.clone();
        let script = fs::read_to_string(native.profile_path(KEPT_CANVAS))?;
        ensure!(
            script.contains(STATUS_LINE),
            "{KEPT_CANVAS} no longer holds the line this case edits: {STATUS_LINE}"
        );
        native.edit_profile_file(
            KEPT_CANVAS,
            script.replace(STATUS_LINE, EDITED_STATUS_LINE).as_bytes(),
        )?;
        let drawn = native.screen_status("the status line the edited script draws", |label| {
            label == EDITED_STATUS
        });
        let same = native.candidate()? == &viewer;
        native.keep_window("live-script-edit")?;
        native.edit_profile_file(KEPT_CANVAS, script.as_bytes())?;
        Verdict::new()
            .expect(
                "the window draws the status line of the edited script while the app runs",
                drawn.is_ok(),
            )
            .expect("the same viewer process drew it, with no relaunch", same)
            .observed("status", drawn.ok())
    })?;
    let package = native.profile_path(SHIPPED_PACKAGE);
    let edited = native.profile_path("edited-git-graph");
    cases.check(native, Case::TheirOwn, |native| {
        native.close()?;
        fs::rename(&package, &edited)?;
        fs::create_dir(&package)?;
        let manifest = THEIR_MANIFEST
            .replace("\"flag\"", &format!("\"{SHIPPED_TYPE}\""))
            .replace("\"Flag\"", &format!("\"{THEIR_NAME}\""));
        fs::write(package.join("manifest.json"), &manifest)?;
        fs::write(package.join("view.vx"), THEIR_VIEW)?;
        let mut theirs = Tree::new();
        walk(&package, Path::new(""), &mut theirs)?;
        native.launch()?;
        let terminal = Terminal::first(native)?;
        open_picker(native, &terminal)?;
        let named = native.observe("the person's own type in the picker", |seen| {
            seen.label(&Target::create_manifest(SHIPPED_TYPE))
                .map(str::to_owned)
        });
        native.keep_window("their-own-vessel")?;
        native.press(Key::Escape)?;
        let mut held = Tree::new();
        walk(&package, Path::new(""), &mut held)?;
        Verdict::new()
            .expect(
                "the picker still offers the Vessel the person made",
                named.as_deref().is_ok_and(|named| named == THEIR_NAME),
            )
            .expect(
                "the person's folder holds what they put there and nothing else",
                held == theirs,
            )
            .observed("named", named.ok())?
            .observed("files", held.into_keys().collect::<Vec<_>>())
    })?;
    cases.check(native, Case::PointsNowhere, |native| {
        native.close()?;
        fs::remove_dir_all(&package)?;
        symlink(NOWHERE, &package)?;
        fs::remove_file(native.profile_path(OLD_NAVIGATION))?;
        native.launch_unprepared()?;
        let drawn = native.observe("the workspace drawn beside the link", |seen| {
            seen.shows(&Target::HOME).then_some(())
        });
        if drawn.is_ok() {
            native.present()?;
        }
        let link = fs::read_link(&package).ok();
        let restored = native.profile_path(OLD_NAVIGATION).exists();
        fs::remove_file(&package)?;
        fs::rename(&edited, &package)?;
        Ok(Verdict::new()
            .expect("the app starts and draws the workspace", drawn.is_ok())
            .expect(
                "the link is still the person's",
                link.as_deref() == Some(Path::new(NOWHERE)),
            )
            .expect("every other shipped file is installed", restored))
    })?;
    cases.check(native, Case::KeptEditDraws, |native| {
        native.close()?;
        native.edit_profile_file(KEPT_CANVAS, KEPT_CANVAS_BYTES)?;
        native.launch_unprepared()?;
        let drawn = native.observe(
            "the workspace drawn with a kept file that cannot load",
            |seen| seen.shows(&Target::HOME).then_some(()),
        );
        if drawn.is_ok() {
            native.present()?;
        }
        let status = native
            .observe("the host status line", |seen| {
                seen.label(&Target::HOST_STATUS).map(str::to_owned)
            })
            .unwrap_or_default();
        let notice = native.settle(
            "the update notice for the other edited files",
            |seen| {
                Some((
                    seen.shows(&Target::profile_update(EDITED_RECORDED)),
                    seen.shows(&Target::profile_update(KEPT_CANVAS)),
                ))
            },
            |(recorded, _)| *recorded,
        );
        let no_newer_version = matches!(notice, Ok((true, false)));
        let listed = status
            .lines()
            .any(|line| line == format!("Your edited file is kept: {KEPT_CANVAS}"));
        let names_text = status.lines().any(|line| {
            line.strip_prefix("Your edited file is kept: ")
                .is_some_and(|path| path.ends_with(".txt"))
        });
        let engine_names_file = status
            .lines()
            .filter(|line| !line.starts_with("Your edited file is kept: "))
            .any(|line| line.contains("status.js"));
        let kept = fs::read(native.profile_path(KEPT_CANVAS)).ok();
        Verdict::new()
            .expect(
                "the workspace is drawn although a kept first-party file cannot load",
                drawn.is_ok(),
            )
            .expect(
                "the kept canvas file has no newer shipped version, so the update notice does not list it",
                no_newer_version,
            )
            .expect(
                "the status line has the line Your edited file is kept: canvas/status.js",
                listed,
            )
            .expect(
                "the status line names no text file, which the canvas never loads",
                !names_text,
            )
            .observed("engineNamesFile", engine_names_file)?
            .expect(
                "the kept file stays on disk byte for byte as the person left it",
                kept.as_deref() == Some(KEPT_CANVAS_BYTES),
            )
            .observed("status", status)
    })?;
    cases.check(native, Case::FailedStandardStaysNamed, |native| {
        native.close()?;
        native.set_runtime_folder_writable(false)?;
        let shown = (|| -> Result<(String, String)> {
            native.edit_profile_file(KEPT_CANVAS, KEPT_CANVAS_BYTES)?;
            native.launch_unprepared()?;
            let first = native
                .observe_unprepared("the host status line after both canvases failed", |seen| {
                    seen.label(&Target::HOST_STATUS)
                        .filter(|text| text.contains(SHIPPED_FAILED))
                        .map(str::to_owned)
                })
                .unwrap_or_default();
            native.edit_profile_file(KEPT_CANVAS, BROKEN_AGAIN_BYTES)?;
            let retried = native
                .observe_unprepared("the host status line after the retry of the second edit", |seen| {
                    seen.label(&Target::HOST_STATUS)
                        .filter(|text| text.contains("retired_theme_again"))
                        .map(str::to_owned)
                })
                .unwrap_or_default();
            Ok((first, retried))
        })();
        native.set_runtime_folder_writable(true)?;
        let (first, retried) = shown?;
        let kept = fs::read(native.profile_path(KEPT_CANVAS)).ok();
        Verdict::new()
            .expect(
                "the status line says the shipped canvas also failed and gives the cause, a refused write",
                first.contains(&format!("{SHIPPED_FAILED}Creating the shipped canvas copy: Permission denied")),
            )
            .expect(
                "the status line names the edited file the person kept",
                first.lines().any(|line| line == KEPT_LINE),
            )
            .expect(
                "the retry of the second edit ran, because the status line names its module",
                retried.contains("retired_theme_again"),
            )
            .expect(
                "after that failed retry the line that the shipped canvas also failed is still there",
                retried.contains(&format!("{SHIPPED_FAILED}Creating the shipped canvas copy: Permission denied")),
            )
            .expect(
                "after that failed retry the status line still names the kept file",
                retried.lines().any(|line| line == KEPT_LINE),
            )
            .expect(
                "the kept file stays on disk byte for byte as the person left it",
                kept.as_deref() == Some(BROKEN_AGAIN_BYTES),
            )
            .observed("firstStatus", first)?
            .observed("retriedStatus", retried)
    })
}

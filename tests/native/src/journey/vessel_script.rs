use super::terminal_input::type_into_cat;
use super::vessel_packages::{made, open_picker, package as send_package};
use super::voyager_do::Voyager;
use super::{Cases, Verdict, cases};
use crate::inspection::Target;
use crate::native::{Native, Terminal};
use crate::x11::Key;
use anyhow::{Context as _, Result, ensure};
use std::fs;
use voyager_contract::{Action, RenameTarget, VesselId};

cases! {
    Opens => "a-script-package-is-offered-by-name-opens-draws-and-counts" setup,
    LiveEdit => "a-saved-edit-appears-by-itself",
    BrokenEdit serves Principle::WorkIsNeverLost => "a-broken-edit-keeps-the-last-good-version-usable-and-says-what-is-wrong",
    StuckScript serves Principle::ResponsiveAtAnyLoad => "an-endless-loop-is-stopped-with-a-reason-and-typing-beside-it-is-quick-again",
    Busy serves Principle::ResponsiveAtAnyLoad => "typing-stays-quick-beside-a-script-whose-jobs-fall-due-together",
    Popover serves Principle::AuthorityIsThePersons => "a-popover-a-script-opens-leaves-the-keyboard-in-the-terminal",
    Search serves Principle::AuthorityIsThePersons => "a-search-field-a-script-focuses-as-it-starts-leaves-the-keyboard-in-the-terminal",
    Press serves Principle::AuthorityIsThePersons => "a-press-in-a-script-vessel-gives-the-keyboard-to-the-field-its-script-names",
    Unchanged serves Principle::ResponsiveAtAnyLoad => "a-terminal-that-prints-does-not-make-a-script-vessel-lay-its-rows-out-again",
    BadPackage => "a-wrong-field-in-vessel-json-is-named-on-screen",
    PackageRemoved serves Principle::WorkIsNeverLost => "removing-its-package-ends-the-script-and-restoring-it-starts-the-script-again",
    Closing serves Principle::ResponsiveAtAnyLoad => "closing-a-vessel-ends-its-script-and-reopening-starts-it-again",
}

pub const CONTROL: Case = Case::LiveEdit;

const TYPE: &str = "counter";
const ADD: &str = "counter-add";
const SCRIPT: &str = "vessels/counter/main.js";
const PACKAGE: &str = "vessels/counter/vessel.json";
const WORD: &str = "const WORD = \"Count\";";
const SHOWN: &str = "const shown = ";
const STARTED: &str = "this.count = 0;";
const LOOP: &str = "this.count = 0;\n    const rows = Array.from({ length: 500 }, (_, id) => ({ id }));\n    cx.timer.every(500, () => { for (;;) rows.find((row) => row.id < 0); });";
const JOBS: &str = "this.count = 0;\n    const work = () => { const end = Date.now() + 1; while (Date.now() < end); };\n    cx.timer.every(500, () => {\n      for (let job = 0; job < 100; job += 1) cx.spawn(async (cx) => { await cx.sleep(5); work(); });\n    });";
const IMPORT: &str = "import { Button } from";
const IMPORT_POPOVER: &str = "import { Button, Popover } from";
const OPENS: &str = "this.count = 0;\n    this.open = false;\n    cx.timer.after(500, () => { this.open = true; cx.notify(); });";
const POPOVER_AND_BUTTON: &str = ".child(\n        Popover.new(\"menu\")\n          .open(this.open)\n          .trigger(div().child(\"Menu\"))\n          .content(\n            div().w(80).h(24).child(\"Choice\").child(Marker.new(\"vessel-part\", \"counter-choice\")),\n          ),\n      )\n      .child(\n        Button.new(\"add\")";
const CHOICE: &str = "counter-choice";
const IMPORT_MARKER: &str = "import { Marker } from";
const IMPORT_COMPOSER: &str = "import { Composer, ComposerState, Marker } from";
const SEARCHES: &str = "this.count = 0;\n    this.text = ComposerState.new(\"Search\");\n    this.text.focus();\n    cx.timer.every(200, (cx) => cx.notify());";
const COMPOSER_AND_BUTTON: &str =
    ".child(Composer.new(this.text))\n      .child(\n        Button.new(\"add\")";
const FIELD: &str = "this.count = 0;\n    this.field = cx.focus_handle();";
const FIELD_AND_BUTTON: &str = ".child(\n        div()\n          .id(\"find\")\n          .h(24)\n          .child(\"Find\")\n          .child(Marker.new(\"vessel-part\", \"counter-find\"))\n          .on_mouse_down(\"left\", () => this.field.focus()),\n      )\n      .child(\n        div()\n          .id(\"field\")\n          .h(24)\n          .track_focus(this.field)\n          .on_key_down((_event, cx) => {\n            this.count += 1;\n            cx.notify();\n          }),\n      )\n      .child(\n        Button.new(\"add\")";
const FIND: &str = "counter-find";
const COUNTED: &str =
    "import { v_virtual_list } from \"gpui-base\";\nlet laid = 0;\nconst WORD = \"Laid\";";
const SHOWN_COUNT: &str = "${this.count}`";
const SHOWN_LAID: &str = "${this.count} ${laid}`";
const BUTTON: &str = ".child(\n        Button.new(\"add\")";
const ROWS_AND_BUTTON: &str = ".child(\n        div().h(200).child(\n          v_virtual_list(\"rows\", 40, 20, (index) => `${index}`, (range) => {\n            laid += 1;\n            return Array.from({ length: range.end - range.start }, (_, index) =>\n              div().h(20).child(`row ${index}`),\n            );\n          }),\n        ),\n      )\n      .child(\n        Button.new(\"add\")";
const PRINTS: u32 = 40;
const STOPPED: &str = "This Vessel was stopped because its script ran too long.";

fn edited(script: &str, edits: &[(&str, &str)]) -> Result<String> {
    edits
        .iter()
        .try_fold(script.to_owned(), |script, (from, to)| {
            ensure!(script.contains(from), "The fixture script has no {from}");
            Ok(script.replacen(from, to, 1))
        })
}

fn save(native: &Native, relative: &str, text: &str) -> Result<()> {
    fs::write(native.profile_path(relative), text)
        .with_context(|| format!("The package file {relative} cannot be saved"))
}

fn drawn(native: &Native) -> Result<String> {
    native.observe("what the script Vessel draws", |seen| {
        seen.label(&Target::vessel_part(TYPE)).map(str::to_owned)
    })
}

fn draws(native: &Native, vessel: &VesselId, text: &str) -> bool {
    native
        .observe("the new drawing with no problem said", |seen| {
            (seen.label(&Target::vessel_part(TYPE)) == Some(text)
                && !seen.shows(&Target::vessel_problem(vessel)))
            .then_some(())
        })
        .is_ok()
}

fn counts(native: &Native, before: &str) -> Result<bool> {
    native.click(&Target::vessel_part(ADD))?;
    Ok(native
        .observe("the count after its button", |seen| {
            seen.label(&Target::vessel_part(TYPE))
                .filter(|now| *now != before)
                .map(str::to_owned)
        })
        .is_ok_and(|now| now.split(' ').next() == before.split(' ').next()))
}

fn laid(native: &Native, count: u32) -> Result<u32> {
    native.click(&Target::vessel_part(ADD))?;
    native.observe("how often the script Vessel laid its rows out", |seen| {
        seen.label(&Target::vessel_part(TYPE))?
            .strip_prefix(&format!("Laid {count} "))?
            .parse()
            .ok()
    })
}

fn stopped(native: &Native, vessel: &VesselId) -> bool {
    native
        .observe("the stuck Vessel stopped with its reason", |seen| {
            let said = seen.label(&Target::vessel_problem(vessel))?;
            (said.starts_with(STOPPED) && seen.shows(&Target::vessel_reload(vessel))).then_some(())
        })
        .is_ok()
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let terminal = Terminal::first(native)?;
    let (_, before) = native
        .document()?
        .context("The layout document is missing")?;
    let script = fs::read_to_string(native.profile_path(SCRIPT))?;
    let package = fs::read_to_string(native.profile_path(PACKAGE))?;
    let vessel = cases.make(native, Case::Opens, |native| {
        open_picker(native, &terminal)?;
        let named = native.observe("the script type in the picker", |seen| {
            seen.label(&Target::create_manifest(TYPE))
                .map(str::to_owned)
        })?;
        native.click(&Target::create_manifest(TYPE))?;
        let vessel = made(native, &before, TYPE, |_| Target::vessel_part(TYPE))?;
        let first = drawn(native)?;
        let counted = counts(native, &first)?;
        Ok((
            Verdict::new()
                .expect(
                    "the picker offers the script type by the name in vessel.json",
                    named == "Counter",
                )
                .expect("the Vessel draws what its script draws", first == "Count 0")
                .expect("its button counts", counted && drawn(native)? == "Count 1")
                .observed("name in the picker", named)?,
            Some(vessel),
        ))
    })?;
    let Some(vessel) = vessel else { return Ok(()) };
    cases.check(native, Case::LiveEdit, |native| {
        save(
            native,
            SCRIPT,
            &edited(&script, &[(WORD, "const WORD = \"Total\";")])?,
        )?;
        Ok(Verdict::new().expect(
            "a saved edit appeared with nothing done in the app",
            draws(native, &vessel, "Total 0"),
        ))
    })?;
    cases.check(native, Case::BrokenEdit, |native| {
        let running = drawn(native)?;
        save(
            native,
            SCRIPT,
            &edited(
                &script,
                &[
                    (WORD, "const WORD = \"Broken\";"),
                    (
                        SHOWN,
                        "throw Error(\"broken on purpose\");\n    const shown = ",
                    ),
                ],
            )?,
        )?;
        let (said, kept) = native.observe("the problem said inside the Vessel", |seen| {
            let said = seen.label(&Target::vessel_problem(&vessel))?;
            let kept = seen.label(&Target::vessel_part(TYPE)).map(str::to_owned);
            Some((said.to_owned(), kept))
        })?;
        native.keep("problem-bar", &native.window_look()?)?;
        let usable = kept.as_deref() == Some(running.as_str()) && counts(native, &running)?;
        save(
            native,
            SCRIPT,
            &edited(&script, &[(WORD, "const WORD = \"Fixed\";")])?,
        )?;
        Verdict::new()
            .expect(
                "the last good version stayed drawn and its button still counted",
                usable,
            )
            .expect(
                "the Vessel says what is wrong and in which file",
                said.contains("broken on purpose") && said.contains("main.js"),
            )
            .expect(
                "fixing the file cleared the problem and drew the new version",
                draws(native, &vessel, "Fixed 0"),
            )
            .observed("problem", said)
    })?;
    cases.check(native, Case::StuckScript, |native| {
        terminal.focus(native)?;
        let stuck = edited(&script, &[(STARTED, LOOP)])?;
        let held = type_into_cat(native, &terminal, || save(native, SCRIPT, &stuck))?;
        let ended = stopped(native, &vessel);
        let after = type_into_cat(native, &terminal, || Ok(()))?;
        native.keep("stopped", &native.window_look()?)?;
        let restarted = ended && {
            native.click(&Target::vessel_reload(&vessel))?;
            native
                .observe("the script running again", |seen| {
                    seen.shows(&Target::vessel_part(TYPE)).then_some(())
                })
                .is_ok()
                && stopped(native, &vessel)
        };
        save(
            native,
            SCRIPT,
            &edited(&script, &[(WORD, "const WORD = \"Back\";")])?,
        )?;
        after.judged(
            Verdict::new()
                .expect(
                    "every key typed while the loop was being stopped arrived",
                    held.arrived(),
                )
                .expect(
                    "the endless loop was stopped with its reason and a Reload button inside the Vessel",
                    ended,
                )
                .expect("Reload started the script again in place", restarted)
                .expect(
                    "once the file was fixed the Vessel drew again with no problem",
                    draws(native, &vessel, "Back 0"),
                )
                .observed("typing while the loop was being stopped", held.timing())?,
        )
    })?;
    cases.check(native, Case::Busy, |native| {
        let busy = edited(
            &script,
            &[(WORD, "const WORD = \"Busy\";"), (STARTED, JOBS)],
        )?;
        save(native, SCRIPT, &busy)?;
        ensure!(
            draws(native, &vessel, "Busy 0"),
            "the script with jobs was not drawn"
        );
        type_into_cat(native, &terminal, || Ok(()))?.judged(Verdict::new())
    })?;
    cases.check(native, Case::Popover, |native| {
        terminal.focus(native)?;
        save(
            native,
            SCRIPT,
            &edited(
                &script,
                &[
                    (IMPORT, IMPORT_POPOVER),
                    (STARTED, OPENS),
                    (BUTTON, POPOVER_AND_BUTTON),
                ],
            )?,
        )?;
        native.observe("the popover the script opened", |seen| {
            seen.shows(&Target::vessel_part(CHOICE)).then_some(())
        })?;
        native.type_text("echo heard-$((40 + 2))\n")?;
        Ok(Verdict::new().expect(
            "the terminal ran the line typed after the popover opened",
            terminal.printed(native, "heard-42")?,
        ))
    })?;
    cases.check(native, Case::Search, |native| {
        terminal.focus(native)?;
        save(
            native,
            SCRIPT,
            &edited(
                &script,
                &[
                    (WORD, "const WORD = \"Search\";"),
                    (IMPORT_MARKER, IMPORT_COMPOSER),
                    (STARTED, SEARCHES),
                    (BUTTON, COMPOSER_AND_BUTTON),
                ],
            )?,
        )?;
        ensure!(
            draws(native, &vessel, "Search 0"),
            "the script with a search field was not drawn"
        );
        native.type_text("echo searched-$((40 + 3))\n")?;
        Ok(Verdict::new().expect(
            "the terminal ran the line typed after the search Vessel was saved",
            terminal.printed(native, "searched-43")?,
        ))
    })?;
    cases.check(native, Case::Press, |native| {
        save(
            native,
            SCRIPT,
            &edited(
                &script,
                &[
                    (WORD, "const WORD = \"Keys\";"),
                    (STARTED, FIELD),
                    (BUTTON, FIELD_AND_BUTTON),
                ],
            )?,
        )?;
        ensure!(
            draws(native, &vessel, "Keys 0"),
            "the script with a field was not drawn"
        );
        terminal.focus(native)?;
        native.click(&Target::vessel_part(FIND))?;
        native.press(Key::Char('a'))?;
        Ok(Verdict::new().expect(
            "the field heard the key typed after the press",
            draws(native, &vessel, "Keys 1"),
        ))
    })?;
    cases.check(native, Case::Unchanged, |native| {
        save(
            native,
            SCRIPT,
            &edited(
                &script,
                &[
                    (WORD, COUNTED),
                    (SHOWN_COUNT, SHOWN_LAID),
                    (BUTTON, ROWS_AND_BUTTON),
                ],
            )?,
        )?;
        ensure!(
            draws(native, &vessel, "Laid 0 0"),
            "the script with rows was not drawn"
        );
        let before = laid(native, 1)?;
        terminal.line(
            native,
            &format!(
                "for i in $(seq {PRINTS}); do echo $i; sleep 0.05; done; echo all-$((40 + 2))"
            ),
        )?;
        let printed = terminal.printed(native, "all-42")?;
        let after = laid(native, 2)?;
        save(
            native,
            SCRIPT,
            &edited(&script, &[(WORD, "const WORD = \"Back\";")])?,
        )?;
        Verdict::new()
            .expect(
                "the script Vessel kept its rows while the terminal beside it printed",
                printed && after - before < PRINTS / 4,
            )
            .expect(
                "the script Vessel drew the next version",
                draws(native, &vessel, "Back 0"),
            )
            .observed(
                "times the rows were laid out while printing",
                after - before,
            )
    })?;
    cases.check(native, Case::BadPackage, |native| {
        let running = drawn(native)?;
        save(native, PACKAGE, "{\"name\": 3}")?;
        let (said, kept) = native.observe("the wrong field named inside the Vessel", |seen| {
            let said = seen.label(&Target::vessel_problem(&vessel))?;
            let kept = seen.label(&Target::vessel_part(TYPE)).map(str::to_owned);
            said.contains("name:").then(|| (said.to_owned(), kept))
        })?;
        save(native, PACKAGE, &package)?;
        Verdict::new()
            .expect(
                "the screen names the field of vessel.json that is wrong",
                said.contains("name: invalid type: integer `3`, expected a string"),
            )
            .expect(
                "the running version stayed drawn",
                kept.as_deref() == Some(running.as_str()),
            )
            .expect(
                "fixing vessel.json cleared the problem",
                draws(native, &vessel, &running),
            )
            .observed("problem", said)
    })?;
    cases.check(native, Case::PackageRemoved, |native| {
        let first = drawn(native)?;
        let counted = counts(native, &first)?;
        let voyager = Voyager::bound(native, "vessel-script")?;
        let type_id = || TYPE.to_owned();
        let removed = send_package(
            native,
            &voyager,
            Action::RemoveVesselPackage { type_id: type_id() },
        )?;
        let said = native
            .observe("the removed type named inside its Vessel", |seen| {
                (!seen.shows(&Target::vessel_part(TYPE)))
                    .then(|| seen.label(&Target::vessel_problem(&vessel)))?
                    .map(str::to_owned)
            })
            .unwrap_or_else(|error| error.to_string());
        native.keep("removed", &native.window_look()?)?;
        let restored = send_package(
            native,
            &voyager,
            Action::RestoreVesselPackage { type_id: type_id() },
        )?;
        Verdict::new()
            .expect(
                "the open Vessel stopped drawing its script and said that its type isn't installed",
                removed.applied()
                    && said == "Counter isn't installed. Anything it saved is still there.",
            )
            .expect(
                "restoring the package started the script again from 0 in the same Vessel",
                counted && restored.applied() && draws(native, &vessel, &first),
            )
            .observed("said while removed", said)
    })?;
    cases.check(native, Case::Closing, |native| {
        let first = drawn(native)?;
        let counted = counts(native, &first)?;
        let kept = drawn(native)?;
        let (voyage, fleet, panel) =
            native.observe("the script Vessel's place in its Fleet", |seen| {
                seen.document.voyages.iter().find_map(|voyage| {
                    voyage.fleets.iter().find_map(|fleet| {
                        fleet
                            .placements
                            .iter()
                            .find(|panel| panel.vessel == vessel)
                            .map(|panel| (voyage.id.clone(), fleet.id.clone(), panel.id.clone()))
                    })
                })
            })?;
        native.click(&Target::create_fleet(&voyage))?;
        native.click(&Target::worker("terminal"))?;
        native.observe("another Fleet drawn without the script Vessel", |seen| {
            (seen.document.selected_fleet.as_ref() != Some(&fleet)
                && !seen.shows(&Target::vessel_part(TYPE)))
            .then_some(())
        })?;
        native.click(&Target::name(&RenameTarget::Fleet { id: fleet }))?;
        let returned = drawn(native)?;
        native.hover(&Target::name(&RenameTarget::Vessel { id: panel.clone() }))?;
        native.click(&Target::close_panel(&panel))?;
        native.observe("the closed script Vessel gone from the screen", |seen| {
            (!seen.shows(&Target::vessel_part(TYPE))).then_some(())
        })?;
        open_picker(native, &terminal)?;
        native.click(&Target::HIDDEN_PANELS)?;
        native.click(&Target::reopen_panel(&panel))?;
        Verdict::new()
            .expect(
                "the count was kept while its Fleet was out of sight",
                counted && returned == kept,
            )
            .expect(
                "reopening the closed Vessel started its script again from 0",
                draws(native, &vessel, &first),
            )
            .observed("count before leaving", kept)
    })
}

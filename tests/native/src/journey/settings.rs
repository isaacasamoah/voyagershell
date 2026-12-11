use super::adopt_by_label::typed;
use super::codex_voyager::{seen as model_requests, server_of, thread_of};
use super::{Cases, Verdict, cases};
use crate::inspection::Target;
use crate::native::{Native, SLOW_TURN_ENDED, Terminal, bound_terminal, pid};
use crate::system::Identity;
use crate::x11::Key;
use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use std::fs;
use voyager_contract::settings::RESTART_WAITING;

cases! {
    ChoosingAnAgent => "choosing-an-agent-writes-the-file-and-stops-nothing",
    BrokenHandEdit => "a-broken-hand-edit-shows-its-error-and-keeps-the-last-good",
    RestartWaits => "restart-waits-for-the-turn",
    RestartStopsOnlyVoyager => "restart-stops-only-voyager-and-starts-the-chosen-agent",
    RestartResumes => "restart-on-the-same-agent-resumes-the-same-conversation",
    BrokenStart => "a-file-broken-before-the-next-start-starts-the-last-good-agent",
    RestartUnstartable => "restart-to-an-agent-that-cannot-start-keeps-voyager-running-and-says-why",
    BadEntryStart => "a-voyager-entry-that-cannot-start-says-why-in-plain-words";
    "a-broken-hand-edit-shows-its-error-and-keeps-the-last-good" needs "choosing-an-agent-writes-the-file-and-stops-nothing",
    "restart-stops-only-voyager-and-starts-the-chosen-agent" needs "restart-waits-for-the-turn",
    "restart-on-the-same-agent-resumes-the-same-conversation" needs "restart-stops-only-voyager-and-starts-the-chosen-agent",
    "a-file-broken-before-the-next-start-starts-the-last-good-agent" needs "restart-stops-only-voyager-and-starts-the-chosen-agent",
    "restart-to-an-agent-that-cannot-start-keeps-voyager-running-and-says-why" needs "a-file-broken-before-the-next-start-starts-the-last-good-agent",
    "a-voyager-entry-that-cannot-start-says-why-in-plain-words" needs "a-file-broken-before-the-next-start-starts-the-last-good-agent",
}

pub const CONTROL: Case = Case::ChoosingAnAgent;

const FILE: &str = "settings.json";
const LAST_GOOD_FILE: &str = "settings.last-good.json";
const RUNNING_ON_CLAUDE: &str = "Voyager is running on Claude.";
const RUNNING_ON_CODEX: &str = "Voyager is running on Codex.";
const SLOW_REQUEST: &str = "[spoken] what is the build crew working on";
const HEARD: &str = "heard: [spoken] what is the build crew working on";
const FIRST_MESSAGE: &str = "Reply with only [vy] ready";
const NEEDS_CODEX: &str =
    "A restart onto Codex needs the Codex package; pass --codex and --codex-sha256";
const SWITCH_TO_CODEX: &str = "Voyager is still running on Claude. Restart Voyager to switch to Codex, and Codex picks up from this conversation.";
const BROKEN: &[u8] = b"{\"voyager\": {\"agent\": ";
const LAST_GOOD: &[u8] = b"{\"voyager\": {\"agent\": \"claude\"}}\n";
const FIXED: &[u8] = b"{\"voyager\": {\"agent\": \"codex\"}}\n";
const LAUNCHES: &str = "launches.json";
const NOT_STARTED: &str = "Voyager didn't start. Voyager's entry in launches.json is a program launch of codex. Set it to {\"kind\":\"codex\"} to run Voyager on Codex. Press Restart Voyager in Settings to try again.";
const MISSING_CLAUDE: &str = "/voyager/missing/claude";
const RESTART_UNSTARTABLE: &str = "Restart refused: Claude can't start, because /voyager/missing/claude can't be run. Fix Voyager's entry in launches.json, or choose another agent in Settings. Nothing was stopped.";
const DEBUG_TEXT: [&str; 5] = [
    "Rejected",
    "kind:",
    "message:",
    "invalid_workspace",
    "was not started",
];

fn chosen_in_file(native: &Native) -> Option<String> {
    let stored: Value = serde_json::from_slice(&fs::read(native.profile_path(FILE)).ok()?).ok()?;
    stored["voyager"]["agent"].as_str().map(str::to_owned)
}

fn default_agent(native: &Native) -> String {
    let launches: Value = fs::read(native.profile_path("launches.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    launches["entries"]
        .as_array()
        .and_then(|entries| entries.iter().find(|entry| entry["id"] == "voyager"))
        .and_then(|entry| entry["launch"]["kind"].as_str())
        .filter(|kind| ["claude", "codex"].contains(kind))
        .unwrap_or("claude")
        .to_owned()
}

fn program_entry(native: &Native) -> Result<Vec<u8>> {
    voyager_entry(native, &["codex"])
}

fn voyager_entry(native: &Native, argv: &[&str]) -> Result<Vec<u8>> {
    let mut launches: Value = serde_json::from_slice(&fs::read(native.profile_path(LAUNCHES))?)?;
    let entries = launches["entries"]
        .as_array_mut()
        .context("launches.json has no entries")?;
    entries.retain(|entry| entry["id"] != "voyager");
    entries.push(
        json!({"id": "voyager", "name": "Voyager", "launch": {"kind": "program", "argv": argv}}),
    );
    Ok(serde_json::to_vec_pretty(&launches)?)
}

fn last_good_agent(native: &Native) -> Option<String> {
    let kept: Value =
        serde_json::from_slice(&fs::read(native.profile_path(LAST_GOOD_FILE)).ok()?).ok()?;
    kept["voyager"]["agent"].as_str().map(str::to_owned)
}

fn last_good_differs_from_defaults(native: &Native) -> Result<String> {
    let defaults = default_agent(native);
    let kept = last_good_agent(native);
    ensure!(
        kept.as_deref().is_some_and(|kept| kept != defaults),
        "The last good settings choose {kept:?} and the defaults resolve to {defaults:?}. They must differ before the file breaks, or an app that forgets the last good would still pass"
    );
    Ok(defaults)
}

fn claude_voyager(native: &Native) -> Result<Option<String>> {
    let Some(address) = bound_terminal(native) else {
        return Ok(None);
    };
    let reported = watched(native, &address)?;
    Ok((reported["state"] == "live"
        && word_after(&reported, &["--session-id", "--resume"]).is_some())
    .then_some(address))
}

fn terminal_state(native: &Native, address: &str) -> Result<Value> {
    native
        .system
        .rpc("terminal.get", json!({"terminal": address}))
}

fn open_dialog(native: &Native) -> Result<()> {
    native.context_click(&Target::HOME)?;
    native.observe("the Home menu with Settings", |seen| {
        seen.shows(&Target::SETTINGS).then_some(())
    })?;
    native.click(&Target::SETTINGS)?;
    native.observe("the Settings dialog with its Voyager section", |seen| {
        (seen.shows(&Target::settings_dialog()) && seen.shows(&Target::settings_section("voyager")))
            .then_some(())
    })
}

fn watched(native: &Native, address: &str) -> Result<Value> {
    native
        .system
        .watch("terminal.get", json!({"terminal": address}))
}

fn ended(native: &Native, address: &str) -> Result<Option<()>> {
    Ok((watched(native, address)?["state"] == "finished").then_some(()))
}

fn running_voyager(native: &Native) -> Result<(String, Value)> {
    native
        .watch(|native| {
            let Some(address) = bound_terminal(native) else {
                return Ok(None);
            };
            let reported = watched(native, &address)?;
            Ok((reported["state"] == "live").then_some((address, reported)))
        })?
        .context("Voyager's bound terminal never ran under Core")
}

fn word_after(reported: &Value, flags: &[&str]) -> Option<String> {
    let words = reported["argv"].as_array()?;
    words
        .windows(2)
        .find(|pair| flags.iter().any(|flag| pair[0] == *flag))
        .and_then(|pair| pair[1].as_str().map(str::to_owned))
}

fn dialog_shown(native: &Native) -> Result<bool> {
    native.observe("whether the Settings dialog is open", |seen| {
        Some(seen.shows(&Target::settings_dialog()))
    })
}

fn show_dialog(native: &Native) -> Result<()> {
    if dialog_shown(native)? {
        return Ok(());
    }
    open_dialog(native)
}

fn hide_dialog(native: &Native) -> Result<()> {
    if !dialog_shown(native)? {
        return Ok(());
    }
    native.press(Key::Escape)?;
    native.observe("the Settings dialog closed by Escape", |seen| {
        (!seen.shows(&Target::settings_dialog())).then_some(())
    })
}

fn choose(native: &Native, agent: &str) -> Result<()> {
    if marked(native, agent)? {
        return Ok(());
    }
    native.click(&Target::settings_agent(agent))?;
    native.observe("the clicked agent marked as chosen", |seen| {
        (seen.label(&Target::settings_agent(agent)) == Some("chosen")).then_some(())
    })
}

fn restart_settled(native: &Native) -> bool {
    native
        .observe("the dialog with no restart pending and no line", |seen| {
            (seen.label(&Target::SETTINGS_RESTART) == Some("")
                && !seen.shows(&Target::SETTINGS_RESTART_LINE))
            .then_some(())
        })
        .is_ok()
}

fn bound_server(native: &Native) -> Option<String> {
    let stored: Value =
        serde_json::from_slice(&fs::read(native.profile_path("voyager.json")).ok()?).ok()?;
    stored["server"].as_str().map(str::to_owned)
}

fn served_voyager(native: &Native) -> Result<Option<(String, String, String)>> {
    let (Some(screen), Some(thread)) = (bound_terminal(native), thread_of(native)?) else {
        return Ok(None);
    };
    let Some(server) = server_of(native)? else {
        return Ok(None);
    };
    let live = watched(native, &screen)?["state"] == "live"
        && bound_server(native).as_deref() == Some(server.as_str());
    Ok(live.then_some((screen, server, thread)))
}

fn first_messages(native: &Native) -> Result<usize> {
    Ok(model_requests(native)?
        .iter()
        .filter(|request| {
            request
                .users
                .iter()
                .any(|text| text.contains(FIRST_MESSAGE))
        })
        .count())
}

fn marked(native: &Native, agent: &str) -> Result<bool> {
    native.observe("the agent choices", |seen| {
        seen.shows(&Target::settings_agent(agent)).then_some(())
    })?;
    Ok(native
        .observe("the chosen mark", |seen| {
            Some(seen.label(&Target::settings_agent(agent)) == Some("chosen"))
        })
        .unwrap_or(false))
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    cases.check(native, Case::ChoosingAnAgent, |native| {
        let voyager = native
            .watch(|native| {
                let Some(address) = bound_terminal(native) else {
                    return Ok(None);
                };
                let reported = terminal_state(native, &address)?;
                Ok((reported["state"] == "live").then_some((address, reported)))
            })?
            .context("A Claude Voyager never ran under Core")?;
        let (address, reported) = voyager;
        let program = Identity::read(pid(&reported)?)?;
        open_dialog(native)?;
        let before = native.drawn_label(
            &Target::SETTINGS_STATUS,
            "the running-on line for Claude",
            |label| label == RUNNING_ON_CLAUDE,
        )?;
        let path = native.drawn_label(
            &Target::SETTINGS_PATH,
            "the settings file's path",
            |label| label.ends_with(FILE),
        )?;
        native.click(&Target::settings_agent("codex"))?;
        let switch = native.drawn_label(
            &Target::SETTINGS_STATUS,
            "the switch line for Codex",
            |label| label == SWITCH_TO_CODEX,
        )?;
        let written =
            native.watch(|native| Ok(chosen_in_file(native).filter(|agent| agent == "codex")))?;
        let after = terminal_state(native, &address)?;
        native.keep_window("settings-chosen")?;
        Verdict::new()
            .expect(
                "the dialog first says Voyager is running on Claude",
                before == RUNNING_ON_CLAUDE,
            )
            .expect(
                "the dialog names the profile's settings.json",
                path == native.profile_path(FILE).to_string_lossy(),
            )
            .expect(
                "settings.json holds voyager.agent codex",
                written.as_deref() == Some("codex"),
            )
            .expect(
                "the dialog marks Codex as chosen and shows the switch line",
                marked(native, "codex")? && switch == SWITCH_TO_CODEX,
            )
            .expect(
                "Voyager's Claude terminal is still live at the same address",
                after["state"] == "live"
                    && bound_terminal(native).as_deref() == Some(address.as_str()),
            )
            .expect(
                "that terminal's program is the same process",
                program.verify().is_ok() && pid(&after)? == program.pid,
            )
            .observed("terminal", json!({"before": reported, "after": after}))
    })?;
    cases.check(native, Case::BrokenHandEdit, |native| {
        ensure!(native.codex, NEEDS_CODEX);
        native.edit_profile_file(FILE, LAST_GOOD)?;
        native.observe("the hand edit to Claude marked as chosen", |seen| {
            (seen.label(&Target::settings_agent("claude")) == Some("chosen")).then_some(())
        })?;
        last_good_differs_from_defaults(native)?;
        native.edit_profile_file(FILE, BROKEN)?;
        let error = native.drawn_label(&Target::SETTINGS_ERROR, "the file's error", |label| {
            !label.is_empty()
        })?;
        let kept = marked(native, "claude")?;
        native.click(&Target::settings_agent("codex"))?;
        let refused = native.drawn_label(&Target::SETTINGS_ERROR, "the refusal", |label| {
            !label.is_empty()
        })?;
        let bytes = fs::read(native.profile_path(FILE))?;
        native.keep_window("settings-broken")?;
        native.edit_profile_file(FILE, FIXED)?;
        let redrawn = native.observe("the dialog after the fix", |seen| {
            (!seen.shows(&Target::SETTINGS_ERROR)
                && seen.label(&Target::settings_agent("codex")) == Some("chosen"))
            .then_some(())
        });
        Verdict::new()
            .expect("the dialog shows the file's error", !error.is_empty())
            .expect("Claude stays marked as chosen", kept)
            .expect(
                "a click on Codex is refused and the file's bytes are unchanged",
                !refused.is_empty() && bytes == BROKEN,
            )
            .expect(
                "a fixed hand edit redraws the open dialog with no error and Codex chosen",
                redrawn.is_ok(),
            )
            .observed("error", json!({"first": error, "refused": refused}))
    })?;
    let shell = cases.make(native, Case::RestartWaits, |native| {
        hide_dialog(native)?;
        let shell = Terminal::first(native)?;
        let (address, reported) = running_voyager(native)?;
        let program = Identity::read(pid(&reported)?)?;
        let session = word_after(&reported, &["--session-id", "--resume"])
            .context("Voyager's terminal names no session")?;
        typed(
            &shell,
            native,
            &format!("(sleep 4; hc send {address} '{SLOW_REQUEST}') &"),
        )?;
        open_dialog(native)?;
        choose(native, "claude")?;
        let working = native.watch(|native| {
            Ok((watched(native, &address)?["status"]["state"] == "working").then_some(()))
        })?;
        native.click(&Target::SETTINGS_RESTART)?;
        let waiting = native
            .drawn_label(
                &Target::SETTINGS_RESTART_LINE,
                "the line that says the restart waits",
                |label| label == RESTART_WAITING,
            )
            .ok();
        let offered = native
            .observe("the waiting restart and its Cancel button", |seen| {
                (seen.label(&Target::SETTINGS_RESTART) == Some("waiting")
                    && seen.shows(&Target::SETTINGS_RESTART_CANCEL))
                .then_some(())
            })
            .is_ok();
        let held = watched(native, &address)?;
        let held_live = program.verify().is_ok();
        let stopped = native.watch_owed(SLOW_TURN_ENDED, |native| ended(native, &address))?;
        let screen = native
            .system
            .rpc("terminal.read", json!({"terminal": address}))?;
        let again = native.watch(|native| {
            let Some(next) = bound_terminal(native).filter(|next| next != &address) else {
                return Ok(None);
            };
            let reported = watched(native, &next)?;
            Ok((reported["state"] == "live").then_some(reported))
        })?;
        let running_on = native
            .drawn_label(
                &Target::SETTINGS_STATUS,
                "the running-on line for Claude",
                |label| label == RUNNING_ON_CLAUDE,
            )
            .ok();
        let settled = restart_settled(native);
        native.keep_window("settings-restart-waited")?;
        let verdict = Verdict::new()
            .expect(
                "Voyager's turn was running when Restart was pressed",
                working.is_some(),
            )
            .expect(
                "Voyager finished that turn before its terminal ended",
                screen["text"]
                    .as_str()
                    .is_some_and(|text| text.contains(HEARD)),
            )
            .expect(
                "the dialog said the restart waits and offered Cancel restart",
                waiting.as_deref() == Some(RESTART_WAITING) && offered,
            )
            .expect(
                "Voyager's terminal and program were still live while the restart waited",
                held["state"] == "live" && pid(&held)? == program.pid && held_live,
            )
            .expect(
                "that terminal ended once the turn was over and its program is gone",
                stopped.is_some() && program.verify().is_err(),
            )
            .expect(
                "Voyager runs again on a new terminal that resumes the same session",
                again.as_ref().is_some_and(|reported| {
                    word_after(reported, &["--resume"]).as_deref() == Some(session.as_str())
                }),
            )
            .expect(
                "the dialog shows no restart line and says Voyager is running on Claude",
                settled && running_on.as_deref() == Some(RUNNING_ON_CLAUDE),
            )
            .observed("held", held)?
            .observed("again", again)?;
        Ok((verdict, Some(shell)))
    })?;
    cases.check(native, Case::RestartStopsOnlyVoyager, |native| {
        ensure!(native.codex, NEEDS_CODEX);
        let shell = shell
            .as_ref()
            .context("The waiting case bound no shell Vessel")?;
        show_dialog(native)?;
        let (address, reported) = running_voyager(native)?;
        let program = Identity::read(pid(&reported)?)?;
        choose(native, "codex")?;
        native.click(&Target::SETTINGS_RESTART)?;
        let stopped = native.watch(|native| ended(native, &address))?;
        let started = native.watch(served_voyager)?;
        let kept = shell.same_program(native);
        let running_on = native
            .drawn_label(
                &Target::SETTINGS_STATUS,
                "the running-on line for Codex",
                |label| label == RUNNING_ON_CODEX,
            )
            .ok();
        let settled = restart_settled(native);
        native.keep_window("settings-restart-switched")?;
        Verdict::new()
            .expect(
                "Voyager's Claude terminal ended and the program Core named for it is gone",
                stopped.is_some() && program.verify().is_err(),
            )
            .expect(
                "Voyager's Codex screen and server run under Core and voyager.json names both",
                started.is_some(),
            )
            .expect(
                "the Terminal Vessel started before the restart still runs its own program",
                kept.is_ok(),
            )
            .expect(
                "the dialog shows no restart line and says Voyager is running on Codex",
                settled && running_on.as_deref() == Some(RUNNING_ON_CODEX),
            )
            .observed("before", reported)?
            .observed("started", started)?
            .observed("kept", kept.err().map(|error| format!("{error:#}")))
    })?;
    cases.check(native, Case::RestartResumes, |native| {
        ensure!(native.codex, NEEDS_CODEX);
        show_dialog(native)?;
        let (screen, server, thread) = native
            .watch(served_voyager)?
            .context("Voyager is not running on Codex")?;
        choose(native, "codex")?;
        let before = first_messages(native)?;
        native.click(&Target::SETTINGS_RESTART)?;
        let stopped = native.watch(|native| {
            Ok(
                (ended(native, &screen)?.is_some() && ended(native, &server)?.is_some())
                    .then_some(()),
            )
        })?;
        let again = native.watch(|native| {
            Ok(served_voyager(native)?
                .filter(|(shown, serving, _)| shown != &screen && serving != &server))
        })?;
        let resumed = match &again {
            Some((shown, _, _)) => word_after(&watched(native, shown)?, &["resume"]),
            None => None,
        };
        let settled = restart_settled(native);
        native.keep_window("settings-restart-resumed")?;
        Verdict::new()
            .expect(
                "the old screen and the old server both ended",
                stopped.is_some(),
            )
            .expect(
                "a new screen and a new server run under Core and are bound",
                again.is_some(),
            )
            .expect(
                "the same conversation is kept and the new screen resumes it",
                again.as_ref().is_some_and(|(_, _, kept)| kept == &thread)
                    && resumed.as_deref() == Some(thread.as_str()),
            )
            .expect(
                "no new conversation was started",
                first_messages(native)? == before,
            )
            .expect("the dialog shows no restart line", settled)
            .observed(
                "before",
                json!({"screen": screen, "server": server, "thread": thread}),
            )?
            .observed("after", again)
    })?;
    cases.check(native, Case::BrokenStart, |native| {
        ensure!(native.codex, NEEDS_CODEX);
        native
            .watch(served_voyager)?
            .context("Voyager is not running on Codex")?;
        show_dialog(native)?;
        native.edit_profile_file(FILE, LAST_GOOD)?;
        native.observe("the hand edit to Claude marked as chosen", |seen| {
            (seen.label(&Target::settings_agent("claude")) == Some("chosen")).then_some(())
        })?;
        let defaults = last_good_differs_from_defaults(native)?;
        hide_dialog(native)?;
        native.edit_profile_file(FILE, BROKEN)?;
        native.close()?;
        native.stop_core()?;
        native.launch()?;
        let started = native.watch(claude_voyager)?;
        open_dialog(native)?;
        let error = native
            .drawn_label(&Target::SETTINGS_ERROR, "the file's error", |label| {
                !label.is_empty()
            })
            .ok();
        let kept = marked(native, "claude")?;
        let running_on = native
            .drawn_label(
                &Target::SETTINGS_STATUS,
                "the running-on line for Claude",
                |label| label == RUNNING_ON_CLAUDE,
            )
            .ok();
        let bytes = fs::read(native.profile_path(FILE))?;
        native.keep_window("settings-broken-start")?;
        Verdict::new()
            .expect(
                "Voyager starts on Claude, the last good choice, under the new Core, where the defaults give Codex",
                started.is_some(),
            )
            .expect(
                "the dialog shows the file's error with Claude still chosen",
                error.is_some() && kept,
            )
            .expect(
                "the dialog says Voyager is running on Claude",
                running_on.as_deref() == Some(RUNNING_ON_CLAUDE),
            )
            .expect("the broken file's bytes are unchanged", bytes == BROKEN)
            .observed("defaults", defaults)?
            .observed("error", error)?
            .observed("started", started)
    })?;
    cases.check(native, Case::RestartUnstartable, |native| {
        show_dialog(native)?;
        let (address, reported) = running_voyager(native)?;
        let program = Identity::read(pid(&reported)?)?;
        native.edit_profile_file(LAUNCHES, &voyager_entry(native, &[MISSING_CLAUDE])?)?;
        native.click(&Target::SETTINGS_RESTART)?;
        let line = native
            .drawn_label(
                &Target::SETTINGS_RESTART_LINE,
                "the restart's line in the dialog",
                |label| !label.is_empty(),
            )
            .ok();
        let status = native
            .screen_status("the restart's line in the status line", |label| {
                label.starts_with("Restart")
            })
            .ok();
        let still = watched(native, &address)?;
        let kept = still["state"] == "live" && program.verify().is_ok();
        let bound = bound_terminal(native);
        native.keep_window("settings-restart-unstartable")?;
        Verdict::new()
            .expect(
                "the dialog says the restart was refused, why, what to do, and that nothing was stopped",
                line.as_deref() == Some(RESTART_UNSTARTABLE),
            )
            .expect(
                "the status line on screen says the same",
                status.as_deref() == Some(RESTART_UNSTARTABLE),
            )
            .expect(
                "Voyager's terminal is still live with the same program Core named before the press",
                kept,
            )
            .expect(
                "voyager.json still names that terminal",
                bound.as_deref() == Some(address.as_str()),
            )
            .observed("before", reported)?
            .observed("after", still)?
            .observed("dialog line", line)?
            .observed("status line", status)?
            .observed("bound", bound)
    })?;
    cases.check(native, Case::BadEntryStart, |native| {
        native.edit_profile_file(LAUNCHES, &program_entry(native)?)?;
        native.close()?;
        native.stop_core()?;
        native.launch()?;
        let drawn = native
            .screen_status("the line that says Voyager didn't start", |label| {
                label.contains("Voyager") && label.contains("start")
            })
            .ok();
        let debug: Vec<&str> = DEBUG_TEXT
            .into_iter()
            .filter(|word| drawn.as_deref().is_some_and(|line| line.contains(word)))
            .collect();
        native.keep_window("settings-bad-entry-start")?;
        Verdict::new()
            .expect(
                "the status line on screen says Voyager didn't start, gives the entry's reason and says what to do",
                drawn.as_deref() == Some(NOT_STARTED),
            )
            .expect("the status line holds no Debug text", drawn.is_some() && debug.is_empty())
            .observed("status line", drawn)?
            .observed("debug text", debug)?
            .observed("bound", bound_terminal(native))
    })
}

use super::{Cases, Verdict, cases};
use crate::inspection::Target;
use crate::native::{Native, bound_terminal, pid};
use crate::system::Identity;
use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use std::fs;

cases! {
    ChoosingAnAgent => "choosing-an-agent-writes-the-file-and-stops-nothing",
    BrokenHandEdit => "a-broken-hand-edit-shows-its-error-and-keeps-the-last-good";
    "a-broken-hand-edit-shows-its-error-and-keeps-the-last-good" needs "choosing-an-agent-writes-the-file-and-stops-nothing",
}

pub const CONTROL: Case = Case::ChoosingAnAgent;

const FILE: &str = "settings.json";
const RUNNING_ON_CLAUDE: &str = "Voyager is running on Claude.";
const SWITCH_TO_CODEX: &str = "Voyager is still running on Claude. Restart Voyager to switch to Codex, and Codex picks up from this conversation.";
const BROKEN: &[u8] = b"{\"voyager\": {\"agent\": ";
const FIXED: &[u8] = b"{\"voyager\": {\"agent\": \"claude\"}}\n";

fn chosen_in_file(native: &Native) -> Option<String> {
    let stored: Value = serde_json::from_slice(&fs::read(native.profile_path(FILE)).ok()?).ok()?;
    stored["voyager"]["agent"].as_str().map(str::to_owned)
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
        native.edit_profile_file(FILE, BROKEN)?;
        let error = native.drawn_label(&Target::SETTINGS_ERROR, "the file's error", |label| {
            !label.is_empty()
        })?;
        let kept = marked(native, "codex")?;
        native.click(&Target::settings_agent("claude"))?;
        let refused = native.drawn_label(&Target::SETTINGS_ERROR, "the refusal", |label| {
            !label.is_empty()
        })?;
        let bytes = fs::read(native.profile_path(FILE))?;
        native.keep_window("settings-broken")?;
        native.edit_profile_file(FILE, FIXED)?;
        let redrawn = native.observe("the dialog after the fix", |seen| {
            (!seen.shows(&Target::SETTINGS_ERROR)
                && seen.label(&Target::settings_agent("claude")) == Some("chosen"))
            .then_some(())
        });
        Verdict::new()
            .expect("the dialog shows the file's error", !error.is_empty())
            .expect("Codex stays marked as chosen", kept)
            .expect(
                "a click on Claude is refused and the file's bytes are unchanged",
                !refused.is_empty() && bytes == BROKEN,
            )
            .expect(
                "a fixed hand edit redraws the open dialog with no error and Claude chosen",
                redrawn.is_ok(),
            )
            .observed("error", json!({"first": error, "refused": refused}))
    })
}

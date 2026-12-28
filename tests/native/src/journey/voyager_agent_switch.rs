use super::voyager_do::Voyager;
use super::voyager_on_codex::{SERVER_LABEL, argv, bound, ready, seen, terminal};
use super::{Cases, Verdict, cases};
use crate::inspection::Target;
use crate::native::Native;
use crate::sandbox::{CLAUDE_CONFIG, CODEX_CONFIG};
use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use voyager_contract::RenameTarget;

cases! {
    CodexToClaude serves Principle::WorkIsNeverLost => "switching-from-codex-to-claude-hands-over-codexs-rollout",
    SentOnce serves Principle::WorkIsNeverLost => "the-handoff-is-sent-once-and-not-again-on-the-next-start",
    ClaudeToCodex serves Principle::WorkIsNeverLost => "switching-from-claude-to-codex-hands-over-claudes-transcript",
    MissingTranscript serves Principle::WorkIsNeverLost => "a-missing-transcript-is-reported-to-the-person-and-the-new-agent";
    "the-handoff-is-sent-once-and-not-again-on-the-next-start" needs "switching-from-codex-to-claude-hands-over-codexs-rollout",
    "switching-from-claude-to-codex-hands-over-claudes-transcript" needs "switching-from-codex-to-claude-hands-over-codexs-rollout",
    "a-missing-transcript-is-reported-to-the-person-and-the-new-agent" needs "switching-from-claude-to-codex-hands-over-claudes-transcript",
}

pub const CONTROL: Case = Case::ClaudeToCodex;

const APP: &str = "[app] ";
const RULES: &str = "Voyager's rules and skills are in your developer instructions. ";
const TAKING_OVER: &str = "taking over as Voyager";
const RENAMED: &str = "Renamed After The Switch";

fn found_words(from: &str, path: &str) -> String {
    format!(
        "You are taking over as Voyager from {from}. Your conversation with the person so far is in {from}'s transcript at {path}. Read it, newest messages last, and carry on from where it ends. Reply with only [vy] ready."
    )
}

fn missing_words(from: &str, id: &str, looked_in: &str) -> String {
    format!(
        "You are taking over as Voyager from {from}. {from}'s transcript of your conversation with the person ({id}) was not found under {looked_in}, so you start without it. In your first reply to the person, say in one sentence that you could not read the earlier conversation. Reply with only [vy] ready."
    )
}

fn files_named(folder: &Path, wanted: &dyn Fn(&str) -> bool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(listing) = fs::read_dir(folder) else {
        return found;
    };
    for entry in listing.flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_named(&path, wanted));
        } else if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(wanted)
        {
            found.push(path);
        }
    }
    found.sort();
    found
}

fn rollouts_of(thread: &str) -> Vec<PathBuf> {
    let ending = format!("-{thread}.jsonl");
    files_named(&Path::new(CODEX_CONFIG).join("sessions"), &|name| {
        name.starts_with("rollout-") && name.ends_with(&ending)
    })
}

fn transcripts_of(session: &str) -> Vec<PathBuf> {
    let wanted = format!("{session}.jsonl");
    files_named(&Path::new(CLAUDE_CONFIG).join("projects"), &|name| {
        name == wanted
    })
}

fn voyager_record(native: &Native) -> Result<Value> {
    let (_, layout) = native.document()?.context("The app saved no layout")?;
    let record = serde_json::to_value(&layout)?;
    record["vessels"]
        .as_array()
        .and_then(|vessels| vessels.iter().find(|vessel| vessel["id"] == "voyager"))
        .cloned()
        .context("The layout holds no Voyager Vessel")
}

fn record_words(native: &Native) -> Result<Vec<String>> {
    Ok(voyager_record(native)?["launch"]["argv"]
        .as_array()
        .map(|words| {
            words
                .iter()
                .filter_map(|word| word.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default())
}

fn word_after(words: &[String], flag: &str) -> Option<String> {
    words
        .windows(2)
        .find(|pair| pair[0] == flag)
        .map(|pair| pair[1].clone())
}

fn session_of(native: &Native) -> Result<Option<String>> {
    Ok(word_after(&record_words(native)?, "--session-id"))
}

fn running_voyager(native: &Native) -> Result<Vec<String>> {
    let listed = native.system.rpc("terminal.list", json!({"all": true}))?;
    let mut found = Vec::new();
    for terminal in listed["terminals"]
        .as_array()
        .context("Core listed no terminals")?
    {
        if terminal["state"] != "live" {
            continue;
        }
        let words = argv(terminal);
        let claude = words.windows(2).any(|pair| pair == ["-n", "voyager"]);
        let codex = words.iter().any(|word| word == "--remote")
            && words.iter().any(|word| word == "resume");
        if claude || codex || terminal["labels"][SERVER_LABEL] == "voyager" {
            found.push(
                terminal["address"]
                    .as_str()
                    .context("A listed terminal has no address")?
                    .to_owned(),
            );
        }
    }
    Ok(found)
}

fn launches(codex: bool) -> Vec<u8> {
    let mut entries =
        vec![json!({"id": "terminal", "name": "Terminal", "launch": {"kind": "terminal"}})];
    if codex {
        entries.push(json!({"id": "voyager", "name": "Voyager", "launch": {"kind": "codex"}}));
    }
    serde_json::to_vec_pretty(&json!({"default": "terminal", "entries": entries}))
        .expect("the launch entries are plain data")
}

fn switch(native: &mut Native, codex: bool) -> Result<()> {
    let running = running_voyager(native)?;
    native.close()?;
    for address in &running {
        native
            .system
            .rpc("terminal.kill", json!({"terminal": address}))?;
    }
    native
        .watch(|native| Ok(running_voyager(native)?.is_empty().then_some(())))?
        .context("Voyager's old programs did not end")?;
    native.edit_profile_file("launches.json", &launches(codex))?;
    native.launch()
}

fn voyager_on_claude(
    native: &Native,
    previous: Option<&str>,
) -> Result<Option<(String, Vec<String>)>> {
    let Some(address) = bound(native).filter(|address| Some(address.as_str()) != previous) else {
        return Ok(None);
    };
    let shown = terminal(native, &address)?;
    let words = argv(&shown);
    Ok(
        (shown["state"] == "live" && words.windows(2).any(|pair| pair == ["-n", "voyager"]))
            .then_some((address, words)),
    )
}

fn added_folder(words: &[String]) -> Option<String> {
    words
        .iter()
        .find_map(|word| word.strip_prefix("--add-dir="))
        .map(str::to_owned)
}

fn app_word(words: &[String]) -> Option<String> {
    words.iter().find(|word| word.starts_with(APP)).cloned()
}

fn handoffs_in_transcript(session: &str) -> usize {
    transcripts_of(session)
        .iter()
        .filter_map(|path| fs::read_to_string(path).ok())
        .flat_map(|text| {
            text.lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .collect::<Vec<_>>()
        })
        .filter(|line| line["type"] == "user")
        .filter(|line| {
            line["message"]["content"]
                .as_str()
                .is_some_and(|text| text.contains(TAKING_OVER))
        })
        .count()
}

fn has_no_handoff(record: &Value) -> bool {
    record.get("handoff").is_none_or(Value::is_null)
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    ensure!(
        native.codex,
        "The voyager-agent-switch journey needs --codex and --codex-sha256"
    );
    cases.check(native, Case::CodexToClaude, |native| {
        let (_, _, thread) = native
            .watch(ready)?
            .context("Voyager's Codex conversation never appeared")?;
        let rollouts = rollouts_of(&thread);
        let before = bound(native);
        switch(native, false)?;
        let started = native.watch(|native| voyager_on_claude(native, before.as_deref()))?;
        let words = started
            .as_ref()
            .map(|(_, words)| words.clone())
            .unwrap_or_default();
        let path = rollouts
            .first()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let folder = rollouts
            .first()
            .and_then(|path| path.parent())
            .map(|folder| folder.to_string_lossy().into_owned());
        Verdict::new()
            .expect(
                "Codex wrote one rollout for the conversation",
                rollouts.len() == 1,
            )
            .expect(
                "Voyager started again on Claude with a new conversation",
                started.is_some(),
            )
            .expect(
                "Claude's first message is the approved text and names that rollout",
                app_word(&words) == Some(format!("{APP}{}", found_words("Codex", &path))),
            )
            .expect(
                "Claude was given the rollout's folder to read",
                folder.is_some() && added_folder(&words) == folder,
            )
            .observed("argv", words)?
            .observed("rollouts", rollouts)
    })?;
    cases.check(native, Case::SentOnce, |native| {
        let before = bound(native);
        let session = session_of(native)?.context("The Claude record holds no session")?;
        let confirmed = has_no_handoff(&voyager_record(native)?);
        let handed = handoffs_in_transcript(&session);
        switch(native, false)?;
        let started = native.watch(|native| voyager_on_claude(native, before.as_deref()))?;
        let words = started
            .as_ref()
            .map(|(_, words)| words.clone())
            .unwrap_or_default();
        let after = voyager_record(native)?;
        let afterwards = handoffs_in_transcript(&session);
        Verdict::new()
            .expect(
                "the saved record held no handoff once the first start was confirmed",
                confirmed,
            )
            .expect("Voyager started again on Claude", started.is_some())
            .expect(
                "the new start resumes the same conversation",
                words
                    .windows(2)
                    .any(|pair| pair[0] == "--resume" && pair[1] == session),
            )
            .expect(
                "the new start carries no handoff message and no folder to read",
                app_word(&words).is_none() && added_folder(&words).is_none(),
            )
            .expect(
                "the saved record still holds no handoff",
                has_no_handoff(&after),
            )
            .expect(
                "Claude's transcript holds the handoff once, before and after the new start",
                handed == 1 && afterwards == 1,
            )
            .observed("argv", words)?
            .observed(
                "handoffs in the transcript",
                json!({"before": handed, "after": afterwards}),
            )
    })?;
    cases.check(native, Case::ClaudeToCodex, |native| {
        let session = session_of(native)?.context("The Claude record holds no session")?;
        let transcripts = transcripts_of(&session);
        let path = transcripts
            .first()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let recorded = transcripts
            .first()
            .and_then(|path| fs::read_to_string(path).ok())
            .unwrap_or_default();
        switch(native, true)?;
        let started = native.watch(ready)?;
        let wanted = format!("{APP}{RULES}{}", found_words("Claude", &path));
        let reached = native.watch(|native| {
            Ok(seen(native)?
                .into_iter()
                .find(|request| request.users.iter().any(|text| text == &wanted)))
        })?;
        Verdict::new()
            .expect(
                "the Claude stand-in wrote one transcript for its session",
                transcripts.len() == 1,
            )
            .expect(
                "that transcript holds the message Codex's rollout was handed over in",
                recorded.contains(TAKING_OVER),
            )
            .expect(
                "Voyager started again on Codex with a new conversation",
                started.is_some(),
            )
            .expect(
                "the model received the rules sentence and the approved text naming that transcript",
                reached.is_some(),
            )
            .observed("wanted", wanted)?
            .observed("transcripts", transcripts)
    })?;
    cases.check(native, Case::MissingTranscript, |native| {
        let (_, _, thread) = native
            .watch(ready)?
            .context("Voyager's Codex conversation never appeared")?;
        let rollouts = rollouts_of(&thread);
        for rollout in &rollouts {
            fs::remove_file(rollout)?;
        }
        let before = bound(native);
        let sessions = format!("{CODEX_CONFIG}/sessions");
        let status = format!(
            "Voyager is now on Claude, but Codex's transcript was not found under {sessions}."
        );
        switch(native, false)?;
        let drawn = native
            .screen_status("the transcript-not-found line in the status line", |label| {
                label == status
            })
            .ok();
        let started = native.watch(|native| voyager_on_claude(native, before.as_deref()))?;
        let words = started
            .as_ref()
            .map(|(_, words)| words.clone())
            .unwrap_or_default();
        let voyager = Voyager::bound(native, "voyager-agent-switch")?;
        let inspected = voyager.inspect(native)?;
        let fleet = inspected
            .layout()?
            .selected_fleet
            .context("Voyager's inspect names no selected Fleet")?;
        let renamed = voyager.workspace(
            native,
            inspected.version(),
            json!({"operation":"rename","target":{"kind":"fleet","id":fleet.0},"name":RENAMED}),
        )?;
        let tab = Target::name(&RenameTarget::Fleet { id: fleet });
        let kept = native.observe("the canvas drawn with the Fleet Voyager renamed", |seen| {
            (seen.label(&tab) == Some(RENAMED))
                .then(|| seen.label(&Target::STATUS).map(str::to_owned))
        })?;
        let cleared = if kept.is_some() {
            native.click(&Target::STATUS)?;
            native
                .observe("the status line without the not-found line", |seen| {
                    (seen.label(&Target::STATUS) != Some(status.as_str())).then_some(())
                })
                .is_ok()
        } else {
            false
        };
        Verdict::new()
            .expect(
                "the conversation had a rollout and it was removed",
                !rollouts.is_empty(),
            )
            .expect(
                "the status line on screen says Voyager is on Claude but Codex's transcript was not found, and where it looked",
                drawn.as_deref() == Some(status.as_str()),
            )
            .expect(
                "Voyager started again on Claude",
                started.is_some(),
            )
            .expect(
                "the switched Voyager renamed the selected Fleet",
                renamed.applied(),
            )
            .expect(
                "the not-found line is still on the status line when the canvas draws that rename",
                kept.as_deref() == Some(status.as_str()),
            )
            .expect(
                "a click in the window clears the not-found line",
                cleared,
            )
            .expect(
                "Claude's first message is the approved not-found text",
                app_word(&words)
                    == Some(format!("{APP}{}", missing_words("Codex", &thread, &sessions))),
            )
            .expect(
                "Claude was given no folder to read",
                added_folder(&words).is_none(),
            )
            .observed("status line", drawn)?
            .observed("status line at the rename", kept)?
            .observed("rename", renamed)?
            .observed("argv", words)
    })
}

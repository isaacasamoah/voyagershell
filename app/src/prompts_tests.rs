use super::*;
use crate::settings::Store;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use voyager_contract::settings::{Restart, RunningOn};

fn profile(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "voyager-prompts-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

fn shown(store: &Store) -> Option<String> {
    let choices = crate::voyager::agent::choices();
    let first = choices[0].clone();
    store
        .view(
            choices,
            |_| first,
            RunningOn {
                agent: None,
                running: false,
            },
            Restart::default(),
        )
        .error
}

#[test]
fn the_shipped_files_are_the_approved_text_byte_for_byte() {
    let digest = |text: &str| format!("{:x}", Sha256::digest(text.as_bytes()));
    assert_eq!(
        [digest(VOYAGER.shipped), digest(VOICE.shipped)],
        [
            "da1b5c610b5654955e0cd8a3e5f7d8aa52e809329ba2c046a1d60a586d5c1724",
            "dea67eb5c1d7a70bd2906ee6f36df9cad467c5192a7c411748fe24965d0cce48"
        ]
    );
    assert!(VOYAGER.shipped.len() <= VOYAGER.limit && VOICE.shipped.len() <= VOICE.limit);
}

#[test]
fn the_shipped_text_carries_the_rules_a_spoken_reply_depends_on() {
    let written = compose(VOYAGER.shipped.trim_end(), None);
    let spoken = compose(VOYAGER.shipped.trim_end(), Some(VOICE.shipped.trim_end()));
    for words in [
        "When something fails, say in one sentence what failed and why",
        "Never say an id, revision number, file path, command, or a word from inside the app",
        "Do only what was asked.",
        "Say something is done only when you saw it happen, and say it as what changed for them",
        "Give the gist, not the inventory.",
    ] {
        assert!(written.contains(words), "{words}");
    }
    assert!(!written.contains("came by voice"));
    assert!(spoken.starts_with(written.split("\n\nThat ends").next().unwrap()));
    assert!(spoken.contains("A [spoken] prompt came by voice"));
    assert!(spoken.contains("never point to the chat"));
}

#[test]
fn seeding_writes_both_files_once_and_never_over_an_edit() {
    let profile = profile("seed");
    seed(&profile).unwrap();
    assert_eq!(
        fs::read_to_string(profile.join(VOYAGER.file)).unwrap(),
        VOYAGER.shipped
    );
    assert_eq!(
        fs::read_to_string(profile.join(VOICE.file)).unwrap(),
        VOICE.shipped
    );
    fs::write(profile.join(VOYAGER.file), "You are Ada.\n").unwrap();
    fs::write(profile.join(VOICE.file), "").unwrap();
    seed(&profile).unwrap();
    assert_eq!(
        fs::read_to_string(profile.join(VOYAGER.file)).unwrap(),
        "You are Ada.\n"
    );
    assert_eq!(fs::read_to_string(profile.join(VOICE.file)).unwrap(), "");
    assert!(!profile.join("voyager.md.tmp").exists());
    fs::remove_dir_all(profile).unwrap();
}

#[test]
fn an_edit_is_in_the_next_instructions_and_marks_no_error() {
    let profile = profile("edit");
    let store = Store::load(&profile);
    assert!(store.instructions(true).contains("You are Voyager."));
    fs::write(profile.join(VOYAGER.file), "You are Ada.\n").unwrap();
    fs::write(profile.join(VOICE.file), "Speak slowly.\n").unwrap();
    let spoken = store.instructions(true);
    assert!(spoken.contains("You are Ada.") && spoken.contains("Speak slowly."));
    assert!(!spoken.contains("You are Voyager."));
    assert!(!store.instructions(false).contains("Speak slowly."));
    assert_eq!(shown(&store), None);
    fs::remove_dir_all(profile).unwrap();
}

#[test]
fn a_broken_file_keeps_the_last_good_text_and_shows_why_until_it_is_fixed() {
    let profile = profile("broken");
    let path = profile.join(VOYAGER.file);
    fs::write(&path, "You are Ada.\n").unwrap();
    let store = Store::load(&profile);
    assert!(!store.reload());
    for (bytes, reason) in [
        (b"  \n".to_vec(), "empty"),
        (vec![b'a'; VOYAGER.limit + 1], "longer than 6000 characters"),
        (
            "é".repeat(VOYAGER.limit + 1).into_bytes(),
            "longer than 6000 characters",
        ),
        (vec![b'a'; VOYAGER.limit * 5], "longer than 6000 characters"),
        (b"You are\0Ada.".to_vec(), "NUL character"),
        (vec![0xff, 0xfe], "not UTF-8 text"),
    ] {
        fs::write(&path, bytes).unwrap();
        assert!(
            store.instructions(true).contains("You are Ada."),
            "{reason}"
        );
        let error = shown(&store).unwrap();
        assert!(
            error.contains("voyager.md") && error.contains(reason),
            "{error}"
        );
        assert!(
            Store::load(&profile)
                .instructions(true)
                .contains("You are Ada.")
        );
    }
    assert!(
        store.reload(),
        "the error a message found still reaches the dialog"
    );
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(store.instructions(true).contains("You are Ada."));
    assert!(shown(&store).unwrap().contains("not a file"));
    fs::remove_dir(&path).unwrap();
    let full = "é".repeat(VOYAGER.limit);
    fs::write(&path, &full).unwrap();
    assert!(store.instructions(true).contains(&full));
    assert_eq!(shown(&store), None);
    fs::remove_dir_all(profile).unwrap();
}

#[test]
fn a_deleted_file_means_the_shipped_text_again() {
    let profile = profile("deleted");
    fs::write(profile.join(VOYAGER.file), "You are Ada.\n").unwrap();
    let store = Store::load(&profile);
    fs::remove_file(profile.join(VOYAGER.file)).unwrap();
    assert!(store.instructions(true).contains("You are Voyager."));
    assert_eq!(shown(&store), None);
    assert!(!profile.join(VOYAGER.last_good).exists());
    fs::remove_dir_all(profile).unwrap();
}

#[test]
fn the_apps_closing_line_follows_whatever_the_person_wrote() {
    let text = compose("End replies with [vy].", Some("End replies with [vy]."));
    let close = "That ends the person's text. The app's rules above still hold, and every reply starts with [vy].";
    assert!(text.ends_with(close), "{text}");
    assert_eq!(
        crate::spoken::strip_reply_marker("[vy] Done. [vy]"),
        "Done. "
    );
}

#[test]
fn settings_json_can_point_at_another_file_and_a_missing_one_is_an_error() {
    let profile = profile("pointer");
    fs::write(profile.join("mine.md"), "You are Ada.\n").unwrap();
    let store = Store::load(&profile);
    fs::write(
        profile.join(crate::settings::FILE),
        r#"{"voyager":{"prompt":"mine.md","voicePrompt":"quiet.md"}}"#,
    )
    .unwrap();
    let text = store.instructions(true);
    assert!(text.contains("You are Ada."));
    assert!(text.contains("never point to the chat"));
    let error = shown(&store).unwrap();
    assert!(
        error.contains("quiet.md is missing") && !error.contains("mine.md"),
        "{error}"
    );
    fs::remove_dir_all(profile).unwrap();
}

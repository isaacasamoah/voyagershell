use super::*;
use std::fs;
use std::path::PathBuf;
use voyager_contract::{VesselId, launch::Launch};

fn scratch(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("voyager-handoff-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn vessel(launch: Launch) -> Vessel {
    Vessel {
        id: VesselId(crate::workspace::VOYAGER_VESSEL.into()),
        type_id: "terminal".into(),
        cwd: "/work".into(),
        backend: None,
        configuration: None,
        start_pending: None,
        launch: Some(launch),
        shell_intent: None,
        adopted: false,
        handoff: None,
    }
}

fn claude_record(session: &str) -> Vessel {
    vessel(voyager::agent::agent().fresh(session))
}

fn codex_record(thread: Option<&str>) -> Vessel {
    let fresh = voyager::agent::named("codex").unwrap().fresh("ignored");
    match thread {
        Some(thread) => vessel(crate::voyager::agent::with_thread(&fresh, thread).unwrap()),
        None => vessel(fresh),
    }
}

fn write(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "{}\n").unwrap();
}

fn found(from: &str, id: &str, path: &str) -> Handoff {
    Handoff {
        from: from.into(),
        id: id.into(),
        transcript: Transcript::Found { path: path.into() },
    }
}

fn missing(from: &str, id: &str, looked_in: &str) -> Handoff {
    Handoff {
        from: from.into(),
        id: id.into(),
        transcript: Transcript::NotFound {
            looked_in: looked_in.into(),
        },
    }
}

#[test]
fn a_claude_record_hands_over_the_transcript_found_in_the_given_folder() {
    let config = scratch("claude-found");
    let file = config.join("projects/-work/s-1.jsonl");
    write(&file);
    assert_eq!(
        capture(&claude_record("s-1"), Some(&config)),
        Some(found("claude", "s-1", &file.to_string_lossy()))
    );
}

#[test]
fn a_codex_record_hands_over_its_rollout_found_in_the_given_folder() {
    let config = scratch("codex-found");
    let file = config.join("sessions/2026/12/05/rollout-2026-12-05T10-00-00-th-1.jsonl");
    write(&file);
    assert_eq!(
        capture(&codex_record(Some("th-1")), Some(&config)),
        Some(found("codex", "th-1", &file.to_string_lossy()))
    );
}

#[test]
fn a_transcript_that_is_not_there_is_handed_over_as_not_found_with_the_folder_searched() {
    let config = scratch("claude-missing");
    assert_eq!(
        capture(&claude_record("s-1"), Some(&config)),
        Some(missing(
            "claude",
            "s-1",
            &config.join("projects").to_string_lossy()
        ))
    );
    assert_eq!(
        capture(&codex_record(Some("th-1")), Some(&config)),
        Some(missing(
            "codex",
            "th-1",
            &config.join("sessions").to_string_lossy()
        ))
    );
}

#[test]
fn a_record_with_no_conversation_hands_over_nothing() {
    let config = scratch("threadless");
    assert_eq!(capture(&codex_record(None), Some(&config)), None);
}

#[test]
fn a_folder_that_cannot_be_located_is_said_in_the_handoff_not_guessed() {
    let handoff = capture(&claude_record("s-1"), None).unwrap();
    assert_eq!(
        handoff.transcript,
        Transcript::NotFound {
            looked_in: HOME_UNSET.into()
        }
    );
}

#[test]
fn a_handoff_whose_first_start_never_confirmed_is_carried_to_the_next_agent_unchanged() {
    let config = scratch("carried");
    let mut old = claude_record("s-2");
    old.handoff = Some(found("codex", "th-1", "/scratch/rollout.jsonl"));
    assert_eq!(
        capture(&old, Some(&config)),
        Some(found("codex", "th-1", "/scratch/rollout.jsonl"))
    );
}

#[test]
fn the_found_words_are_the_approved_text() {
    assert_eq!(
        words(&found("claude", "s-1", "/scratch/projects/-w/s-1.jsonl")),
        "You are taking over as Voyager from Claude. Your conversation with the person so far is in Claude's transcript at /scratch/projects/-w/s-1.jsonl. Read it, newest messages last, and carry on from where it ends. Reply with only [vy] ready."
    );
    assert_eq!(
        words(&found("codex", "th-1", "/scratch/rollout.jsonl")),
        "You are taking over as Voyager from Codex. Your conversation with the person so far is in Codex's transcript at /scratch/rollout.jsonl. Read it, newest messages last, and carry on from where it ends. Reply with only [vy] ready."
    );
}

#[test]
fn the_not_found_words_and_status_line_are_the_approved_text() {
    let handoff = missing("codex", "th-1", "/scratch/sessions");
    assert_eq!(
        words(&handoff),
        "You are taking over as Voyager from Codex. Codex's transcript of your conversation with the person (th-1) was not found under /scratch/sessions, so you start without it. In your first reply to the person, say in one sentence that you could not read the earlier conversation. Reply with only [vy] ready."
    );
    assert_eq!(
        status(&handoff, "Claude").as_deref(),
        Some(
            "Voyager is now on Claude, but Codex's transcript was not found under /scratch/sessions."
        )
    );
}

#[test]
fn a_found_transcript_has_no_status_line() {
    assert_eq!(status(&found("claude", "s-1", "/p"), "Codex"), None);
}

#[test]
fn the_codex_first_message_keeps_the_rules_sentence_and_is_an_app_message() {
    assert_eq!(
        first_message(None),
        "[app] Voyager's rules and skills are in your developer instructions. Reply with only [vy] ready."
    );
    let handed = first_message(Some(&found("claude", "s-1", "/p/s-1.jsonl")));
    assert_eq!(
        handed,
        "[app] Voyager's rules and skills are in your developer instructions. You are taking over as Voyager from Claude. Your conversation with the person so far is in Claude's transcript at /p/s-1.jsonl. Read it, newest messages last, and carry on from where it ends. Reply with only [vy] ready."
    );
    assert!(crate::spoken::is_app(&handed));
}

fn claude_words(resume: bool, handoff: Option<&Handoff>) -> Vec<String> {
    voyager::agent::agent().command(
        vec!["claude".into()],
        "s-9",
        resume,
        None,
        handoff.map(super::opening).as_ref(),
        "",
    )
}

const VARIADIC: [&str; 3] = ["--add-dir", "--disallowedTools", "--allowedTools"];

fn prompts(words: &[String]) -> Vec<&str> {
    let mut found = Vec::new();
    let mut variadic = false;
    let mut takes_value = false;
    let mut rest = words.iter().skip(1);
    while let Some(word) = rest.next() {
        if word == "--" {
            found.extend(rest.map(String::as_str));
            break;
        }
        if word.starts_with('-') {
            let name = word.split('=').next().unwrap_or(word);
            variadic = !word.contains('=') && VARIADIC.contains(&name);
            takes_value = !word.contains('=') && !variadic;
        } else if takes_value {
            takes_value = false;
        } else if !variadic {
            found.push(word.as_str());
        }
    }
    found
}

#[test]
fn a_claude_handoff_start_carries_the_folder_and_the_message_as_its_prompt() {
    let handoff = found(
        "codex",
        "th-1",
        "/scratch/sessions/2026/12/05/rollout-th-1.jsonl",
    );
    let words = claude_words(false, Some(&handoff));
    let message = crate::spoken::app_prompt(&super::words(&handoff));
    assert!(words.contains(&"--add-dir=/scratch/sessions/2026/12/05".to_owned()));
    assert!(!words.iter().any(|word| word == "--add-dir"));
    assert_eq!(prompts(&words), [message.as_str()]);
    assert_eq!(words.last(), Some(&message));
}

#[test]
fn a_prompt_after_a_spaced_add_dir_would_be_swallowed_as_a_folder() {
    let swallowed: Vec<String> = ["claude", "--add-dir", "/scratch/folder", "[app] take over"]
        .map(String::from)
        .to_vec();
    assert!(prompts(&swallowed).is_empty());
    let kept: Vec<String> = [
        "claude",
        "--add-dir=/scratch/folder",
        "--",
        "[app] take over",
    ]
    .map(String::from)
    .to_vec();
    assert_eq!(prompts(&kept), ["[app] take over"]);
}

#[test]
fn a_claude_resume_carries_neither_the_folder_nor_the_message() {
    let handoff = found("codex", "th-1", "/scratch/rollout-th-1.jsonl");
    assert_eq!(claude_words(true, Some(&handoff)), claude_words(true, None));
}

#[test]
fn a_claude_start_without_a_handoff_is_unchanged() {
    let words = claude_words(false, None);
    assert!(!words.iter().any(|word| word == "--add-dir"));
    assert!(!words.iter().any(|word| crate::spoken::is_app(word)));
    assert!(prompts(&words).is_empty());
}

#[test]
fn a_claude_not_found_start_sends_the_message_and_adds_no_folder() {
    let handoff = missing("codex", "th-1", "/scratch/sessions");
    let words = claude_words(false, Some(&handoff));
    assert!(!words.iter().any(|word| word.starts_with("--add-dir")));
    let message = crate::spoken::app_prompt(&super::words(&handoff));
    assert_eq!(prompts(&words), [message.as_str()]);
}

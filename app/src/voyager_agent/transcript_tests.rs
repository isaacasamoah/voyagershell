use super::claude::{self, ClaudeCode};
use super::codex::{self, CodexCli};
use super::contract::Agent;
use super::transcript::Lookup;
use std::ffi::OsString;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

fn scratch(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("voyager-transcripts-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn write(path: &Path, age: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "{}\n").unwrap();
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 - age))
        .unwrap();
}

#[test]
fn a_claude_transcript_is_found_under_the_configured_folder() {
    let config = scratch("claude-found");
    let file = config.join("projects/-work-here/abc-123.jsonl");
    write(&file, 0);
    write(&config.join("projects/-work-here/other.jsonl"), 0);
    assert_eq!(
        ClaudeCode.transcript(&config, "abc-123"),
        Lookup::Found(file)
    );
}

#[test]
fn a_missing_claude_transcript_names_the_folder_that_was_searched() {
    let config = scratch("claude-missing");
    write(&config.join("projects/-work-here/other.jsonl"), 0);
    assert_eq!(
        ClaudeCode.transcript(&config, "abc-123"),
        Lookup::NotFound {
            looked_in: config.join("projects")
        }
    );
    assert_eq!(
        ClaudeCode.transcript(&scratch("claude-empty"), "abc-123"),
        Lookup::NotFound {
            looked_in: scratch("claude-empty").join("projects")
        }
    );
}

#[test]
fn the_newest_of_two_claude_transcripts_with_one_id_is_taken() {
    let config = scratch("claude-two");
    let old = config.join("projects/-old/abc-123.jsonl");
    let new = config.join("projects/-new/abc-123.jsonl");
    write(&old, 500);
    write(&new, 10);
    assert_eq!(
        ClaudeCode.transcript(&config, "abc-123"),
        Lookup::Found(new)
    );
}

#[test]
fn a_codex_rollout_is_found_by_its_thread_id_under_the_configured_folder() {
    let config = scratch("codex-found");
    let file = config.join("sessions/2026/12/05/rollout-2026-12-05T10-00-00-thread-1.jsonl");
    write(&file, 0);
    write(
        &config.join("sessions/2026/12/05/rollout-2026-12-05T10-00-00-thread-10.jsonl"),
        0,
    );
    assert_eq!(
        CodexCli.transcript(&config, "thread-1"),
        Lookup::Found(file)
    );
}

#[test]
fn a_missing_codex_rollout_names_the_folder_that_was_searched() {
    let config = scratch("codex-missing");
    write(
        &config.join("sessions/2026/12/05/rollout-2026-12-05T10-00-00-thread-2.jsonl"),
        0,
    );
    write(
        &config.join("sessions/2026/12/05/not-a-rollout-thread-1.jsonl"),
        0,
    );
    assert_eq!(
        CodexCli.transcript(&config, "thread-1"),
        Lookup::NotFound {
            looked_in: config.join("sessions")
        }
    );
}

#[test]
fn the_newest_of_two_codex_rollouts_with_one_id_is_taken() {
    let config = scratch("codex-two");
    let old = config.join("sessions/2026/11/30/rollout-2026-11-30T09-00-00-thread-1.jsonl");
    let new = config.join("sessions/2026/12/05/rollout-2026-12-05T10-00-00-thread-1.jsonl");
    write(&old, 500);
    write(&new, 10);
    assert_eq!(CodexCli.transcript(&config, "thread-1"), Lookup::Found(new));
}

#[test]
fn an_id_that_is_not_a_plain_name_finds_nothing() {
    let config = scratch("odd-ids");
    write(&config.join("projects/-work/secret.jsonl"), 0);
    write(&config.join("secret.jsonl"), 0);
    for id in ["", "../secret", "a/b", "..", "*", "a b"] {
        assert!(matches!(
            ClaudeCode.transcript(&config.join("projects/-work"), id),
            Lookup::NotFound { .. }
        ));
        assert!(matches!(
            ClaudeCode.transcript(&config, id),
            Lookup::NotFound { .. }
        ));
        assert!(matches!(
            CodexCli.transcript(&config, id),
            Lookup::NotFound { .. }
        ));
    }
}

#[test]
fn a_lookup_reads_only_the_folder_it_is_given_and_never_a_decoy_home() {
    let home = scratch("decoy-home");
    let decoy_claude = home.join(".claude/projects/-work/abc-123.jsonl");
    let decoy_codex =
        home.join(".codex/sessions/2026/12/05/rollout-2026-12-05T10-00-00-thread-1.jsonl");
    write(&decoy_claude, 0);
    write(&decoy_codex, 0);
    let configured = scratch("decoy-configured");
    assert_eq!(
        ClaudeCode.transcript(&configured, "abc-123"),
        Lookup::NotFound {
            looked_in: configured.join("projects")
        }
    );
    assert_eq!(
        CodexCli.transcript(&configured, "thread-1"),
        Lookup::NotFound {
            looked_in: configured.join("sessions")
        }
    );
    assert_eq!(
        ClaudeCode.transcript(&home.join(".claude"), "abc-123"),
        Lookup::Found(decoy_claude)
    );
    assert_eq!(
        CodexCli.transcript(&home.join(".codex"), "thread-1"),
        Lookup::Found(decoy_codex)
    );
}

#[test]
fn the_config_folder_is_the_variable_when_set_else_the_agents_folder_under_home() {
    let some = |text: &str| Some(OsString::from(text));
    assert_eq!(
        claude::config_in(some("/scratch/c"), some("/h")),
        Some(PathBuf::from("/scratch/c"))
    );
    assert_eq!(
        claude::config_in(None, some("/h")),
        Some(PathBuf::from("/h/.claude"))
    );
    assert_eq!(
        claude::config_in(some(""), some("/h")),
        Some(PathBuf::from("/h/.claude"))
    );
    assert_eq!(claude::config_in(None, None), None);
    assert_eq!(
        codex::config_in(some("/scratch/x"), some("/h")),
        Some(PathBuf::from("/scratch/x"))
    );
    assert_eq!(
        codex::config_in(None, some("/h")),
        Some(PathBuf::from("/h/.codex"))
    );
    assert_eq!(codex::config_in(None, None), None);
}

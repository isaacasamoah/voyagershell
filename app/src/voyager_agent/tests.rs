use super::*;
use std::path::Path;
use voyager_principles::serves;

#[test]
fn the_launch_settings_carry_one_sync_focus_hook_and_three_async_reply_hooks() {
    let settings = settings_argument(&agent().command(
        Vec::new(),
        "s1",
        false,
        Some(Path::new("/opt/it's/voyager")),
        None,
        "",
    ));
    let hooks = &settings["hooks"];
    assert_eq!(hooks.as_object().unwrap().len(), 5);
    let command = |event: &str| hooks[event][0]["hooks"][0].clone();
    assert!(command("UserPromptSubmit").get("async").is_none());
    assert!(
        command("UserPromptSubmit")["command"]
            .as_str()
            .unwrap()
            .ends_with(" focus --hook claude")
    );
    for event in ["MessageDisplay", "Stop", "StopFailure"] {
        assert_eq!(command(event)["async"], true, "{event}");
        assert!(
            command(event)["command"]
                .as_str()
                .unwrap()
                .ends_with(" reply --hook claude"),
            "{event}"
        );
    }
}

fn settings_argument(words: &[String]) -> serde_json::Value {
    let at = words.iter().position(|word| word == "--settings").unwrap();
    assert_eq!(words.iter().filter(|word| *word == "--settings").count(), 1);
    serde_json::from_str(&words[at + 1]).unwrap()
}

#[test]
fn the_voyager_launch_carries_the_spoken_rule_beside_its_identity() {
    let words = agent().command(Vec::new(), "session-1", false, None, None, "own words");
    let at = words
        .iter()
        .position(|word| word == "--append-system-prompt")
        .unwrap();
    assert_eq!(words[at + 1], format!("{}\nown words", rules()));
    assert_eq!(
        words
            .iter()
            .filter(|word| *word == "--append-system-prompt")
            .count(),
        1
    );
}

#[test]
fn the_launch_always_carries_the_background_env_and_adds_hooks_only_with_a_command() {
    let known = settings_argument(&agent().command(
        Vec::new(),
        "s1",
        false,
        Some(Path::new("/opt/voyager")),
        None,
        "",
    ));
    assert_eq!(known["env"]["VOYAGER_BACKGROUND"], "1");
    assert_eq!(known["hooks"].as_object().unwrap().len(), 5);
    let unknown = settings_argument(&agent().command(Vec::new(), "s1", true, None, None, ""));
    assert_eq!(unknown["env"]["VOYAGER_BACKGROUND"], "1");
    assert!(unknown.get("hooks").is_none());
}

#[test]
fn the_launch_removes_the_task_tools_on_a_fresh_start_and_a_resume() {
    for resume in [false, true] {
        let words = agent().command(Vec::new(), "s1", resume, None, None, "");
        let at = words
            .iter()
            .position(|word| word == "--disallowedTools")
            .unwrap();
        assert_eq!(
            words[at + 1].split(',').collect::<Vec<_>>(),
            [
                "TaskCreate",
                "TaskUpdate",
                "TaskList",
                "TaskGet",
                "TodoWrite"
            ]
        );
        assert_eq!(
            words
                .iter()
                .filter(|word| *word == "--disallowedTools")
                .count(),
            1
        );
    }
}

#[test]
fn the_background_env_stays_out_of_argv_so_the_session_is_still_recognised() {
    for command in [None, Some(Path::new("/opt/voyager"))] {
        let words = agent().command(Vec::new(), "s1", false, command, None, "");
        let value_of = |flag: &str| words.iter().position(|word| word == flag).unwrap() + 1;
        let (settings_at, prompt_at) = (value_of("--settings"), value_of("--append-system-prompt"));
        assert!(
            words
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != settings_at && *index != prompt_at)
                .all(|(_, word)| !word.contains("VOYAGER_BACKGROUND"))
        );
        let mut argv = vec!["claude".to_owned()];
        argv.extend(words);
        let terminal: crate::core_shapes::Terminal = serde_json::from_value(serde_json::json!({
            "address":"t1", "labels":{}, "argv":argv, "cwd":"/work",
            "state":"live", "created_ms":0, "screen":"exact", "cols":80, "rows":24
        }))
        .unwrap();
        assert!(agent().runs(&terminal, "s1"));
    }
}

#[test]
fn the_identity_sends_voyager_to_its_skill_and_asks_for_the_reply_marker_once() {
    let words = agent().command(Vec::new(), "s1", false, None, None, "");
    let at = words
        .iter()
        .position(|word| word == "--append-system-prompt")
        .unwrap();
    let prompt = &words[at + 1];
    assert!(prompt.contains("Run voyager --skill to learn the commands"));
    assert_eq!(prompt.matches(crate::spoken::REPLY_MARKER).count(), 2);
    assert!(prompt.contains(&crate::spoken::reply_rule()));
}

#[test]
fn the_identity_names_the_background_session_its_marker_and_that_the_marker_replaces_others() {
    let words = agent().command(Vec::new(), "s1", true, None, None, "");
    let at = words
        .iter()
        .position(|word| word == "--append-system-prompt")
        .unwrap();
    let prompt = &words[at + 1];
    assert!(prompt.contains(
        "This is the app's background Voyager session, which runs with VOYAGER_BACKGROUND=1."
    ));
    assert!(prompt.contains("Your reply marker is [vy]"));
    assert!(prompt.contains("replaces any other reply marker your instructions name"));
    assert!(!prompt.to_lowercase().contains("oru"));
}

#[test]
fn both_launch_lines_carry_one_sync_skills_hook_at_session_start() {
    for resume in [false, true] {
        let known = settings_argument(&agent().command(
            Vec::new(),
            "s1",
            resume,
            Some(Path::new("/opt/it's/voyager")),
            None,
            "",
        ));
        let start = &known["hooks"]["SessionStart"];
        assert_eq!(start.as_array().unwrap().len(), 1);
        assert!(start[0].get("matcher").is_none());
        let command = &start[0]["hooks"][0];
        assert!(command.get("async").is_none());
        assert_eq!(
            command["command"],
            r#"'/opt/it'\''s/voyager' skills --hook claude"#
        );
    }
}

#[test]
fn only_the_claude_hook_flag_is_taken() {
    let words = |list: &[&str]| list.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    use super::hook;
    assert_eq!(
        hook(&words(&["focus", "--hook", "claude"]), String::new, |_| {
            None
        }),
        Some(Hooked::Printed(String::new()))
    );
    assert_eq!(
        hook(&words(&["focus", "--hook", "other"]), String::new, |_| None),
        None
    );
    assert_eq!(hook(&words(&["focus"]), String::new, |_| None), None);
}

#[test]
fn only_the_claude_skills_hook_flag_is_taken() {
    let words = |list: &[&str]| list.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    use super::hook;
    assert!(matches!(
        hook(&words(&["skills", "--hook", "claude"]), String::new, |_| {
            None
        }),
        Some(Hooked::Printed(output)) if output.contains("SessionStart")
    ));
    assert_eq!(
        hook(&words(&["skills", "--hook", "codex"]), String::new, |_| {
            None
        }),
        None
    );
}

#[test]
fn only_the_claude_reply_flag_is_taken() {
    let words = |list: &[&str]| list.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    use super::hook;
    assert_eq!(
        hook(&words(&["reply", "--hook", "claude"]), String::new, |_| {
            None
        }),
        Some(Hooked::Silent)
    );
    assert_eq!(
        hook(&words(&["reply", "--hook", "other"]), String::new, |_| None),
        None
    );
    assert_eq!(hook(&words(&["reply"]), String::new, |_| None), None);
}

fn allowed(words: &[String]) -> Vec<String> {
    let settings = settings_argument(words);
    assert_eq!(
        settings["permissions"].as_object().unwrap().len(),
        1,
        "the launch only allows, it never denies, asks or changes the mode"
    );
    serde_json::from_value(settings["permissions"]["allow"].clone()).unwrap()
}

#[test]
fn the_launch_allows_the_voyager_command_by_its_bare_name_and_its_installed_path_only() {
    let installed = Path::new("/home/friend/.local/share/voyagershell/current/voyager");
    for resume in [false, true] {
        let words = agent().command(Vec::new(), "s1", resume, Some(installed), None, "");
        assert_eq!(
            allowed(&words),
            [
                "Bash(voyager *)",
                "Bash(/home/friend/.local/share/voyagershell/current/voyager *)"
            ]
        );
    }
}

#[test]
fn a_launch_with_no_known_command_path_allows_only_the_bare_voyager_command() {
    let words = agent().command(Vec::new(), "s1", false, None, None, "");
    assert_eq!(allowed(&words), ["Bash(voyager *)"]);
}

#[test]
fn the_launch_grants_no_other_permission_flag() {
    let words = agent().command(
        Vec::new(),
        "s1",
        false,
        Some(Path::new("/opt/voyager")),
        None,
        "",
    );
    for flag in [
        "--allowedTools",
        "--allowed-tools",
        "--permission-mode",
        "--dangerously-skip-permissions",
    ] {
        assert!(
            !words.iter().any(|word| word.starts_with(flag)),
            "{flag} in {words:?}"
        );
    }
}

serves!(
    Principle::AuthorityIsThePersons,
    a_launch_with_no_known_command_path_allows_only_the_bare_voyager_command,
    the_launch_allows_the_voyager_command_by_its_bare_name_and_its_installed_path_only,
    the_launch_grants_no_other_permission_flag
);
serves!(
    Principle::VoiceIsThePersons,
    both_launch_lines_carry_one_sync_skills_hook_at_session_start
);

use super::claude::Claude;
use super::*;
use std::path::Path;
use std::sync::Mutex;

struct Recorded {
    readings: Mutex<Vec<Standing>>,
    written: Mutex<Vec<&'static str>>,
}

impl Recorded {
    fn reading(readings: &[Standing]) -> Claude<Self> {
        Claude(Self {
            readings: Mutex::new(readings.iter().rev().copied().collect()),
            written: Mutex::default(),
        })
    }
}

impl Terminal for Recorded {
    fn standing(&self) -> Standing {
        self.written.lock().unwrap().push("read");
        self.readings
            .lock()
            .unwrap()
            .pop()
            .unwrap_or(Standing::Idle)
    }
    fn say(&self, _: &str) -> Result<(), SendFailure> {
        self.written.lock().unwrap().push("say");
        Ok(())
    }
    fn interrupt(&self) -> Option<String> {
        self.written.lock().unwrap().push("escape");
        Some("stopped".into())
    }
}

#[test]
fn a_rest_after_the_first_turn_ended_is_sent_whole_with_no_read_and_no_escape() {
    let voyager = Recorded::reading(&[]);
    assert_eq!(voyager.prepare_rest(FirstPart::Ended), Ok(Prepared::Whole));
    assert!(voyager.0.written.lock().unwrap().is_empty());
}

#[test]
fn a_running_first_turn_is_interrupted_once_after_one_read() {
    for standing in [Standing::Working, Standing::Idle, Standing::NotRunning] {
        let voyager = Recorded::reading(&[standing]);
        assert_eq!(
            voyager.prepare_rest(FirstPart::Running),
            Ok(Prepared::Interrupted("stopped".into())),
            "{standing:?}"
        );
        assert_eq!(*voyager.0.written.lock().unwrap(), ["read", "escape"]);
    }
}

#[test]
fn a_voyager_waiting_for_a_permission_gets_no_escape() {
    let voyager = Recorded::reading(&[Standing::Blocked]);
    assert_eq!(voyager.prepare_rest(FirstPart::Running), Err(Blocked));
    assert_eq!(*voyager.0.written.lock().unwrap(), ["read"]);
}

#[test]
fn an_unknown_standing_is_read_once_more_before_the_escape() {
    let voyager = Recorded::reading(&[Standing::Unknown, Standing::Blocked]);
    assert_eq!(voyager.prepare_rest(FirstPart::Running), Err(Blocked));
    assert_eq!(*voyager.0.written.lock().unwrap(), ["read", "read"]);
    let voyager = Recorded::reading(&[Standing::Unknown, Standing::Unknown]);
    assert_eq!(
        voyager.prepare_rest(FirstPart::Running),
        Ok(Prepared::Interrupted("stopped".into()))
    );
    assert_eq!(
        *voyager.0.written.lock().unwrap(),
        ["read", "read", "escape"]
    );
}

const KINDS: [(&str, Phrase); 7] = [
    ("blocked", Phrase::NeedsYou),
    ("not_found", Phrase::Gone),
    ("finished", Phrase::Gone),
    ("busy", Phrase::Busy),
    ("disconnected", Phrase::Disconnected),
    ("conflict", Phrase::NotRunning),
    ("anything_else", Phrase::NotRunning),
];

fn rejected(kind: &str, message: &str) -> ProgramError {
    ProgramError::Rejected {
        kind: kind.into(),
        message: message.into(),
    }
}

fn names_a_terminal(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    chars.windows(2).enumerate().any(|(at, pair)| {
        pair[0].eq_ignore_ascii_case(&'t')
            && pair[1].is_ascii_digit()
            && (at == 0 || !chars[at - 1].is_alphanumeric())
    })
}

#[test]
fn a_live_program_that_reports_nothing_is_unknown_and_the_idle_words_are_idle() {
    assert_eq!(standing_of(true, None), Standing::Unknown);
    for state in ["idle", "done", "error"] {
        assert_eq!(standing_of(true, Some(state)), Standing::Idle, "{state}");
    }
}

#[test]
fn working_and_blocked_are_read_from_the_programs_own_report() {
    assert_eq!(standing_of(true, Some("working")), Standing::Working);
    assert_eq!(standing_of(true, Some("blocked")), Standing::Blocked);
}

#[test]
fn a_program_that_is_gone_is_not_running_whatever_it_last_said() {
    assert_eq!(standing_of(false, Some("working")), Standing::NotRunning);
    assert_eq!(standing_of(false, None), Standing::NotRunning);
}

#[test]
fn a_failed_read_of_core_is_unknown_and_never_not_running() {
    let lost = ProgramError::Uncertain("Core did not answer".into());
    assert_eq!(standing_from(Err(lost)), Standing::Unknown);
    let refused = ProgramError::Rejected {
        kind: "not_found".into(),
        message: "no such program".into(),
    };
    assert_eq!(standing_from(Err(refused)), Standing::Unknown);
}

#[test]
fn a_refusal_from_core_is_known_and_an_unconfirmed_send_is_not() {
    let known = failure_of(&rejected("not_found", "no such terminal"));
    assert!(known.refused);
    assert_eq!(known.reason, "Not sent. Voyager isn't running.");
    let lost = failure_of(&ProgramError::Uncertain("no answer".into()));
    assert!(!lost.refused);
    assert_eq!(
        lost.reason,
        "I can't tell whether that reached Voyager, so I didn't send it again."
    );
}

#[test]
fn a_program_core_reports_ended_or_gone_is_not_running() {
    for state in [None, Some("done"), Some("working")] {
        let ended = standing_from(Ok(ProgramReply::Status {
            live: false,
            state: state.map(str::to_owned),
        }));
        assert_eq!(ended, Standing::NotRunning);
    }
}

#[test]
fn an_unclear_answer_is_unknown() {
    assert_eq!(
        standing_from(Ok(ProgramReply::Status {
            live: true,
            state: Some("starting".into())
        })),
        Standing::Unknown
    );
    assert_eq!(standing_from(Ok(ProgramReply::Sent)), Standing::Unknown);
    assert_eq!(
        standing_from(Ok(ProgramReply::Live(true))),
        Standing::Unknown
    );
}

#[test]
fn only_an_answer_that_says_not_working_counts_as_idle() {
    let said = |live, state: Option<&str>| {
        standing_from(Ok(ProgramReply::Status {
            live,
            state: state.map(str::to_owned),
        }))
    };
    assert_eq!(said(true, Some("done")), Standing::Idle);
    assert_eq!(said(true, None), Standing::Unknown);
    assert_eq!(said(false, None), Standing::NotRunning);
    assert_eq!(said(true, Some("working")), Standing::Working);
}

#[test]
fn each_refusal_kind_gets_the_note_that_matches_its_spoken_line() {
    let notes = [
        ("blocked", "Not sent. Voyager needs you on Home first."),
        ("not_found", "Not sent. Voyager isn't running."),
        ("finished", "Not sent. Voyager isn't running."),
        (
            "busy",
            "Not sent. Voyager can't take that right now. Try again in a moment.",
        ),
        (
            "disconnected",
            "Not sent. I lost the connection to Voyager.",
        ),
        ("conflict", "Not sent. I couldn't pass that to Voyager."),
        (
            "anything_else",
            "Not sent. I couldn't pass that to Voyager.",
        ),
    ];
    for (kind, note) in notes {
        assert_eq!(refusal(&rejected(kind, "Core's own words")), note, "{kind}");
    }
    for (kind, phrase) in KINDS {
        assert_eq!(failure_of(&rejected(kind, "x")).phrase, phrase, "{kind}");
        assert!(
            refusal(&rejected(kind, "x")).ends_with(phrase.words()),
            "{kind}"
        );
    }
}

#[test]
fn a_lost_or_uncertain_send_never_says_not_sent() {
    let lost = [
        ProgramError::Uncertain("Core result unconfirmed".into()),
        ProgramError::Uncertain("Core cancelled: send cancelled before typing".into()),
        ProgramError::Uncertain("Core internal: cannot save terminals".into()),
        rejected("unavailable", "registry persistence timed out"),
        rejected("unavailable", "t1 is still starting"),
    ];
    for error in &lost {
        let failure = failure_of(error);
        assert!(!failure.refused, "{error:?}");
        assert!(!failure.reason.contains("Not sent"), "{error:?}");
        assert_eq!(failure.reason, Phrase::Unconfirmed.words(), "{error:?}");
        assert_eq!(failure.phrase, Phrase::Unconfirmed, "{error:?}");
    }
}

#[test]
fn no_chat_note_carries_a_terminal_address_or_core_text() {
    let raw = "Not sent. t1 is blocked (waiting)";
    let mut errors: Vec<ProgramError> = KINDS.iter().map(|(kind, _)| rejected(kind, raw)).collect();
    errors.push(ProgramError::Uncertain(format!("Core blocked: {raw}")));
    for error in &errors {
        let note = refusal(error);
        assert!(!names_a_terminal(&note), "{note}");
        assert!(!note.contains("t1") && !note.contains("waiting"), "{note}");
        assert!(!note.contains("Core"), "{note}");
        assert!(!failure_of(error).reason.contains("(waiting)"), "{note}");
    }
    assert!(names_a_terminal("Not sent. t1 is blocked"));
    assert!(!names_a_terminal("Voyager can't take that right now."));
}

#[test]
fn the_launch_settings_carry_one_sync_focus_hook_and_three_async_reply_hooks() {
    let settings =
        settings_argument(&agent().arguments("s1", false, Some(Path::new("/opt/it's/voyager"))));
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
    let words = agent().arguments("session-1", false, None);
    let at = words
        .iter()
        .position(|word| word == "--append-system-prompt")
        .unwrap();
    assert_eq!(words[at + 1], crate::voyager_adapter::rules());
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
    let known = settings_argument(&agent().arguments("s1", false, Some(Path::new("/opt/voyager"))));
    assert_eq!(known["env"]["VOYAGER_BACKGROUND"], "1");
    assert_eq!(known["hooks"].as_object().unwrap().len(), 5);
    let unknown = settings_argument(&agent().arguments("s1", true, None));
    assert_eq!(unknown["env"]["VOYAGER_BACKGROUND"], "1");
    assert!(unknown.get("hooks").is_none());
}

#[test]
fn the_launch_removes_the_task_tools_on_a_fresh_start_and_a_resume() {
    for resume in [false, true] {
        let words = agent().arguments("s1", resume, None);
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
        let words = agent().arguments("s1", false, command);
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
    let words = agent().arguments("s1", false, None);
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
    let words = agent().arguments("s1", true, None);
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
        let known = settings_argument(&agent().arguments(
            "s1",
            resume,
            Some(Path::new("/opt/it's/voyager")),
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

use super::*;
use serde_json::json;

fn terminal(argv: &[&str], labels: Value, state: &str) -> Terminal {
    serde_json::from_value(json!({
        "address":"t9", "labels":labels, "argv":argv, "cwd":"/work",
        "state":state, "created_ms":0, "screen":"exact", "cols":80, "rows":24
    }))
    .unwrap()
}

fn vessel(launch: Launch) -> Vessel {
    Vessel {
        id: voyager_contract::VesselId(crate::workspace::VOYAGER_VESSEL.into()),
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

#[test]
fn a_fresh_record_names_the_socket_and_gains_the_thread_once_it_exists() {
    let fresh = CodexCli.fresh("ignored");
    assert!(CodexCli.owns(&fresh));
    assert_eq!(CodexCli.session(&vessel(fresh.clone())), None);
    let socket = socket_of(&fresh).unwrap();
    assert!(socket.ends_with("voyager-codex-voyager.sock"));
    assert!(socket.to_string_lossy().len() < 108);
    let recorded = with_thread(&fresh, "th-1").unwrap();
    assert_eq!(CodexCli.session(&vessel(recorded.clone())), Some("th-1"));
    assert_eq!(socket_of(&recorded), Some(socket));
}

#[test]
fn the_screen_resumes_the_thread_on_the_server_socket_without_the_entry_flags() {
    let argv = CodexCli.command(
        vec![
            "/bin/codex".into(),
            "--no-daemon".into(),
            "--model".into(),
            "m".into(),
        ],
        "th-1",
        true,
        None,
        None,
        "",
    );
    assert_eq!(&argv[..3], ["/bin/codex", "resume", "th-1"]);
    assert_eq!(argv[3], "--remote");
    assert!(argv[4].starts_with("unix://"));
    assert!(
        !argv
            .iter()
            .any(|word| word == "--no-daemon" || word == "--model")
    );
}

#[test]
fn only_a_live_screen_of_the_same_thread_on_a_remote_counts_as_running() {
    let argv = CodexCli.command(vec!["/bin/codex".into()], "th-1", true, None, None, "");
    let words: Vec<&str> = argv.iter().map(String::as_str).collect();
    assert!(CodexCli.runs(&terminal(&words, json!({}), "live"), "th-1"));
    assert!(!CodexCli.runs(&terminal(&words, json!({}), "finished"), "th-1"));
    assert!(!CodexCli.runs(&terminal(&words, json!({}), "live"), "th-2"));
    assert!(!CodexCli.runs(
        &terminal(&["/bin/codex", "resume", "th-1"], json!({}), "live"),
        "th-1"
    ));
    assert!(!CodexCli.runs(
        &terminal(
            &["/bin/claude", "resume", "th-1", "--remote", "unix:///x"],
            json!({}),
            "live"
        ),
        "th-1"
    ));
}

#[test]
fn the_server_drops_api_keys_and_is_known_by_label_argv_and_socket() {
    let record = vessel(with_thread(&CodexCli.fresh(""), "th-1").unwrap());
    let server = CodexCli.server(&record).unwrap();
    assert_eq!(server.argv[0], "env");
    for key in ["OPENAI_API_KEY", "CODEX_API_KEY"] {
        assert!(
            server.argv.windows(2).any(|pair| pair == ["-u", key]),
            "{key}"
        );
    }
    assert!(server.argv.contains(&"VOYAGER_BACKGROUND=1".to_owned()));
    assert!(
        server
            .argv
            .windows(3)
            .any(|three| three[0] == "app-server" && three[1] == "--listen")
    );
    assert_eq!(server.label, (SERVER_LABEL.into(), "voyager".into()));
    let argv: Vec<&str> = server.argv.iter().map(String::as_str).collect();
    let labelled = json!({SERVER_LABEL: "voyager"});
    assert!(serves(&terminal(&argv, labelled.clone(), "live"), &server));
    assert!(!serves(&terminal(&argv, json!({}), "live"), &server));
    assert!(!serves(
        &terminal(&argv, labelled.clone(), "finished"),
        &server
    ));
    let elsewhere = [
        "env",
        "codex",
        "app-server",
        "--listen",
        "unix:///elsewhere.sock",
    ];
    assert!(!serves(&terminal(&elsewhere, labelled, "live"), &server));
    assert!(super::super::claude::ClaudeCode.server(&record).is_none());
}

#[test]
fn the_setting_chooses_codex_only_for_a_codex_entry_and_maps_its_permissions() {
    let spec = LaunchSpec::Agent {
        kind: "codex".into(),
        model: Some("m".into()),
        effort: None,
        permissions: Some(Permissions::ReadOnly),
        network: false,
    };
    let settings = Settings::of(&spec).unwrap();
    let thread = settings.thread("/work", "rules");
    assert_eq!(thread["approvalPolicy"], "on-request");
    assert_eq!(thread["sandbox"], "read-only");
    assert_eq!(thread["model"], "m");
    assert_eq!(thread["developerInstructions"], "rules");
    assert!(
        Settings::of(&LaunchSpec::Agent {
            kind: "claude".into(),
            model: None,
            effort: None,
            permissions: None,
            network: false,
        })
        .is_none()
    );
    assert_eq!(
        crate::voyager::agent::chosen(Some(&spec), None).name(),
        "codex"
    );
    assert_eq!(crate::voyager::agent::chosen(None, None).name(), "claude");
}

#[test]
fn a_kept_record_keeps_its_own_agent_whatever_the_setting() {
    let codex = with_thread(&CodexCli.fresh(""), "th-1").unwrap();
    assert_eq!(crate::voyager::agent::of(Some(&codex)).name(), "codex");
    let claude = super::super::claude::ClaudeCode.fresh("s-1");
    assert_eq!(crate::voyager::agent::of(Some(&claude)).name(), "claude");
    assert_eq!(crate::voyager::agent::of(None).name(), "claude");
}

#[test]
fn a_codex_voyager_runs_only_with_yolo_or_workspace_write_with_network() {
    let folder = std::env::temp_dir().join(format!("voyager-codex-sandbox-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let launches = folder.join("launches.json");
    let chosen = |launch: &str| {
        std::fs::write(
            &launches,
            format!(
                r#"{{"default":"voyager","entries":[{{"id":"voyager","name":"Voyager","launch":{launch}}}]}}"#
            ),
        )
        .unwrap();
        crate::voyager::start::chosen(Some(&launches), None)
            .map(|(agent, settings)| (agent.name(), settings.thread("/work", "rules")))
    };
    for refused in [
        r#"{"kind":"codex","permissions":"read-only"}"#,
        r#"{"kind":"codex","permissions":"read-only","network":true}"#,
        r#"{"kind":"codex","permissions":"workspace-write"}"#,
    ] {
        assert_eq!(chosen(refused), Err(SANDBOX_REFUSED.into()), "{refused}");
    }
    let (agent, thread) =
        chosen(r#"{"kind":"codex","permissions":"workspace-write","network":true}"#).unwrap();
    assert_eq!(agent, "codex");
    assert_eq!(thread["sandbox"], "workspace-write");
    assert_eq!(
        thread["config"]["sandbox_workspace_write"],
        json!({"network_access": true})
    );
    for yolo in [
        r#"{"kind":"codex","permissions":"yolo"}"#,
        r#"{"kind":"codex"}"#,
    ] {
        let (agent, thread) = chosen(yolo).unwrap();
        assert_eq!(agent, "codex");
        assert_eq!(thread["sandbox"], "danger-full-access", "{yolo}");
        assert_eq!(thread["approvalPolicy"], "never", "{yolo}");
        assert!(thread.get("config").is_none(), "{yolo}");
    }
    assert_eq!(
        chosen(r#"{"kind":"claude","network":true}"#),
        Err("Claude takes no network setting".into())
    );
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn codex_dotenv_follows_codex_home_then_the_home_directory() {
    let some = |value: &str| Some(OsString::from(value));
    assert_eq!(codex_dotenv(some("/c"), some("/h")), Some("/c/.env".into()));
    assert_eq!(
        codex_dotenv(some(""), some("/h")),
        Some("/h/.codex/.env".into())
    );
    assert_eq!(
        codex_dotenv(None, some("/h")),
        Some("/h/.codex/.env".into())
    );
    assert_eq!(codex_dotenv(None, None), None);
}

fn dotenv(name: &str, text: Option<&str>) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!(
        "voyager-codex-dotenv-{name}-{}",
        std::process::id()
    ));
    fs::create_dir_all(&root).unwrap();
    let file = root.join(".env");
    if let Some(text) = text {
        fs::write(&file, text).unwrap();
    }
    (root, file)
}

#[test]
fn a_dotenv_naming_an_api_key_stops_voyager_starting_on_codex_and_never_shows_the_key() {
    let planted = "# note\nOTHER=1\nexport OPENAI_API_KEY=\"sk-planted-value\"\n";
    let (root, file) = dotenv("refuse", Some(planted));
    let message = refuse_dotenv_api_key(&file).expect_err("a key in the dotenv refuses to start");
    fs::remove_dir_all(&root).unwrap();
    assert!(message.contains(&file.display().to_string()), "{message}");
    assert!(message.contains("OPENAI_API_KEY"), "{message}");
    assert!(message.contains("per use"), "{message}");
    assert!(!message.contains("sk-planted-value"), "{message}");
}

#[test]
fn a_dotenv_without_an_api_key_or_no_dotenv_lets_voyager_start_on_codex() {
    let unrelated = "OPENAI_BASE_URL=https://example.invalid\n# OPENAI_API_KEY=sk-commented\nMY_OPENAI_API_KEY=x\n";
    let (root, file) = dotenv("start", Some(unrelated));
    let with_file = refuse_dotenv_api_key(&file);
    fs::remove_file(&file).unwrap();
    let without_file = refuse_dotenv_api_key(&file);
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(with_file, Ok(()));
    assert_eq!(without_file, Ok(()));
}

#[test]
fn an_api_key_line_is_found_with_or_without_export_in_any_case() {
    assert_eq!(api_key_name("CODEX_API_KEY=x"), Some("CODEX_API_KEY"));
    assert_eq!(
        api_key_name("  export openai_api_key = x"),
        Some("OPENAI_API_KEY")
    );
    assert_eq!(api_key_name("exportOPENAI_API_KEY=x"), None);
    assert_eq!(api_key_name("MY_OPENAI_API_KEY=x"), None);
    assert_eq!(api_key_name("# OPENAI_API_KEY"), None);
}

use crate::spoken::{Kind, kind_of};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};
use voyager_contract::{
    context::Focus,
    socket::{SocketReply, SocketRequest},
};

pub const DEADLINE: Duration = Duration::from_millis(200);
pub const PROMPT_WAIT: Duration = Duration::from_millis(50);

const SESSION_LINE: &str =
    "This is the app's background Voyager session, which runs with VOYAGER_BACKGROUND=1.";
pub(crate) fn rules() -> String {
    format!(
        "{SESSION_LINE} {} {} {} {}\n{}",
        crate::spoken::reply_rule(),
        crate::spoken::app_rule(),
        crate::spoken::joins_rule(),
        crate::spoken::chat_rule(),
        crate::spoken::guide()
    )
}

fn prompt_rules(kind: Kind) -> String {
    match kind {
        Kind::Chat => format!(
            "{SESSION_LINE} {} {} {}\n{}",
            crate::spoken::reply_rule(),
            crate::spoken::app_rule(),
            crate::spoken::chat_rule(),
            crate::spoken::written_guide()
        ),
        Kind::Spoken | Kind::Typed | Kind::App => format!(
            "{SESSION_LINE} {} {} {}\n{}",
            crate::spoken::reply_rule(),
            crate::spoken::app_rule(),
            crate::spoken::joins_rule(),
            crate::spoken::guide()
        ),
    }
}

const SKILLS: [(&str, &str); 2] = [
    ("unslop", include_str!("../../skills/unslop/SKILL.md")),
    ("bro", include_str!("../../skills/bro/SKILL.md")),
];
const SKILL_PLUGIN: &str = "pstack@";

pub fn claude_output(focus: &Focus, kind: Kind) -> String {
    let record = serde_json::to_string(focus).unwrap_or_default();
    let text = format!(
        "VoyagerShell focus at this prompt: The user is docked on {}. This is the app's dock context now, so no tool call is needed to learn it.\n{record}\n{}",
        focus.path.join(" > "),
        prompt_rules(kind)
    );
    json!({"hookSpecificOutput":{"hookEventName":"UserPromptSubmit","additionalContext":text}})
        .to_string()
}

#[derive(Deserialize)]
struct Submitted {
    #[serde(default)]
    prompt: String,
    prompt_id: Option<String>,
}

fn arrived(input: &str) -> (Kind, Option<String>) {
    let Ok(submitted) = serde_json::from_str::<Submitted>(input) else {
        return (Kind::Typed, None);
    };
    let id = submitted.prompt_id.filter(|id| !id.is_empty());
    let kind = kind_of(&submitted.prompt);
    if kind != Kind::Typed && id.is_none() {
        eprintln!("A marked prompt arrived with no prompt_id, so it is treated as typed");
    }
    match id {
        Some(id) => (kind, Some(id)),
        None => (Kind::Typed, None),
    }
}

pub fn claude_hook(
    read: impl FnOnce() -> String + Send + 'static,
    ask: impl FnOnce(SocketRequest) -> Option<SocketReply> + Send + 'static,
) -> String {
    let started = std::time::Instant::now();
    let (prompt_sender, prompt_receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = prompt_sender.send(arrived(&read()));
    });
    let (kind, prompt) = prompt_receiver
        .recv_timeout(PROMPT_WAIT)
        .unwrap_or((Kind::Typed, None));
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(ask(SocketRequest::Focus { kind, prompt }));
    });
    match receiver.recv_timeout(DEADLINE.saturating_sub(started.elapsed())) {
        Ok(Some(SocketReply::Focus { focus })) => claude_output(&focus, kind),
        _ => String::new(),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Unloaded {
    NoRecord,
    NotListed,
    NoFile,
    Unreadable,
}

#[derive(Deserialize)]
struct PluginRecord {
    plugins: BTreeMap<String, Vec<PluginInstall>>,
}

#[derive(Deserialize)]
struct PluginInstall {
    #[serde(rename = "installPath")]
    install_path: PathBuf,
}

fn plugin_record() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".claude")))
        .map(|config| config.join("plugins").join("installed_plugins.json"))
}

fn skill_folder(record: &str) -> Result<PathBuf, Unloaded> {
    let record: PluginRecord = serde_json::from_str(record).map_err(|_| Unloaded::Unreadable)?;
    record
        .plugins
        .into_iter()
        .filter(|(name, _)| name.starts_with(SKILL_PLUGIN))
        .flat_map(|(_, installs)| installs)
        .next()
        .map(|install| install.install_path.join("skills"))
        .ok_or(Unloaded::NotListed)
}

fn skills_lead() -> String {
    format!(
        "When a prompt is {}, apply the two skills below, exactly as written, to the reply you write before you send it. Keep every fact, name, number, yes or no, and action.",
        crate::spoken::MARKER
    )
}

fn installed_skills(
    record: Option<&Path>,
    read: impl Fn(&Path) -> Option<String>,
) -> Result<Vec<String>, Unloaded> {
    let record = record.and_then(&read).ok_or(Unloaded::NoRecord)?;
    let folder = skill_folder(&record)?;
    SKILLS
        .iter()
        .map(|(name, _)| read(&folder.join(name).join("SKILL.md")).ok_or(Unloaded::NoFile))
        .collect()
}

fn skills(record: Option<&Path>, read: impl Fn(&Path) -> Option<String>) -> String {
    let texts = installed_skills(record, read)
        .unwrap_or_else(|_| SKILLS.iter().map(|(_, text)| (*text).to_owned()).collect());
    let blocks = SKILLS
        .iter()
        .zip(texts)
        .map(|((name, _), text)| format!("<skill name=\"{name}\">\n{text}\n</skill>"));
    std::iter::once(skills_lead())
        .chain(blocks)
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub(crate) fn skills_text() -> String {
    skills(plugin_record().as_deref(), |path| {
        std::fs::read_to_string(path).ok()
    })
}

pub(super) fn skills_hook() -> String {
    skills_output(skills(plugin_record().as_deref(), |path| {
        std::fs::read_to_string(path).ok()
    }))
}

fn skills_output(text: String) -> String {
    json!({"hookSpecificOutput":{"hookEventName":"SessionStart","additionalContext":text}})
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const REMINDER_BOUND: usize = 4532;
    const SPOKEN_RULES_BYTES: usize = 4231;
    const CHAT_RULES_BYTES: usize = 4020;
    use voyager_contract::Context;

    fn focus() -> Focus {
        Focus {
            scope: Context::Workspace,
            path: vec!["Home".into(), "Crew".into(), "crew".into()],
            cwd: Some("/work".into()),
            revision: 7,
        }
    }

    #[test]
    fn the_output_is_a_user_prompt_submit_context_that_names_the_dock() {
        let output: serde_json::Value =
            serde_json::from_str(&claude_output(&focus(), Kind::Typed)).unwrap();
        let hook = &output["hookSpecificOutput"];
        assert_eq!(hook["hookEventName"], "UserPromptSubmit");
        let text = hook["additionalContext"].as_str().unwrap();
        assert!(text.contains("Home > Crew > crew"));
        assert!(text.contains("\"revision\":\"7\""));
        assert!(text.ends_with(&prompt_rules(Kind::Typed)));
    }

    #[test]
    fn the_per_prompt_rules_carry_the_session_line_the_marker_rule_and_the_guide() {
        for kind in [Kind::Spoken, Kind::Typed, Kind::App] {
            let text = prompt_rules(kind);
            assert!(text.starts_with(SESSION_LINE));
            assert!(text.contains(&crate::spoken::reply_rule()));
            assert!(text.contains(&crate::spoken::app_rule()));
            assert!(!text.contains("[cut off]"));
            assert!(!text.contains("[whole]"));
            assert!(!text.contains("[unfinished]"));
            assert!(!text.contains(&crate::spoken::chat_rule()));
            assert!(text.ends_with(&crate::spoken::guide()));
            assert!(text.contains("Run voyager --skill"));
            assert!(!text.to_lowercase().contains("oru"));
        }
    }

    #[test]
    fn a_chat_prompt_gets_the_chat_rule_in_place_of_the_spoken_reply_rules() {
        let text = prompt_rules(Kind::Chat);
        assert!(text.starts_with(SESSION_LINE));
        assert!(text.contains(&crate::spoken::reply_rule()));
        assert!(text.contains(&crate::spoken::app_rule()));
        assert!(text.contains(&crate::spoken::chat_rule()));
        assert!(!text.contains("[cut off]"));
        assert!(!text.contains("[whole]"));
        assert!(!text.contains("[unfinished]"));
        assert!(!text.contains("came by voice"));
        assert!(text.ends_with(&crate::spoken::written_guide()));
        for kept in [
            "## Who you are",
            "## How you talk",
            "## What matters",
            "## How long",
            "## Truth and actions",
            "## Examples",
        ] {
            assert!(text.contains(kept), "{kept}");
        }
        assert!(text.contains("Run voyager --skill"));
        assert!(!text.to_lowercase().contains("oru"));
    }

    #[test]
    fn each_prompt_kind_gets_its_own_rules_inside_the_reminder_bound() {
        let sizes =
            [Kind::Spoken, Kind::Chat, Kind::Typed, Kind::App].map(|kind| prompt_rules(kind).len());
        assert_eq!(
            sizes,
            [
                SPOKEN_RULES_BYTES,
                CHAT_RULES_BYTES,
                SPOKEN_RULES_BYTES,
                SPOKEN_RULES_BYTES
            ]
        );
        assert!(sizes.iter().all(|size| *size < REMINDER_BOUND), "{sizes:?}");
    }

    #[test]
    fn the_launch_rules_carry_every_rule_for_every_kind() {
        let text = rules();
        for rule in [
            crate::spoken::reply_rule(),
            crate::spoken::app_rule(),
            crate::spoken::chat_rule(),
        ] {
            assert!(text.contains(&rule), "{rule}");
        }
        assert!(!text.contains("[cut off]"));
        assert!(!text.contains("[unfinished]"));
        assert!(text.ends_with(&crate::spoken::guide()));
    }

    #[test]
    fn a_reply_that_is_not_a_focus_prints_nothing() {
        let refused = SocketReply::Refused {
            message: "no".into(),
        };
        assert_eq!(claude_hook(String::new, move |_| Some(refused)), "");
        assert_eq!(claude_hook(String::new, |_| None), "");
    }

    #[test]
    fn a_stalled_socket_prints_nothing_within_the_deadline() {
        let started = std::time::Instant::now();
        let output = claude_hook(String::new, |_| {
            std::thread::sleep(Duration::from_secs(5));
            None
        });
        assert_eq!(output, "");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_focus_reply_prints_the_hook_output() {
        let reply = SocketReply::Focus { focus: focus() };
        let output = claude_hook(String::new, move |request| {
            assert_eq!(
                request,
                SocketRequest::Focus {
                    kind: Kind::Typed,
                    prompt: None
                }
            );
            Some(reply)
        });
        assert!(output.contains("UserPromptSubmit"));
    }

    fn submitted(prompt: &str) -> String {
        json!({"session_id":"s","hook_event_name":"UserPromptSubmit","source":"user","prompt_id":"p1","prompt":prompt})
            .to_string()
    }

    fn asked(input: String) -> SocketRequest {
        let (sender, receiver) = std::sync::mpsc::channel();
        let reply = SocketReply::Focus { focus: focus() };
        claude_hook(
            move || input,
            move |request| {
                sender.send(request).unwrap();
                Some(reply)
            },
        );
        receiver.recv().unwrap()
    }

    #[test]
    fn every_prompt_sends_its_id_and_a_marked_one_sends_its_kind() {
        assert_eq!(
            asked(submitted(&crate::spoken::prompt("rename the build tab"))),
            SocketRequest::Focus {
                kind: Kind::Spoken,
                prompt: Some("p1".into())
            }
        );
        assert_eq!(
            asked(submitted(&crate::spoken::chat_prompt(
                "rename the build tab"
            ))),
            SocketRequest::Focus {
                kind: Kind::Chat,
                prompt: Some("p1".into())
            }
        );
        assert_eq!(
            asked(submitted("rename the build tab")),
            SocketRequest::Focus {
                kind: Kind::Typed,
                prompt: Some("p1".into())
            }
        );
    }

    #[test]
    fn an_app_prompt_sends_its_prompt_id_and_the_app_kind() {
        assert_eq!(
            asked(submitted(&crate::spoken::app_prompt("take over"))),
            SocketRequest::Focus {
                kind: Kind::App,
                prompt: Some("p1".into())
            }
        );
    }

    #[test]
    fn an_app_prompt_with_no_prompt_id_is_sent_as_typed() {
        let input = json!({"hook_event_name":"UserPromptSubmit","prompt":crate::spoken::app_prompt("take over")})
            .to_string();
        assert_eq!(
            asked(input),
            SocketRequest::Focus {
                kind: Kind::Typed,
                prompt: None
            }
        );
    }

    #[test]
    fn a_spoken_prompt_with_no_prompt_id_is_sent_as_typed() {
        let input =
            json!({"hook_event_name":"UserPromptSubmit","prompt":crate::spoken::prompt("open it")})
                .to_string();
        assert_eq!(
            asked(input),
            SocketRequest::Focus {
                kind: Kind::Typed,
                prompt: None
            }
        );
    }

    #[test]
    fn an_unreadable_prompt_still_prints_the_dock_as_typed() {
        assert_eq!(
            asked("not json".into()),
            SocketRequest::Focus {
                kind: Kind::Typed,
                prompt: None
            }
        );
        assert_eq!(
            asked(String::new()),
            SocketRequest::Focus {
                kind: Kind::Typed,
                prompt: None
            }
        );
        assert_eq!(
            asked("{}".into()),
            SocketRequest::Focus {
                kind: Kind::Typed,
                prompt: None
            }
        );
    }

    #[test]
    fn a_prompt_that_never_arrives_still_prints_the_dock_as_typed() {
        let (sender, receiver) = std::sync::mpsc::channel();
        let reply = SocketReply::Focus { focus: focus() };
        let started = std::time::Instant::now();
        let output = claude_hook(
            || {
                std::thread::sleep(Duration::from_secs(5));
                String::new()
            },
            move |request| {
                sender.send(request).unwrap();
                Some(reply)
            },
        );
        assert!(output.contains("UserPromptSubmit"));
        assert_eq!(
            receiver.recv().unwrap(),
            SocketRequest::Focus {
                kind: Kind::Typed,
                prompt: None
            }
        );
        assert!(started.elapsed() < DEADLINE);
    }

    #[test]
    fn a_slow_socket_after_a_late_prompt_still_ends_within_the_deadline() {
        let started = std::time::Instant::now();
        let output = claude_hook(
            || {
                std::thread::sleep(Duration::from_secs(5));
                String::new()
            },
            |_| {
                std::thread::sleep(Duration::from_secs(5));
                None
            },
        );
        assert_eq!(output, "");
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_typed_focus_request_keeps_its_older_wire_form() {
        assert_eq!(
            serde_json::to_string(&SocketRequest::Focus {
                kind: Kind::Typed,
                prompt: None
            })
            .unwrap(),
            r#"{"command":"focus"}"#
        );
        assert_eq!(
            serde_json::to_string(&SocketRequest::Focus {
                kind: Kind::Spoken,
                prompt: Some("p1".into())
            })
            .unwrap(),
            r#"{"command":"focus","kind":"spoken","prompt":"p1"}"#
        );
        assert_eq!(
            serde_json::to_string(&SocketRequest::Focus {
                kind: Kind::App,
                prompt: Some("p1".into())
            })
            .unwrap(),
            r#"{"command":"focus","kind":"app","prompt":"p1"}"#
        );
        assert_eq!(
            serde_json::from_str::<SocketRequest>(r#"{"command":"focus"}"#).unwrap(),
            SocketRequest::Focus {
                kind: Kind::Typed,
                prompt: None
            }
        );
    }

    const UNSLOP: &str =
        "# Unslop\n\nCut the tells: \u{2014} \"quotes\", `code`, 'apostrophes'\n\n";
    const BRO: &str = "---\nname: bro\n---\nSay it plainly.";

    fn files(entries: &[(&str, &str)]) -> impl Fn(&Path) -> Option<String> + use<> {
        let files: std::collections::HashMap<PathBuf, String> = entries
            .iter()
            .map(|(path, text)| (PathBuf::from(path), (*text).to_owned()))
            .collect();
        move |path| files.get(path).cloned()
    }

    const RECORD: &str = "/home/someone/.claude/plugins/installed_plugins.json";
    const LISTED: &str = r#"{"version":2,"plugins":{"other@market":[{"scope":"user","installPath":"/plugins/other"}],"pstack@pstack-claude":[{"scope":"user","installPath":"/plugins/pstack/0.9.138","version":"0.9.138"}]}}"#;

    fn installed(record: &str) -> impl Fn(&Path) -> Option<String> + use<> {
        files(&[
            (RECORD, record),
            ("/plugins/pstack/0.9.138/skills/unslop/SKILL.md", UNSLOP),
            ("/plugins/pstack/0.9.138/skills/bro/SKILL.md", BRO),
        ])
    }

    fn context(output: &str) -> String {
        let output: serde_json::Value = serde_json::from_str(output).unwrap();
        assert_eq!(
            output["hookSpecificOutput"]["hookEventName"],
            "SessionStart"
        );
        output["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn the_skills_are_printed_again_after_a_resume_or_a_compaction() {
        let words = ["skills", "--hook", "claude"].map(String::from);
        let printed = |source: &str| {
            let input = format!(r#"{{"source":"{source}"}}"#);
            match crate::voyager_agent::hook(&words, move || input, |_| None) {
                Some(crate::voyager_agent::Hooked::Printed(output)) => output,
                other => panic!("the skills hook printed nothing: {other:?}"),
            }
        };
        let fresh = printed("startup");
        assert!(context(&fresh).starts_with(&skills_lead()));
        for source in ["resume", "compact", "clear"] {
            assert_eq!(printed(source), fresh, "{source}");
        }
    }

    fn shipped() -> String {
        format!(
            "{}\n\n<skill name=\"unslop\">\n{}\n</skill>\n\n<skill name=\"bro\">\n{}\n</skill>",
            skills_lead(),
            SKILLS[0].1,
            SKILLS[1].1
        )
    }

    #[test]
    fn a_readable_installed_pstack_is_printed_byte_for_byte_after_the_lead() {
        let text = context(&skills_output(skills(
            Some(Path::new(RECORD)),
            installed(LISTED),
        )));
        assert_eq!(
            text,
            format!(
                "{}\n\n<skill name=\"unslop\">\n{UNSLOP}\n</skill>\n\n<skill name=\"bro\">\n{BRO}\n</skill>",
                skills_lead()
            )
        );
        assert!(text.starts_with("When a prompt is [spoken], apply the two skills below"));
    }

    #[test]
    fn a_missing_pstack_prints_the_copy_shipped_with_the_app() {
        assert_eq!(skills(None, installed(LISTED)), shipped());
        assert_eq!(skills(Some(Path::new(RECORD)), files(&[])), shipped());
        assert_eq!(
            skills(
                Some(Path::new(RECORD)),
                installed(
                    r#"{"version":2,"plugins":{"other@market":[{"installPath":"/plugins/other"}]}}"#
                )
            ),
            shipped()
        );
    }

    #[test]
    fn an_installed_pstack_that_cannot_be_read_prints_the_shipped_copy_for_both_skills() {
        let record = Some(Path::new(RECORD));
        assert_eq!(skills(record, installed("not json")), shipped());
        assert_eq!(
            skills(
                record,
                files(&[
                    (RECORD, LISTED),
                    ("/plugins/pstack/0.9.138/skills/unslop/SKILL.md", UNSLOP)
                ])
            ),
            shipped()
        );
    }

    #[test]
    fn the_shipped_copy_is_pinned_to_pstack_2044f18_by_sha256() {
        use sha2::{Digest, Sha256};
        let digest = |text: &str| format!("{:x}", Sha256::digest(text.as_bytes()));
        assert_eq!(
            digest(SKILLS[0].1),
            "0503149a9b85dad02bbc747a3aeb534e2ba07f53c5fd57e491ea3d1e67659aa3"
        );
        assert_eq!(
            digest(SKILLS[1].1),
            "18acb10aae040eb78058cb07f2f1e0ae607886b64c692082fc804cc6ce86f469"
        );
        assert_eq!(
            digest(include_str!("../../skills/LICENSE-pstack")),
            "5b1faca8cef6b7433b49c812c5e9e04bb1eb73b67171d67729983e0b46b9bb78"
        );
        assert_eq!(SKILLS.map(|(name, _)| name), ["unslop", "bro"]);
    }

    #[test]
    fn each_failure_to_find_the_installed_skills_is_named() {
        let record = Some(Path::new(RECORD));
        assert_eq!(
            installed_skills(None, installed(LISTED)),
            Err(Unloaded::NoRecord)
        );
        assert_eq!(
            installed_skills(record, files(&[])),
            Err(Unloaded::NoRecord)
        );
        assert_eq!(
            installed_skills(
                record,
                installed(
                    r#"{"version":2,"plugins":{"other@market":[{"installPath":"/plugins/other"}]}}"#
                )
            ),
            Err(Unloaded::NotListed)
        );
        assert_eq!(
            installed_skills(
                record,
                installed(r#"{"version":2,"plugins":{"pstack@pstack-claude":[]}}"#)
            ),
            Err(Unloaded::NotListed)
        );
        assert_eq!(
            installed_skills(
                record,
                files(&[
                    (RECORD, LISTED),
                    ("/plugins/pstack/0.9.138/skills/unslop/SKILL.md", UNSLOP)
                ])
            ),
            Err(Unloaded::NoFile)
        );
        for unreadable in [
            "not json",
            r#"{"version":3,"plugins":["pstack@pstack-claude"]}"#,
            r#"{"version":2,"plugins":{"pstack@pstack-claude":[{"path":"/plugins/pstack"}]}}"#,
        ] {
            assert_eq!(
                installed_skills(record, installed(unreadable)),
                Err(Unloaded::Unreadable),
                "{unreadable}"
            );
        }
        assert_eq!(
            installed_skills(record, installed(LISTED)),
            Ok(vec![UNSLOP.to_owned(), BRO.to_owned()])
        );
    }
}

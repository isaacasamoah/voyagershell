use super::{Cases, Verdict, cases};
use crate::audio::speech::{DOCK_ON_THIS_FLEET, OPEN_THE_ROADMAP};
use crate::audio::voice;
use crate::codex::voyager::{
    CHAT_BOTH_REPLY, CHAT_DONE, CHAT_FIRST_REPLY, CHAT_HOLD, CHAT_STEER, FIRST_REPLY, SPOKEN_REPLY,
    STATUS_ASK, Seen,
};
use crate::inspection::Target;
use crate::native::{Native, voyages};
use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use std::fs;
use voyager_contract::{Action, Context};

cases! {
    ServerAndScreen serves Principle::AgnosticOfAgentAndWorkflow => "core-runs-the-codex-server-and-its-screen-without-api-keys",
    RulesFirst => "rules-and-skills-reach-the-first-turn" setup,
    Authority serves Principle::AuthorityIsThePersons => "a-voyager-command-the-codex-model-runs-acts-as-the-bound-voyager",
    DockNote serves Principle::ContextIsExplicit => "the-next-turn-tells-the-model-where-the-avatar-is-docked",
    ChatSteers serves Principle::VoiceIsThePersons => "a-second-chat-message-joins-the-running-turn-without-stopping-it",
    SpokenReachesVoyager serves Principle::AgnosticOfAgentAndWorkflow => "spoken-words-reach-the-codex-voyager-and-its-reply-is-spoken",
    SpeechStopsTheSpokenTurn serves Principle::VoiceIsThePersons => "more-speech-during-a-spoken-turn-replaces-it-with-one-new-turn",
    Relaunch serves Principle::ProgramsOutliveViews | Principle::WorkIsNeverLost => "relaunch-resumes-the-same-conversation";
    "the-next-turn-tells-the-model-where-the-avatar-is-docked" needs "a-voyager-command-the-codex-model-runs-acts-as-the-bound-voyager",
}

pub const CONTROL: Case = Case::Authority;
pub const CHAT_HOLD_CONTROL: (&str, Case) = ("voyager-on-codex-chat-hold", Case::ChatSteers);

pub(super) const SERVER_LABEL: &str = "voyager-codex-server";
const SESSION_LINE: &str = "This is the app's background Voyager session";
const DOCK_NOTE: &str = "VoyagerShell focus: the user is docked on";
const SKILLS: [&str; 2] = [
    include_str!("../../../../app/skills/unslop/SKILL.md"),
    include_str!("../../../../app/skills/bro/SKILL.md"),
];

const SOCKET: &str = "/voyager/runtime/voyager-codex-voyager.sock";

pub(super) fn bound(native: &Native) -> Option<String> {
    let stored: Value =
        serde_json::from_slice(&fs::read(native.profile_path("voyager.json")).ok()?).ok()?;
    stored["terminal"].as_str().map(str::to_owned)
}

pub(super) fn server_of(native: &Native) -> Result<Option<String>> {
    let listed = native.system.rpc(
        "terminal.list",
        json!({"labels": {SERVER_LABEL: "voyager"}}),
    )?;
    Ok(listed["terminals"].as_array().and_then(|terminals| {
        terminals
            .iter()
            .find(|terminal| terminal["state"] == "live")
            .and_then(|terminal| terminal["address"].as_str().map(str::to_owned))
    }))
}

pub(super) fn terminal(native: &Native, address: &str) -> Result<Value> {
    native
        .system
        .rpc("terminal.get", json!({"terminal": address}))
}

pub(super) fn argv(terminal: &Value) -> Vec<String> {
    terminal["argv"]
        .as_array()
        .map(|words| {
            words
                .iter()
                .filter_map(|word| word.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn thread_of(native: &Native) -> Result<Option<String>> {
    let Some((_, layout)) = native.document()? else {
        return Ok(None);
    };
    let record = serde_json::to_value(&layout)?;
    let words = record["vessels"]
        .as_array()
        .and_then(|vessels| vessels.iter().find(|vessel| vessel["id"] == "voyager"))
        .and_then(|vessel| vessel["launch"]["argv"].as_array().cloned())
        .unwrap_or_default();
    Ok(words
        .windows(2)
        .find(|pair| pair[0] == "resume")
        .and_then(|pair| pair[1].as_str().map(str::to_owned)))
}

pub(super) fn seen(native: &Native) -> Result<Vec<Seen>> {
    Ok(native
        .codex_model
        .as_ref()
        .context("The run has no Codex stand-in; pass --codex and --codex-sha256")?
        .seen())
}

pub(super) fn ready(native: &Native) -> Result<Option<(String, String, String)>> {
    let (Some(screen), Some(thread)) = (bound(native), thread_of(native)?) else {
        return Ok(None);
    };
    let Some(server) = server_of(native)? else {
        return Ok(None);
    };
    Ok(Some((screen, server, thread)))
}

fn ask(native: &Native, thread: &str, text: &str) -> Result<()> {
    let record = native.system.evidence.join(format!(
        "codex-client-{}.jsonl",
        text.split_whitespace().last().unwrap_or("turn")
    ));
    let mut client = crate::codex::Client::connect(SOCKET, &record)?;
    client.call(
        "initialize",
        json!({"clientInfo":{"name":"verifier","version":"0"},"capabilities":{"experimentalApi":true}}),
    )?;
    client.notify("initialized")?;
    client.call(
        "turn/start",
        json!({"threadId": thread, "input": [{"type": "text", "text": text}]}),
    )?;
    Ok(())
}

fn said_as(reply: &str) -> String {
    reply.trim_start_matches("[vy]").trim().to_owned()
}

fn model(native: &Native) -> Result<&crate::codex::voyager::Model> {
    native
        .codex_model
        .as_ref()
        .context("The run has no Codex stand-in; pass --codex and --codex-sha256")
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    ensure!(
        native.codex,
        "The voyager-on-codex journey needs --codex and --codex-sha256"
    );
    let started = native
        .watch(ready)?
        .context("Voyager's Codex binding and conversation never appeared")?;
    cases.check(native, Case::ServerAndScreen, |native| {
        let (screen, server, thread) = started.clone();
        let screen_terminal = terminal(native, &screen)?;
        let server_terminal = terminal(native, &server)?;
        let screen_words = argv(&screen_terminal);
        let server_words = argv(&server_terminal);
        let socket = screen_words
            .windows(2)
            .find(|pair| pair[0] == "--remote")
            .map(|pair| pair[1].clone())
            .unwrap_or_default();
        Verdict::new()
            .expect("Core runs Voyager's screen", screen_terminal["state"] == "live")
            .expect(
                "the screen resumes the recorded conversation on the server's socket",
                screen_words.windows(2).any(|pair| pair[0] == "resume" && pair[1] == thread)
                    && socket.starts_with("unix://"),
            )
            .expect("Core runs the server", server_terminal["state"] == "live")
            .expect(
                "the server carries Voyager's server label",
                server_terminal["labels"][SERVER_LABEL] == "voyager",
            )
            .expect(
                "the server is codex app-server listening on the screen's socket, with the API keys removed",
                server_words.iter().any(|word| word == "app-server")
                    && server_words.contains(&socket)
                    && server_words.windows(2).any(|pair| pair == ["-u", "OPENAI_API_KEY"]),
            )
            .observed("screen", screen_words)?
            .observed("server", server_words)
    })?;
    cases.check(native, Case::RulesFirst, |native| {
        let requests = seen(native)?;
        let first = requests.iter().find(|request| {
            request
                .users
                .iter()
                .any(|text| text.contains("Reply with only [vy] ready"))
        });
        Verdict::new()
            .expect(
                "the model received Voyager's first message",
                first.is_some(),
            )
            .expect(
                "that turn carried Voyager's rules and both shipped skills, byte for byte, as developer instructions",
                first.is_some_and(|request| {
                    let developer = request.developers.join("\n");
                    developer.contains(SESSION_LINE)
                        && SKILLS.iter().all(|skill| developer.contains(skill))
                }),
            )
            .observed("first reply", FIRST_REPLY)?
            .observed("requests", requests.len())
    })?;
    cases.check(native, Case::Authority, |native| {
        let (screen, _, thread) = started.clone();
        let (_, layout) = native.document()?.context("The app saved no layout")?;
        let voyage = voyages(&layout)
            .next()
            .context("The layout holds no Voyage")?
            .id
            .clone();
        let target = Context::Voyage { id: voyage };
        let request = super::docking_and_keyboard_focus::request_line(
            native,
            &format!("HC_TERMINAL_ID={screen}"),
            "voyager-on-codex-dock",
            Action::Dock {
                context: target.clone(),
            },
        )?;
        native
            .codex_model
            .as_ref()
            .context("The run has no Codex stand-in")?
            .run_next(format!("voyager do workspace '{request}'"));
        let before = seen(native)?.len();
        ask(native, &thread, STATUS_ASK)?;
        let output = native.watch(|native| {
            Ok(seen(native)?
                .into_iter()
                .skip(before)
                .flat_map(|request| request.outputs)
                .find(|output| output.contains("status") || output.contains("rror")))
        })?;
        let docked = native.watch(|native| {
            Ok(native
                .document()?
                .map(|(_, layout)| layout.context)
                .filter(|context| context == &target))
        })?;
        Verdict::new()
            .expect(
                "the model's voyager do workspace command ran and returned",
                output.is_some(),
            )
            .expect(
                "the dock, run on the server's terminal, was applied as the bound Voyager's",
                output.as_ref().is_some_and(|text| text.contains("applied")),
            )
            .expect(
                "the saved layout is docked on that Voyage",
                docked.is_some(),
            )
            .observed("output", output)
    })?;
    cases.check(native, Case::DockNote, |native| {
        let (_, _, thread) = started.clone();
        let (_, layout) = native.document()?.context("The app saved no layout")?;
        let name = voyages(&layout)
            .next()
            .context("The layout holds no Voyage")?
            .name
            .clone();
        let before = seen(native)?.len();
        ask(native, &thread, "case dock note")?;
        let later = native.watch(|native| {
            Ok(seen(native)?.into_iter().skip(before).find(|request| {
                request
                    .users
                    .iter()
                    .any(|text| text.contains("case dock note"))
            }))
        })?;
        Verdict::new()
            .expect("the typed turn reached the model", later.is_some())
            .expect(
                "the model saw the app's dock note naming the Voyage the avatar is docked on",
                later.as_ref().is_some_and(|request| {
                    request
                        .developers
                        .iter()
                        .any(|text| text.contains(DOCK_NOTE) && text.contains(&name))
                }),
            )
            .observed("developer items", later.map(|request| request.developers))
    })?;
    cases.check(native, Case::ChatSteers, |native| {
        let before = seen(native)?.len();
        voice::chat_lines(native)?;
        super::chat::send(native, CHAT_HOLD)?;
        let holding = native.watch(|native| {
            Ok(seen(native)?.into_iter().skip(before).find(|request| {
                request
                    .users
                    .last()
                    .is_some_and(|text| text.contains(CHAT_HOLD))
            }))
        })?;
        native.settle(
            "the chat box empty once the first message is sent",
            |seen| Some(seen.label(&Target::CHAT_COMPOSER).map(str::to_owned)),
            |draft| draft.as_deref() == Some(""),
        )?;
        super::chat::send_without_clicking(native, CHAT_STEER)?;
        let working = native.observe("the chat while the command runs", |seen| {
            Some(seen.shows(&Target::CHAT_STATUS))
        })?;
        let both = said_as(CHAT_BOTH_REPLY);
        let done = native.settle(
            "the chat's answer drawn with Thinking gone",
            |seen| {
                let lines: Vec<String> = voice::drawn_chat_lines(&seen.frame.elements)
                    .into_iter()
                    .map(|(_, label)| label)
                    .collect();
                Some((lines, seen.shows(&Target::CHAT_STATUS)))
            },
            |(lines, thinking)| !thinking && lines.last() == Some(&both),
        )?;
        let after = seen(native)?;
        let first_after_command = after
            .iter()
            .skip(before)
            .find(|request| request.outputs.iter().any(|output| output.contains(CHAT_DONE)));
        let (lines, thinking) = &done;
        let count = |text: &str| lines.iter().filter(|line| *line == text).count();
        Verdict::new()
            .expect(
                "the first message started a turn that ran a command",
                holding.is_some(),
            )
            .expect(
                "the command ran to its end, so nothing stopped the work under way",
                first_after_command.is_some(),
            )
            .expect(
                "the second message joined the running turn, so the model's first request after the command holds both messages",
                first_after_command.is_some_and(|request| {
                    request.users.iter().any(|text| text.contains(CHAT_STEER))
                }),
            )
            .expect("the chat showed Thinking while the command ran", working)
            .expect(
                "the chat draws one answer, the one that covers both messages, after both messages",
                count(&said_as(CHAT_FIRST_REPLY)) == 0
                    && count(&both) == 1
                    && lines.ends_with(&[CHAT_HOLD.to_owned(), CHAT_STEER.to_owned(), both.clone()]),
            )
            .expect("Thinking is gone once the turn has ended", !thinking)
            .observed("chat", lines)?
            .observed(
                "firstAfterCommand",
                first_after_command.map(|request| request.users.clone()),
            )
    })?;
    cases.check(native, Case::SpokenReachesVoyager, |native| {
        super::voice::needs_the_engine(native)?;
        let before = seen(native)?.len();
        let traced = voice::marks(&native.voice_trace())?.len();
        let said = match voice::converse(native, &DOCK_ON_THIS_FLEET, "codex-spoken") {
            Ok(said) => said,
            Err(error) => {
                let marks = voice::marks(&native.voice_trace())?;
                let fresh = marks.get(traced..).unwrap_or_default();
                let heard = fresh.iter().any(|mark| mark.event == "heard");
                if !heard || fresh.iter().any(|mark| mark.event == "sent") {
                    return Err(error);
                }
                return Verdict::new()
                    .expect("the app reports that it sent the words", false)
                    .observed("conversation error", format!("{error:#}"))?
                    .observed("trace", fresh);
            }
        };
        let heard = said.heard.clone().unwrap_or_default();
        let prompt = format!("[spoken] {heard}");
        let reached = native.watch(|native| {
            Ok(seen(native)?
                .into_iter()
                .skip(before)
                .find(|request| request.users.iter().any(|text| text == &prompt)))
        })?;
        Verdict::new()
            .expect("the app reports that it sent the words", said.sent)
            .expect(
                "the Codex Voyager's model received the spoken marker and the words heard",
                !heard.is_empty() && reached.is_some(),
            )
            .expect(
                "exactly one reply is spoken, the Codex Voyager's own",
                said.spoken_texts == [said_as(SPOKEN_REPLY)],
            )
            .observed("conversation", json!(said))
    })?;
    cases.check(native, Case::SpeechStopsTheSpokenTurn, |native| {
        super::voice::needs_the_engine(native)?;
        let answered = model(native)?.first_parts_answered();
        let before = seen(native)?.len();
        let chat_before = voice::chat_lines(native)?;
        let resumed = voice::resume_during(
            native,
            &OPEN_THE_ROADMAP.samples()?,
            Some((&DOCK_ON_THIS_FLEET.samples()?, &["sent", "listening"])),
            "codex-rest",
        )?;
        let added = voice::new_chat_lines(&chat_before, &voice::chat_lines(native)?);
        let count = |event: &str| {
            resumed
                .marks
                .iter()
                .filter(|mark| mark.event == event)
                .count()
        };
        let stopped = resumed
            .marks
            .iter()
            .filter(|mark| mark.event == "interrupted")
            .filter_map(|mark| mark.words.clone())
            .collect::<Vec<_>>();
        let requests: Vec<Seen> = seen(native)?.into_iter().skip(before).collect();
        let rest = requests.iter().find(|request| {
            request.users.last().is_some_and(|text| {
                text.starts_with("[spoken]")
                    && text.to_lowercase().contains("dock")
                    && !text.to_lowercase().contains("roadmap")
            })
        });
        let whole = requests
            .iter()
            .any(|request| request.users.iter().any(|text| text.contains("[whole]")));
        Verdict::new()
            .expect(
                "the rest comes while the person's spoken turn runs, so the app stops that turn through the server, sees it end, and sends the rest",
                stopped == ["interrupted"] && count("sent") == 2,
            )
            .expect(
                "the model never answered the first part on its own",
                model(native)?.first_parts_answered() == answered,
            )
            .expect(
                "the model gets the rest as its own plain spoken message",
                rest.is_some() && !whole,
            )
            .expect(
                "exactly one reply is spoken, the one to the rest",
                resumed.spoken_texts == [said_as(SPOKEN_REPLY)],
            )
            .expect(
                "the chat gains that one reply",
                added.anchored && added.lines == [said_as(SPOKEN_REPLY)],
            )
            .observed("chatAdded", &added)?
            .observed("rest", rest.map(|request| request.users.clone()))?
            .observed("resumed", resumed)
    })?;
    cases.check(native, Case::Relaunch, |native| {
        let (screen, server, thread) = started.clone();
        let firsts = |native: &Native| -> Result<usize> {
            Ok(seen(native)?
                .iter()
                .filter(|request| {
                    request
                        .users
                        .iter()
                        .any(|text| text.contains("Reply with only [vy] ready"))
                })
                .count())
        };
        let before = firsts(native)?;
        native.close()?;
        native.launch()?;
        let again = native.watch(ready)?;
        Verdict::new()
            .expect("Voyager is bound again after the relaunch", again.is_some())
            .expect(
                "the same screen, the same server and the same conversation are kept",
                again.as_ref().is_some_and(|(shown, kept, resumed)| {
                    shown == &screen && kept == &server && resumed == &thread
                }),
            )
            .expect("no new conversation was started", firsts(native)? == before)
            .observed("after", again)
    })
}

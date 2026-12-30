mod look;

use super::docking_and_keyboard_focus::{show_fleet, voyager_caller};
use super::workspace::{Finish, Open, rename};
use super::{Cases, Verdict, cases};
use crate::agent::{
    CHAT_FAILURE, CHAT_FOLDED_REPLY, CHAT_PARTS, CHAT_REPLY, TYPED_LINE, chat_long_reply,
};
use crate::inspection::Target;
use crate::native::{
    CHAT_FOLLOW_LOOK, EXPECTATION, LOOK, Native, Seen, Stopwatch, Wheel, bound_terminal, hold,
};
use crate::sandbox::COMMAND;
use crate::system::poll;
use crate::x11::{Key, Reading};
use anyhow::{Context as _, Result};
use serde::Serialize;
use serde_json::{Value, json};
use voyager_contract::{FleetId, RenameTarget, WorkspaceView};

cases! {
    OpenChat => "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
    OpenChatLook => "the-open-chat-draws-messages-above-an-outlined-composer",
    SendMessage serves Principle::VoiceIsThePersons => "a-sent-message-reaches-voyager-once-and-its-answer-is-drawn-below",
    ScrollAndFollow serves Principle::VoiceIsThePersons => "the-chat-follows-new-answers-and-the-wheel-scrolls-back",
    LongAnswerLook serves Principle::EveryEffectIsKnown => "a-long-answer-stays-inside-the-chat-with-a-clean-margin",
    AnswerDrawnWhole serves Principle::EveryEffectIsKnown | Principle::VoiceIsThePersons => "a-streaming-answer-is-hidden-under-thinking-until-drawn-whole",
    MessageWhileWorking serves Principle::VoiceIsThePersons => "a-message-sent-mid-turn-reaches-voyager-and-gets-its-own-answer",
    MessageTakenIn serves Principle::VoiceIsThePersons => "a-message-folded-into-the-running-turn-gets-one-answer-for-both",
    CollapsedChatLook => "beside-a-collapsed-sidebar-the-chat-fits-with-a-clean-margin",
    CollapseAndReopen serves Principle::VoiceIsThePersons => "collapsing-the-sidebar-or-reopening-the-chat-keeps-the-draft",
    HomeWithChatOpen serves Principle::VoiceIsThePersons => "opening-home-keeps-the-chat-draft-and-the-dock-unchanged",
    FailedTurnIsDrawn serves Principle::EveryEffectIsKnown => "a-failed-turn-is-drawn-with-its-error-and-send-returns",
    FailedTurnLook serves Principle::EveryEffectIsKnown => "a-failed-turns-long-error-wraps-at-the-end-of-the-chat",
    RenameWhileVoyagerWorks serves Principle::ResponsiveAtAnyLoad => "renaming-a-fleet-mid-turn-saves-before-the-turn-ends-and-sends-voyager-nothing",
    TypedReplyOnlyInChat serves Principle::AgnosticOfAgentAndWorkflow => "answers-to-lines-typed-in-voyagers-terminal-stay-out-of-the-chat",
    PeekStaysHere serves Principle::ArrangementIsThePersons => "voyager-peeking-another-fleet-leaves-the-selection-and-dock-unchanged",
    CopyFromChatBox serves Principle::VoiceIsThePersons => "copy-from-the-chat-box-puts-the-selection-on-the-clipboard";
    "the-open-chat-draws-messages-above-an-outlined-composer" needs "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
    "a-sent-message-reaches-voyager-once-and-its-answer-is-drawn-below" needs "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
    "a-streaming-answer-is-hidden-under-thinking-until-drawn-whole" needs "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
    "a-message-sent-mid-turn-reaches-voyager-and-gets-its-own-answer" needs "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
    "a-message-folded-into-the-running-turn-gets-one-answer-for-both" needs "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
    "the-chat-follows-new-answers-and-the-wheel-scrolls-back" needs "a-sent-message-reaches-voyager-once-and-its-answer-is-drawn-below",
    "a-long-answer-stays-inside-the-chat-with-a-clean-margin" needs "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
    "beside-a-collapsed-sidebar-the-chat-fits-with-a-clean-margin" needs "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
    "collapsing-the-sidebar-or-reopening-the-chat-keeps-the-draft" needs "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
    "opening-home-keeps-the-chat-draft-and-the-dock-unchanged" needs "collapsing-the-sidebar-or-reopening-the-chat-keeps-the-draft",
    "a-failed-turn-is-drawn-with-its-error-and-send-returns" needs "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
    "a-failed-turns-long-error-wraps-at-the-end-of-the-chat" needs "a-failed-turn-is-drawn-with-its-error-and-send-returns",
    "renaming-a-fleet-mid-turn-saves-before-the-turn-ends-and-sends-voyager-nothing" needs "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
    "answers-to-lines-typed-in-voyagers-terminal-stay-out-of-the-chat" needs "a-sent-message-reaches-voyager-once-and-its-answer-is-drawn-below",
    "voyager-peeking-another-fleet-leaves-the-selection-and-dock-unchanged" needs "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
    "copy-from-the-chat-box-puts-the-selection-on-the-clipboard" needs "opening-the-chat-shows-an-empty-composer-and-sends-nothing",
}

pub const CONTROL: Case = Case::AnswerDrawnWhole;

const HEARD: &str = "Stand-in claude heard: ";
const HEARD_MID_TURN: &str = "Stand-in claude heard mid-turn: ";
const INTERRUPTED: &str = "Stand-in claude was interrupted";
const STREAMED: &str = "Stand-in claude streamed: ";
const CHAT: &str = "[chat] ";
const FIRST: &str = "Hello from the verifier";
const HELD: &str = "Answer in two parts, hold";
const FIRST_HELD: &str = "Start a first answer, hold";
const MID_TURN: &str = "Then answer this too, hold";
const FOLD_HELD: &str = "Wait for my next line, hold and fold";
const FOLD_NEXT: &str = "Here is that next line";
const LONG: &str = "Tell me about the ocean at long length";
const FOLLOW: &str = "And one more thing";
const SCROLL_CLICKS: usize = 40;
const DRAFT: &str = "Write an essay later, hold";
const FAILING: &str = "Please fail this turn";
const FAILED: &str = "That didn't work.";
const WORKING: &str = "Keep working, hold";
const CARRY_ON: &str = "Carry on";
const RENAMED_BY_HAND: &str = "Renamed while working";
const TYPED_ANSWER: &str = "The typed answer";
const COPY_DRAFT: &str = "Copy this draft";
const COPY_WORD: &str = "draft";
const CANARY: &str = "VERIFIER-CANARY";

#[derive(Clone, Debug, PartialEq, Serialize)]
struct Chat {
    composer: Option<String>,
    send: Option<String>,
    status: bool,
    error: Option<String>,
    messages: Vec<String>,
}

impl Chat {
    fn of(seen: &Seen) -> Self {
        Self {
            composer: seen.label(&Target::CHAT_COMPOSER).map(str::to_owned),
            send: seen.label(&Target::CHAT_SEND).map(str::to_owned),
            status: seen.shows(&Target::CHAT_STATUS),
            error: seen.label(&Target::CHAT_ERROR).map(str::to_owned),
            messages: crate::audio::voice::drawn_chat_lines(&seen.frame.elements)
                .into_iter()
                .map(|(_, label)| label)
                .collect(),
        }
    }

    fn says(&self, text: &str) -> bool {
        self.count(text) > 0
    }

    fn count(&self, text: &str) -> usize {
        self.messages.iter().filter(|shown| *shown == text).count()
    }

    fn mentions(&self, part: &str) -> bool {
        self.messages.iter().any(|shown| shown.contains(part))
    }

    fn sending(&self) -> bool {
        self.send.as_deref() == Some("Send")
    }

    fn last(&self) -> Option<&str> {
        self.messages.last().map(String::as_str)
    }
}

struct Voyager(String);

impl Voyager {
    fn count(&self, native: &Native, line: &str) -> Result<usize> {
        let read = native
            .system
            .watch("terminal.read", json!({"terminal":self.0,"lines":10_000}))?;
        Ok(squashed(read["text"].as_str().unwrap_or_default())
            .matches(&squashed(line))
            .count())
    }

    fn sees(&self, native: &Native, line: &str) -> Result<Option<usize>> {
        native.watch(|native| Ok(Some(self.count(native, line)?).filter(|seen| *seen > 0)))
    }

    fn chat_heard(&self, native: &Native) -> Result<usize> {
        self.count(native, &format!("{HEARD}{CHAT}"))
    }

    fn type_line(&self, native: &Native, text: &str) -> Result<()> {
        native
            .system
            .execute("hc", &["send", &self.0, text], None)
            .map(drop)
    }

    fn peek(&self, native: &Native, target: &Value) -> Result<Value> {
        Ok(serde_json::from_str(&native.system.execute(
            "env",
            &[
                &voyager_caller(&self.0),
                COMMAND,
                "do",
                "peek",
                &target.to_string(),
            ],
            None,
        )?)?)
    }
}

fn squashed(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

fn heard(words: &str) -> String {
    format!("{HEARD}{CHAT}{words}")
}

fn streamed(words: &str) -> String {
    format!("{STREAMED}{CHAT}{words}")
}

fn heard_mid_turn(words: &str) -> String {
    format!("{HEARD_MID_TURN}{CHAT}{words}")
}

fn ends_with(chat: &Chat, lines: &[&str]) -> bool {
    chat.messages.len() >= lines.len()
        && chat.messages[chat.messages.len() - lines.len()..]
            .iter()
            .zip(lines)
            .all(|(shown, line)| shown == line)
}

fn type_draft(native: &Native, text: &str) -> Result<Option<String>> {
    native.click(&Target::CHAT_COMPOSER)?;
    type_on(native, text)
}

fn type_on(native: &Native, text: &str) -> Result<Option<String>> {
    native.type_text(text)?;
    native.settle(
        "the composer holding the typed text",
        |seen| Some(seen.label(&Target::CHAT_COMPOSER).map(str::to_owned)),
        |draft| draft.as_deref() == Some(text),
    )
}

fn clear_draft(native: &Native, draft: &str) -> Result<()> {
    native.click(&Target::CHAT_COMPOSER)?;
    for _ in draft.chars() {
        native.press(Key::Right)?;
    }
    for _ in draft.chars() {
        native.press(Key::BackSpace)?;
    }
    native.settle(
        "the composer empty again",
        |seen| Some(seen.label(&Target::CHAT_COMPOSER).map(str::to_owned)),
        |left| left.as_deref() == Some(""),
    )?;
    Ok(())
}

pub(super) fn send(native: &Native, text: &str) -> Result<Option<String>> {
    let draft = type_draft(native, text)?;
    native.press(Key::Return)?;
    Ok(draft)
}

pub(super) fn send_without_clicking(native: &Native, text: &str) -> Result<Option<String>> {
    let draft = type_on(native, text)?;
    native.press(Key::Return)?;
    Ok(draft)
}

fn drawn(native: &Native, what: &str, done: impl Fn(&Chat) -> bool) -> Result<Chat> {
    native.settle(what, |seen| Some(Chat::of(seen)), done)
}

pub(super) fn saved_name(native: &Native, fleet: &FleetId) -> Result<Option<String>> {
    Ok(native.document()?.and_then(|(_, layout)| {
        layout
            .voyages
            .iter()
            .flat_map(|voyage| &voyage.fleets)
            .find(|found| &found.id == fleet)
            .map(|found| found.name.clone())
    }))
}

fn latest(native: &Native) -> Result<Option<String>> {
    native.observe("the latest message", |seen| {
        Some(Chat::of(seen).last().map(str::to_owned))
    })
}

fn kept(chat: &Chat, last: Option<&str>) -> bool {
    chat.composer.as_deref() == Some(DRAFT) && chat.last() == last
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let Some(voyager) = cases.make(native, Case::OpenChat, |native| {
        let terminal = native.watch(|native| {
            Ok(bound_terminal(native).filter(|terminal| {
                native
                    .system
                    .watch("terminal.get", json!({"terminal":terminal}))
                    .is_ok_and(|found| found["state"] == "live")
            }))
        })?;
        native.click(&Target::CHAT_TOGGLE)?;
        let chat = drawn(native, "the chat drawn with an empty composer", |chat| {
            chat.composer.as_deref() == Some("") && chat.sending()
        })?;
        let voyager = terminal.clone().map(Voyager);
        let sent = match &voyager {
            Some(voyager) => voyager.chat_heard(native)?,
            None => 0,
        };
        let verdict = Verdict::new()
            .expect("the app bound a live Voyager at launch", voyager.is_some())
            .expect(
                "the composer is drawn and empty",
                chat.composer.as_deref() == Some(""),
            )
            .expect("the send control reads Send", chat.sending())
            .expect("no message is drawn", chat.messages.is_empty())
            .expect("opening the chat sends nothing to Voyager", sent == 0)
            .observed("chat", &chat)?
            .observed("voyager", &terminal)?;
        Ok((verdict, voyager))
    })?
    else {
        return Ok(());
    };

    cases.check(native, Case::OpenChatLook, |native| {
        let open = look::sight(native, "the empty chat drawn in the open sidebar", |_| true)?;
        open.keep(native, "chat-open")?;
        let outlined = open.composer_outlined();
        Verdict::new()
            .expect(
                "the messages area, the composer and Send are drawn inside the window, with the messages above the composer and Send inside the composer",
                open.layout.stacked(),
            )
            .expect(
                "the composer's outline is drawn in a colour other than the one around it",
                outlined.mostly(),
            )
            .observed("layout", &open.layout)?
            .observed("outlined", outlined)
    })?;

    cases.check(native, Case::SendMessage, |native| {
        let pressed = Stopwatch::start();
        let draft = send(native, FIRST)?;
        let reached = voyager.sees(native, &heard(FIRST))?;
        let send_to_heard = pressed.lap();
        let chat = drawn(native, "the answer drawn after the message", |chat| {
            chat.sending() && chat.says(CHAT_REPLY)
        })?;
        let times = voyager.count(native, &heard(FIRST))?;
        Verdict::new()
            .expect(
                "the composer held the typed text before Return",
                draft.as_deref() == Some(FIRST),
            )
            .expect(
                "Voyager's terminal received the message once, marked as a chat message",
                reached.is_some() && times == 1,
            )
            .expect(
                "the composer cleared and the message is drawn once",
                chat.composer.as_deref() == Some("") && chat.count(FIRST) == 1,
            )
            .expect(
                "Voyager's answer is drawn once below the message, with Send drawn again",
                chat.count(CHAT_REPLY) == 1 && chat.last() == Some(CHAT_REPLY) && chat.sending(),
            )
            .observed("chat", &chat)?
            .observed("sendToHeardMs", send_to_heard)
    })?;

    cases.check(native, Case::ScrollAndFollow, |native| {
        send(native, LONG)?;
        let whole = chat_long_reply();
        let followed = drawn(native, "the long answer drawn at the end of the chat", |chat| {
            chat.sending() && chat.says(&whole) && !chat.says(FIRST)
        })?;
        let (_, before) = native
            .document()?
            .context("The layout document is missing")?;
        native.wheel(&Target::CHAT_MESSAGES, Wheel::Up, SCROLL_CLICKS)?;
        let scrolled = drawn(
            native,
            "the first message drawn after the wheel moved the chat up",
            |chat| chat.says(FIRST),
        )?;
        let (_, after) = native
            .document()?
            .context("The layout document is missing")?;
        send(native, FOLLOW)?;
        let again = drawn(native, "the next answer drawn at the end of the chat", |chat| {
            chat.sending() && chat.says(FOLLOW) && chat.last() == Some(CHAT_REPLY)
        })?;
        Verdict::new()
            .expect(
                "a long answer is drawn at the end of the chat, with the first message scrolled out of view",
                followed.says(&whole) && !followed.says(FIRST),
            )
            .expect(
                "the wheel scrolls the chat back to its first message",
                scrolled.says(FIRST),
            )
            .expect(
                "scrolling the chat changes nothing in the workspace",
                after == before,
            )
            .expect(
                "the next answer is drawn at the end of the chat, with the first message scrolled out again",
                again.last() == Some(CHAT_REPLY) && !again.says(FIRST),
            )
            .observed("followed", &followed)?
            .observed("scrolled", &scrolled)?
            .observed("again", &again)
    })?;

    cases.check(native, Case::LongAnswerLook, |native| {
        send(native, LONG)?;
        let whole = chat_long_reply();
        drawn(native, "the long answer drawn", |chat| {
            chat.sending() && chat.says(&whole)
        })?;
        let long = look::sight(native, "the long answer drawn in the chat", |layout| {
            layout.line(&whole).is_some()
        })?;
        long.keep(native, "chat-long-answer")?;
        let answer = long.layout.line(&whole);
        let margin = long.margin_clear();
        Verdict::new()
            .expect(
                "the messages area, the composer and Send stay drawn inside the window, with the messages above the composer and Send inside the composer",
                long.layout.stacked(),
            )
            .expect(
                "the margin at the left of the long answer's lines is the panel's colour",
                margin.mostly(),
            )
            .expect(
                "the long answer's visible lines are drawn in ink",
                answer.is_some_and(|answer| long.inked(answer.bounds).some()),
            )
            .observed("layout", &long.layout)?
            .observed("margin", margin)
    })?;

    cases.check(native, Case::AnswerDrawnWhole, |native| {
        send(native, HELD)?;
        let parts = voyager.sees(native, &streamed(HELD))?;
        hold(CHAT_FOLLOW_LOOK)?;
        let held = drawn(native, "the chat while Voyager's answer streams", |chat| {
            chat.says(HELD)
        })?;
        let whole = CHAT_PARTS.concat();
        let done = drawn(native, "the held answer drawn at its turn end", |chat| {
            chat.sending() && !chat.status && chat.last() == Some(whole.as_str())
        })?;
        Verdict::new()
            .expect("Voyager streamed the first parts of its answer", parts.is_some())
            .expect(
                "while the answer streams, no part of it is drawn, and the chat shows Thinking and Send",
                !held.mentions(CHAT_PARTS[0]) && held.status && held.sending(),
            )
            .expect(
                "at the turn end the whole answer is drawn once",
                done.count(&whole) == 1,
            )
            .expect("Thinking is gone once the turn has ended", !done.status)
            .observed("held", &held)?
            .observed("done", &done)
    })?;

    cases.check(native, Case::MessageWhileWorking, |native| {
        send(native, FIRST_HELD)?;
        let parts = voyager.sees(native, &streamed(FIRST_HELD))?;
        let interrupted = voyager.count(native, INTERRUPTED)?;
        send(native, MID_TURN)?;
        let mid_turn = voyager.sees(native, &heard_mid_turn(MID_TURN))?;
        let whole = CHAT_PARTS.concat();
        let first = drawn(
            native,
            "the first answer drawn and the second turn running",
            |chat| ends_with(chat, &[MID_TURN, &whole]) && chat.status,
        )?;
        let done = drawn(native, "both answers drawn", |chat| {
            chat.sending() && !chat.status && ends_with(chat, &[MID_TURN, &whole, &whole])
        })?;
        let stopped = voyager.count(native, INTERRUPTED)? - interrupted;
        Verdict::new()
            .expect("Voyager was streaming its first answer", parts.is_some())
            .expect(
                "Voyager read the second message while its first answer was still running",
                mid_turn.is_some(),
            )
            .expect(
                "nothing stopped the first answer, which is drawn whole",
                stopped == 0 && ends_with(&first, &[FIRST_HELD, MID_TURN, &whole]),
            )
            .expect(
                "once the first answer is drawn, the chat shows Thinking again while Voyager answers the second message in a turn of its own",
                first.status && ends_with(&first, &[MID_TURN, &whole]),
            )
            .expect(
                "the second answer is drawn after the first, and Thinking is gone when its turn ends",
                ends_with(&done, &[FIRST_HELD, MID_TURN, &whole, &whole]) && !done.status,
            )
            .observed("first", &first)?
            .observed("done", &done)
    })?;

    cases.check(native, Case::MessageTakenIn, |native| {
        send(native, FOLD_HELD)?;
        let parts = voyager.sees(native, &streamed(FOLD_HELD))?;
        send(native, FOLD_NEXT)?;
        let mid_turn = voyager.sees(native, &heard_mid_turn(FOLD_NEXT))?;
        let done = drawn(native, "the one answer drawn", |chat| {
            chat.sending() && !chat.status && chat.says(CHAT_FOLDED_REPLY)
        })?;
        hold(CHAT_FOLLOW_LOOK)?;
        let after = drawn(native, "the chat a moment after the answer", |_| true)?;
        Verdict::new()
            .expect("Voyager was streaming its answer", parts.is_some())
            .expect(
                "Voyager read the second message while its answer was still running",
                mid_turn.is_some(),
            )
            .expect(
                "one answer that covers both messages is drawn once, after both",
                ends_with(&done, &[FOLD_HELD, FOLD_NEXT, CHAT_FOLDED_REPLY])
                    && done.count(CHAT_FOLDED_REPLY) == 1,
            )
            .expect(
                "no further answer follows, and Thinking is gone once the turn has ended",
                after.messages == done.messages && !after.status && !done.status,
            )
            .observed("done", &done)?
            .observed("after", &after)
    })?;

    cases.check(native, Case::CollapsedChatLook, |native| {
        native.click(&Target::SIDEBAR_TOGGLE)?;
        native.settle(
            "the sidebar collapsed",
            |seen| Some(!seen.shows(&Target::WORKSPACE_DOCK)),
            |collapsed| *collapsed,
        )?;
        let collapsed = look::sight(native, "the chat drawn beside the collapsed sidebar", |_| true)?;
        collapsed.keep(native, "chat-collapsed")?;
        native.click(&Target::SIDEBAR_TOGGLE)?;
        native.settle(
            "the sidebar expanded again",
            |seen| Some(seen.shows(&Target::WORKSPACE_DOCK)),
            |shown| *shown,
        )?;
        let margin = collapsed.margin_clear();
        Verdict::new()
            .expect(
                "with the sidebar collapsed the messages area, the composer and Send are drawn inside the window, with the messages above the composer and Send inside the composer",
                collapsed.layout.stacked(),
            )
            .expect(
                "with the sidebar collapsed the margin at the left of the chat is the panel's colour, so the shell behind it does not show",
                margin.mostly(),
            )
            .observed("layout", &collapsed.layout)?
            .observed("margin", margin)
    })?;

    cases.check(native, Case::CollapseAndReopen, |native| {
        let last = latest(native)?;
        let draft = type_draft(native, DRAFT)?;
        native.click(&Target::SIDEBAR_TOGGLE)?;
        let collapsed = native.settle(
            "the chat drawn beside the collapsed sidebar",
            |seen| (!seen.shows(&Target::WORKSPACE_DOCK)).then(|| Chat::of(seen)),
            |chat| kept(chat, last.as_deref()),
        )?;
        native.click(&Target::CHAT_TOGGLE)?;
        let closed = native.settle(
            "the chat closed",
            |seen| Some(seen.shows(&Target::CHAT_COMPOSER)),
            |shown| !*shown,
        )?;
        native.click(&Target::CHAT_TOGGLE)?;
        let reopened = native.settle(
            "the chat reopened",
            |seen| seen.shows(&Target::CHAT_COMPOSER).then(|| Chat::of(seen)),
            |chat| kept(chat, last.as_deref()),
        )?;
        native.click(&Target::SIDEBAR_TOGGLE)?;
        let expanded = native.settle(
            "the chat drawn in the expanded sidebar",
            |seen| seen.shows(&Target::WORKSPACE_DOCK).then(|| Chat::of(seen)),
            |chat| kept(chat, last.as_deref()),
        )?;
        Verdict::new()
            .expect(
                "the composer held the typed draft",
                draft.as_deref() == Some(DRAFT),
            )
            .expect(
                "with the sidebar collapsed the chat still shows the draft and the latest message",
                kept(&collapsed, last.as_deref()),
            )
            .expect("the chat toggle closes the chat", !closed)
            .expect(
                "reopened, the chat shows the same draft and the latest message",
                kept(&reopened, last.as_deref()),
            )
            .expect(
                "with the sidebar expanded again the chat shows the same draft and the latest message",
                kept(&expanded, last.as_deref()),
            )
            .observed("latest", &last)?
            .observed("collapsed", &collapsed)?
            .observed("reopened", &reopened)?
            .observed("expanded", &expanded)
    })?;

    cases.check(native, Case::HomeWithChatOpen, |native| {
        let last = latest(native)?;
        let (_, before) = native
            .document()?
            .context("The layout document is missing")?;
        native.click(&Target::HOME)?;
        let home = native.settle(
            "Home drawn with the chat open",
            |seen| (seen.document.view == WorkspaceView::Home).then(|| Chat::of(seen)),
            |chat| kept(chat, last.as_deref()),
        )?;
        let (_, after) = native
            .document()?
            .context("The layout document is missing")?;
        show_fleet(native)?;
        clear_draft(native, DRAFT)?;
        Verdict::new()
            .expect(
                "on Home the chat stays open with the same draft and the latest message",
                kept(&home, last.as_deref()),
            )
            .expect(
                "opening Home keeps the dock where it was",
                after.context == before.context,
            )
            .observed("home", &home)
    })?;

    cases.check(native, Case::FailedTurnIsDrawn, |native| {
        send(native, FAILING)?;
        let shown = format!("{FAILED} {CHAT_FAILURE}");
        let failed = drawn(native, "the failed turn drawn", |chat| {
            chat.sending() && chat.says(&shown)
        })?;
        Verdict::new()
            .expect(
                "a turn that failed is drawn as That didn't work with its error, and Send is drawn again",
                failed.count(&shown) == 1 && failed.sending() && !failed.status,
            )
            .observed("failed", &failed)
    })?;

    cases.check(native, Case::FailedTurnLook, |native| {
        let shown = format!("{FAILED} {CHAT_FAILURE}");
        let failed = look::sight(
            native,
            "the failed turn in view at the end of the chat",
            |layout| layout.line(&shown).is_some() && layout.line(FAILING).is_some(),
        )?;
        failed.keep(native, "chat-failed-turn")?;
        let (line, asked) = (failed.layout.line(&shown), failed.layout.line(FAILING));
        Verdict::new()
            .expect(
                "the failed turn is the end of the messages area, which stops just below it",
                line.is_some_and(|line| failed.layout.ends_the_area(line)),
            )
            .expect(
                "the failure's long error wraps onto more lines than the message that asked for it",
                line.zip(asked)
                    .is_some_and(|(line, asked)| look::taller_than(line, asked)),
            )
            .expect(
                "the failed turn is drawn in ink",
                line.is_some_and(|line| failed.inked(line.bounds).some()),
            )
            .observed("layout", &failed.layout)
    })?;

    cases.check(native, Case::RenameWhileVoyagerWorks, |native| {
        let (_, layout) = native
            .document()?
            .context("The layout document is missing")?;
        let fleet = layout
            .selected_fleet
            .context("The layout has no selected Fleet")?;
        send(native, WORKING)?;
        let parts = voyager.sees(native, &streamed(WORKING))?;
        let heard_before = voyager.chat_heard(native)?;
        let started = Stopwatch::start();
        let subject = RenameTarget::Fleet { id: fleet.clone() };
        rename(native, &subject, Open::DoubleClick, RENAMED_BY_HAND, Finish::Enter)?;
        let saved = native.watch(|native| {
            Ok(saved_name(native, &fleet)?.filter(|name| name == RENAMED_BY_HAND))
        })?;
        let elapsed = started.lap();
        let working = drawn(native, "the answer still in progress after the rename", |chat| {
            chat.status
        })?;
        let heard_after = voyager.chat_heard(native)?;
        send(native, CARRY_ON)?;
        let done = drawn(native, "both answers drawn", |chat| {
            chat.sending() && chat.says(CARRY_ON) && chat.last() == Some(CHAT_REPLY)
        })?;
        Verdict::new()
            .expect(
                "the Fleet's saved name is the typed name while Voyager's turn is still in progress",
                parts.is_some() && saved.is_some() && working.status,
            )
            .expect("the rename sent nothing to Voyager", heard_after == heard_before)
            .expect(
                "the held answer ends and the next message is answered",
                done.mentions(CHAT_PARTS[1]) && done.last() == Some(CHAT_REPLY),
            )
            .observed("renameMs", elapsed)?
            .observed("working", &working)
    })?;

    cases.check(native, Case::TypedReplyOnlyInChat, |native| {
        let before = native.observe("the chat before the typed turn", |seen| {
            Some(Chat::of(seen))
        })?;
        voyager.type_line(native, &format!("{TYPED_LINE} {TYPED_ANSWER}"))?;
        let ended = voyager.sees(native, &format!("{HEARD}{TYPED_LINE} {TYPED_ANSWER}"))?;
        hold(CHAT_FOLLOW_LOOK)?;
        let after = native.observe("the chat after the typed turn", |seen| Some(Chat::of(seen)))?;
        Verdict::new()
            .expect(
                "Voyager answered a line typed straight into its terminal",
                ended.is_some(),
            )
            .expect(
                "that answer is not put in the chat, and the chat is unchanged",
                !after.mentions(TYPED_ANSWER) && after.messages == before.messages,
            )
            .expect(
                "the last chat answer is drawn once, never again as a voice note",
                after.last() == Some(CHAT_REPLY)
                    && after.count(CHAT_REPLY) == before.count(CHAT_REPLY),
            )
            .observed("before", &before)?
            .observed("after", &after)
    })?;

    cases.check(native, Case::PeekStaysHere, |native| {
        let (_, before) = native
            .document()?
            .context("The layout document is missing")?;
        let voyage = before
            .selected_voyage
            .clone()
            .context("The layout has no selected Voyage")?;
        let here = before
            .selected_fleet
            .clone()
            .context("The layout has no selected Fleet")?;
        native.click(&Target::create_fleet(&voyage))?;
        native.click(&Target::worker("terminal"))?;
        let (other, vessel) = native.settle(
            "a second Fleet created and selected",
            |seen| {
                let fleet = seen
                    .document
                    .voyages
                    .iter()
                    .flat_map(|voyage| &voyage.fleets)
                    .find(|fleet| {
                        fleet.id != here && seen.document.selected_fleet.as_ref() == Some(&fleet.id)
                    })?;
                Some((fleet.id.clone(), fleet.placements.first()?.id.clone()))
            },
            |_| true,
        )?;
        native.click(&Target::name(&RenameTarget::Fleet { id: here.clone() }))?;
        native.settle(
            "the first Fleet selected again",
            |seen| Some(seen.document.selected_fleet.clone()),
            |selected| selected.as_ref() == Some(&here),
        )?;
        let (_, still) = native
            .document()?
            .context("The layout document is missing")?;
        let peeks = [
            voyager.peek(native, &json!({"kind":"fleet","id":other.0}))?,
            voyager.peek(native, &json!({"kind":"vessel","id":vessel.0}))?,
        ];
        let (_, after) = native
            .document()?
            .context("The layout document is missing")?;
        Verdict::new()
            .expect(
                "each peek from Voyager's terminal returned an Applied read that names the other Fleet",
                peeks.iter().all(|peek| {
                    peek["reply"]["status"] == "applied" && peek.to_string().contains(&other.0)
                }),
            )
            .expect(
                "the selected Fleet, the dock, the view and every remembered Vessel are unchanged",
                after.selected_fleet == still.selected_fleet
                    && after.context == still.context
                    && after.view == still.view
                    && after.last_vessels == still.last_vessels
                    && after.navigation == still.navigation,
            )
            .observed("peeks", &peeks)
    })?;

    cases.check(native, Case::CopyFromChatBox, |native| {
        let draft = type_draft(native, COPY_DRAFT)?;
        let verifier = native.clipboard()?.window();
        native.clipboard()?.own(CANARY)?;
        for _ in COPY_WORD.chars() {
            native.press(Key::Left.shift())?;
        }
        native.press(Key::Char('c').ctrl())?;
        poll(EXPECTATION, LOOK, true, || {
            Ok((native.clipboard()?.owner()? != Some(verifier)).then_some(()))
        })?;
        let read = native.clipboard()?.read()?;
        let owner = native.clipboard()?.owner()?;
        let kept = drawn(native, "the composer after the copy", |_| true)?;
        clear_draft(native, COPY_DRAFT)?;
        Verdict::new()
            .expect(
                "the composer held the typed draft",
                draft.as_deref() == Some(COPY_DRAFT),
            )
            .expect(
                "another X client reads exactly the selected word from the clipboard",
                read == Reading::Text(COPY_WORD.into()),
            )
            .expect(
                "a client other than the verifier took the clipboard",
                owner.is_some_and(|owner| owner != verifier),
            )
            .expect(
                "copying leaves the whole draft in the composer",
                kept.composer.as_deref() == Some(COPY_DRAFT),
            )
            .observed("clipboard", &read)?
            .observed("clipboard owner", owner)?
            .observed("verifier window", verifier)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chat_counts_whole_messages_and_names_the_send_phase() {
        let chat = Chat {
            composer: Some(String::new()),
            send: Some("Send".into()),
            status: true,
            error: None,
            messages: vec![FIRST.into(), CHAT_REPLY.into(), CHAT_REPLY.into()],
        };
        assert_eq!(chat.count(CHAT_REPLY), 2);
        assert!(chat.says(FIRST) && chat.sending());
        assert!(chat.mentions("Chat reply") && !chat.says("Chat reply"));
        assert_eq!(chat.last(), Some(CHAT_REPLY));
    }

    #[test]
    fn terminal_lines_match_across_wrapping() {
        let screen = squashed("Stand-in claude heard: [chat] Hello from\n the verifier");
        assert!(screen.contains(&squashed(&heard(FIRST))));
    }

    #[test]
    fn every_chat_case_text_gets_the_answer_its_case_waits_for() {
        use crate::agent::{ChatAnswer, chat_answer};
        let held = ChatAnswer::Held { folds: false };
        for (text, wanted) in [
            (HELD, held),
            (FIRST_HELD, held),
            (MID_TURN, held),
            (WORKING, held),
            (FOLD_HELD, ChatAnswer::Held { folds: true }),
            (LONG, ChatAnswer::Long),
            (FAILING, ChatAnswer::Fail),
            (FIRST, ChatAnswer::Plain),
            (FOLLOW, ChatAnswer::Plain),
            (FOLD_NEXT, ChatAnswer::Plain),
            (CARRY_ON, ChatAnswer::Plain),
        ] {
            assert_eq!(chat_answer(text), wanted, "{text}");
        }
    }
}

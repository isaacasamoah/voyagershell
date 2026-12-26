use super::{Cases, Verdict, cases};
use crate::inspection::Target;
use crate::native::{Native, bound_terminal, fleets, voyages};
use crate::x11::Key;
use anyhow::{Context as _, Result};
use serde_json::json;
use voyager_contract::inspection::Role;

cases! {
    LineDrawn serves Principle::EveryEffectIsKnown => "the-status-line-says-voyager-cannot-reply-without-its-command",
    NoVoyagerBound serves Principle::EveryEffectIsKnown => "no-background-voyager-starts-without-the-command",
    LineSurvivesLayoutChange serves Principle::EveryEffectIsKnown => "the-cannot-reply-line-stays-after-a-layout-change",
    ChatSaysWhy serves Principle::EveryEffectIsKnown => "chat-says-why-nothing-was-sent",
}

pub const CONTROL: Case = Case::LineDrawn;

const WORDS: &str = "Voyager can't reply: the voyager command is missing.";
const TYPED: &str = "Is anyone there";

fn voyager_terminals(native: &Native) -> Result<Vec<String>> {
    let listed = native.system.rpc("terminal.list", json!({"all":true}))?;
    let mut found = Vec::new();
    for terminal in listed["terminals"]
        .as_array()
        .context("Core listed no terminals")?
    {
        let argv: Vec<&str> = terminal["argv"]
            .as_array()
            .map(|words| words.iter().filter_map(|word| word.as_str()).collect())
            .unwrap_or_default();
        if argv.windows(2).any(|pair| pair == ["-n", "voyager"]) {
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

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    cases.check(native, Case::LineDrawn, |native| {
        let drawn = native.screen_status("the missing command line in the status line", |label| {
            label.contains(WORDS)
        })?;
        Verdict::new()
            .expect(
                "the status line on screen says Voyager cannot reply because the voyager command is missing",
                !drawn.is_empty(),
            )
            .expect("the status line holds that line and no error text", drawn == WORDS)
            .observed("status line", drawn)
    })?;
    cases.check(native, Case::NoVoyagerBound, |native| {
        let bound = bound_terminal(native);
        let started = voyager_terminals(native)?;
        Verdict::new()
            .expect("voyager.json names no terminal", bound.is_none())
            .expect(
                "Core lists no program started as the background Voyager",
                started.is_empty(),
            )
            .observed("bound", bound)?
            .observed("started", started)
    })?;
    cases.check(native, Case::LineSurvivesLayoutChange, |native| {
        let (_, before) = native.document()?.context("The app saved no layout")?;
        let voyage = voyages(&before)
            .next()
            .context("The layout holds no Voyage")?
            .id
            .clone();
        let had = fleets(&before).count();
        native.click(&Target::create_fleet(&voyage))?;
        native.click(&Target::worker("terminal"))?;
        let grown = native.watch(|native| {
            Ok(native
                .document()?
                .map(|(_, layout)| fleets(&layout).count())
                .filter(|count| *count > had))
        })?;
        let drawn = native.screen_status("the missing command line after the layout change", |label| {
            label.contains(WORDS)
        })?;
        Verdict::new()
            .expect("a new Fleet was saved", grown.is_some())
            .expect(
                "the status line on screen still says Voyager cannot reply after the layout changed",
                !drawn.is_empty(),
            )
            .expect("the status line holds that line and no error text", drawn == WORDS)
            .observed("fleets before", had)?
            .observed("status line", drawn)
    })?;
    cases.check(native, Case::ChatSaysWhy, |native| {
        native.click(&Target::CHAT_TOGGLE)?;
        native.settle(
            "the chat composer drawn",
            |seen| Some(seen.shows(&Target::CHAT_COMPOSER)),
            |shown| *shown,
        )?;
        native.click(&Target::CHAT_COMPOSER)?;
        native.type_text(TYPED)?;
        native.settle(
            "the composer holding the typed text",
            |seen| Some(seen.label(&Target::CHAT_COMPOSER).map(str::to_owned)),
            |draft| draft.as_deref() == Some(TYPED),
        )?;
        native.press(Key::Return)?;
        let (error, composer, messages) = native.settle(
            "the chat's error line drawn",
            |seen| {
                Some((
                    seen.label(&Target::CHAT_ERROR).map(str::to_owned),
                    seen.label(&Target::CHAT_COMPOSER).map(str::to_owned),
                    seen.frame
                        .elements
                        .iter()
                        .filter(|element| element.role == Role::ChatMessage)
                        .count(),
                ))
            },
            |(error, _, _)| error.is_some(),
        )?;
        Verdict::new()
            .expect(
                "the chat says why the message was not sent",
                error.as_deref() == Some(WORDS),
            )
            .expect(
                "nothing is drawn as sent and the text stays in the composer",
                messages == 0 && composer.as_deref() == Some(TYPED),
            )
            .observed("error", &error)?
            .observed("composer", &composer)
    })
}

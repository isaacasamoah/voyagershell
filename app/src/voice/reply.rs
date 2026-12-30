use crate::{
    replies::{Ending, Message, Turn},
    spoken::Kind,
    voice::speech::{Phrase, SpokenText, Standing},
};
use std::collections::HashSet;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Line {
    Reply {
        turn: String,
        text: SpokenText,
        chat: String,
    },
    ReadAloud(SpokenText),
    Said(Phrase),
}

impl Line {
    pub fn text(&self) -> Option<&SpokenText> {
        match self {
            Self::Reply { text, .. } | Self::ReadAloud(text) => Some(text),
            Self::Said(_) => None,
        }
    }

    pub fn for_the_chat(&self) -> Option<&str> {
        match self {
            Self::Reply { chat, .. } => Some(chat),
            Self::ReadAloud(_) | Self::Said(_) => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct Watcher {
    said: HashSet<(String, String)>,
    failed: HashSet<String>,
    blocked: HashSet<String>,
}

fn line_for(turn: &Turn, message: &Message) -> Option<Line> {
    let aloud = message.aloud.as_ref().unwrap_or(&message.text);
    let text = SpokenText::from_reply(aloud)?;
    let chat = match *aloud == message.text {
        true => text.as_str(),
        false => message.text.trim_end(),
    };
    Some(match turn.kind {
        Kind::Spoken => Line::Reply {
            turn: turn.id.clone(),
            chat: chat.to_owned(),
            text,
        },
        Kind::Typed | Kind::Chat | Kind::App => Line::ReadAloud(text),
    })
}

impl Watcher {
    pub fn starting_at(turns: &[Turn]) -> Self {
        let mut watcher = Self::default();
        for turn in turns {
            let ended = turn.ending.is_some();
            for message in turn
                .messages
                .iter()
                .filter(|message| message.complete || ended)
            {
                watcher.said.insert((turn.id.clone(), message.id.clone()));
            }
            if ended {
                watcher.failed.insert(turn.id.clone());
            }
            watcher.blocked.insert(turn.id.clone());
        }
        watcher
    }

    fn unsaid<'a>(&self, turn: &'a Turn) -> impl Iterator<Item = &'a Message> {
        turn.finished().filter(move |message| {
            (turn.kind == Kind::Spoken || message.aloud.is_some())
                && !self.said.contains(&(turn.id.clone(), message.id.clone()))
        })
    }

    pub fn lines(
        &mut self,
        turns: &[Turn],
        mut standing: impl FnMut() -> Option<Standing>,
    ) -> Vec<Line> {
        let mut lines = Vec::new();
        let mut known: Option<Option<Standing>> = None;
        for turn in turns {
            let unsaid: Vec<&Message> = self.unsaid(turn).collect();
            for message in unsaid {
                self.said.insert((turn.id.clone(), message.id.clone()));
                lines.extend(line_for(turn, message));
            }
            if turn.kind != Kind::Spoken {
                continue;
            }
            match &turn.ending {
                Some(Ending::Failed { .. }) if self.failed.insert(turn.id.clone()) => {
                    lines.push(Line::Said(Phrase::Failed));
                }
                None if !self.blocked.contains(&turn.id)
                    && *known.get_or_insert_with(&mut standing) == Some(Standing::Blocked) =>
                {
                    self.blocked.insert(turn.id.clone());
                    lines.push(Line::Said(Phrase::NeedsYou));
                }
                _ => {}
            }
        }
        lines
    }

    pub fn waiting_on_voyager(&self, turns: &[Turn]) -> bool {
        turns.iter().any(|turn| {
            self.unsaid(turn).next().is_some()
                || turn.kind == Kind::Spoken
                    && match &turn.ending {
                        Some(Ending::Failed { .. }) => !self.failed.contains(&turn.id),
                        Some(Ending::Stopped { .. } | Ending::Lost) => false,
                        None => !self.blocked.contains(&turn.id),
                    }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replies::Replies;
    use voyager_contract::reply::ReplyEvent;
    use voyager_principles::serves;

    fn text(turn: &str, message: &str, index: u32, last: bool, words: &str) -> ReplyEvent {
        ReplyEvent::Text {
            turn: turn.into(),
            message: message.into(),
            index,
            last,
            text: words.into(),
        }
    }

    fn end(turn: &str, words: &str) -> ReplyEvent {
        ReplyEvent::TurnEnd {
            turn: turn.into(),
            text: words.into(),
        }
    }

    fn spoken(replies: &Replies, event: ReplyEvent) {
        replies.accept_with(event, |_| crate::spoken::Kind::Spoken);
    }

    fn typed(replies: &Replies, event: ReplyEvent) {
        replies.accept(event);
    }

    fn idle() -> Option<Standing> {
        Some(Standing::Idle)
    }

    fn working() -> Option<Standing> {
        Some(Standing::Working)
    }

    fn tick(
        watcher: &mut Watcher,
        replies: &Replies,
        standing: impl FnMut() -> Option<Standing>,
    ) -> Vec<String> {
        watcher
            .lines(&replies.snapshot().turns, standing)
            .into_iter()
            .map(|line| match line {
                Line::Reply { text, .. } | Line::ReadAloud(text) => text.as_str().to_owned(),
                Line::Said(phrase) => phrase.key().to_owned(),
            })
            .collect()
    }

    #[test]
    fn a_message_is_spoken_as_soon_as_it_is_complete_while_voyager_still_works() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        spoken(&replies, text("p1", "m1", 0, true, "Docked it."));
        assert_eq!(tick(&mut watcher, &replies, working), vec!["Docked it."]);
        assert!(tick(&mut watcher, &replies, working).is_empty());
    }

    #[test]
    fn each_message_of_a_turn_is_spoken_once_in_order() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        spoken(&replies, text("p1", "m1", 0, true, "Checking the fleet."));
        spoken(&replies, text("p1", "m2", 0, false, "It has "));
        assert_eq!(
            tick(&mut watcher, &replies, working),
            vec!["Checking the fleet."]
        );
        spoken(&replies, text("p1", "m2", 1, true, "three tabs."));
        assert_eq!(
            tick(&mut watcher, &replies, working),
            vec!["It has three tabs."]
        );
        spoken(&replies, end("p1", "It has three tabs."));
        assert!(tick(&mut watcher, &replies, idle).is_empty());
    }

    #[test]
    fn a_message_still_unfinished_when_the_turn_stops_is_spoken_at_the_stop() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        spoken(&replies, text("p1", "m1", 0, false, "Renamed it."));
        assert!(tick(&mut watcher, &replies, working).is_empty());
        spoken(&replies, end("p1", "Renamed it."));
        assert_eq!(tick(&mut watcher, &replies, working), vec!["Renamed it."]);
    }

    #[test]
    fn a_turn_that_carries_on_after_its_stop_speaks_only_its_new_messages() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        spoken(&replies, text("p1", "m1", 0, true, "Docked it."));
        spoken(&replies, end("p1", "Docked it."));
        assert_eq!(tick(&mut watcher, &replies, idle), vec!["Docked it."]);
        spoken(
            &replies,
            text("p1", "m2", 0, true, "Then renamed the fleet."),
        );
        assert_eq!(
            tick(&mut watcher, &replies, working),
            vec!["Then renamed the fleet."]
        );
        spoken(&replies, end("p1", "Then renamed the fleet."));
        assert!(tick(&mut watcher, &replies, idle).is_empty());
    }

    #[test]
    fn messages_are_spoken_even_when_core_cannot_say_how_voyager_stands() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        spoken(&replies, text("p1", "m1", 0, true, "Part one."));
        assert_eq!(tick(&mut watcher, &replies, || None), vec!["Part one."]);
        spoken(&replies, text("p1", "m2", 0, true, "Part two."));
        assert_eq!(
            tick(&mut watcher, &replies, || Some(Standing::Unknown)),
            vec!["Part two."]
        );
    }

    #[test]
    fn a_turn_with_messages_is_spoken_from_its_messages_only() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        spoken(&replies, text("p1", "m1", 0, true, "Renamed it."));
        spoken(&replies, end("p1", "Renamed it, and the stop says more."));
        assert_eq!(tick(&mut watcher, &replies, idle), vec!["Renamed it."]);
        assert!(tick(&mut watcher, &replies, idle).is_empty());
    }

    #[test]
    fn a_stop_that_arrives_twice_is_spoken_once() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        spoken(&replies, text("p1", "m1", 0, true, "Done."));
        for _ in 0..3 {
            spoken(&replies, end("p1", "Done."));
        }
        assert_eq!(tick(&mut watcher, &replies, idle), vec!["Done."]);
        spoken(&replies, end("p1", "Done."));
        assert!(tick(&mut watcher, &replies, idle).is_empty());
    }

    #[test]
    fn a_message_whose_last_words_come_after_the_stop_is_spoken_whole_and_once() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        spoken(&replies, text("p1", "m1", 0, false, "Docked it. "));
        spoken(&replies, end("p1", "Docked it. Then renamed the fleet."));
        assert_eq!(
            tick(&mut watcher, &replies, idle),
            vec!["Docked it. Then renamed the fleet."]
        );
        spoken(
            &replies,
            text("p1", "m1", 1, true, "Then renamed the fleet."),
        );
        assert!(tick(&mut watcher, &replies, idle).is_empty());
    }

    #[test]
    fn a_turn_the_ledger_did_not_mark_spoken_stays_silent_whatever_it_says() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        typed(&replies, text("t1", "m1", 0, true, "Typed answer."));
        typed(&replies, end("t1", "Typed answer."));
        typed(
            &replies,
            ReplyEvent::TurnFailed {
                turn: Some("t2".into()),
                error: "rate_limit".into(),
            },
        );
        assert!(tick(&mut watcher, &replies, || Some(Standing::Blocked)).is_empty());
    }

    #[test]
    fn a_message_marked_to_be_read_aloud_is_spoken_once_from_a_turn_nobody_spoke() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        typed(&replies, text("t1", "m1", 0, true, "[vy] Reading it."));
        typed(
            &replies,
            text("t1", "m2", 0, true, "[vy] [aloud] The build passed."),
        );
        typed(&replies, text("t1", "m3", 0, true, "[vy] Filed it."));
        let lines = watcher.lines(&replies.snapshot().turns, idle);
        let marked = SpokenText::from_reply("The build passed.").unwrap();
        assert_eq!(lines, vec![Line::ReadAloud(marked)]);
        typed(&replies, end("t1", "[vy] Filed it."));
        assert!(tick(&mut watcher, &replies, idle).is_empty());
    }

    #[test]
    fn a_spoken_turn_is_read_aloud_once_with_or_without_the_mark() {
        for (words, chat) in [
            ("[vy] [aloud] Docked it.", "Docked it."),
            ("[vy] Docked it.", "Docked it."),
            (
                "[vy] [aloud] Docked it.\n\n[vy] Six tabs are open.",
                "Docked it.\n\nSix tabs are open.",
            ),
        ] {
            let (replies, mut watcher) = (Replies::default(), Watcher::default());
            spoken(&replies, text("p1", "m1", 0, true, words));
            let lines = watcher.lines(&replies.snapshot().turns, idle);
            let answer = Line::Reply {
                turn: "p1".into(),
                text: SpokenText::from_reply("Docked it.").unwrap(),
                chat: chat.into(),
            };
            assert_eq!(lines, vec![answer], "{words}");
        }
    }

    #[test]
    fn a_failed_spoken_turn_says_the_fixed_failure_line_once() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        spoken(&replies, text("p1", "m1", 0, true, "Working on it."));
        spoken(
            &replies,
            ReplyEvent::TurnFailed {
                turn: Some("p1".into()),
                error: "rate_limit".into(),
            },
        );
        assert_eq!(
            tick(&mut watcher, &replies, idle),
            vec!["Working on it.", "failed"]
        );
        assert!(tick(&mut watcher, &replies, idle).is_empty());
    }

    #[test]
    fn a_spoken_turn_that_is_blocked_says_so_once_and_still_speaks_when_it_ends() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        spoken(&replies, text("p1", "m1", 0, false, "Starting. "));
        assert_eq!(
            tick(&mut watcher, &replies, || Some(Standing::Blocked)),
            vec!["needs-you"]
        );
        assert!(tick(&mut watcher, &replies, || Some(Standing::Blocked)).is_empty());
        spoken(&replies, text("p1", "m1", 1, true, "Done."));
        spoken(&replies, end("p1", "Starting. Done."));
        assert_eq!(tick(&mut watcher, &replies, idle), vec!["Starting. Done."]);
    }

    #[test]
    fn standing_is_not_asked_for_a_turn_nobody_will_speak() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        typed(&replies, text("t1", "m1", 0, true, "Typed."));
        let asked = std::cell::Cell::new(0);
        tick(&mut watcher, &replies, || {
            asked.set(asked.get() + 1);
            Some(Standing::Idle)
        });
        assert_eq!(asked.get(), 0);
        assert!(!watcher.waiting_on_voyager(&replies.snapshot().turns));
    }

    #[test]
    fn turns_that_ended_before_the_watcher_started_are_never_spoken() {
        let replies = Replies::default();
        spoken(&replies, text("old", "m1", 0, true, "Old news."));
        spoken(&replies, end("old", "Old news."));
        spoken(&replies, text("open", "m1", 0, false, "Working. "));
        let mut watcher = Watcher::starting_at(&replies.snapshot().turns);
        assert!(tick(&mut watcher, &replies, || Some(Standing::Blocked)).is_empty());
        spoken(&replies, text("open", "m1", 1, true, "Now done."));
        assert_eq!(
            tick(&mut watcher, &replies, idle),
            vec!["Working. Now done."]
        );
    }

    #[test]
    fn a_reply_with_nothing_speakable_says_nothing() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        spoken(&replies, text("code", "m1", 0, true, "```\nonly code\n```"));
        spoken(&replies, end("code", "```\nonly code\n```"));
        assert!(tick(&mut watcher, &replies, idle).is_empty());
    }

    #[test]
    fn a_first_reply_and_the_reply_to_later_words_are_both_spoken_in_order() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        spoken(&replies, text("p1", "m1", 0, true, "First half."));
        spoken(&replies, end("p1", "First half."));
        spoken(&replies, text("p2", "m2", 0, true, "The whole answer."));
        spoken(&replies, end("p2", "The whole answer."));
        assert_eq!(
            tick(&mut watcher, &replies, idle),
            vec!["First half.", "The whole answer."]
        );
        assert!(tick(&mut watcher, &replies, idle).is_empty());
    }

    #[test]
    fn a_prompt_queued_behind_a_running_turn_gets_both_replies_in_order_and_none_dropped() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        spoken(
            &replies,
            text("bc538cac", "m1", 0, true, "Notes has many lines."),
        );
        spoken(&replies, end("bc538cac", "Notes has many lines."));
        spoken(
            &replies,
            text(
                "9459bd70",
                "m2",
                0,
                true,
                "Its first heading is How you talk.",
            ),
        );
        spoken(
            &replies,
            end("9459bd70", "Its first heading is How you talk."),
        );
        assert_eq!(
            tick(&mut watcher, &replies, idle),
            vec![
                "Notes has many lines.",
                "Its first heading is How you talk."
            ]
        );
    }

    #[test]
    fn a_reply_is_never_turned_into_a_go_on_line() {
        let (replies, mut watcher) = (Replies::default(), Watcher::default());
        spoken(&replies, end("p1", "[vy] [unfinished]"));
        let lines = tick(&mut watcher, &replies, idle);
        assert!(!lines.iter().any(|line| line == "go-on"), "{lines:?}");
    }

    serves!(
        Principle::VoiceIsThePersons,
        a_message_is_spoken_as_soon_as_it_is_complete_while_voyager_still_works,
        a_message_marked_to_be_read_aloud_is_spoken_once_from_a_turn_nobody_spoke,
        a_spoken_turn_is_read_aloud_once_with_or_without_the_mark,
        a_message_still_unfinished_when_the_turn_stops_is_spoken_at_the_stop,
        a_prompt_queued_behind_a_running_turn_gets_both_replies_in_order_and_none_dropped,
        a_stop_that_arrives_twice_is_spoken_once,
        a_turn_that_carries_on_after_its_stop_speaks_only_its_new_messages,
        a_turn_the_ledger_did_not_mark_spoken_stays_silent_whatever_it_says,
        a_turn_with_messages_is_spoken_from_its_messages_only,
        each_message_of_a_turn_is_spoken_once_in_order
    );
}

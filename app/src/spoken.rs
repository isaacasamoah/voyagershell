use std::{
    borrow::Cow,
    collections::{HashMap, VecDeque},
};
use voyager_contract::VesselId;
pub use voyager_contract::socket::TurnKind as Kind;

pub const MARKER: &str = "[spoken]";
pub const CHAT: &str = "[chat]";
pub const APP_MARKER: &str = "[app]";
pub const REPLY_MARKER: &str = "[vy]";
pub const ALOUD: &str = "[aloud]";
pub const JOINED: &str = "[joined]";
pub const ADDED: &str = "[The person added these words before hearing the whole answer to their last spoken request. They did not stop your work. If it was interrupted, the app did that to pass these words on, so check what the interrupted step already did and finish what is left of it, without repeating anything that already took effect, unless these words change or cancel it. Any of that answer they have not heard yet will not be read aloud, so give it again. Treat that request and these words as one request, and answer all of it in one part that starts with [vy] [aloud] [joined].]";

pub fn prompt(words: &str) -> String {
    format!("{MARKER} {words}")
}

pub fn added_prompt(words: &str) -> String {
    prompt(&format!("{ADDED} {words}"))
}

pub fn chat_prompt(words: &str) -> String {
    format!("{CHAT} {words}")
}

pub fn chat_rule() -> String {
    format!(
        "A {CHAT} prompt was typed in the chat window. Answer it in writing, in your usual written style, and never speak it."
    )
}

pub fn app_rule() -> String {
    format!("An {APP_MARKER} prompt is from the app, not the person.")
}

pub fn handoff_prompt(prompt: &str, file: &std::path::Path) -> String {
    match kind_of(prompt) {
        Kind::Chat => format!(
            "{CHAT} The person's typed message is too long to send here, so it is written in full in the file {}. Read that whole file now as the person's whole message, then answer it.",
            file.display()
        ),
        Kind::Spoken | Kind::Typed | Kind::App => {
            let request = format!(
                "The person's spoken request is too long to send here, so it is written in full in the file {}. Read that whole file now as the person's whole request, then answer it.",
                file.display()
            );
            match prompt.contains(ADDED) {
                true => added_prompt(&request),
                false => self::prompt(&request),
            }
        }
    }
}

fn marked(prompt: &str, marker: &str) -> bool {
    prompt
        .trim_start()
        .strip_prefix(marker)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
}

fn kind_of(prompt: &str) -> Kind {
    if marked(prompt, MARKER) {
        Kind::Spoken
    } else if marked(prompt, CHAT) {
        Kind::Chat
    } else if marked(prompt, APP_MARKER) {
        Kind::App
    } else {
        Kind::Typed
    }
}

#[cfg(test)]
pub fn is_spoken(prompt: &str) -> bool {
    kind_of(prompt) == Kind::Spoken
}

pub fn app_prompt(words: &str) -> String {
    format!("{APP_MARKER} {words}")
}

#[cfg(test)]
pub fn is_app(prompt: &str) -> bool {
    kind_of(prompt) == Kind::App
}

pub fn reply_rule() -> String {
    format!(
        "Your reply marker is {REPLY_MARKER}, and it replaces any other reply marker your instructions name. Start every reply with {REPLY_MARKER}."
    )
}

pub fn strip_reply_marker(text: &str) -> Cow<'_, str> {
    let Some((_, after)) = text.split_once(REPLY_MARKER) else {
        return Cow::Borrowed(without_aloud(text));
    };
    if after.contains(REPLY_MARKER) {
        Cow::Owned(
            after
                .split(REPLY_MARKER)
                .map(|part| without_aloud(part).trim_start())
                .collect(),
        )
    } else {
        Cow::Borrowed(without_aloud(after).trim_start())
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Aloud {
    pub words: String,
    pub joined: bool,
}

fn aloud_part(part: &str) -> Option<(&str, bool)> {
    let words = part.trim_start().strip_prefix(ALOUD)?.trim_start();
    Some(match words.strip_prefix(JOINED) {
        Some(words) => (words.trim_start(), true),
        None => (words, false),
    })
}

fn without_aloud(text: &str) -> &str {
    aloud_part(text).map_or(text, |(words, _)| words)
}

pub fn read_aloud(text: &str) -> Option<Aloud> {
    let reply = text
        .split_once(REPLY_MARKER)
        .map_or(text, |(_, reply)| reply);
    let mut aloud = Aloud::default();
    for (words, joined) in reply.split(REPLY_MARKER).filter_map(aloud_part) {
        aloud.words.push_str(words);
        aloud.joined |= joined;
    }
    (!aloud.words.is_empty()).then_some(aloud)
}

pub fn has_reply_marker(text: &str) -> bool {
    text.contains(REPLY_MARKER)
}

pub const COMMANDS: &str =
    "Run voyager --skill to learn the commands, and voyager status before you change anything.";

pub const BY_VOICE: &str = "A [spoken] prompt came by voice. Only the parts of a message that start with [vy] [aloud] are read aloud. Start a part that way when it answers something the person said by voice, whichever turn you write it in, or gives the result of something they asked for by voice. Put everything else in a separate part that starts with [vy] alone, above all an agent's report they did not ask for by voice.";

const PENDING_LIMIT: usize = 16;

fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn holds(arrived: &str, sent: &str) -> bool {
    let sent = words(sent);
    let lines: Vec<&str> = arrived
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    words(arrived) == sent
        || lines
            .get(1..lines.len().saturating_sub(1))
            .is_some_and(|inside| !inside.is_empty() && words(&inside.join("\n")) == sent)
}

#[derive(Debug, Default)]
pub struct TurnLedger {
    sent: HashMap<String, VecDeque<(String, Kind)>>,
    pending: HashMap<String, VecDeque<(String, Kind)>>,
    turns: HashMap<String, HashMap<String, Kind>>,
    queued: HashMap<String, VecDeque<Kind>>,
}

impl TurnLedger {
    pub fn marked_prompt(&mut self, vessel: &VesselId, prompt: &str, kind: Kind) {
        if kind == Kind::App {
            self.turns
                .entry(vessel.0.clone())
                .or_default()
                .insert(prompt.into(), Kind::App);
            return;
        }
        let known = self
            .turns
            .get(&vessel.0)
            .is_some_and(|turns| turns.contains_key(prompt));
        let marks = self.pending.entry(vessel.0.clone()).or_default();
        if known || marks.iter().any(|(mark, _)| mark == prompt) {
            self.queued
                .entry(vessel.0.clone())
                .or_default()
                .push_back(kind);
            return;
        }
        self.queued.remove(&vessel.0);
        marks.push_back((prompt.into(), kind));
        while marks.len() > PENDING_LIMIT {
            marks.pop_front();
        }
    }

    pub fn sent(&mut self, vessel: &VesselId, text: &str) {
        self.sent
            .entry(vessel.0.clone())
            .or_default()
            .push_back((text.into(), kind_of(text)));
    }

    pub fn refused(&mut self, vessel: &VesselId, text: &str) {
        if let Some(open) = self.sent.get_mut(&vessel.0)
            && let Some(at) = open.iter().rposition(|(sent, _)| sent == text)
        {
            open.remove(at);
        }
    }

    pub fn started(&mut self, vessel: &VesselId) {
        self.sent.remove(&vessel.0);
    }

    pub fn arrived(&mut self, vessel: &VesselId, turn: &str, text: &str) -> Kind {
        let kind = self.source(vessel, text);
        self.marked_prompt(vessel, turn, kind);
        kind
    }

    fn source(&mut self, vessel: &VesselId, text: &str) -> Kind {
        let Some(open) = self.sent.get_mut(&vessel.0) else {
            return Kind::Typed;
        };
        let Some(at) = open.iter().position(|(sent, _)| holds(text, sent)) else {
            return Kind::Typed;
        };
        open.drain(..=at)
            .next_back()
            .map_or(Kind::Typed, |(_, kind)| kind)
    }

    pub fn typed_prompt(&mut self, vessel: &VesselId) {
        self.queued.remove(&vessel.0);
    }

    pub fn observe(&mut self, vessel: &VesselId, turn: &str) -> Kind {
        let turns = self.turns.entry(vessel.0.clone()).or_default();
        if let Some(kind) = turns.get(turn) {
            return *kind;
        }
        let marked = self.pending.get_mut(&vessel.0).and_then(|marks| {
            let at = marks.iter().position(|(mark, _)| mark == turn)?;
            marks.remove(at)
        });
        let kind = match marked {
            Some((_, kind)) => kind,
            None => self
                .queued
                .get_mut(&vessel.0)
                .and_then(VecDeque::pop_front)
                .unwrap_or(Kind::Typed),
        };
        turns.insert(turn.into(), kind);
        kind
    }

    pub fn keep_only(&mut self, live: impl Fn(&str) -> bool) {
        self.sent.retain(|vessel, _| live(vessel));
        self.pending.retain(|vessel, _| live(vessel));
        self.turns.retain(|vessel, _| live(vessel));
        self.queued.retain(|vessel, _| live(vessel));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voyager_principles::serves;

    fn vessel(id: &str) -> VesselId {
        VesselId(id.into())
    }

    #[test]
    fn a_prompt_built_for_voice_is_read_back_as_spoken() {
        assert!(is_spoken(&prompt("rename the build tab")));
        assert!(is_spoken("  [spoken] open the roadmap"));
        assert!(is_spoken("[spoken]"));
    }

    #[test]
    fn an_app_prompt_is_read_back_as_app_and_never_as_spoken() {
        let built = app_prompt("take over");
        assert_eq!(built, "[app] take over");
        assert!(is_app(&built));
        assert!(is_app("  [app]"));
        assert!(!is_spoken(&built));
        assert!(!is_app(&prompt("take over")));
        assert!(!is_app("please [app] take over"));
        assert!(!is_app("[apple] take over"));
    }

    #[test]
    fn the_ledger_keeps_an_app_turn_apart_from_spoken_and_typed_ones() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("voyager");
        ledger.marked_prompt(&voyager, "s1", Kind::Spoken);
        ledger.marked_prompt(&voyager, "a1", Kind::App);
        assert_eq!(ledger.observe(&voyager, "a1"), Kind::App);
        assert_eq!(ledger.observe(&voyager, "s1"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "t1"), Kind::Typed);
        assert_eq!(ledger.observe(&vessel("worker"), "a1"), Kind::Typed);
    }

    #[test]
    fn only_a_leading_marker_makes_a_prompt_spoken() {
        assert!(!is_spoken("rename the build tab"));
        assert!(!is_spoken("please [spoken] rename"));
        assert!(!is_spoken("[spokenly] rename"));
        assert!(!is_spoken("[Spoken] rename"));
    }

    #[test]
    fn a_reply_is_what_follows_its_first_marker() {
        assert_eq!(strip_reply_marker("[vy] Docked it."), "Docked it.");
        assert_eq!(strip_reply_marker("  [vy]\nDocked it."), "Docked it.");
        assert_eq!(strip_reply_marker("[vy]"), "");
        assert_eq!(strip_reply_marker("Docked [vy] it."), "it.");
        assert_eq!(strip_reply_marker("[vyx] Docked it."), "[vyx] Docked it.");
        assert_eq!(strip_reply_marker("[VY] Docked it."), "[VY] Docked it.");
    }

    #[test]
    fn text_before_the_marker_is_never_part_of_the_reply() {
        let reminder =
            "The task tools haven't been used recently. Consider TaskCreate.\n[vy] Docked it.";
        assert_eq!(strip_reply_marker(reminder), "Docked it.");
        assert_eq!(strip_reply_marker("Thinking aloud.\n\n[vy]"), "");
    }

    #[test]
    fn later_markers_are_removed_wherever_they_sit() {
        assert_eq!(strip_reply_marker("[vy] [vy] Again."), "Again.");
        assert_eq!(strip_reply_marker("[vy] [aloud] Done."), "Done.");
        assert_eq!(strip_reply_marker("[aloud] Done."), "Done.");
        assert_eq!(strip_reply_marker("[vy] [aloud] [joined] Done."), "Done.");
        assert_eq!(
            strip_reply_marker("[vy] [aloud] Done. [vy] [aloud] More."),
            "Done. More."
        );
        assert_eq!(strip_reply_marker("[vy] Done. [vy] More."), "Done. More.");
        assert_eq!(
            strip_reply_marker("[vy] Done.\n[vy]\nMore."),
            "Done.\nMore."
        );
        assert_eq!(strip_reply_marker("[vy] Done. [vy]"), "Done. ");
        assert_eq!(strip_reply_marker("[vy]Docked[vy]it."), "Dockedit.");
        assert!(!strip_reply_marker("note [vy] a [vy] b [vy]").contains(REPLY_MARKER));
    }

    #[test]
    fn a_reply_with_no_marker_is_kept_whole() {
        assert_eq!(strip_reply_marker("Docked it."), "Docked it.");
        assert_eq!(strip_reply_marker("  Docked it.  "), "  Docked it.  ");
        assert_eq!(strip_reply_marker(""), "");
        assert!(matches!(strip_reply_marker("Docked it."), Cow::Borrowed(_)));
    }

    #[test]
    fn a_reply_has_the_marker_when_it_appears_anywhere() {
        assert!(has_reply_marker("[vy] Done."));
        assert!(has_reply_marker("[vy]"));
        assert!(has_reply_marker("Done. [vy]"));
        assert!(has_reply_marker("Reminder text.\n[vy] Done."));
        assert!(!has_reply_marker("Done."));
        assert!(!has_reply_marker("[vyx] Done."));
        assert!(!has_reply_marker(""));
    }

    #[test]
    fn the_reply_rule_names_the_marker_the_app_strips() {
        assert_eq!(
            reply_rule(),
            "Your reply marker is [vy], and it replaces any other reply marker your instructions name. Start every reply with [vy]."
        );
    }

    #[test]
    fn a_chat_prompt_is_its_own_kind_and_never_spoken() {
        assert_eq!(kind_of(&chat_prompt("rename the build tab")), Kind::Chat);
        assert_eq!(kind_of("  [chat] open the roadmap"), Kind::Chat);
        assert_eq!(kind_of("[chat]"), Kind::Chat);
        assert_eq!(kind_of("[chatty] rename"), Kind::Typed);
        assert_eq!(kind_of("please [chat] rename"), Kind::Typed);
        assert_eq!(kind_of(&prompt("rename")), Kind::Spoken);
        assert_eq!(kind_of("rename"), Kind::Typed);
        assert!(!is_spoken(&chat_prompt("rename")));
    }

    #[test]
    fn a_handoff_keeps_the_marker_of_the_prompt_it_replaces() {
        let file = std::path::Path::new("/profile/voyager/spoken/1.txt");
        let typed = handoff_prompt(&chat_prompt("a long message"), file);
        let said = handoff_prompt(&prompt("a long request"), file);
        assert_eq!(kind_of(&typed), Kind::Chat, "{typed}");
        assert_eq!(kind_of(&said), Kind::Spoken, "{said}");
        assert!(typed.contains("/profile/voyager/spoken/1.txt"));
        assert!(said.contains("/profile/voyager/spoken/1.txt"));
    }

    #[test]
    fn a_chat_prompt_marks_its_turn_as_chat() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("v1");
        ledger.marked_prompt(&voyager, "turn-1", Kind::Chat);
        ledger.marked_prompt(&voyager, "turn-2", Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "turn-2"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "turn-1"), Kind::Chat);
        assert_eq!(ledger.observe(&voyager, "turn-3"), Kind::Typed);
    }

    #[test]
    fn the_turn_after_a_spoken_prompt_is_spoken_and_keeps_its_mark() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("v1");
        ledger.marked_prompt(&voyager, "turn-1", Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "turn-1"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "turn-1"), Kind::Spoken);
    }

    #[test]
    fn two_spoken_prompts_before_any_turn_give_two_spoken_turns_in_order() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("v1");
        ledger.marked_prompt(&voyager, "turn-1", Kind::Spoken);
        ledger.marked_prompt(&voyager, "turn-2", Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "turn-1"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "turn-2"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "turn-3"), Kind::Typed);
        assert_eq!(ledger.observe(&voyager, "turn-1"), Kind::Spoken);
    }

    #[test]
    fn a_spoken_prompt_marks_only_its_own_turn_whatever_order_the_turns_start_in() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("v1");
        assert_eq!(ledger.observe(&voyager, "turn-1"), Kind::Typed);
        ledger.marked_prompt(&voyager, "turn-2", Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "turn-2"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "turn-3"), Kind::Typed);
        assert_eq!(ledger.observe(&voyager, "turn-2"), Kind::Spoken);
    }

    #[test]
    fn a_late_event_of_an_earlier_turn_does_not_take_the_mark() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("v1");
        assert_eq!(ledger.observe(&voyager, "turn-1"), Kind::Typed);
        ledger.marked_prompt(&voyager, "turn-2", Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "turn-1"), Kind::Typed);
        assert_eq!(ledger.observe(&voyager, "turn-2"), Kind::Spoken);
    }

    #[test]
    fn a_mark_belongs_to_the_vessel_that_sent_it() {
        let mut ledger = TurnLedger::default();
        ledger.marked_prompt(&vessel("v1"), "turn-1", Kind::Spoken);
        assert_eq!(ledger.observe(&vessel("v2"), "turn-1"), Kind::Typed);
        assert_eq!(ledger.observe(&vessel("v1"), "turn-1"), Kind::Spoken);
    }

    #[test]
    fn a_vessel_that_is_gone_loses_its_marks() {
        let mut ledger = TurnLedger::default();
        ledger.marked_prompt(&vessel("v1"), "turn-1", Kind::Spoken);
        ledger.observe(&vessel("v2"), "turn-1");
        ledger.keep_only(|vessel| vessel == "v2");
        assert_eq!(ledger.observe(&vessel("v1"), "turn-1"), Kind::Typed);
        assert_eq!(ledger.observe(&vessel("v2"), "turn-1"), Kind::Typed);
    }

    #[test]
    fn a_typed_prompt_between_two_spoken_ones_does_not_take_a_mark() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("v1");
        ledger.marked_prompt(&voyager, "p1", Kind::Spoken);
        ledger.marked_prompt(&voyager, "p3", Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "p1"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "p2"), Kind::Typed);
        assert_eq!(ledger.observe(&voyager, "p3"), Kind::Spoken);
    }

    #[test]
    fn a_prompt_that_never_produced_a_turn_leaves_no_mark_for_a_later_one() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("v1");
        ledger.marked_prompt(&voyager, "p1", Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "p2"), Kind::Typed);
    }

    #[test]
    fn pending_marks_are_bounded_and_the_oldest_goes_first() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("v1");
        for number in 0..=PENDING_LIMIT {
            ledger.marked_prompt(&voyager, &format!("p{number}"), Kind::Spoken);
        }
        assert_eq!(ledger.observe(&voyager, "p0"), Kind::Typed);
        assert_eq!(ledger.observe(&voyager, "p1"), Kind::Spoken);
    }

    #[test]
    fn a_prompt_folded_into_the_running_turn_leaves_a_credit_that_the_next_prompt_event_discards() {
        let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
        ledger.marked_prompt(&voyager, "02d45bde", Kind::Spoken);
        ledger.marked_prompt(&voyager, "02d45bde", Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "02d45bde"), Kind::Spoken);
        ledger.typed_prompt(&voyager);
        assert_eq!(ledger.observe(&voyager, "typed-9"), Kind::Typed);
    }

    #[test]
    fn a_prompt_queued_behind_a_running_turn_marks_the_new_turn_that_answers_it_spoken() {
        for (running, queued) in [("bc538cac", "9459bd70"), ("72cba46d", "74f7db5f")] {
            let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
            ledger.marked_prompt(&voyager, running, Kind::Spoken);
            ledger.marked_prompt(&voyager, running, Kind::Spoken);
            assert_eq!(ledger.observe(&voyager, running), Kind::Spoken);
            assert_eq!(ledger.observe(&voyager, queued), Kind::Spoken, "{queued}");
            assert_eq!(ledger.observe(&voyager, "later"), Kind::Typed);
        }
    }

    #[test]
    fn a_chat_prompt_sent_during_a_spoken_or_typed_turn_marks_the_new_turn_that_answers_it_chat() {
        for running in [Kind::Spoken, Kind::Typed] {
            let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
            ledger.marked_prompt(&voyager, "p1", running);
            assert_eq!(ledger.observe(&voyager, "p1"), running);
            ledger.marked_prompt(&voyager, "p1", Kind::Chat);
            assert_eq!(ledger.observe(&voyager, "p1"), running, "{running:?}");
            assert_eq!(ledger.observe(&voyager, "q1"), Kind::Chat, "{running:?}");
        }
    }

    #[test]
    fn a_chat_prompt_sent_before_a_typed_turn_is_first_observed_leaves_that_turn_typed() {
        let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
        ledger.marked_prompt(&voyager, "p1", Kind::Typed);
        ledger.marked_prompt(&voyager, "p1", Kind::Chat);
        assert_eq!(ledger.observe(&voyager, "p1"), Kind::Typed);
        assert_eq!(ledger.observe(&voyager, "q1"), Kind::Chat);
    }

    #[test]
    fn only_a_prompt_event_with_a_new_id_discards_a_credit_and_a_repeated_id_adds_one() {
        for kind in [Kind::Spoken, Kind::Chat, Kind::Typed] {
            let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
            ledger.marked_prompt(&voyager, "p1", Kind::Spoken);
            ledger.marked_prompt(&voyager, "p1", Kind::Spoken);
            assert_eq!(ledger.observe(&voyager, "p1"), Kind::Spoken);
            ledger.marked_prompt(&voyager, "p1", kind);
            assert_eq!(ledger.observe(&voyager, "q1"), Kind::Spoken, "{kind:?}");
            assert_eq!(ledger.observe(&voyager, "q2"), kind, "{kind:?}");

            let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
            ledger.marked_prompt(&voyager, "p1", Kind::Spoken);
            ledger.marked_prompt(&voyager, "p1", Kind::Spoken);
            assert_eq!(ledger.observe(&voyager, "p1"), Kind::Spoken);
            ledger.marked_prompt(&voyager, "p2", kind);
            assert_eq!(ledger.observe(&voyager, "p2"), kind, "{kind:?}");
            assert_eq!(ledger.observe(&voyager, "q1"), Kind::Typed, "{kind:?}");
        }
    }

    #[test]
    fn a_typed_prompt_after_a_fold_does_not_inherit_the_credit() {
        let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
        ledger.marked_prompt(&voyager, "p1", Kind::Spoken);
        ledger.marked_prompt(&voyager, "p1", Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "p1"), Kind::Spoken);
        ledger.typed_prompt(&voyager);
        assert_eq!(ledger.observe(&voyager, "t2"), Kind::Typed);
        ledger.marked_prompt(&voyager, "p3", Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "p3"), Kind::Spoken);
    }

    #[test]
    fn two_prompts_queued_behind_one_turn_mark_at_most_two_new_turns_spoken() {
        let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
        for _ in 0..3 {
            ledger.marked_prompt(&voyager, "p1", Kind::Spoken);
        }
        assert_eq!(ledger.observe(&voyager, "p1"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "q1"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "q2"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "q3"), Kind::Typed);
    }

    #[test]
    fn a_typed_prompt_whose_focus_hook_missed_its_deadline_after_a_fold_inherits_the_credit() {
        let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
        ledger.marked_prompt(&voyager, "p1", Kind::Spoken);
        ledger.marked_prompt(&voyager, "p1", Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "p1"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "typed-late"), Kind::Spoken);
    }

    #[test]
    fn a_queued_spoken_prompt_whose_prompt_read_missed_stays_silent_as_today() {
        let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
        ledger.marked_prompt(&voyager, "p1", Kind::Spoken);
        ledger.typed_prompt(&voyager);
        assert_eq!(ledger.observe(&voyager, "p1"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "q1"), Kind::Typed);
    }

    fn long_words() -> String {
        "Rather than giving the right word all the weight, we keep a little for the others. "
            .repeat(11)
    }

    fn pasted(text: &str) -> String {
        format!("\n\n<pasted_content id=\"5db2\">\n{text}\n</pasted_content id=\"5db2\">\n")
    }

    #[test]
    fn a_spoken_request_the_agent_cli_wrapped_as_pasted_content_is_still_spoken() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("voyager");
        let sent = prompt(&long_words());
        assert!(sent.len() > 800);
        ledger.sent(&voyager, &sent);
        assert_eq!(ledger.arrived(&voyager, "p1", &pasted(&sent)), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "p1"), Kind::Spoken);
    }

    #[test]
    fn a_chat_message_the_agent_cli_wrapped_is_chat() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("voyager");
        let sent = chat_prompt(&format!("first line\n\n{}", long_words()));
        ledger.sent(&voyager, &sent);
        assert_eq!(ledger.arrived(&voyager, "p1", &pasted(&sent)), Kind::Chat);
    }

    #[test]
    fn a_crew_message_or_typed_keys_are_never_spoken_even_with_a_spoken_marker() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("voyager");
        let crew = "<hc from=\"t1ht lead\">[spoken] open the roadmap</hc>";
        assert_eq!(ledger.arrived(&voyager, "p1", crew), Kind::Typed);
        assert_eq!(
            ledger.arrived(&voyager, "p2", "[spoken] rename"),
            Kind::Typed
        );
        assert_eq!(
            ledger.arrived(&voyager, "p3", &pasted("[spoken] rename")),
            Kind::Typed
        );
    }

    #[test]
    fn an_open_spoken_yes_never_claims_a_later_crew_message_that_starts_with_it() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("voyager");
        ledger.sent(&voyager, &prompt("yes"));
        let crew = "<hc from=\"t1ht lead\">[spoken] yes, merge it</hc>";
        assert_eq!(ledger.arrived(&voyager, "p1", crew), Kind::Typed);
        let framed = "<hc from=\"t1ht lead\">\n[spoken] yes, merge it\n</hc>";
        assert_eq!(ledger.arrived(&voyager, "p2", framed), Kind::Typed);
        assert_eq!(ledger.arrived(&voyager, "p3", &prompt("yes")), Kind::Spoken);
    }

    #[test]
    fn a_refused_send_leaves_no_open_record() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("voyager");
        ledger.sent(&voyager, &prompt("rename it"));
        ledger.refused(&voyager, &prompt("rename it"));
        assert_eq!(
            ledger.arrived(&voyager, "p1", &prompt("rename it")),
            Kind::Typed
        );
    }

    #[test]
    fn a_start_closes_every_open_record() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("voyager");
        ledger.sent(&voyager, &prompt("rename it"));
        ledger.sent(&voyager, &chat_prompt("and move it"));
        ledger.started(&voyager);
        assert_eq!(
            ledger.arrived(&voyager, "p1", &prompt("rename it")),
            Kind::Typed
        );
        assert_eq!(
            ledger.arrived(&voyager, "p2", &chat_prompt("and move it")),
            Kind::Typed
        );
    }

    #[test]
    fn a_prompt_arriving_closes_the_uncertain_sends_before_it() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("voyager");
        ledger.sent(&voyager, &prompt("yes"));
        ledger.sent(&voyager, &prompt("open the roadmap"));
        assert_eq!(
            ledger.arrived(&voyager, "p1", &prompt("open the roadmap")),
            Kind::Spoken
        );
        assert_eq!(ledger.arrived(&voyager, "p2", &prompt("yes")), Kind::Typed);
    }

    #[test]
    fn the_same_words_sent_twice_are_claimed_once_each() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("voyager");
        ledger.sent(&voyager, &prompt("yes"));
        ledger.sent(&voyager, &prompt("yes"));
        assert_eq!(ledger.arrived(&voyager, "p1", &prompt("yes")), Kind::Spoken);
        assert_eq!(ledger.arrived(&voyager, "p2", &prompt("yes")), Kind::Spoken);
        assert_eq!(ledger.arrived(&voyager, "p3", &prompt("yes")), Kind::Typed);
    }

    #[test]
    fn an_app_message_is_app_only_when_the_app_sent_it() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("voyager");
        ledger.sent(&voyager, &app_prompt("take over"));
        assert_eq!(
            ledger.arrived(&voyager, "p1", &app_prompt("take over")),
            Kind::App
        );
        assert_eq!(
            ledger.arrived(&voyager, "p2", &app_prompt("take over")),
            Kind::Typed
        );
    }

    #[test]
    fn only_the_parts_that_start_with_the_mark_are_read_aloud() {
        for (text, aloud) in [
            ("[vy] [aloud] Done.", Some("Done.")),
            ("[vy]\n[aloud] Done.", Some("Done.")),
            ("[aloud] Done.", Some("Done.")),
            (
                "[vy] [aloud] Done.\n\n[vy] An agent tidied up.",
                Some("Done.\n\n"),
            ),
            ("[vy] The loop is here. [vy] [aloud] Done.", Some("Done.")),
            (
                "[vy] [aloud] One. [vy] Two. [vy] [aloud] Three.",
                Some("One. Three."),
            ),
            ("[vy] Done.", None),
            ("Done.", None),
            ("[vy] I start it with [aloud].", None),
            ("[aloud] A thought.\n[vy] Done.", None),
        ] {
            let found = read_aloud(text).map(|aloud| aloud.words);
            assert_eq!(found.as_deref(), aloud, "{text}");
        }
        assert!(BY_VOICE.contains(&format!("{REPLY_MARKER} {ALOUD}")));
    }

    #[test]
    fn an_answer_is_joined_when_a_part_read_aloud_starts_with_the_joined_mark() {
        for (text, words, joined) in [
            ("[vy] [aloud] [joined] Done.", "Done.", true),
            ("[vy] [aloud]\n[joined] Done.", "Done.", true),
            (
                "[vy] An agent tidied up. [vy] [aloud] [joined] Done.",
                "Done.",
                true,
            ),
            (
                "[vy] [aloud] One. [vy] [aloud] [joined] Two.",
                "One. Two.",
                true,
            ),
            ("[vy] [aloud] It says [joined].", "It says [joined].", false),
        ] {
            let aloud = Aloud {
                words: words.into(),
                joined,
            };
            assert_eq!(read_aloud(text), Some(aloud), "{text}");
        }
        assert!(ADDED.contains(&format!("{REPLY_MARKER} {ALOUD} {JOINED}")));
    }

    #[test]
    fn a_long_addition_handed_over_in_a_file_still_joins_the_request_before_it() {
        let file = std::path::Path::new("/tmp/long.txt");
        let handed = handoff_prompt(&added_prompt("and the rest"), file);
        assert!(is_spoken(&handed));
        assert!(handed.contains(ADDED), "{handed}");
        assert!(!handoff_prompt(&prompt("the start"), file).contains(ADDED));
    }

    serves!(
        Principle::VoiceIsThePersons,
        a_crew_message_or_typed_keys_are_never_spoken_even_with_a_spoken_marker,
        a_spoken_request_the_agent_cli_wrapped_as_pasted_content_is_still_spoken,
        an_open_spoken_yes_never_claims_a_later_crew_message_that_starts_with_it
    );
}

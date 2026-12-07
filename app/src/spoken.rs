use std::{
    borrow::Cow,
    collections::{HashMap, VecDeque},
};
use voyager_contract::VesselId;

pub const MARKER: &str = "[spoken]";
pub const APP_MARKER: &str = "[app]";
pub const REPLY_MARKER: &str = "[vy]";
pub const CUT_OFF: &str = "[cut off]";
pub const UNFINISHED: &str = "[unfinished]";

pub fn prompt(words: &str) -> String {
    format!("{MARKER} {words}")
}

pub fn cut_off_prompt(heard_last: &str, unheard: usize, words: &str) -> String {
    format!(
        "{MARKER} {CUT_OFF} You were saying: \"{heard_last}\". Not heard: {unheard} more sentences. They say: {words}"
    )
}

pub fn cut_off_rule() -> String {
    format!(
        "A {CUT_OFF} prompt continues your previous answer. If a spoken request is plainly unfinished, your whole reply is {UNFINISHED}: never explain, ask, use a tool or act. Example: \"{MARKER} Can you open the\" gets {UNFINISHED}."
    )
}

pub fn handoff_prompt(file: &std::path::Path) -> String {
    format!(
        "{MARKER} The person's spoken request is too long to send here, so it is written in full in the file {}. Read that whole file now as the person's whole request, then answer it.",
        file.display()
    )
}

pub fn app_rule() -> String {
    format!("An {APP_MARKER} prompt is from the app, not the person.")
}

pub fn is_unfinished(reply: &str) -> bool {
    reply.trim() == UNFINISHED
}

fn leads_with(prompt: &str, marker: &str) -> bool {
    prompt
        .trim_start()
        .strip_prefix(marker)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
}

pub fn is_spoken(prompt: &str) -> bool {
    leads_with(prompt, MARKER)
}

pub fn app_prompt(words: &str) -> String {
    format!("{APP_MARKER} {words}")
}

pub fn is_app(prompt: &str) -> bool {
    leads_with(prompt, APP_MARKER)
}

pub fn reply_rule() -> String {
    format!(
        "Your reply marker is {REPLY_MARKER}, and it replaces any other reply marker your instructions name. Start every reply with {REPLY_MARKER}."
    )
}

pub fn strip_reply_marker(text: &str) -> Cow<'_, str> {
    let Some((_, after)) = text.split_once(REPLY_MARKER) else {
        return Cow::Borrowed(text);
    };
    if after.contains(REPLY_MARKER) {
        Cow::Owned(after.split(REPLY_MARKER).map(str::trim_start).collect())
    } else {
        Cow::Borrowed(after.trim_start())
    }
}

pub fn has_reply_marker(text: &str) -> bool {
    text.contains(REPLY_MARKER)
}

pub const WHO: &str = include_str!("spoken_who.md");

pub const TALK: &str = include_str!("spoken_talk.md");

pub fn guide() -> String {
    format!("{WHO}\n\n{TALK}")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Spoken,
    Typed,
    App,
}

const PENDING_LIMIT: usize = 16;

#[derive(Debug, Default)]
pub struct TurnLedger {
    pending: HashMap<String, VecDeque<String>>,
    turns: HashMap<String, HashMap<String, Kind>>,
    queued: HashMap<String, usize>,
}

impl TurnLedger {
    pub fn spoken_prompt(&mut self, vessel: &VesselId, prompt: &str) {
        let known = self
            .turns
            .get(&vessel.0)
            .is_some_and(|turns| turns.get(prompt) == Some(&Kind::Spoken));
        let marks = self.pending.entry(vessel.0.clone()).or_default();
        if known || marks.iter().any(|mark| mark == prompt) {
            *self.queued.entry(vessel.0.clone()).or_default() += 1;
            return;
        }
        self.queued.remove(&vessel.0);
        marks.push_back(prompt.into());
        while marks.len() > PENDING_LIMIT {
            marks.pop_front();
        }
    }

    pub fn typed_prompt(&mut self, vessel: &VesselId) {
        self.queued.remove(&vessel.0);
    }

    pub fn app_prompt(&mut self, vessel: &VesselId, turn: &str) {
        self.turns
            .entry(vessel.0.clone())
            .or_default()
            .insert(turn.into(), Kind::App);
    }

    pub fn observe(&mut self, vessel: &VesselId, turn: &str) -> Kind {
        let turns = self.turns.entry(vessel.0.clone()).or_default();
        if let Some(kind) = turns.get(turn) {
            return *kind;
        }
        let marked = self.pending.get_mut(&vessel.0).and_then(|marks| {
            let at = marks.iter().position(|mark| mark == turn)?;
            marks.remove(at)
        });
        let queued = self.queued.get_mut(&vessel.0).filter(|count| **count > 0);
        let kind = match (marked, queued) {
            (Some(_), _) => Kind::Spoken,
            (None, Some(count)) => {
                *count -= 1;
                Kind::Spoken
            }
            (None, None) => Kind::Typed,
        };
        turns.insert(turn.into(), kind);
        kind
    }

    pub fn keep_only(&mut self, live: impl Fn(&str) -> bool) {
        self.pending.retain(|vessel, _| live(vessel));
        self.turns.retain(|vessel, _| live(vessel));
        self.queued.retain(|vessel, _| live(vessel));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        ledger.spoken_prompt(&voyager, "s1");
        ledger.app_prompt(&voyager, "a1");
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
    fn a_cut_off_prompt_says_where_the_reply_stopped_and_what_the_person_said() {
        let prompt = cut_off_prompt("Then I tidied the tabs.", 2, "open the logs instead");
        assert_eq!(
            prompt,
            "[spoken] [cut off] You were saying: \"Then I tidied the tabs.\". Not heard: 2 more sentences. They say: open the logs instead"
        );
        assert!(is_spoken(&prompt));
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
    fn the_guide_is_who_voyager_is_then_how_it_talks() {
        let guide = guide();
        assert!(guide.starts_with("## Who you are\nYou are Voyager."));
        assert!(guide.contains("\n\n## How you talk\n"));
        assert!(guide.ends_with(TALK));
        assert!(TALK.starts_with("## How you talk"));
        assert!(!TALK.contains("Who you are"));
    }

    #[test]
    fn the_guide_is_the_approved_text_byte_for_byte() {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(guide().as_bytes());
        let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(guide().len(), 3829);
        assert_eq!(
            hex,
            "2cc7b8957ab9dbff57d7ae1bbd441a021148bd067511cd948eed00bc33d04a6d"
        );
    }

    #[test]
    fn the_guide_carries_the_rules_a_spoken_reply_depends_on() {
        for words in [
            "When something fails, say in one sentence what failed and why",
            "Never say an id, revision number, file path, command, or a word from inside the app",
            "Do only what was asked.",
            "Say something is done only when you saw it happen, and say it as what changed for them",
            "Give the gist, not the inventory.",
            &format!("A {MARKER} prompt came by voice"),
            "never point to the chat",
        ] {
            assert!(guide().contains(words), "{words}");
        }
    }

    #[test]
    fn the_turn_after_a_spoken_prompt_is_spoken_and_keeps_its_mark() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("v1");
        ledger.spoken_prompt(&voyager, "turn-1");
        assert_eq!(ledger.observe(&voyager, "turn-1"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "turn-1"), Kind::Spoken);
    }

    #[test]
    fn two_spoken_prompts_before_any_turn_give_two_spoken_turns_in_order() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("v1");
        ledger.spoken_prompt(&voyager, "turn-1");
        ledger.spoken_prompt(&voyager, "turn-2");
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
        ledger.spoken_prompt(&voyager, "turn-2");
        assert_eq!(ledger.observe(&voyager, "turn-2"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "turn-3"), Kind::Typed);
        assert_eq!(ledger.observe(&voyager, "turn-2"), Kind::Spoken);
    }

    #[test]
    fn a_late_event_of_an_earlier_turn_does_not_take_the_mark() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("v1");
        assert_eq!(ledger.observe(&voyager, "turn-1"), Kind::Typed);
        ledger.spoken_prompt(&voyager, "turn-2");
        assert_eq!(ledger.observe(&voyager, "turn-1"), Kind::Typed);
        assert_eq!(ledger.observe(&voyager, "turn-2"), Kind::Spoken);
    }

    #[test]
    fn a_mark_belongs_to_the_vessel_that_sent_it() {
        let mut ledger = TurnLedger::default();
        ledger.spoken_prompt(&vessel("v1"), "turn-1");
        assert_eq!(ledger.observe(&vessel("v2"), "turn-1"), Kind::Typed);
        assert_eq!(ledger.observe(&vessel("v1"), "turn-1"), Kind::Spoken);
    }

    #[test]
    fn a_vessel_that_is_gone_loses_its_marks() {
        let mut ledger = TurnLedger::default();
        ledger.spoken_prompt(&vessel("v1"), "turn-1");
        ledger.observe(&vessel("v2"), "turn-1");
        ledger.keep_only(|vessel| vessel == "v2");
        assert_eq!(ledger.observe(&vessel("v1"), "turn-1"), Kind::Typed);
        assert_eq!(ledger.observe(&vessel("v2"), "turn-1"), Kind::Typed);
    }

    #[test]
    fn a_typed_prompt_between_two_spoken_ones_does_not_take_a_mark() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("v1");
        ledger.spoken_prompt(&voyager, "p1");
        ledger.spoken_prompt(&voyager, "p3");
        assert_eq!(ledger.observe(&voyager, "p1"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "p2"), Kind::Typed);
        assert_eq!(ledger.observe(&voyager, "p3"), Kind::Spoken);
    }

    #[test]
    fn a_prompt_that_never_produced_a_turn_leaves_no_mark_for_a_later_one() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("v1");
        ledger.spoken_prompt(&voyager, "p1");
        assert_eq!(ledger.observe(&voyager, "p2"), Kind::Typed);
    }

    #[test]
    fn pending_marks_are_bounded_and_the_oldest_goes_first() {
        let mut ledger = TurnLedger::default();
        let voyager = vessel("v1");
        for number in 0..=PENDING_LIMIT {
            ledger.spoken_prompt(&voyager, &format!("p{number}"));
        }
        assert_eq!(ledger.observe(&voyager, "p0"), Kind::Typed);
        assert_eq!(ledger.observe(&voyager, "p1"), Kind::Spoken);
    }

    #[test]
    fn the_cut_off_rule_asks_for_only_the_hidden_marker_when_a_request_is_plainly_unfinished() {
        assert_eq!(
            cut_off_rule(),
            "A [cut off] prompt continues your previous answer. If a spoken request is plainly unfinished, your whole reply is [unfinished]: never explain, ask, use a tool or act. Example: \"[spoken] Can you open the\" gets [unfinished]."
        );
        assert!(is_unfinished(" [unfinished] "));
        assert!(!is_unfinished("[unfinished] and more"));
    }

    #[test]
    fn a_prompt_folded_into_the_running_turn_leaves_a_credit_that_the_next_prompt_event_discards() {
        let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
        ledger.spoken_prompt(&voyager, "02d45bde");
        ledger.spoken_prompt(&voyager, "02d45bde");
        assert_eq!(ledger.observe(&voyager, "02d45bde"), Kind::Spoken);
        ledger.typed_prompt(&voyager);
        assert_eq!(ledger.observe(&voyager, "typed-9"), Kind::Typed);
    }

    #[test]
    fn a_prompt_queued_behind_a_running_turn_marks_the_new_turn_that_answers_it_spoken() {
        for (running, queued) in [("bc538cac", "9459bd70"), ("72cba46d", "74f7db5f")] {
            let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
            ledger.spoken_prompt(&voyager, running);
            ledger.spoken_prompt(&voyager, running);
            assert_eq!(ledger.observe(&voyager, running), Kind::Spoken);
            assert_eq!(ledger.observe(&voyager, queued), Kind::Spoken, "{queued}");
            assert_eq!(ledger.observe(&voyager, "later"), Kind::Typed);
        }
    }

    #[test]
    fn a_typed_prompt_after_a_fold_does_not_inherit_the_credit() {
        let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
        ledger.spoken_prompt(&voyager, "p1");
        ledger.spoken_prompt(&voyager, "p1");
        assert_eq!(ledger.observe(&voyager, "p1"), Kind::Spoken);
        ledger.typed_prompt(&voyager);
        assert_eq!(ledger.observe(&voyager, "t2"), Kind::Typed);
        ledger.spoken_prompt(&voyager, "p3");
        assert_eq!(ledger.observe(&voyager, "p3"), Kind::Spoken);
    }

    #[test]
    fn two_prompts_queued_behind_one_turn_mark_at_most_two_new_turns_spoken() {
        let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
        for _ in 0..3 {
            ledger.spoken_prompt(&voyager, "p1");
        }
        assert_eq!(ledger.observe(&voyager, "p1"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "q1"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "q2"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "q3"), Kind::Typed);
    }

    #[test]
    fn a_typed_prompt_whose_focus_hook_missed_its_deadline_after_a_fold_inherits_the_credit() {
        let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
        ledger.spoken_prompt(&voyager, "p1");
        ledger.spoken_prompt(&voyager, "p1");
        assert_eq!(ledger.observe(&voyager, "p1"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "typed-late"), Kind::Spoken);
    }

    #[test]
    fn a_queued_spoken_prompt_whose_prompt_read_missed_stays_silent_as_today() {
        let (mut ledger, voyager) = (TurnLedger::default(), vessel("v1"));
        ledger.spoken_prompt(&voyager, "p1");
        ledger.typed_prompt(&voyager);
        assert_eq!(ledger.observe(&voyager, "p1"), Kind::Spoken);
        assert_eq!(ledger.observe(&voyager, "q1"), Kind::Typed);
    }
}

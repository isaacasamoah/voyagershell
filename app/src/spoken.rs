use std::{
    borrow::Cow,
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};
use voyager_contract::VesselId;
pub use voyager_contract::socket::TurnKind as Kind;

pub const MARKER: &str = "[spoken]";
pub const CHAT: &str = "[chat]";
pub const REPLY_MARKER: &str = "[vy]";
pub const CUT_OFF: &str = "[cut off]";
pub const WHOLE: &str = "[whole]";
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

pub fn whole_prompt(words: &str) -> String {
    format!(
        "{MARKER} {WHOLE} The earlier part was cut off and may already have changed things. Make your first tool call a read that checks what already happened. Request: {words}"
    )
}

pub fn chat_prompt(words: &str) -> String {
    format!("{CHAT} {words}")
}

pub fn chat_rule() -> String {
    format!(
        "A {CHAT} prompt was typed in the chat window. Answer it in writing, in your usual written style, and never speak it."
    )
}

pub fn handoff_prompt(prompt: &str, file: &std::path::Path) -> String {
    match kind_of(prompt) {
        Kind::Chat => format!(
            "{CHAT} The person's typed message is too long to send here, so it is written in full in the file {}. Read that whole file now as the person's whole message, then answer it.",
            file.display()
        ),
        Kind::Spoken | Kind::Typed => format!(
            "{MARKER} The person's spoken request is too long to send here, so it is written in full in the file {}. Read that whole file now as the person's whole request, then answer it.",
            file.display()
        ),
    }
}

pub fn whole_rule() -> String {
    format!(
        "A {WHOLE} prompt replaces your previous spoken request, which was cut short. Answer it in one reply. Before acting again, check the state of anything the earlier part started, and say what was already done."
    )
}

pub fn is_unfinished(reply: &str) -> bool {
    reply.trim() == UNFINISHED
}

fn marked(prompt: &str, marker: &str) -> bool {
    prompt
        .trim_start()
        .strip_prefix(marker)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
}

pub fn kind_of(prompt: &str) -> Kind {
    if marked(prompt, MARKER) {
        Kind::Spoken
    } else if marked(prompt, CHAT) {
        Kind::Chat
    } else {
        Kind::Typed
    }
}

pub fn is_spoken(prompt: &str) -> bool {
    kind_of(prompt) == Kind::Spoken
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

const BY_VOICE: &str = "## By voice\n";

pub fn written_guide() -> String {
    let guide = guide();
    let Some(start) = guide.find(BY_VOICE) else {
        return guide;
    };
    let after = start + BY_VOICE.len();
    let end = guide[after..]
        .find("\n## ")
        .map_or(guide.len(), |at| after + at + 1);
    format!("{}{}", &guide[..start], &guide[end..])
}

const PENDING_LIMIT: usize = 16;

#[derive(Debug, Default)]
pub struct TurnLedger {
    pending: HashMap<String, VecDeque<(String, Kind)>>,
    turns: HashMap<String, HashMap<String, Kind>>,
    queued: HashMap<String, VecDeque<Kind>>,
}

impl TurnLedger {
    pub fn marked_prompt(&mut self, vessel: &VesselId, prompt: &str, kind: Kind) {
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
        self.pending.retain(|vessel, _| live(vessel));
        self.turns.retain(|vessel, _| live(vessel));
        self.queued.retain(|vessel, _| live(vessel));
    }
}

pub const ARRIVAL_WAIT: Duration = Duration::from_secs(3);
const LOG_LIMIT: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SendNo(u64);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Verdict {
    Speak,
    Drop,
    Wait,
    Replaced(Vec<String>),
}

#[derive(Debug)]
enum Entry {
    Sent(SendNo),
    Arrived(String),
}

#[derive(Debug)]
struct Join {
    first: SendNo,
    next: Option<SendNo>,
    asked: Option<Instant>,
    uncertain: bool,
}

#[derive(Debug, Default)]
struct Log {
    sent: u64,
    entries: VecDeque<Entry>,
    joins: Vec<Join>,
    answered: HashSet<String>,
}

impl Log {
    fn sending(&mut self) -> SendNo {
        self.sent += 1;
        let no = SendNo(self.sent);
        self.push(Entry::Sent(no));
        no
    }

    fn push(&mut self, entry: Entry) {
        self.entries.push_back(entry);
        while self.entries.len() > LOG_LIMIT {
            if let Some(Entry::Arrived(turn)) = self.entries.pop_front() {
                self.answered.remove(&turn);
            }
        }
        let entries = &self.entries;
        self.joins.retain(|join| {
            entries
                .iter()
                .any(|entry| matches!(entry, Entry::Sent(no) if *no == join.first))
        });
    }

    fn unsent(&mut self, no: SendNo) {
        self.entries
            .retain(|entry| !matches!(entry, Entry::Sent(sent) if *sent == no));
        self.joins
            .retain(|join| join.first != no && join.next != Some(no));
    }

    fn arrived(&mut self, turn: &str) {
        let seen = self
            .entries
            .iter()
            .any(|entry| matches!(entry, Entry::Arrived(id) if id == turn));
        if !seen {
            self.push(Entry::Arrived(turn.into()));
            return;
        }
        let first = self.sent_before(turn);
        for join in self
            .joins
            .iter_mut()
            .filter(|join| Some(join.first) == first)
        {
            join.uncertain = true;
        }
    }

    fn window(&self, no: SendNo) -> Option<Vec<&str>> {
        let at = self
            .entries
            .iter()
            .position(|entry| matches!(entry, Entry::Sent(sent) if *sent == no))?;
        Some(
            self.entries
                .iter()
                .skip(at + 1)
                .map_while(|entry| match entry {
                    Entry::Arrived(turn) => Some(turn.as_str()),
                    Entry::Sent(_) => None,
                })
                .collect(),
        )
    }

    fn sent_before(&self, turn: &str) -> Option<SendNo> {
        let at = self
            .entries
            .iter()
            .position(|entry| matches!(entry, Entry::Arrived(id) if id == turn))?;
        self.entries
            .iter()
            .take(at)
            .rev()
            .find_map(|entry| match entry {
                Entry::Sent(no) => Some(*no),
                Entry::Arrived(_) => None,
            })
    }

    fn open(&mut self, first: SendNo) -> bool {
        let Some(window) = self.window(first) else {
            return false;
        };
        let free = !window.iter().any(|turn| self.answered.contains(*turn))
            && !self.joins.iter().any(|join| join.first == first);
        if free {
            self.joins.push(Join {
                first,
                next: None,
                asked: None,
                uncertain: false,
            });
        }
        free
    }

    fn replaced(&mut self, first: SendNo, next: SendNo) {
        if let Some(join) = self.joins.iter_mut().find(|join| join.first == first) {
            join.next = Some(next);
        }
    }

    fn abandon(&mut self, first: SendNo) {
        self.joins
            .retain(|join| join.first != first || join.next.is_some());
    }

    fn verdict(&mut self, turn: &str, now: Instant) -> Verdict {
        let Some(first) = self.sent_before(turn) else {
            return Verdict::Speak;
        };
        let Some(at) = self.joins.iter().position(|join| join.first == first) else {
            return Verdict::Speak;
        };
        if self.joins[at].uncertain {
            return Verdict::Speak;
        }
        let Some(next) = self.joins[at].next else {
            return Verdict::Wait;
        };
        let whole: Vec<String> = self
            .window(next)
            .unwrap_or_default()
            .into_iter()
            .map(str::to_owned)
            .collect();
        if !whole.is_empty() {
            return Verdict::Replaced(whole);
        }
        let asked = *self.joins[at].asked.get_or_insert(now);
        if now.saturating_duration_since(asked) < ARRIVAL_WAIT {
            Verdict::Wait
        } else {
            Verdict::Speak
        }
    }

    fn start(&mut self, turn: &str, now: Instant) -> Verdict {
        let verdict = self.verdict(turn, now);
        if matches!(verdict, Verdict::Speak | Verdict::Drop) {
            self.answered.insert(turn.into());
        }
        verdict
    }
}

#[derive(Clone, Debug, Default)]
pub struct Joins {
    log: Arc<Mutex<Log>>,
}

impl Joins {
    fn log(&self) -> std::sync::MutexGuard<'_, Log> {
        self.log.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn sending(&self) -> SendNo {
        self.log().sending()
    }

    pub fn unsent(&self, no: SendNo) {
        self.log().unsent(no);
    }

    pub fn arrived(&self, turn: &str) {
        self.log().arrived(turn);
    }

    pub fn open(&self, first: SendNo) -> Option<Opened> {
        self.log().open(first).then(|| Opened {
            joins: self.clone(),
            first,
            continued: false,
        })
    }

    pub fn verdict(&self, turn: &str, now: Instant) -> Verdict {
        self.log().verdict(turn, now)
    }

    pub fn start(&self, turn: &str, now: Instant) -> Verdict {
        self.log().start(turn, now)
    }

    pub fn answered(&self, turn: &str) {
        self.log().answered.insert(turn.into());
    }

    pub fn window_of(&self, first: SendNo) -> Vec<String> {
        self.log()
            .window(first)
            .unwrap_or_default()
            .into_iter()
            .map(str::to_owned)
            .collect()
    }
}

#[derive(Debug)]
pub struct Opened {
    joins: Joins,
    first: SendNo,
    continued: bool,
}

impl Opened {
    pub fn replaced(mut self, next: SendNo) {
        self.joins.log().replaced(self.first, next);
        self.continued = true;
    }

    pub fn first(&self) -> SendNo {
        self.first
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        if !self.continued {
            self.joins.log().abandon(self.first);
        }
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
    fn the_written_guide_is_the_guide_without_its_by_voice_section() {
        let guide = guide();
        let written = written_guide();
        assert!(guide.contains("## By voice\n"));
        assert!(!written.contains("## By voice"));
        assert!(!written.contains("came by voice"));
        assert_eq!(guide.len() - written.len(), 178);
        assert!(written.contains("## Truth and actions") && written.contains("## Examples"));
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

    fn later(at: Instant, millis: u64) -> Instant {
        at + Duration::from_millis(millis)
    }

    #[test]
    fn a_whole_prompt_is_spoken_and_says_it_replaces_the_request() {
        let prompt = whole_prompt("open the roadmap in the build fleet");
        assert_eq!(
            prompt,
            "[spoken] [whole] The earlier part was cut off and may already have changed things. Make your first tool call a read that checks what already happened. Request: open the roadmap in the build fleet"
        );
        assert!(is_spoken(&prompt));
    }

    #[test]
    fn the_whole_rule_asks_for_one_reply_that_checks_before_acting_again() {
        assert_eq!(
            whole_rule(),
            "A [whole] prompt replaces your previous spoken request, which was cut short. Answer it in one reply. Before acting again, check the state of anything the earlier part started, and say what was already done."
        );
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
    fn the_first_reply_is_replaced_when_its_event_arrives_after_the_onset() {
        let (joins, now) = (Joins::default(), Instant::now());
        let first = joins.sending();
        let opened = joins.open(first).expect("the onset opens a join");
        joins.arrived("p1");
        assert_eq!(joins.verdict("p1", now), Verdict::Wait);
        let next = joins.sending();
        opened.replaced(next);
        assert_eq!(joins.verdict("p1", now), Verdict::Wait);
        joins.arrived("p2");
        assert_eq!(joins.start("p1", now), Verdict::Replaced(vec!["p2".into()]));
        assert_eq!(joins.start("p2", now), Verdict::Speak);
    }

    #[test]
    fn the_onset_holds_a_first_reply_that_has_not_started() {
        let (joins, now) = (Joins::default(), Instant::now());
        let first = joins.sending();
        joins.arrived("p1");
        let opened = joins.open(first).expect("the reply had not started");
        assert_eq!(joins.start("p1", now), Verdict::Wait);
        drop(opened);
        assert_eq!(joins.start("p1", now), Verdict::Speak);
    }

    #[test]
    fn a_first_reply_that_started_before_the_onset_opens_no_join() {
        let (joins, now) = (Joins::default(), Instant::now());
        let first = joins.sending();
        joins.arrived("p1");
        assert_eq!(joins.start("p1", now), Verdict::Speak);
        assert!(joins.open(first).is_none());
    }

    #[test]
    fn a_continuation_whose_event_never_arrives_drops_nothing() {
        let (joins, now) = (Joins::default(), Instant::now());
        let first = joins.sending();
        joins.arrived("p1");
        let opened = joins.open(first).expect("join");
        opened.replaced(joins.sending());
        assert_eq!(joins.verdict("p1", now), Verdict::Wait);
        assert_eq!(joins.verdict("p1", later(now, 2_900)), Verdict::Wait);
        assert_eq!(joins.start("p1", later(now, 3_000)), Verdict::Speak);
    }

    #[test]
    fn a_first_half_whose_event_never_arrives_drops_nothing() {
        let (joins, now) = (Joins::default(), Instant::now());
        let first = joins.sending();
        let opened = joins.open(first).expect("join");
        opened.replaced(joins.sending());
        joins.arrived("p2");
        assert_eq!(joins.start("p1", now), Verdict::Speak);
        assert_eq!(joins.start("p2", now), Verdict::Speak);
    }

    #[test]
    fn a_first_half_event_that_arrives_after_the_continuation_was_sent_drops_nothing() {
        let (joins, now) = (Joins::default(), Instant::now());
        let first = joins.sending();
        let opened = joins.open(first).expect("join");
        opened.replaced(joins.sending());
        joins.arrived("p1");
        joins.arrived("p2");
        assert_eq!(joins.start("p1", now), Verdict::Speak);
        assert_eq!(joins.start("p2", now), Verdict::Speak);
    }

    #[test]
    fn a_chain_of_three_replaces_the_first_two_and_speaks_the_last() {
        let (joins, now) = (Joins::default(), Instant::now());
        let first = joins.sending();
        joins.arrived("p1");
        let opened = joins.open(first).expect("first join");
        let second = joins.sending();
        opened.replaced(second);
        joins.arrived("p2");
        let opened = joins.open(second).expect("second join");
        let third = joins.sending();
        opened.replaced(third);
        joins.arrived("p3");
        assert_eq!(joins.start("p1", now), Verdict::Replaced(vec!["p2".into()]));
        assert_eq!(joins.start("p2", now), Verdict::Replaced(vec!["p3".into()]));
        assert_eq!(joins.start("p3", now), Verdict::Speak);
    }

    #[test]
    fn two_identical_requests_are_told_apart_by_their_turns() {
        let (joins, now) = (Joins::default(), Instant::now());
        let first = joins.sending();
        joins.arrived("p1");
        assert_eq!(joins.start("p1", now), Verdict::Speak);
        let again = joins.sending();
        joins.arrived("p2");
        let opened = joins
            .open(again)
            .expect("the second request had not started");
        opened.replaced(joins.sending());
        joins.arrived("p3");
        assert!(joins.open(first).is_none());
        assert_eq!(joins.start("p2", now), Verdict::Replaced(vec!["p3".into()]));
        assert_eq!(joins.start("p3", now), Verdict::Speak);
    }

    #[test]
    fn a_refused_continuation_lets_the_first_reply_speak() {
        let (joins, now) = (Joins::default(), Instant::now());
        let first = joins.sending();
        joins.arrived("p1");
        let opened = joins.open(first).expect("join");
        let next = joins.sending();
        joins.unsent(next);
        drop(opened);
        assert_eq!(joins.start("p1", now), Verdict::Speak);
    }

    #[test]
    fn a_turn_no_join_names_is_spoken() {
        let joins = Joins::default();
        joins.arrived("p9");
        assert_eq!(joins.start("p9", Instant::now()), Verdict::Speak);
        assert_eq!(joins.start("unknown", Instant::now()), Verdict::Speak);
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

    #[test]
    fn a_repeat_prompt_event_makes_the_join_uncertain_so_both_replies_play() {
        let (joins, now) = (Joins::default(), Instant::now());
        let first = joins.sending();
        joins.arrived("bc538cac");
        let opened = joins.open(first).expect("join");
        opened.replaced(joins.sending());
        joins.arrived("bc538cac");
        assert_eq!(joins.start("bc538cac", now), Verdict::Speak);
        assert_eq!(joins.start("9459bd70", now), Verdict::Speak);
    }
}

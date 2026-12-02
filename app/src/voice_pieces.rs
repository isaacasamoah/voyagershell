use crate::{
    speech::{Fault, Hearing, SAMPLE_RATE, Utterance},
    voice_layer::Vocabulary,
    voice_parts::Trace,
};
use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread::Scope,
};

const AROUND_WORDS: usize = 6;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Heard {
    Words(String),
    Missing(Fault),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    part: usize,
    seconds: u64,
    heard: Heard,
}

impl Entry {
    pub fn new(part: usize, samples: usize, heard: Heard) -> Self {
        let rate = SAMPLE_RATE as usize;
        Self {
            part,
            seconds: ((samples + rate / 2) / rate) as u64,
            heard,
        }
    }

    fn words(&self) -> Option<&str> {
        match &self.heard {
            Heard::Words(words) => Some(words.trim()),
            Heard::Missing(_) => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct Record {
    entries: Vec<Entry>,
}

impl Record {
    pub fn settle(&mut self, entry: Entry) {
        let at = self.entries.partition_point(|kept| kept.part < entry.part);
        self.entries.insert(at, entry);
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn unheard(&self) -> Option<Fault> {
        let mut last = None;
        for entry in &self.entries {
            match &entry.heard {
                Heard::Words(_) => return None,
                Heard::Missing(fault) => last = Some(fault.clone()),
            }
        }
        last
    }

    pub fn text(&self, earlier: &str) -> String {
        let parts = self.entries.len();
        let mut said: Vec<&str> = earlier.split_whitespace().collect();
        let mut text: Vec<String> = Vec::new();
        for (at, entry) in self.entries.iter().enumerate() {
            match entry.words() {
                Some(words) => {
                    said.extend(words.split_whitespace());
                    if !words.is_empty() {
                        text.push(words.to_owned());
                    }
                }
                None => {
                    let before = &said[said.len().saturating_sub(AROUND_WORDS)..];
                    let after: Vec<&str> = self.entries[at + 1..]
                        .iter()
                        .filter_map(Entry::words)
                        .flat_map(str::split_whitespace)
                        .take(AROUND_WORDS)
                        .collect();
                    text.push(missing(entry, parts, before, &after));
                }
            }
        }
        text.join(" ")
    }
}

fn missing(entry: &Entry, parts: usize, before: &[&str], after: &[&str]) -> String {
    let (seconds, part) = (entry.seconds, entry.part);
    let before = match before {
        [] => "the start".to_owned(),
        words => format!("\"…{}\"", words.join(" ")),
    };
    let after = match after {
        [] => "the end".to_owned(),
        words => format!("\"{}…\"", words.join(" ")),
    };
    format!(
        "[not heard: about {seconds} s, part {part} of {parts}, between {before} and {after}; ask the person for this part before you answer]"
    )
}

struct Part {
    number: usize,
    samples: Vec<i16>,
}

#[derive(Clone, Copy)]
pub struct Ear<'a> {
    pub hearing: &'a dyn Hearing,
    pub vocabulary: &'a Vocabulary,
    pub trace: &'a Trace,
}

impl Ear<'_> {
    fn attempt(&self, utterance: &Utterance) -> Result<String, Fault> {
        self.hearing.hear(utterance, &(self.vocabulary)())
    }

    fn hear(&self, part: Part) -> Entry {
        let number = part.number.to_string();
        let samples = part.samples.len();
        let utterance = Utterance {
            samples: part.samples,
        };
        let heard = match self.attempt(&utterance) {
            Ok(words) => Heard::Words(words),
            Err(_) => {
                self.trace.mark_words("piece-retry", &number);
                match self.attempt(&utterance) {
                    Ok(words) => Heard::Words(words),
                    Err(fault) => {
                        self.trace.mark_words("piece-missing", &number);
                        Heard::Missing(fault)
                    }
                }
            }
        };
        if let Heard::Words(words) = &heard {
            self.trace
                .mark_words("piece-heard", &format!("{number}: {words}"));
        }
        Entry::new(part.number, samples, heard)
    }
}

pub struct Hearer {
    parts: Sender<Part>,
    entries: Receiver<Entry>,
    closed: usize,
}

impl Hearer {
    pub fn start<'scope, 'env: 'scope>(scope: &'scope Scope<'scope, 'env>, ear: Ear<'env>) -> Self {
        let (parts, waiting) = mpsc::channel::<Part>();
        let (heard, entries) = mpsc::channel();
        scope.spawn(move || {
            for part in waiting {
                if heard.send(ear.hear(part)).is_err() {
                    return;
                }
            }
        });
        Self {
            parts,
            entries,
            closed: 0,
        }
    }

    pub fn close(&mut self, samples: Vec<i16>) {
        self.closed += 1;
        let _ = self.parts.send(Part {
            number: self.closed,
            samples,
        });
    }

    pub fn record(&mut self) -> Record {
        let mut record = Record::default();
        for _ in 0..std::mem::take(&mut self.closed) {
            match self.entries.recv() {
                Ok(entry) => record.settle(entry),
                Err(_) => break,
            }
        }
        record
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
        thread,
    };

    const SECOND: usize = SAMPLE_RATE as usize;

    fn words(part: usize, seconds: usize, words: &str) -> Entry {
        Entry::new(part, seconds * SECOND, Heard::Words(words.into()))
    }

    fn lost(part: usize, seconds: usize) -> Entry {
        let fault = Fault::Failed("The voice engine did not answer".into());
        Entry::new(part, seconds * SECOND, Heard::Missing(fault))
    }

    fn record(entries: impl IntoIterator<Item = Entry>) -> Record {
        let mut record = Record::default();
        for entry in entries {
            record.settle(entry);
        }
        record
    }

    #[test]
    fn pieces_heard_out_of_order_read_in_the_order_they_were_said() {
        let record = record([
            words(3, 4, "and send it."),
            words(1, 17, "Open the roadmap"),
            words(2, 19, "in the build fleet"),
        ]);
        assert_eq!(
            record.text(""),
            "Open the roadmap in the build fleet and send it."
        );
    }

    #[test]
    fn an_unheard_piece_reads_as_a_marker_with_its_place_and_the_words_around_it() {
        let record = record([
            words(1, 16, "Summarise the open pull requests and"),
            words(2, 17, "read it while I work"),
            lost(3, 18),
            words(4, 15, "Open the calendar."),
            words(5, 15, "Book Friday."),
            words(6, 15, "Thanks for that."),
            words(7, 4, "Go."),
        ]);
        assert_eq!(
            record.text(""),
            "Summarise the open pull requests and read it while I work \
             [not heard: about 18 s, part 3 of 7, between \"…and read it while I work\" \
             and \"Open the calendar. Book Friday. Thanks…\"; \
             ask the person for this part before you answer] \
             Open the calendar. Book Friday. Thanks for that. Go."
        );
        assert_eq!(record.unheard(), None);
    }

    #[test]
    fn an_unheard_first_or_last_piece_is_placed_at_the_start_or_the_end() {
        let first = record([lost(1, 15), words(2, 16, "Open the roadmap.")]);
        assert_eq!(
            first.text(""),
            "[not heard: about 15 s, part 1 of 2, between the start and \"Open the roadmap.…\"; \
             ask the person for this part before you answer] Open the roadmap."
        );
        let last = record([words(1, 16, "Open the roadmap."), lost(2, 3)]);
        assert_eq!(
            last.text(""),
            "Open the roadmap. [not heard: about 3 s, part 2 of 2, between \"…Open the roadmap.\" \
             and the end; ask the person for this part before you answer]"
        );
    }

    #[test]
    fn words_held_from_before_a_pause_are_the_words_before_an_unheard_first_piece() {
        let record = record([lost(1, 2)]);
        assert_eq!(
            record.text("Open the roadmap"),
            "[not heard: about 2 s, part 1 of 1, between \"…Open the roadmap\" and the end; \
             ask the person for this part before you answer]"
        );
    }

    #[test]
    fn a_turn_is_unheard_only_when_no_piece_was_heard() {
        let fault = Fault::Failed("The voice engine did not answer".into());
        assert_eq!(record([lost(1, 15), lost(2, 3)]).unheard(), Some(fault));
        assert_eq!(record([lost(1, 15), words(2, 3, "Go.")]).unheard(), None);
        assert_eq!(Record::default().unheard(), None);
    }

    struct Engine {
        answers: Mutex<VecDeque<Result<&'static str, Fault>>>,
        heard: Mutex<Vec<usize>>,
    }

    impl Engine {
        fn answering(answers: Vec<Result<&'static str, Fault>>) -> Self {
            Self {
                answers: Mutex::new(answers.into()),
                heard: Mutex::default(),
            }
        }
    }

    impl Hearing for Engine {
        fn hear(&self, utterance: &Utterance, _: &[String]) -> Result<String, Fault> {
            self.heard.lock().unwrap().push(utterance.samples.len());
            let answer = self.answers.lock().unwrap().pop_front();
            answer.unwrap_or(Ok("more")).map(str::to_owned)
        }
    }

    fn heard_through(engine: &Engine, pieces: &[usize]) -> String {
        let vocabulary: Vocabulary = Arc::new(Vec::new);
        let trace = Trace::off();
        thread::scope(|scope| {
            let ear = Ear {
                hearing: engine,
                vocabulary: &vocabulary,
                trace: &trace,
            };
            let mut hearer = Hearer::start(scope, ear);
            for seconds in pieces {
                hearer.close(vec![0; seconds * SECOND]);
            }
            hearer.record().text("")
        })
    }

    #[test]
    fn a_failed_hearing_is_tried_once_more_at_once_and_its_words_keep_their_place() {
        let failed = Err(Fault::Failed("busy".into()));
        let engine = Engine::answering(vec![Ok("One."), failed, Ok("Two."), Ok("Three.")]);
        assert_eq!(heard_through(&engine, &[16, 17, 2]), "One. Two. Three.");
        let lengths = engine.heard.lock().unwrap().clone();
        assert_eq!(lengths, [16, 17, 17, 2].map(|seconds| seconds * SECOND));
    }

    #[test]
    fn a_piece_that_fails_twice_is_marked_and_never_tried_a_third_time() {
        let failed = || Err(Fault::Failed("busy".into()));
        let engine = Engine::answering(vec![Ok("One."), failed(), failed(), Ok("Three.")]);
        assert_eq!(
            heard_through(&engine, &[16, 17, 2]),
            "One. [not heard: about 17 s, part 2 of 3, between \"…One.\" and \"Three.…\"; \
             ask the person for this part before you answer] Three."
        );
        assert_eq!(engine.heard.lock().unwrap().len(), 4);
    }
}

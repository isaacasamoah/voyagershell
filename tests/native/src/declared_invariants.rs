use anyhow::{Result, ensure};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;
use std::path::Path;

const MODEL: &str = "tests/native/declared-invariants.toml";

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum Confidence {
    Stated,
    Inferred,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Principle {
    pub id: String,
    pub says: String,
    pub source: String,
    #[serde(default)]
    pub clause: Vec<Clause>,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Clause {
    pub says: String,
    pub why: String,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub id: String,
    pub fact: String,
    pub command: String,
    pub measured: String,
    pub expires: String,
    pub confidence: Confidence,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct OutOfScope {
    pub id: String,
    pub state: String,
    pub why: String,
    pub revisit_when: String,
    pub confidence: Confidence,
}

#[derive(Debug)]
pub struct Model {
    pub principle: Vec<Principle>,
    pub envelope: Vec<Envelope>,
    pub out_of_scope: Vec<OutOfScope>,
}

const KINDS: [&str; 3] = ["principle", "envelope", "out_of_scope"];

fn entries<T: DeserializeOwned>(
    table: &toml::Table,
    kind: &str,
    problems: &mut Vec<String>,
) -> Vec<T> {
    let Some(value) = table.get(kind) else {
        problems.push(format!("No [[{kind}]] entries"));
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        problems.push(format!("{kind} must be an array of tables"));
        return Vec::new();
    };
    let mut parsed = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let label = item
            .get("id")
            .and_then(toml::Value::as_str)
            .map_or_else(|| format!("#{}", index + 1), String::from);
        match item.clone().try_into::<T>() {
            Ok(entry) => parsed.push(entry),
            Err(error) => problems.push(format!("{kind} {label}: {}", error.message())),
        }
    }
    parsed
}

fn code_name(word: &str) -> bool {
    let snake = word.trim_matches('_').contains('_');
    let file = word.rsplit_once('.').is_some_and(|(name, extension)| {
        !name.is_empty()
            && (1..=5).contains(&extension.len())
            && extension.chars().all(|c| c.is_ascii_lowercase())
    });
    snake || file || word.contains("::") || word.contains('/')
}

fn filled(problems: &mut Vec<String>, kind: &str, id: &str, fields: &[(&str, &str)]) {
    for (name, text) in fields {
        if text.trim().is_empty() {
            problems.push(format!("{kind} {id}: {name} is empty"));
        }
    }
}

impl Model {
    pub fn parse(text: &str) -> Result<Self> {
        let table: toml::Table = toml::from_str(text)
            .map_err(|error| anyhow::anyhow!("Declared invariants: {error}"))?;
        let mut problems = Vec::new();
        for key in table.keys().filter(|key| !KINDS.contains(&key.as_str())) {
            problems.push(format!("Unknown section {key}"));
        }
        let model = Model {
            principle: entries(&table, "principle", &mut problems),
            envelope: entries(&table, "envelope", &mut problems),
            out_of_scope: entries(&table, "out_of_scope", &mut problems),
        };
        ensure!(
            problems.is_empty(),
            "Declared invariants:\n{}",
            problems.join("\n")
        );
        Ok(model)
    }

    pub fn validate(&self) -> Result<()> {
        let mut problems = Vec::new();
        let mut seen = BTreeSet::new();
        let ids = self
            .principle
            .iter()
            .map(|entry| entry.id.as_str())
            .chain(self.envelope.iter().map(|entry| entry.id.as_str()))
            .chain(self.out_of_scope.iter().map(|entry| entry.id.as_str()));
        for id in ids {
            if !seen.insert(id) {
                problems.push(format!("Duplicate id {id}"));
            }
        }
        for entry in &self.principle {
            principle_problems(entry, &mut problems);
        }
        for entry in &self.envelope {
            filled(
                &mut problems,
                "envelope",
                &entry.id,
                &[
                    ("id", &entry.id),
                    ("fact", &entry.fact),
                    ("command", &entry.command),
                    ("expires", &entry.expires),
                ],
            );
        }
        for entry in &self.out_of_scope {
            filled(
                &mut problems,
                "out_of_scope",
                &entry.id,
                &[
                    ("id", &entry.id),
                    ("state", &entry.state),
                    ("why", &entry.why),
                    ("revisit_when", &entry.revisit_when),
                ],
            );
        }
        ensure!(problems.is_empty(), "{}", problems.join("\n"));
        Ok(())
    }

    pub fn counts(&self) -> String {
        let unmeasured: Vec<&str> = self
            .envelope
            .iter()
            .filter(|entry| entry.measured.trim().is_empty())
            .map(|entry| entry.id.as_str())
            .collect();
        let stated = self
            .envelope
            .iter()
            .map(|entry| entry.confidence)
            .chain(self.out_of_scope.iter().map(|entry| entry.confidence))
            .filter(|confidence| *confidence == Confidence::Stated)
            .count();
        format!(
            "{} principles, {} envelope entries, {} out of scope, {stated} stated\n\
             envelope entries with no measurement ({}): {}",
            self.principle.len(),
            self.envelope.len(),
            self.out_of_scope.len(),
            unmeasured.len(),
            unmeasured.join(", ")
        )
    }
}

fn principle_problems(entry: &Principle, problems: &mut Vec<String>) {
    let id = &entry.id;
    let mut texts = vec![
        ("id", id.as_str()),
        ("says", entry.says.as_str()),
        ("source", entry.source.as_str()),
    ];
    for clause in &entry.clause {
        texts.extend([
            ("clause says", clause.says.as_str()),
            ("clause why", clause.why.as_str()),
        ]);
    }
    filled(problems, "principle", id, &texts);
    let sentences = std::iter::once(&entry.says).chain(entry.clause.iter().map(|c| &c.says));
    let words = sentences
        .flat_map(|says| says.split_whitespace())
        .map(|word| word.trim_matches(|c: char| !(c.is_alphanumeric() || c == '_')));
    for word in words.filter(|word| code_name(word)) {
        problems.push(format!(
            "principle {id}: says names {word}; say it without a path, :: or snake_case name, so a refactor cannot make it false"
        ));
    }
}

pub fn load(root: &Path) -> Result<Model> {
    let model = Model::parse(&std::fs::read_to_string(root.join(MODEL))?)?;
    model.validate()?;
    Ok(model)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: &str = r#"
[[principle]]
id = "keep-programs"
says = "Programs outlive views."
source = "the user"

[[principle.clause]]
says = "A view never stops a program."
why = "Nothing can watch every view."

[[envelope]]
id = "latency"
fact = "Reply time."
command = "Time it."
measured = ""
expires = "When Core changes"
confidence = "inferred"

[[out_of_scope]]
id = "other-os"
state = "Another platform."
why = "Linux only."
revisit_when = "A port starts."
confidence = "stated"
"#;

    fn failure(text: &str) -> String {
        let model = match Model::parse(text) {
            Ok(model) => model,
            Err(error) => return format!("{error:#}"),
        };
        format!("{:#}", model.validate().unwrap_err())
    }

    fn broken(from: &str, to: &str) -> String {
        assert!(SEED.contains(from), "{from} is not in the seed");
        let message = failure(&SEED.replacen(from, to, 1));
        match message.strip_prefix("Declared invariants:\n") {
            Some(problems) => problems.to_string(),
            None => message,
        }
    }

    #[test]
    fn seed_model_is_valid() {
        let model = Model::parse(SEED).unwrap();
        model.validate().unwrap();
        assert_eq!(
            model.counts(),
            "1 principles, 1 envelope entries, 1 out of scope, 1 stated\n\
             envelope entries with no measurement (1): latency"
        );
    }

    #[test]
    fn an_invariant_entry_is_an_unknown_section() {
        let section = "invariant";
        assert_eq!(
            broken(
                "[[envelope]]",
                &format!(
                    "[[{section}]]\nid = \"keep\"\nprinciple = \"keep-programs\"\n\n[[envelope]]"
                )
            ),
            "Unknown section invariant"
        );
    }

    #[test]
    fn a_principle_refuses_a_check_a_types_or_a_gap_field() {
        for field in [
            "check = [\"journey:quit-and-restore/quitting-the-app-leaves-core-and-every-shell-running\"]",
            "types = [\"app/src/core_viewer.rs#Lease\"]",
            "gap = \"No check yet.\"",
            "type_gap = \"A Run can finish with nothing observed.\"",
        ] {
            let message = broken(
                "source = \"the user\"",
                &format!("source = \"the user\"\n{field}"),
            );
            let name = field.split(' ').next().unwrap();
            assert!(
                message.starts_with("principle keep-programs: unknown field"),
                "{message}"
            );
            assert!(message.contains(&format!("`{name}`")), "{message}");
        }
    }

    #[test]
    fn a_missing_section_is_named() {
        assert_eq!(
            broken("[[envelope]]", "[[ignored_envelope]]"),
            "Unknown section ignored_envelope\nNo [[envelope]] entries"
        );
    }

    #[test]
    fn duplicate_id_names_the_entry() {
        assert!(broken("id = \"other-os\"", "id = \"latency\"").contains("Duplicate id latency"));
        assert!(
            broken("id = \"other-os\"", "id = \"keep-programs\"")
                .contains("Duplicate id keep-programs")
        );
    }

    #[test]
    fn empty_text_fails_except_measured() {
        assert_eq!(
            broken("says = \"Programs outlive views.\"", "says = \"\""),
            "principle keep-programs: says is empty"
        );
        assert_eq!(
            broken("fact = \"Reply time.\"", "fact = \"\""),
            "envelope latency: fact is empty"
        );
        assert_eq!(
            broken("why = \"Linux only.\"", "why = \" \""),
            "out_of_scope other-os: why is empty"
        );
    }

    #[test]
    fn a_confidence_is_a_closed_set() {
        assert!(
            broken("confidence = \"stated\"", "confidence = \"guessed\"")
                .contains("out_of_scope other-os")
        );
    }

    #[test]
    fn a_clause_needs_its_why() {
        assert!(
            broken("why = \"Nothing can watch every view.\"\n", "").contains("missing field `why`")
        );
        assert_eq!(
            broken("why = \"Nothing can watch every view.\"", "why = \" \""),
            "principle keep-programs: clause why is empty"
        );
    }

    #[test]
    fn a_principle_sentence_names_no_code() {
        for name in [
            "voice_parts.rs",
            "app/src/client.rs",
            "Core::begin",
            "send_failure",
        ] {
            assert_eq!(
                broken("outlive views.", &format!("outlive {name}.")),
                format!(
                    "principle keep-programs: says names {name}; say it without a path, :: or snake_case name, so a refactor cannot make it false"
                )
            );
        }
        assert!(
            broken("stops a program.", "stops a program_id.").contains("says names program_id;")
        );
        for word in ["0.1", "person's", "Voyager", "re-run", "U.S"] {
            assert!(!code_name(word), "{word}");
        }
    }

    #[test]
    fn every_problem_is_reported_together() {
        let bad = SEED
            .replacen("id = \"other-os\"", "id = \"latency\"", 1)
            .replacen("fact = \"Reply time.\"", "fact = \"\"", 1);
        assert_eq!(failure(&bad).lines().count(), 2);
    }

    #[test]
    fn committed_model_passes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        load(&root).unwrap();
    }
}

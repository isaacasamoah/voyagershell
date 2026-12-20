use schemars::{JsonSchema, Schema, generate::SchemaSettings};
use serde::{Deserialize, Serialize};

pub const FILE: &str = "orchestration.toml";
pub const SCHEMA_FILE: &str = "orchestration.schema.json";
pub const WORD_LIMIT: usize = 32;

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "How this person's Fleets coordinate. A missing file or section means the plain default, and the app never writes one out."
)]
pub struct Orchestration {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "The state words a Fleet may show, in the order the person works through them. Without this list any word of 1 to 32 characters works."
    )]
    pub states: Option<Vec<State>>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct State {
    #[schemars(description = "The word the Fleet's tab shows.")]
    pub word: StateWord,
    #[schemars(description = "What the word means, in one line.")]
    pub means: Line,
    #[schemars(description = "When to set the word, in one line.")]
    pub when: Line,
}

#[derive(
    Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, JsonSchema,
)]
#[serde(try_from = "String", into = "String")]
pub struct StateWord(#[schemars(length(min = 1, max = WORD_LIMIT))] String);

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(try_from = "String", into = "String")]
pub struct Line(#[schemars(length(min = 1))] String);

fn one_line(value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err("is empty".into());
    }
    if value.chars().any(char::is_control) {
        return Err("must be one line with no control characters".into());
    }
    if value.trim() != value {
        return Err("starts or ends with a space".into());
    }
    Ok(())
}

impl TryFrom<String> for StateWord {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        one_line(&value).map_err(|reason| format!("state word {value:?} {reason}"))?;
        if value.chars().count() > WORD_LIMIT {
            return Err(format!(
                "state word {value:?} is longer than {WORD_LIMIT} characters"
            ));
        }
        Ok(Self(value))
    }
}

impl TryFrom<String> for Line {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        one_line(&value).map_err(|reason| format!("line {value:?} {reason}"))?;
        Ok(Self(value))
    }
}

impl From<StateWord> for String {
    fn from(value: StateWord) -> Self {
        value.0
    }
}

impl From<Line> for String {
    fn from(value: Line) -> Self {
        value.0
    }
}

impl StateWord {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Line {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

pub fn schema() -> Schema {
    SchemaSettings::draft07()
        .into_generator()
        .into_root_schema_for::<Orchestration>()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(value: &str) -> Result<StateWord, String> {
        StateWord::try_from(value.to_owned())
    }

    #[test]
    fn a_word_is_one_to_thirty_two_characters_on_one_line() {
        assert!(word("build").is_ok());
        assert!(word("plan approved").is_ok());
        assert!(word(&"é".repeat(WORD_LIMIT)).is_ok());
        assert!(word(&"é".repeat(WORD_LIMIT + 1)).is_err());
        assert!(word("").is_err());
        assert!(word("two\nlines").is_err());
        assert!(word(" build").is_err());
    }

    #[test]
    fn a_line_has_no_length_limit_but_must_be_one_line() {
        assert!(Line::try_from("x".repeat(500)).is_ok());
        assert!(Line::try_from("a\tb".to_owned()).is_err());
        assert!(Line::try_from("   ".to_owned()).is_err());
    }
}

use crate::kept_file::{self, Kept, Missing};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    fmt, io,
    path::{Path, PathBuf},
};
use toml::Spanned;
use voyager_contract::orchestration::{FILE, Line, Orchestration, SCHEMA_FILE, State, StateWord};
use voyager_contract::settings::FileView;

pub const LAST_GOOD_FILE: &str = "orchestration.last-good.toml";

const LIMIT: u64 = 65536;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Problem {
    pub at: Option<(usize, usize)>,
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.at {
            Some((line, column)) => {
                write!(formatter, "line {line}, column {column}: {}", self.message)
            }
            None => formatter.write_str(&self.message),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOrchestration {
    #[serde(default)]
    states: Option<Vec<RawState>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawState {
    word: Spanned<String>,
    means: Spanned<String>,
    when: Spanned<String>,
}

fn position(text: &str, offset: usize) -> (usize, usize) {
    let before = &text[..offset.min(text.len())];
    let line = before.matches('\n').count() + 1;
    let column = before
        .rsplit('\n')
        .next()
        .map_or(0, |last| last.chars().count())
        + 1;
    (line, column)
}

fn problem(text: &str, span: Option<std::ops::Range<usize>>, message: String) -> Problem {
    Problem {
        at: span.map(|span| position(text, span.start)),
        message,
    }
}

fn field<T: TryFrom<String, Error = String>>(
    text: &str,
    value: Spanned<String>,
    problems: &mut Vec<Problem>,
) -> Option<T> {
    let span = value.span();
    T::try_from(value.into_inner())
        .map_err(|message| problems.push(problem(text, Some(span), message)))
        .ok()
}

pub fn check(bytes: &[u8]) -> Result<Orchestration, Vec<Problem>> {
    let text = std::str::from_utf8(bytes).map_err(|error| {
        vec![Problem {
            at: None,
            message: format!("is not UTF-8: {error}"),
        }]
    })?;
    let raw: RawOrchestration = toml::from_str(text).map_err(|error| {
        vec![problem(
            text,
            error.span(),
            error.message().trim().to_owned(),
        )]
    })?;
    let Some(entries) = raw.states else {
        return Ok(Orchestration::default());
    };
    if entries.is_empty() {
        return Err(vec![Problem {
            at: None,
            message: "states lists no words: list at least one, or remove states for any word"
                .into(),
        }]);
    }
    let mut problems = Vec::new();
    let mut seen = BTreeSet::new();
    let mut states = Vec::new();
    for entry in entries {
        let span = entry.word.span();
        let word = field::<StateWord>(text, entry.word, &mut problems);
        let means = field::<Line>(text, entry.means, &mut problems);
        let when = field::<Line>(text, entry.when, &mut problems);
        if let Some(word) = &word
            && !seen.insert(word.clone())
        {
            problems.push(problem(
                text,
                Some(span),
                format!("state word {:?} is listed twice", word.as_str()),
            ));
        }
        if let (Some(word), Some(means), Some(when)) = (word, means, when) {
            states.push(State { word, means, when });
        }
    }
    if problems.is_empty() {
        Ok(Orchestration {
            states: Some(states),
        })
    } else {
        Err(problems)
    }
}

pub fn check_file(path: &Path) -> Result<Orchestration, Vec<Problem>> {
    match kept_file::read(path, LIMIT) {
        Ok(Some(bytes)) => check(&bytes),
        Ok(None) => Err(vec![Problem {
            at: None,
            message: "does not exist".into(),
        }]),
        Err(message) => Err(vec![Problem { at: None, message }]),
    }
}

fn parse(bytes: &[u8]) -> Result<Orchestration, String> {
    check(bytes).map_err(|problems| {
        problems
            .iter()
            .map(Problem::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    })
}

#[derive(Clone, Debug)]
pub struct Store {
    profile: Option<PathBuf>,
    kept: Kept<Orchestration>,
}

impl Default for Store {
    fn default() -> Self {
        Self::unbound()
    }
}

fn source(profile: &Path, pointer: Option<&str>) -> (PathBuf, Missing) {
    match pointer {
        Some(file) => (profile.join(file), Missing::Error),
        None => (profile.join(FILE), Missing::Default),
    }
}

impl Store {
    pub fn unbound() -> Self {
        Self {
            profile: None,
            kept: Kept::unbound(LIMIT, parse),
        }
    }

    pub fn load(profile: &Path, pointer: Option<&str>) -> Self {
        let (path, missing) = source(profile, pointer);
        Self {
            profile: Some(profile.to_owned()),
            kept: Kept::load(&path, missing, profile.join(LAST_GOOD_FILE), LIMIT, parse),
        }
    }

    pub fn reload(&self, pointer: Option<&str>) -> bool {
        match &self.profile {
            Some(profile) => {
                let (path, missing) = source(profile, pointer);
                self.kept.reload(&path, missing)
            }
            None => false,
        }
    }

    pub fn current(&self) -> Orchestration {
        self.kept.good()
    }

    pub fn view(&self, pointer: Option<&str>) -> FileView {
        FileView {
            path: self
                .profile
                .as_deref()
                .map(|profile| source(profile, pointer).0.display().to_string())
                .unwrap_or_default(),
            error: self.kept.error(),
        }
    }

    pub fn write_schema(&self) -> io::Result<()> {
        let Some(profile) = &self.profile else {
            return Ok(());
        };
        let path = profile.join(SCHEMA_FILE);
        let schema = serde_json::to_vec_pretty(&voyager_contract::orchestration::schema())?;
        if std::fs::read(&path).is_ok_and(|current| current == schema) {
            return Ok(());
        }
        kept_file::write(&path, &schema)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const PHASES: &str = "[[states]]\nword = \"build\"\nmeans = \"code is being written\"\nwhen = \"when the plan is approved\"\n\n[[states]]\nword = \"verify\"\nmeans = \"an independent check runs\"\nwhen = \"when the change is up for review\"\n";

    fn profile(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "voyager-orchestration-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn words(orchestration: &Orchestration) -> Vec<String> {
        orchestration
            .states
            .iter()
            .flatten()
            .map(|state| state.word.as_str().to_owned())
            .collect()
    }

    fn messages(text: &str) -> Vec<String> {
        check(text.as_bytes())
            .unwrap_err()
            .iter()
            .map(Problem::to_string)
            .collect()
    }

    #[test]
    fn the_states_keep_the_person_s_order_with_meaning_and_when() {
        let parsed = check(PHASES.as_bytes()).unwrap();
        assert_eq!(words(&parsed), ["build", "verify"]);
        let first = &parsed.states.unwrap()[0];
        assert_eq!(first.means.as_str(), "code is being written");
        assert_eq!(first.when.as_str(), "when the plan is approved");
    }

    #[test]
    fn no_file_and_an_empty_file_are_the_plain_default() {
        assert_eq!(check(b"").unwrap(), Orchestration::default());
        let profile = profile("missing");
        let store = Store::load(&profile, None);
        assert_eq!(store.current(), Orchestration::default());
        assert_eq!(store.view(None).error, None);
        assert!(!profile.join(FILE).exists());
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn each_problem_is_named_with_its_line() {
        let problems = messages(
            "[[states]]\nword = \"shipping-to-everyone-on-the-planet\"\nmeans = \"x\"\nwhen = \"y\"\n\n[[states]]\nword = \"build\"\nmeans = \"x\"\nwhen = \"y\"\n\n[[states]]\nword = \"build\"\nmeans = \"x\"\nwhen = \" \"\n",
        );
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(
            problems[0].starts_with("line 2, column 8:") && problems[0].contains("longer than 32")
        );
        assert!(problems[1].starts_with("line 14, column 8:") && problems[1].contains("empty"));
        assert!(
            problems[2].starts_with("line 12, column 8:") && problems[2].contains("listed twice")
        );
    }

    #[test]
    fn an_unknown_section_a_missing_field_and_bad_syntax_are_named() {
        let unknown = messages("[ranks]\nmeans = \"x\"\n");
        assert!(
            unknown[0].starts_with("line 1,") && unknown[0].contains("ranks"),
            "{unknown:?}"
        );
        let missing = messages("[[states]]\nword = \"build\"\nmeans = \"x\"\n");
        assert!(missing[0].contains("when"), "{missing:?}");
        let syntax = messages("[[states]\n");
        assert!(syntax[0].starts_with("line 1,"), "{syntax:?}");
        let empty = messages("states = []\n");
        assert!(empty[0].contains("no words"), "{empty:?}");
    }

    #[test]
    fn a_broken_edit_keeps_the_last_good_and_a_fix_clears_the_error() {
        let profile = profile("broken");
        fs::write(profile.join(FILE), PHASES).unwrap();
        let store = Store::load(&profile, None);
        assert_eq!(words(&store.current()), ["build", "verify"]);
        fs::write(profile.join(FILE), "[[states]]\nword = \"\"\n").unwrap();
        assert!(store.reload(None));
        assert_eq!(words(&store.current()), ["build", "verify"]);
        assert!(store.view(None).error.is_some());
        let restarted = Store::load(&profile, None);
        assert_eq!(words(&restarted.current()), ["build", "verify"]);
        assert!(restarted.view(None).error.is_some());
        fs::write(profile.join(FILE), PHASES.replace("verify", "review")).unwrap();
        assert!(store.reload(None));
        assert_eq!(words(&store.current()), ["build", "review"]);
        assert_eq!(store.view(None).error, None);
        assert!(!store.reload(None));
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn the_setting_points_at_another_file_and_a_missing_one_is_an_error() {
        let profile = profile("pointer");
        let elsewhere = profile.join("workshop.toml");
        fs::write(&elsewhere, PHASES).unwrap();
        let store = Store::load(&profile, Some("workshop.toml"));
        assert_eq!(words(&store.current()), ["build", "verify"]);
        assert_eq!(
            store.view(Some("workshop.toml")).path,
            elsewhere.display().to_string()
        );
        assert!(store.reload(Some("gone.toml")));
        assert_eq!(words(&store.current()), ["build", "verify"]);
        assert!(
            store
                .view(Some("gone.toml"))
                .error
                .unwrap()
                .contains("does not exist")
        );
        assert!(store.reload(None));
        assert_eq!(store.current(), Orchestration::default());
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn the_schema_lands_beside_the_file() {
        let profile = profile("schema");
        let store = Store::load(&profile, None);
        store.write_schema().unwrap();
        store.write_schema().unwrap();
        assert!(profile.join(SCHEMA_FILE).exists());
        assert!(!profile.join(format!("{SCHEMA_FILE}.tmp")).exists());
        fs::remove_dir_all(profile).unwrap();
    }
}

use crate::VesselId;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    path::{Path, PathBuf},
};

macro_rules! text {
    ($name:ident, $parse:expr, $($schema:tt)+) => {
        #[derive(
            Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, JsonSchema,
        )]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(#[schemars($($schema)+)] String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = String;

            fn try_from(value: String) -> Result<Self, String> {
                let parse: fn(String) -> Result<String, String> = $parse;
                parse(value).map(Self)
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(&self.0)
            }
        }
    };
}

text!(
    Line,
    |text| filled(one_line(&text), "a line of text"),
    length(min = 1)
);
text!(
    PlanId,
    |text| filled(one_line(&text), "a plan id"),
    length(min = 1)
);
text!(
    ItemId,
    |text| filled(one_line(&text), "an item id"),
    length(min = 1)
);
text!(Command, |text| filled(text, "a command"), length(min = 1));
text!(
    CommitHash,
    commit_hash,
    regex(pattern = "^[0-9a-fA-F]{7,64}$")
);
text!(
    Url,
    url,
    regex(pattern = r"^[A-Za-z][A-Za-z0-9+.-]*://\S+$")
);
text!(ProfileId, profile_id, regex(pattern = "^[0-9a-f]{16}$"));

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn filled(text: String, what: &str) -> Result<String, String> {
    if text.trim().is_empty() {
        Err(format!("{what} is empty"))
    } else {
        Ok(text)
    }
}

fn commit_hash(text: String) -> Result<String, String> {
    if (7..=64).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(text)
    } else {
        Err(format!(
            "hash {text:?} is not 7 to 64 hexadecimal characters; HEAD or a branch name can move, so give what git rev-parse prints"
        ))
    }
}

fn url(text: String) -> Result<String, String> {
    let scheme = |scheme: &str| {
        scheme.starts_with(|first: char| first.is_ascii_alphabetic())
            && scheme
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"+.-".contains(&byte))
    };
    let whole = text
        .split_once("://")
        .is_some_and(|(before, rest)| scheme(before) && !rest.is_empty());
    if whole && !text.contains(char::is_whitespace) {
        Ok(text)
    } else {
        Err(format!(
            "url {text:?} is not a whole address with no spaces, such as https://example.org/pull/7; for anything else, send `seen` with `what`"
        ))
    }
}

fn profile_id(text: String) -> Result<String, String> {
    let hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    if text.len() == 16 && text.bytes().all(hex) {
        Ok(text)
    } else {
        Err(format!("{text:?} is not a profile id"))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, JsonSchema)]
#[serde(transparent)]
pub struct SessionName(pub String);

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(try_from = "PathBuf", into = "PathBuf")]
#[schemars(with = "String")]
pub struct Folder(PathBuf);

impl Folder {
    pub fn as_path(&self) -> &Path {
        &self.0
    }
}

impl TryFrom<PathBuf> for Folder {
    type Error = String;

    fn try_from(value: PathBuf) -> Result<Self, String> {
        if value.is_absolute() {
            Ok(Self(value))
        } else {
            Err(format!(
                "folder {value:?} is relative; give its absolute path"
            ))
        }
    }
}

impl From<Folder> for PathBuf {
    fn from(value: Folder) -> Self {
        value.0
    }
}

impl ProfileId {
    pub fn new(bits: u64) -> Self {
        Self(format!("{bits:016x}"))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, JsonSchema)]
#[serde(try_from = "String", into = "String")]
#[schemars(with = "String")]
pub struct EntryId {
    pub profile: ProfileId,
    pub number: u64,
}

impl fmt::Display for EntryId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}-{}", self.profile.as_str(), self.number)
    }
}

impl TryFrom<String> for EntryId {
    type Error = String;

    fn try_from(value: String) -> Result<Self, String> {
        let unknown = || format!("{value:?} is not an entry id");
        let (profile, number) = value.split_once('-').ok_or_else(unknown)?;
        Ok(Self {
            profile: ProfileId::try_from(profile.to_owned()).map_err(|_| unknown())?,
            number: number.parse().map_err(|_| unknown())?,
        })
    }
}

impl From<EntryId> for String {
    fn from(value: EntryId) -> Self {
        value.to_string()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Sender {
    Voyager,
    #[serde(untagged)]
    Vessel(VesselSender),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VesselSender {
    pub vessel: VesselId,
    pub session: SessionName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<Line>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    pub id: EntryId,
    pub at_ms: u64,
    pub request_id: String,
    pub from: Sender,
    pub say: Say,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Say {
    Plan {
        id: PlanId,
        title: Line,
        items: Vec<Item>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        folder: Option<Folder>,
    },
    Step {
        plan: PlanId,
        item: ItemId,
        now: Step,
    },
    Change {
        plan: PlanId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        add: Vec<Item>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        drop: Vec<Dropped>,
    },
    Finish {
        plan: PlanId,
    },
    Take {
        plan: PlanId,
    },
}

impl Say {
    pub fn plan(&self) -> &PlanId {
        match self {
            Self::Plan { id, .. } => id,
            Self::Step { plan, .. }
            | Self::Change { plan, .. }
            | Self::Finish { plan }
            | Self::Take { plan } => plan,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: ItemId,
    pub text: Line,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<Line>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Dropped {
    pub item: ItemId,
    pub why: Line,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "is", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Step {
    Started {},
    Done { proof: Proofs },
    Blocked { on: Line },
    Reopened { why: Line },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(try_from = "Vec<Proof>", into = "Vec<Proof>")]
pub struct Proofs(#[schemars(length(min = 1))] Vec<Proof>);

impl Proofs {
    pub fn as_slice(&self) -> &[Proof] {
        &self.0
    }

    pub fn checked(&self) -> bool {
        self.0
            .iter()
            .any(|proof| !matches!(proof, Proof::Unchecked { .. }))
    }

    pub fn failing(&self) -> bool {
        self.0
            .iter()
            .any(|proof| matches!(proof, Proof::Ran { exit, .. } if *exit != 0))
    }
}

impl TryFrom<Vec<Proof>> for Proofs {
    type Error = String;

    fn try_from(value: Vec<Proof>) -> Result<Self, String> {
        if value.is_empty() {
            return Err(
                "`proof` is empty; say how it was checked, or send `unchecked` with a `why`".into(),
            );
        }
        Ok(Self(value))
    }
}

impl From<Proofs> for Vec<Proof> {
    fn from(value: Proofs) -> Self {
        value.0
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Proof {
    Ran {
        command: Command,
        #[schemars(transform = unformatted)]
        exit: i32,
    },
    Commit {
        folder: Folder,
        hash: CommitHash,
    },
    Link {
        url: Url,
    },
    Seen {
        what: Line,
    },
    Unchecked {
        why: Line,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum ItemState {
    Unfinished(Unfinished),
    Settled(Settled),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "is", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Unfinished {
    Open {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reopened: Option<Line>,
    },
    Started,
    Blocked {
        on: Line,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "is", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Settled {
    Done {
        proof: Proofs,
        of: Item,
    },
    Dropped {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<Line>,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Earlier {
    pub was: Settled,
    pub by: Sender,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemView {
    pub item: Item,
    pub first: Item,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_by: Option<Sender>,
    pub state: ItemState,
    pub by: Sender,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub earlier: Vec<Earlier>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Finished {
    #[schemars(transform = unformatted)]
    pub at_ms: u64,
    pub by: Sender,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanView {
    pub id: PlanId,
    pub title: Line,
    pub first_title: Line,
    pub owner: Sender,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taken_from: Vec<Sender>,
    pub placed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<Folder>,
    #[schemars(transform = unformatted)]
    pub submitted_ms: u64,
    #[schemars(transform = unformatted)]
    pub changed_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished: Option<Finished>,
    pub items: Vec<ItemView>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Listing {
    pub plans: Vec<PlanView>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more_finished: Vec<PlanId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread: Option<String>,
}

fn unformatted(schema: &mut schemars::Schema) {
    schema.remove("format");
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Tally {
    pub done: usize,
    pub unchecked: usize,
    pub failing: usize,
    pub outdated: usize,
    pub open: usize,
    pub never_done: usize,
    pub dropped: usize,
    pub added: usize,
}

impl Tally {
    pub fn live(self) -> usize {
        self.done + self.open + self.never_done
    }
}

impl PlanView {
    pub fn tally(&self) -> Tally {
        let mut tally = Tally::default();
        for view in &self.items {
            tally.added += usize::from(view.added_by.is_some());
            match &view.state {
                ItemState::Unfinished(_) if self.finished.is_some() => tally.never_done += 1,
                ItemState::Unfinished(_) => tally.open += 1,
                ItemState::Settled(Settled::Done { proof, of }) => {
                    tally.done += 1;
                    tally.unchecked += usize::from(!proof.checked());
                    tally.failing += usize::from(proof.failing());
                    tally.outdated += usize::from(of != &view.item);
                }
                ItemState::Settled(Settled::Dropped { .. }) => tally.dropped += 1,
            }
        }
        tally
    }
}

#[cfg(test)]
mod tests;

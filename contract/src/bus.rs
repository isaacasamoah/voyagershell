use crate::VesselId;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    convert::identity,
    fmt,
    path::{Path, PathBuf},
    str::FromStr,
};

macro_rules! text {
    ($name:ident, $what:literal, $kept:expr) => {
        #[derive(
            Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, JsonSchema,
        )]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(#[schemars(length(min = 1))] String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = String;

            fn try_from(value: String) -> Result<Self, String> {
                let kept: String = $kept(value);
                if kept.trim().is_empty() {
                    return Err(concat!($what, " is empty").into());
                }
                Ok(Self(kept))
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

text!(Line, "a line of text", one_line);
text!(PlanId, "a plan id", one_line);
text!(ItemId, "an item id", one_line);
text!(RoleName, "a role name", one_line);
text!(RouteName, "a route name", one_line);
text!(Command, "a command", identity);

fn one_line(text: String) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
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

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, JsonSchema)]
#[serde(try_from = "String", into = "String")]
pub struct ProfileId(#[schemars(regex(pattern = "^[0-9a-f]{16}$"))] String);

impl ProfileId {
    pub fn new(bits: u64) -> Self {
        Self(format!("{bits:016x}"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ProfileId {
    type Error = String;

    fn try_from(value: String) -> Result<Self, String> {
        let hex = value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        if value.len() == 16 && hex {
            Ok(Self(value))
        } else {
            Err(format!("{value:?} is not a profile id"))
        }
    }
}

impl From<ProfileId> for String {
    fn from(value: ProfileId) -> Self {
        value.0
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
    Person,
    Voyager,
    #[serde(untagged)]
    Vessel(VesselSender),
    #[serde(untagged)]
    Route(RouteSender),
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
#[serde(deny_unknown_fields)]
pub struct RouteSender {
    pub route: RouteName,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Receiver {
    Person,
    Voyager,
    Vessel(VesselId),
    Role(RoleName),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cause {
    pub route: RouteName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<EntryId>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    pub id: EntryId,
    pub at_ms: u64,
    pub request_id: String,
    pub from: Sender,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Receiver>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<EntryId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<Cause>,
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
    Started,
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
        hash: Line,
    },
    Link {
        url: Line,
    },
    Seen {
        what: Line,
    },
    Unchecked {
        why: Line,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Receiver>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<EntryId>,
    pub say: Say,
}

impl FromStr for Draft {
    type Err = serde_json::Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut fields: Map<String, Value> = serde_json::from_str(text)?;
        let mut taken = |name: &str| fields.remove(name).unwrap_or_default();
        let (to, about) = (taken("to"), taken("about"));
        Ok(Self {
            to: serde_json::from_value(to)?,
            about: serde_json::from_value(about)?,
            say: serde_json::from_value(Value::Object(fields))?,
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "is", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ItemState {
    Open {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reopened: Option<Line>,
    },
    Started,
    Blocked {
        on: Line,
    },
    Done {
        proof: Proofs,
    },
    Dropped {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<Line>,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarlierDrop {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Line>,
    pub by: Sender,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemView {
    pub id: ItemId,
    pub text: Line,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_text: Option<Line>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<Line>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_by: Option<Sender>,
    pub state: ItemState,
    pub by: Sender,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub earlier_drops: Vec<EarlierDrop>,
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
    pub owner: Sender,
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

pub(crate) fn unformatted(schema: &mut schemars::Schema) {
    schema.remove("format");
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Tally {
    pub done: usize,
    pub unchecked: usize,
    pub failing: usize,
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
    pub fn never_done(&self, item: &ItemView) -> bool {
        self.finished.is_some()
            && matches!(
                item.state,
                ItemState::Open { .. } | ItemState::Started | ItemState::Blocked { .. }
            )
    }

    pub fn tally(&self) -> Tally {
        let mut tally = Tally::default();
        for item in &self.items {
            tally.added += usize::from(item.added_by.is_some());
            match &item.state {
                _ if self.never_done(item) => tally.never_done += 1,
                ItemState::Open { .. } | ItemState::Started | ItemState::Blocked { .. } => {
                    tally.open += 1;
                }
                ItemState::Done { proof } => {
                    tally.done += 1;
                    tally.unchecked += usize::from(!proof.checked());
                    tally.failing += usize::from(proof.failing());
                }
                ItemState::Dropped { .. } => tally.dropped += 1,
            }
        }
        tally
    }
}

#[cfg(test)]
mod tests;

use serde::Deserialize;
use std::{
    collections::HashMap,
    time::{SystemTime, UNIX_EPOCH},
};
use voyager_contract::activity::{ActivityState, ReportedActivity};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Lapse {
    Disconnected,
    Quitting,
    CreditUnavailable,
    ChannelClosed,
    InvalidFrame,
    SubscriptionUnavailable,
    InvalidMetadata,
    InvalidNotification,
    SequenceGap,
    EarlyBytesOverLimit,
    LineOverLimit,
    ReportsOverLimit,
}

impl Lapse {
    fn words(self) -> &'static str {
        match self {
            Self::Disconnected => "Core is disconnected",
            Self::Quitting => "Voyager is quitting",
            Self::CreditUnavailable => "Activity credit is unavailable",
            Self::ChannelClosed => "Activity channel closed",
            Self::InvalidFrame => "Invalid activity frame",
            Self::SubscriptionUnavailable => "Activity subscription is unavailable",
            Self::InvalidMetadata => "Invalid terminal activity metadata",
            Self::InvalidNotification => "Invalid activity notification",
            Self::SequenceGap => "Activity sequence gap",
            Self::EarlyBytesOverLimit => "Early activity byte limit exceeded",
            Self::LineOverLimit => "Activity line limit exceeded",
            Self::ReportsOverLimit => "Activity report limit exceeded",
        }
    }

    fn limited(self) -> bool {
        matches!(
            self,
            Self::EarlyBytesOverLimit | Self::LineOverLimit | Self::ReportsOverLimit
        )
    }
}

#[derive(Deserialize)]
pub(super) struct Root {
    state: String,
    kind: Option<String>,
    progress: Option<u8>,
    #[serde(default)]
    app: String,
    #[serde(default)]
    pub(super) title: String,
    #[serde(default)]
    pub(super) msg: String,
}

#[derive(Deserialize)]
pub(super) struct Fact {
    pub(super) status: Option<Root>,
    reported: Option<bool>,
    status_ms: Option<u64>,
    #[serde(default)]
    records: HashMap<String, serde::de::IgnoredAny>,
}

pub(super) fn unknown(reason: &str) -> ReportedActivity {
    ReportedActivity {
        state: ActivityState::Unknown,
        reason: Some(reason.into()),
        reported: None,
        app: None,
        title: None,
        message: None,
        kind: None,
        progress: None,
        source_ms: None,
        observed_ms: None,
        sequence: None,
        limited: false,
    }
}

pub(super) fn lapsed(lapse: Lapse) -> ReportedActivity {
    ReportedActivity {
        limited: lapse.limited(),
        ..unknown(lapse.words())
    }
}

pub(super) fn observed(fact: Fact, seq: Option<u64>) -> ReportedActivity {
    let mut result = unknown(if fact.reported.is_none() {
        "Core reported flag is unavailable"
    } else if fact.reported == Some(false) {
        "No status was reported"
    } else if !fact.records.is_empty() {
        "Only child records were reported"
    } else {
        "The root status was cleared"
    });
    result.reported = fact.reported;
    result.source_ms = fact.status_ms.map(|value| value.to_string());
    result.observed_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|value| value.as_millis().to_string());
    result.sequence = seq.map(|value| value.to_string());
    if fact.reported != Some(true) && fact.status.is_some() {
        result.reason = Some("Root metadata was not marked reported".into());
        return result;
    }
    if let Some(root) = fact.status {
        result.state = match root.state.as_str() {
            "working" => ActivityState::Working,
            "blocked" => ActivityState::Blocked,
            "idle" => ActivityState::Idle,
            "done" => ActivityState::Done,
            "error" => ActivityState::Error,
            _ => ActivityState::Unknown,
        };
        result.reason =
            (result.state == ActivityState::Unknown).then(|| "Unsupported reported word".into());
        if root.app.len() <= 32 {
            result.app = (!root.app.is_empty()).then_some(root.app);
        } else {
            result.limited = true;
        }
        if root
            .kind
            .as_deref()
            .is_none_or(|kind| matches!(kind, "permission" | "question" | "auth"))
        {
            result.kind = root.kind;
        } else {
            result.limited = true;
        }
        result.progress = root.progress.filter(|value| *value <= 100);
        result.limited |= root.progress.is_some() && result.progress.is_none();
        if result.limited && result.reason.is_none() {
            result.reason = Some("Unsupported optional metadata was omitted".into());
        }
    }
    result
}

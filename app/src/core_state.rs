use crate::core_shapes::Terminal;
use std::{
    collections::BTreeSet,
    fmt,
    sync::{Mutex, OnceLock},
};

const LIVE: &str = "live";
const FINISHED: &str = "finished";
const EXITED: &str = "exited";
const SPAWN_PENDING: &str = "spawn_pending";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalState {
    Live,
    Finished,
    Unknown(String),
}

impl TerminalState {
    pub fn parse(word: &str) -> Self {
        match word {
            LIVE => Self::Live,
            FINISHED => Self::Finished,
            other => {
                if first_sighting(other) {
                    eprintln!(
                        "Core reported unknown terminal state {other:?}; the terminal is kept"
                    );
                }
                Self::Unknown(other.to_owned())
            }
        }
    }

    pub fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown(_))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RefusalKind {
    ParseError,
    InvalidRequest,
    UnknownMethod,
    InvalidParams,
    UnsupportedGeneration,
    Conflict,
    NotFound,
    MachineUnknown,
    Unavailable,
    NeedsUpdate,
    NameTaken,
    SpawnFailed,
    InvalidTemplate,
    Config,
    Finished,
    NeedsFramed,
    Blocked,
    StatusMismatch,
    Busy,
    ChangedCore,
    Disconnected,
    Exhausted,
    Invalid,
    InvalidProcess,
    InvalidSession,
    InvalidTerminalGeometry,
    InvalidWorkspace,
    LayoutChanged,
    Quitting,
    TooLarge,
    UnsupportedCore,
    ViewerExpired,
    ViewerLimit,
    VoyageClose,
    VoyagerServer,
}

impl RefusalKind {
    const FROM_CORE: [Self; 18] = [
        Self::ParseError,
        Self::InvalidRequest,
        Self::UnknownMethod,
        Self::InvalidParams,
        Self::UnsupportedGeneration,
        Self::Conflict,
        Self::NotFound,
        Self::MachineUnknown,
        Self::Unavailable,
        Self::NeedsUpdate,
        Self::NameTaken,
        Self::SpawnFailed,
        Self::InvalidTemplate,
        Self::Config,
        Self::Finished,
        Self::NeedsFramed,
        Self::Blocked,
        Self::StatusMismatch,
    ];

    pub(crate) fn from_core(word: &str) -> Option<Self> {
        Self::FROM_CORE.into_iter().find(|kind| kind.word() == word)
    }

    fn word(self) -> &'static str {
        match self {
            Self::ParseError => "parse_error",
            Self::InvalidRequest => "invalid_request",
            Self::UnknownMethod => "unknown_method",
            Self::InvalidParams => "invalid_params",
            Self::UnsupportedGeneration => "unsupported_generation",
            Self::Conflict => "conflict",
            Self::NotFound => "not_found",
            Self::MachineUnknown => "machine_unknown",
            Self::Unavailable => "unavailable",
            Self::NeedsUpdate => "needs_update",
            Self::NameTaken => "name_taken",
            Self::SpawnFailed => "spawn_failed",
            Self::InvalidTemplate => "invalid_template",
            Self::Config => "config",
            Self::Finished => FINISHED,
            Self::NeedsFramed => "needs_framed",
            Self::Blocked => "blocked",
            Self::StatusMismatch => "status_mismatch",
            Self::Busy => "busy",
            Self::ChangedCore => "changed_core",
            Self::Disconnected => "disconnected",
            Self::Exhausted => "exhausted",
            Self::Invalid => "invalid",
            Self::InvalidProcess => "invalid_process",
            Self::InvalidSession => "invalid_session",
            Self::InvalidTerminalGeometry => "invalid_terminal_geometry",
            Self::InvalidWorkspace => "invalid_workspace",
            Self::LayoutChanged => "layout_changed",
            Self::Quitting => "quitting",
            Self::TooLarge => "too_large",
            Self::UnsupportedCore => "unsupported_core",
            Self::ViewerExpired => "viewer_expired",
            Self::ViewerLimit => "viewer_limit",
            Self::VoyageClose => "voyage_close",
            Self::VoyagerServer => "voyager_server",
        }
    }
}

impl fmt::Display for RefusalKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.word())
    }
}

impl fmt::Debug for RefusalKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.word(), formatter)
    }
}

fn first_sighting(word: &str) -> bool {
    static SEEN: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();
    SEEN.get_or_init(Mutex::default)
        .lock()
        .map(|mut seen| seen.insert(word.to_owned()))
        .unwrap_or(false)
}

impl Terminal {
    pub fn lifecycle(&self) -> TerminalState {
        TerminalState::parse(&self.state)
    }

    pub fn is_live(&self) -> bool {
        self.lifecycle() == TerminalState::Live
    }

    pub fn start_unconfirmed(&self) -> bool {
        self.reason.as_deref() == Some(SPAWN_PENDING)
    }

    pub fn has_ended(&self) -> bool {
        self.lifecycle() == TerminalState::Finished && !self.start_unconfirmed()
    }

    pub fn has_exited(&self) -> bool {
        exited(Some(&self.state), self.reason.as_deref())
    }
}

pub(crate) fn live(state: Option<&str>) -> bool {
    state == Some(LIVE)
}

pub(crate) fn exited(state: Option<&str>, reason: Option<&str>) -> bool {
    state == Some(FINISHED) && exit_reason(reason)
}

pub(crate) fn exit_reason(reason: Option<&str>) -> bool {
    reason == Some(EXITED)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terminal(state: &str, reason: Option<&str>) -> Terminal {
        serde_json::from_value(serde_json::json!({
            "address":"t1", "labels":{}, "argv":["bash"], "cwd":"/tmp",
            "state":state, "reason":reason, "created_ms":0, "screen":"exact", "cols":80, "rows":24
        }))
        .unwrap()
    }

    #[test]
    fn a_reason_core_gives_keeps_its_word_and_the_apps_own_words_are_not_core_reasons() {
        for word in [
            "parse_error",
            "invalid_request",
            "unknown_method",
            "invalid_params",
            "unsupported_generation",
            "conflict",
            "not_found",
            "machine_unknown",
            "unavailable",
            "needs_update",
            "name_taken",
            "spawn_failed",
            "invalid_template",
            "config",
            "finished",
            "needs_framed",
            "blocked",
            "status_mismatch",
        ] {
            let kind = RefusalKind::from_core(word).unwrap();
            assert_eq!(kind.to_string(), word);
            assert_eq!(format!("{kind:?}"), format!("{word:?}"));
        }
        for word in ["busy", "disconnected", "future_error", ""] {
            assert!(RefusalKind::from_core(word).is_none(), "{word}");
        }
    }

    #[test]
    fn core_words_parse_to_their_state_and_unknown_words_are_kept() {
        assert_eq!(TerminalState::parse("live"), TerminalState::Live);
        assert_eq!(TerminalState::parse("finished"), TerminalState::Finished);
        assert_eq!(
            TerminalState::parse("paused-by-core"),
            TerminalState::Unknown("paused-by-core".into())
        );
        assert!(TerminalState::parse("").is_unknown());
    }

    #[test]
    fn an_unknown_word_is_reported_once() {
        assert!(first_sighting("a-word-only-this-test-uses"));
        assert!(!first_sighting("a-word-only-this-test-uses"));
    }

    #[test]
    fn ended_needs_a_finished_state_and_a_confirmed_start() {
        assert!(terminal("finished", Some("exited")).has_exited());
        assert!(terminal("finished", Some("killed")).has_ended());
        assert!(!terminal("finished", Some("killed")).has_exited());
        assert!(!terminal("finished", Some("spawn_pending")).has_ended());
        assert!(!terminal("live", None).has_ended());
        assert!(!terminal("unknown", None).has_ended());
        assert!(terminal("live", None).is_live());
        assert!(!terminal("unknown", None).is_live());
    }
}

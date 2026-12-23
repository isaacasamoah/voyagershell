use std::error::Error;
use std::fmt;
use std::str::FromStr;

macro_rules! principles {
    ($($variant:ident => $id:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub enum Principle {
            $($variant),+
        }

        impl Principle {
            pub const ALL: &[Self] = &[$(Self::$variant),+];

            pub const fn id(self) -> &'static str {
                match self {
                    $(Self::$variant => $id),+
                }
            }
        }
    };
}

principles! {
    ProgramsOutliveViews => "programs-outlive-views",
    WorkIsNeverLost => "work-is-never-lost",
    ArrangementIsThePersons => "arrangement-is-the-persons",
    ContextIsExplicit => "context-is-explicit",
    AuthorityIsThePersons => "authority-is-the-persons",
    EveryEffectIsKnown => "every-effect-is-known",
    ResponsiveAtAnyLoad => "responsive-at-any-load",
    VoiceIsThePersons => "voice-is-the-persons",
    AgnosticOfAgentAndWorkflow => "agnostic-of-agent-and-workflow",
    OneSourceForEachFact => "one-source-for-each-fact",
    ChecksTellTheTruth => "checks-tell-the-truth",
}

impl fmt::Display for Principle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnknownPrinciple(String);

impl fmt::Display for UnknownPrinciple {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown principle {}", self.0)
    }
}

impl Error for UnknownPrinciple {}

impl FromStr for Principle {
    type Err = UnknownPrinciple;

    fn from_str(id: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .iter()
            .copied()
            .find(|principle| principle.id() == id)
            .ok_or_else(|| UnknownPrinciple(id.to_owned()))
    }
}

#[macro_export]
macro_rules! serves {
    (Principle::$principle:ident, $($test:path),+ $(,)?) => {
        const _: () = {
            let _ = $crate::Principle::$principle;
            $(let _ = $test;)+
        };
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_principle_parses_back_from_its_id() {
        for principle in Principle::ALL {
            assert_eq!(principle.id().parse::<Principle>(), Ok(*principle));
            assert_eq!(principle.to_string(), principle.id());
        }
    }

    #[test]
    fn ids_are_unique_kebab_case_words() {
        let mut seen = Vec::new();
        for principle in Principle::ALL {
            let id = principle.id();
            assert!(
                id.split('-')
                    .all(|word| !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase())),
                "{id}"
            );
            assert!(!seen.contains(&id), "{id} is listed twice");
            seen.push(id);
        }
    }

    #[test]
    fn an_unknown_id_is_named_in_the_error() {
        let error = "work-is-nver-lost".parse::<Principle>().unwrap_err();
        assert_eq!(error.to_string(), "unknown principle work-is-nver-lost");
    }
}

use crate::launch::Defaults;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Caller {
    Person,
    Voyager,
    Agent,
}

impl Caller {
    pub fn launch_defaults(self) -> Defaults {
        match self {
            Self::Person | Self::Voyager => Defaults::Table,
            Self::Agent => Defaults::Plain,
        }
    }

    pub fn brings_up_what_is_placed(self) -> bool {
        match self {
            Self::Person | Self::Voyager => true,
            Self::Agent => false,
        }
    }

    pub fn keeps_maximize(self) -> bool {
        match self {
            Self::Person | Self::Voyager => false,
            Self::Agent => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_agent_starts_plain_keeps_the_maximize_and_leaves_what_is_placed() {
        for (caller, defaults, keeps, brings_up) in [
            (Caller::Person, Defaults::Table, false, true),
            (Caller::Voyager, Defaults::Table, false, true),
            (Caller::Agent, Defaults::Plain, true, false),
        ] {
            assert_eq!(caller.launch_defaults(), defaults, "{caller:?}");
            assert_eq!(caller.keeps_maximize(), keeps, "{caller:?}");
            assert_eq!(caller.brings_up_what_is_placed(), brings_up, "{caller:?}");
        }
    }
}

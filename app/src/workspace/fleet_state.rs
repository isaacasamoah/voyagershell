use super::Model;
use voyager_contract::{
    Actor, FleetId, FleetState,
    orchestration::{Orchestration, State, StateWord},
};

pub(crate) struct Claim {
    pub(crate) actor: Actor,
    pub(crate) now: u64,
}

fn unlisted(word: &StateWord, listed: &[State]) -> String {
    let words = listed
        .iter()
        .map(|state| format!("{} ({})", state.word.as_str(), state.means.as_str()))
        .collect::<Vec<_>>()
        .join("; ");
    format!(
        "State word {:?} is not one of this setup's words. Use one of: {words}. Nothing was changed",
        word.as_str()
    )
}

impl Model {
    pub(crate) fn set_fleet_state(
        &mut self,
        fleet: &FleetId,
        word: StateWord,
        line: String,
        claim: Claim,
        config: &Orchestration,
    ) -> Result<(), String> {
        if line.chars().any(char::is_control) {
            return Err("A state line must be one line with no control characters".into());
        }
        if let Some(listed) = &config.states
            && !listed.iter().any(|state| state.word == word)
        {
            return Err(unlisted(&word, listed));
        }
        let fleet = self
            .layout
            .containers_mut()
            .flat_map(|voyage| &mut voyage.fleets)
            .find(|item| &item.id == fleet)
            .ok_or("Fleet not found")?;
        let since = match &fleet.state {
            Some(held) if held.word == word => held.since,
            _ => claim.now,
        };
        fleet.state = Some(FleetState {
            word,
            line,
            set_by: claim.actor,
            since,
            updated: claim.now,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voyager_contract::{Action, VesselId, orchestration::Line};

    fn word(text: &str) -> StateWord {
        StateWord::try_from(text.to_owned()).unwrap()
    }

    fn listed(words: &[&str]) -> Orchestration {
        Orchestration {
            states: Some(
                words
                    .iter()
                    .map(|text| State {
                        word: word(text),
                        means: Line::try_from(format!("{text} means this")).unwrap(),
                        when: Line::try_from(format!("{text} when")).unwrap(),
                    })
                    .collect(),
            ),
        }
    }

    fn model() -> (Model, FleetId) {
        let mut model = Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "Crew".into(),
                cwd: "/tmp".into(),
            })
            .unwrap();
        let fleet = model.layout.voyages[0].fleets[0].id.clone();
        (model, fleet)
    }

    fn claim(actor: Actor, now: u64) -> Claim {
        Claim { actor, now }
    }

    fn state(model: &Model) -> FleetState {
        model.layout.voyages[0].fleets[0].state.clone().unwrap()
    }

    #[test]
    fn a_write_records_the_caller_and_stamps_both_times() {
        let (mut model, fleet) = model();
        let agent = Actor::Vessel {
            id: VesselId("vessel-9".into()),
        };
        model
            .set_fleet_state(
                &fleet,
                word("build"),
                "writing the parser".into(),
                claim(agent.clone(), 100),
                &Orchestration::default(),
            )
            .unwrap();
        let held = state(&model);
        assert_eq!(held.word, word("build"));
        assert_eq!(held.line, "writing the parser");
        assert_eq!(held.set_by, agent);
        assert_eq!((held.since, held.updated), (100, 100));
    }

    #[test]
    fn the_same_word_keeps_since_and_a_new_word_resets_it() {
        let (mut model, fleet) = model();
        let none = Orchestration::default();
        for (text, line, now, since) in [
            ("build", "one", 100, 100),
            ("build", "two", 250, 100),
            ("verify", "three", 400, 400),
        ] {
            model
                .set_fleet_state(
                    &fleet,
                    word(text),
                    line.into(),
                    claim(Actor::Person, now),
                    &none,
                )
                .unwrap();
            let held = state(&model);
            assert_eq!((held.since, held.updated), (since, now), "{line}");
            assert_eq!(held.line, line);
        }
    }

    #[test]
    fn with_a_list_an_unlisted_word_is_refused_naming_it_and_the_listed_words_with_meanings() {
        let (mut model, fleet) = model();
        let config = listed(&["build", "verify"]);
        model
            .set_fleet_state(
                &fleet,
                word("build"),
                String::new(),
                claim(Actor::Voyager, 1),
                &config,
            )
            .unwrap();
        let before = model.layout.clone();
        let error = model
            .set_fleet_state(
                &fleet,
                word("shipping"),
                "x".into(),
                claim(Actor::Voyager, 2),
                &config,
            )
            .unwrap_err();
        assert!(error.contains("\"shipping\""), "{error}");
        assert!(error.contains("build (build means this)"), "{error}");
        assert!(error.contains("verify (verify means this)"), "{error}");
        assert_eq!(model.layout, before);
    }

    #[test]
    fn with_no_list_any_word_works_and_a_line_must_be_one_line() {
        let (mut model, fleet) = model();
        let none = Orchestration::default();
        assert!(
            model
                .set_fleet_state(
                    &fleet,
                    word("anything at all"),
                    String::new(),
                    claim(Actor::Person, 1),
                    &none
                )
                .is_ok()
        );
        assert!(
            model
                .set_fleet_state(
                    &fleet,
                    word("build"),
                    "two\nlines".into(),
                    claim(Actor::Person, 2),
                    &none
                )
                .is_err()
        );
        assert_eq!(state(&model).word, word("anything at all"));
    }

    #[test]
    fn a_missing_fleet_is_refused() {
        let (mut model, _) = model();
        let missing = FleetId("nowhere".into());
        assert!(
            model
                .set_fleet_state(
                    &missing,
                    word("build"),
                    String::new(),
                    claim(Actor::Person, 1),
                    &Orchestration::default()
                )
                .is_err()
        );
    }

    #[test]
    fn the_state_survives_select_move_close_reopen_and_a_layout_round_trip() {
        let (mut model, first) = model();
        model
            .apply(Action::CreateFleet {
                voyage: model.layout.voyages[0].id.clone(),
                name: "Second".into(),
            })
            .unwrap();
        let second = model.layout.voyages[0].fleets[1].id.clone();
        model
            .set_fleet_state(
                &first,
                word("build"),
                "line".into(),
                claim(Actor::Voyager, 5),
                &Orchestration::default(),
            )
            .unwrap();
        let expected = state(&model);
        for action in [
            Action::SelectFleet { id: second.clone() },
            Action::SelectFleet { id: first.clone() },
            Action::MoveFleet {
                id: first.clone(),
                target: second.clone(),
                before: false,
            },
            Action::CloseFleet { id: first.clone() },
            Action::ReopenFleet { id: first.clone() },
        ] {
            model.apply(action).unwrap();
            let held = model.layout.voyages[0]
                .fleets
                .iter()
                .find(|fleet| fleet.id == first)
                .and_then(|fleet| fleet.state.clone());
            assert_eq!(held, Some(expected.clone()));
        }
        let text = serde_json::to_string(&model.layout).unwrap();
        let back: voyager_contract::Layout = serde_json::from_str(&text).unwrap();
        assert_eq!(back, model.layout);
    }
}

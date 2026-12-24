use super::*;
use voyager_principles::serves;

#[test]
fn the_acknowledgement_says_only_sent() {
    assert_eq!(Phrase::Sent.words(), "Sent.");
}

#[test]
fn an_idle_working_or_unknown_voyager_is_sent_the_words() {
    for standing in [Standing::Idle, Standing::Working, Standing::Unknown] {
        assert_eq!(acknowledge(standing), Acknowledgement::Send, "{standing:?}");
    }
}

#[test]
fn a_blocked_or_absent_voyager_receives_nothing_and_hears_why() {
    assert_eq!(
        acknowledge(Standing::Blocked),
        Acknowledgement::Refuse(Refusal::NeedsYou)
    );
    assert_eq!(
        acknowledge(Standing::NotRunning),
        Acknowledgement::Refuse(Refusal::Gone)
    );
}

serves!(
    Principle::VoiceIsThePersons,
    a_blocked_or_absent_voyager_receives_nothing_and_hears_why,
    an_idle_working_or_unknown_voyager_is_sent_the_words,
    the_acknowledgement_says_only_sent
);

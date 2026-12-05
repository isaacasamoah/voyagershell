use super::*;

fn running(rig: &Rig, turn: &str, spoken: bool) {
    rig.replies.accept_with(
        voyager_contract::reply::ReplyEvent::Text {
            turn: turn.into(),
            message: "m1".into(),
            index: 0,
            last: false,
            text: "[vy] Working on it.".into(),
        },
        |_| spoken,
    );
}

fn writes(rig: &Rig) -> Vec<String> {
    rig.voyager.0.writes.lock().unwrap().clone()
}

#[test]
fn speaking_while_voyager_works_on_a_spoken_turn_stops_it_then_sends_the_words_as_a_new_turn() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Working, false);
    running(&rig, "p0", true);
    rig.serve("rename the fleet");
    assert_eq!(
        writes(&rig),
        vec![talk_over::ESCAPE, "[spoken] rename the fleet"]
    );
}

#[test]
fn speaking_while_voyager_works_on_an_agents_message_sends_the_words_without_stopping_it() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Working, false);
    running(&rig, "a1", false);
    rig.serve("rename the fleet");
    assert_eq!(writes(&rig), vec!["[spoken] rename the fleet"]);
}

#[test]
fn speaking_to_a_voyager_waiting_for_a_permission_stops_nothing_and_sends_nothing() {
    let rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Blocked, false);
    running(&rig, "p0", true);
    rig.serve("rename the fleet");
    assert!(writes(&rig).is_empty());
    assert_eq!(rig.played(), vec![mark(Phrase::NeedsYou)]);
}

#[test]
fn speech_after_a_send_is_a_new_turn_and_each_part_is_sent_once_in_order() {
    let rig = Rig::new(
        vec![Mic::Opens(sentence()), Mic::Opens(sentence())],
        Standing::Idle,
        false,
    );
    let hearing = Arc::new(talk_over::Hears::new(
        &["open the roadmap", "in the build fleet"],
        Duration::ZERO,
    ));
    rig.serve_with(&hearing);
    assert_eq!(
        writes(&rig),
        vec!["[spoken] open the roadmap", "[spoken] in the build fleet"]
    );
}

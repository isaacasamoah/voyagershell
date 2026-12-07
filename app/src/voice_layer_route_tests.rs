use super::*;

const SURE_CHAT: &str = r#"{"kind": "chat", "say": "I'm good, thanks."}"#;

#[test]
fn small_talk_is_answered_by_the_voice_and_nothing_reaches_voyager() {
    let mut rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Idle, false);
    rig.model = Model::Says(SURE_CHAT);
    rig.serve("How are you?");
    assert!(rig.said().is_empty());
    assert_eq!(rig.played().last(), Some(&CHAT_CLIP));
    assert_eq!(rig.notes(), vec!["I'm good, thanks."]);
    assert!(rig.snapshot().on);
}

#[test]
fn small_talk_is_answered_whatever_voyagers_state() {
    for standing in [Standing::Working, Standing::Blocked, Standing::NotRunning] {
        let mut rig = Rig::new(vec![Mic::Opens(sentence())], standing, false);
        rig.model = Model::Says(SURE_CHAT);
        rig.serve("Hello.");
        assert!(rig.said().is_empty(), "{standing:?}");
        assert_eq!(rig.played().last(), Some(&CHAT_CLIP), "{standing:?}");
    }
}

#[test]
fn help_what_can_you_do_never_mind_and_cancel_reach_voyager_even_when_the_model_says_chat() {
    for heard in ["Help.", "What can you do?", "Never mind.", "Cancel that."] {
        let mut rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Idle, false);
        rig.model = Model::Says(SURE_CHAT);
        rig.serve(heard);
        assert_eq!(rig.said(), vec![format!("[spoken] {heard}")]);
        assert!(!rig.played().contains(&CHAT_CLIP), "{heard}");
    }
}

#[test]
fn a_chat_reply_that_promises_an_action_is_not_spoken_and_the_words_reach_voyager() {
    let mut rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Idle, false);
    rig.model = Model::Says(r#"{"kind": "chat", "say": "Sure, I'll rename it."}"#);
    rig.serve("Rename it to Harbor.");
    assert_eq!(rig.said(), vec!["[spoken] Rename it to Harbor."]);
    assert!(rig.played().is_empty());
    assert!(rig.notes().is_empty());
}

#[test]
fn a_failed_route_or_a_chat_reply_that_cannot_be_spoken_still_reaches_voyager() {
    let mut failed = Rig::new(vec![Mic::Opens(sentence())], Standing::Idle, false);
    failed.model = Model::Fails;
    failed.serve("Hello.");
    let mut silent = Rig::new(vec![Mic::Opens(sentence())], Standing::Idle, false);
    silent.model = Model::Says(SURE_CHAT);
    silent.voiced = Voiced { speaks: false };
    silent.serve("Hello.");
    for rig in [failed, silent] {
        assert_eq!(rig.said(), vec!["[spoken] Hello."]);
        assert!(rig.played().is_empty());
    }
}

#[test]
fn a_fast_decision_plays_only_the_chat_reply() {
    let mut rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Idle, false);
    rig.model = Model::Says(SURE_CHAT);
    rig.serve("Hello.");
    assert_eq!(rig.played(), vec![CHAT_CLIP]);
}

#[test]
fn a_slow_decision_plays_only_the_chat_reply_once_it_is_ready() {
    let mut rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Idle, false);
    rig.model = Model::Slow(SURE_CHAT);
    rig.serve("Hello.");
    assert_eq!(rig.played(), vec![CHAT_CLIP]);
    assert!(rig.said().is_empty());
}

#[test]
fn a_chat_reply_of_two_sentences_plays_each_sentence_in_order() {
    let mut rig = Rig::new(vec![Mic::Opens(sentence())], Standing::Idle, false);
    rig.model = Model::Says(r#"{"kind": "chat", "say": "I'm good, thanks. You?"}"#);
    rig.serve("How are you?");
    assert_eq!(rig.played(), vec![CHAT_CLIP, CHAT_CLIP]);
    assert!(rig.said().is_empty());
}

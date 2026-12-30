use super::*;
use serde_json::{Value, json};

fn read(entry: &str) -> Result<Say, String> {
    serde_json::from_str(entry).map_err(|error| error.to_string())
}

fn refusal(value: &Value) -> String {
    read(&value.to_string()).unwrap_err()
}

fn tick(proof: &Value) -> Value {
    json!({"kind":"step","plan":"p","item":"a","now":{"is":"done","proof":proof}})
}

#[test]
fn an_entry_without_a_known_kind_or_with_its_own_sender_is_refused_by_name() {
    assert!(refusal(&json!({"text":"still here"})).contains("missing field `kind`"));
    assert!(refusal(&json!({"kind":"chat","text":"thanks"})).contains("unknown variant `chat`"));
    let forged = json!({"kind":"finish","plan":"p","from":"person"});
    assert!(refusal(&forged).contains("unknown field `from`"));
}

#[test]
fn a_tick_says_how_it_was_checked_or_that_it_was_not() {
    let bare = json!({"kind":"step","plan":"p","item":"a","now":{"is":"done"}});
    assert!(refusal(&bare).contains("missing field `proof`"));
    assert!(refusal(&tick(&json!([]))).contains("`proof` is empty"));
    assert!(
        read(&tick(&json!([{"kind":"unchecked","why":"no display here"}])).to_string()).is_ok()
    );
    assert!(
        read(&tick(&json!([{"kind":"ran","command":"cargo test","exit":0}])).to_string()).is_ok()
    );
}

#[test]
fn a_field_that_nothing_acts_on_is_refused_by_name() {
    for (field, value) in [
        ("to", json!("person")),
        ("about", json!("0000000000000007-12")),
        ("cause", json!({"route":"morning"})),
    ] {
        let mut entry = json!({"kind":"finish","plan":"p"});
        entry[field] = value;
        let message = refusal(&entry);
        assert!(
            message.contains(&format!("unknown field `{field}`")),
            "{message}"
        );
    }
    let proof = json!([{"kind":"seen","what":"It opens"}]);
    let started = json!({"kind":"step","plan":"p","item":"a","now":{"is":"started","proof":proof}});
    assert!(refusal(&started).contains("unknown field `proof`"));
}

#[test]
fn an_entry_that_repeats_a_key_is_refused_by_name() {
    for (entry, key) in [
        (
            r#"{"kind":"change","plan":"p","drop":[{"item":"a","why":"One"}],"drop":[{"item":"b","why":"Two"}]}"#,
            "drop",
        ),
        (r#"{"kind":"finish","kind":"take","plan":"p"}"#, "kind"),
        (
            r#"{"kind":"step","plan":"p","item":"a","now":{"is":"started"},"now":{"is":"blocked","on":"It"}}"#,
            "now",
        ),
    ] {
        let message = read(entry).unwrap_err();
        assert!(
            message.contains(&format!("duplicate field `{key}`")),
            "{message}"
        );
    }
}

#[test]
fn a_commit_is_named_by_its_hash_and_never_by_a_name_that_can_move() {
    let commit = |hash: &str| tick(&json!([{"kind":"commit","folder":"/work","hash":hash}]));
    for hash in ["a1b2c3d", "A1B2C3D4", &"0f".repeat(32)] {
        assert!(read(&commit(hash).to_string()).is_ok(), "{hash}");
    }
    let long = "0f".repeat(32) + "0";
    for hash in [
        "HEAD",
        "main",
        "$(git rev-parse HEAD)",
        "a1b2c3",
        "feature",
        &long,
    ] {
        let message = refusal(&commit(hash));
        assert!(
            message.contains("7 to 64 hexadecimal characters")
                && message.contains("HEAD or a branch name can move"),
            "{hash}: {message}"
        );
    }
}

#[test]
fn a_link_is_a_whole_address() {
    let link = |url: &str| tick(&json!([{"kind":"link","url":url}]));
    for url in [
        "https://example.org/pull/7",
        "http://localhost:3000",
        "file:///work/a.png",
    ] {
        assert!(read(&link(url).to_string()).is_ok(), "{url}");
    }
    for url in [
        "the PR",
        "#769",
        "example.org/7",
        "https://",
        "://x",
        "7://x",
        "PR:https://example.org/7",
        "https://example.org/7\n",
        "see https://example.org",
        "https://example.org/a b",
        "",
    ] {
        let message = refusal(&link(url));
        assert!(
            message.contains("is not a whole address with no spaces"),
            "{url}: {message}"
        );
    }
}

#[test]
fn an_entry_id_names_its_profile_and_survives_a_round_trip() {
    let first = EntryId {
        profile: ProfileId::new(1),
        number: 4,
    };
    let second = EntryId {
        profile: ProfileId::new(2),
        number: 4,
    };
    assert_ne!(first.to_string(), second.to_string());
    let read: EntryId = serde_json::from_value(json!(first)).unwrap();
    assert_eq!(read, first);
    assert!(serde_json::from_value::<EntryId>(json!("4")).is_err());
}

#[test]
fn every_sender_reads_back_as_itself() {
    for (sender, written) in [
        (Sender::Voyager, json!("voyager")),
        (
            Sender::Vessel(VesselSender {
                vessel: VesselId("vessel-3".into()),
                session: SessionName("voyager-a".into()),
                name: Some(Line::try_from("graph".to_owned()).unwrap()),
            }),
            json!({"vessel":"vessel-3","session":"voyager-a","name":"graph"}),
        ),
    ] {
        assert_eq!(serde_json::to_value(&sender).unwrap(), written);
        assert_eq!(serde_json::from_value::<Sender>(written).unwrap(), sender);
    }
}

#[test]
fn a_saved_vessel_sender_always_names_its_session() {
    let error = serde_json::from_value::<VesselSender>(json!({"vessel":"vessel-3"})).unwrap_err();
    assert!(error.to_string().contains("missing field `session`"));
}

#[test]
fn a_folder_is_absolute_in_a_plan_and_in_a_commit() {
    let plan =
        |folder: &str| json!({"kind":"plan","id":"p","title":"T","items":[],"folder":folder});
    let commit = |folder: &str| tick(&json!([{"kind":"commit","folder":folder,"hash":"abc1234"}]));
    for entry in [plan("/work"), commit("/work")] {
        assert!(read(&entry.to_string()).is_ok(), "{entry}");
    }
    for entry in [plan("."), commit("work/app"), commit("")] {
        let message = refusal(&entry);
        assert!(
            message.contains("is relative; give its absolute path"),
            "{entry}: {message}"
        );
    }
}

#[test]
fn a_command_is_kept_exactly_as_sent_and_a_blank_one_is_refused() {
    let sent = " grep 'a  b' x \\\n\t&& cargo test\n";
    let entry = tick(&json!([{"kind":"ran","command":sent,"exit":0}]));
    let written = serde_json::to_value(read(&entry.to_string()).unwrap()).unwrap();
    assert_eq!(written["now"]["proof"][0]["command"], sent);
    let blank = tick(&json!([{"kind":"ran","command":" \n","exit":0}]));
    assert!(refusal(&blank).contains("a command is empty"));
}

#[test]
fn text_over_several_lines_becomes_one_line_and_empty_text_is_refused() {
    let line = Line::try_from("Two\n  proofs ".to_owned()).unwrap();
    assert_eq!(line.as_str(), "Two proofs");
    assert_eq!(
        ItemId::try_from(" \n".to_owned()).unwrap_err(),
        "an item id is empty"
    );
}

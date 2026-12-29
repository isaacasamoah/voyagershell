use super::*;
use serde_json::json;

fn draft(value: &Value) -> Result<Draft, String> {
    value
        .to_string()
        .parse()
        .map_err(|error: serde_json::Error| error.to_string())
}

fn refusal(value: &Value) -> String {
    draft(value).unwrap_err()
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
        draft(&tick(
            &json!([{"kind":"unchecked","why":"no display here"}])
        ))
        .is_ok()
    );
    assert!(
        draft(&tick(
            &json!([{"kind":"ran","command":"cargo test","exit":0}])
        ))
        .is_ok()
    );
}

#[test]
fn a_destination_and_a_link_are_the_same_fields_for_every_kind() {
    let id = EntryId {
        profile: ProfileId::new(7),
        number: 12,
    };
    for (to, receiver) in [
        (json!("voyager"), Receiver::Voyager),
        (json!("person"), Receiver::Person),
        (
            json!({"vessel":"vessel-3"}),
            Receiver::Vessel(VesselId("vessel-3".into())),
        ),
        (
            json!({"role":"crew"}),
            Receiver::Role(RoleName::try_from("crew".to_owned()).unwrap()),
        ),
    ] {
        let read = draft(&json!({"kind":"finish","plan":"p","to":to,"about":id})).unwrap();
        assert_eq!(read.to, Some(receiver));
        assert_eq!(read.about, Some(id.clone()));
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
        (Sender::Person, json!("person")),
        (Sender::Voyager, json!("voyager")),
        (
            Sender::Vessel(VesselSender {
                vessel: VesselId("vessel-3".into()),
                session: SessionName("voyager-a".into()),
                name: Some(Line::try_from("graph".to_owned()).unwrap()),
            }),
            json!({"vessel":"vessel-3","session":"voyager-a","name":"graph"}),
        ),
        (
            Sender::Route(RouteSender {
                route: RouteName::try_from("morning".to_owned()).unwrap(),
            }),
            json!({"route":"morning"}),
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
    let commit = |folder: &str| tick(&json!([{"kind":"commit","folder":folder,"hash":"abc123"}]));
    for entry in [plan("/work"), commit("/work")] {
        assert!(draft(&entry).is_ok(), "{entry}");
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
    let written = serde_json::to_value(draft(&entry).unwrap()).unwrap();
    assert_eq!(written["say"]["now"]["proof"][0]["command"], sent);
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

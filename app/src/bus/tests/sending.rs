use super::*;

fn in_session(session: &str, name: &str) -> Sender {
    Sender::Vessel(VesselSender {
        vessel: VesselId("content-3".into()),
        session: SessionName(session.into()),
        name: Some(Line::try_from(name.to_owned()).unwrap()),
    })
}

#[test]
fn the_same_vessel_id_in_another_session_is_another_author_and_is_not_placed_here() {
    let profile = Profile::new();
    let there = profile.open_in("voyager-a");
    there.follow(&canvas(&[("content-3", "graph-design")]));
    let from = there.sender(&VesselId("content-3".into()));
    assert_eq!(from, in_session("voyager-a", "graph-design"));
    there.send(from, request("once", &graph())).unwrap();

    let here = profile.open_in("voyager-b");
    here.follow(&canvas(&[("content-3", "release-notes")]));
    let mine = here.sender(&VesselId("content-3".into()));
    let message = refusal(&here, &mine, &graph());
    assert!(
        message.contains("belongs to graph-design (content-3 in voyager-a)"),
        "{message}"
    );
    let own = plan("notes", &[("a", "A")]);
    here.send(mine, request("once", &own)).unwrap();
    assert_eq!(profile.entries().len(), 2, "the request ids are apart too");
    assert_eq!(
        lines(&here, None)["picture"],
        json!([
            "release-notes (content-3): Git graph, round one (notes), 0 of 1 done",
            "graph-design (content-3 in voyager-a): Git graph, round one (git-graph), 0 of 4 done, not placed",
        ])
    );
}

#[test]
fn a_saved_entry_is_read_back_whatever_a_send_would_refuse_now() {
    let profile = Profile::new();
    let bus = profile.open();
    let captain = vessel("vessel-13");
    sent(&bus, &author(), &one("git-graph"));
    sent(&bus, &author(), &finish("git-graph"));
    let refused = [
        plan("git-graph", &[("a", "A"), ("b", "B"), ("b", "B")]),
        json!({"kind":"change","plan":"git-graph"}),
        json!({"kind":"change","plan":"git-graph","add":[{"id":"a","text":"Again"}]}),
    ];
    let mut entry = profile.entries().remove(0);
    entry.from = captain.clone();
    let mut held = profile.held();
    for (number, say) in (3..).zip(&refused) {
        refusal(&bus, &captain, say);
        entry.id.number = number;
        entry.say = serde_json::from_value(say.clone()).unwrap();
        held.extend(serde_json::to_vec(&entry).unwrap());
        held.push(b'\n');
    }
    fs::write(profile.month(), held).unwrap();

    let bus = profile.open();
    let read = only(&bus, "git-graph");
    assert_eq!((&read.owner, &read.finished), (&captain, &None));
    assert_eq!(item(&read, "a").item.text.as_str(), "Again");
    assert!(refusal(&bus, &author(), &one("git-graph")).contains("belongs to vessel-13"));
}

#[test]
fn a_command_is_saved_as_it_was_sent_and_printed_on_one_line() {
    let profile = Profile::new();
    let bus = profile.open();
    let command = "grep 'a  b' x\n\n  cargo test\n";
    sent(&bus, &author(), &graph());
    let proof = json!({"kind":"ran","command":command,"exit":0});
    sent(&bus, &author(), &done("git-graph", "proofs", &proof));
    let saved = serde_json::to_value(&profile.entries()[1]).unwrap();
    assert_eq!(saved["say"]["now"]["proof"][0]["command"], command);
    assert_eq!(
        lines(&bus, Some("git-graph"))["picture"][1],
        "  done: Two proofs (proofs). Ran grep 'a  b' x cargo test, exit 0"
    );
}

#[test]
fn a_new_workspace_counts_from_the_clock_once_the_profile_has_a_record() {
    let profile = Profile::new();
    let bus = profile.open();
    assert_eq!(bus.first_id(), 0);
    sent(&bus, &author(), &graph());
    let first = bus.first_id();
    assert!(first >= profile.entries()[0].at_ms, "{first}");
    assert_eq!(Bus::open(None, SESSION).first_id(), 0);
}

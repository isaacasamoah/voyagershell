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
fn an_entry_for_someone_is_refused_while_nothing_is_delivered_and_a_link_is_kept() {
    let profile = Profile::new();
    let bus = profile.open();
    let first = sent(&bus, &author(), &graph());
    let held = profile.held();
    let mut addressed = finish("git-graph");
    addressed["to"] = json!("person");
    let message = refusal(&bus, &author(), &addressed);
    assert!(message.contains("send it without `to`"), "{message}");
    assert_eq!(profile.held(), held);

    let mut linked = finish("git-graph");
    linked["about"] = json!(first);
    sent(&bus, &author(), &linked);
    assert_eq!(profile.entries()[1].about, Some(first));
}

#[test]
fn a_saved_plan_is_read_back_whoever_sent_it_again() {
    let profile = Profile::new();
    sent(&profile.open(), &author(), &graph());
    let mut again = profile.entries().remove(0);
    let captain = vessel("vessel-13");
    again.id.number += 1;
    again.from = captain.clone();
    let mut held = profile.held();
    held.extend(serde_json::to_vec(&again).unwrap());
    held.push(b'\n');
    fs::write(profile.month(), held).unwrap();

    let bus = profile.open();
    assert_eq!(only(&bus, "git-graph").owner, captain);
    assert!(refusal(&bus, &author(), &graph()).contains("belongs to vessel-13"));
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

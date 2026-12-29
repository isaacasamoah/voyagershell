use super::*;
use voyager_contract::bus::{Finished, Folder};

pub(super) fn step(item: &str, now: &Value) -> Value {
    json!({"kind":"step","plan":"git-graph","item":item,"now":now})
}

fn add(item: &str, text: &str) -> Value {
    json!({"kind":"change","plan":"git-graph","add":[{"id":item,"text":text}]})
}

pub(super) fn ids(bus: &Bus, named: Option<&str>) -> Vec<String> {
    let listing = bus.plans(named).unwrap();
    listing
        .plans
        .iter()
        .map(|plan| plan.id.to_string())
        .collect()
}

pub(super) fn printed_line(bus: &Bus, item: &str) -> String {
    let marked = format!("({item})");
    let printed = lines(bus, Some("git-graph"));
    let mut found = printed["picture"].as_array().unwrap()[1..]
        .iter()
        .map(|line| line.as_str().unwrap().trim_start().to_owned())
        .filter(|line| line.contains(&marked));
    let line = found.next().unwrap_or_else(|| panic!("no {item}"));
    assert_eq!(found.next(), None);
    line
}

pub(super) fn heading(bus: &Bus) -> String {
    let printed = lines(bus, Some("git-graph"));
    printed["picture"][0].as_str().unwrap().to_owned()
}

fn after(layout: &Arc<Layout>, action: Action) -> Arc<Layout> {
    let mut model = crate::workspace::Model {
        layout: Layout::clone(layout),
    };
    model.apply(action).unwrap();
    Arc::new(model.layout)
}

#[test]
fn every_unfinished_plan_is_listed_and_an_owner_with_none_shows_its_latest_finished_one() {
    let profile = Profile::new();
    let bus = profile.open();
    let seats = canvas(&[("vessel-12", "graph-design")]);
    bus.follow(&seats);
    let helper = vessel("vessel-3");
    for id in ["big", "small", "one", "two"] {
        sent(&bus, &author(), &one(id));
    }
    sent(&bus, &author(), &finish("small"));
    assert_eq!(ids(&bus, None), ["two", "one", "big"]);
    bus.follow(&canvas(&[]));
    assert_eq!(ids(&bus, None), ["two", "one", "big"]);
    let shown = bus.plans(None).unwrap().plans;
    assert!(shown.iter().all(|plan| !plan.placed));

    bus.follow(&seats);
    sent(&bus, &author(), &finish("one"));
    sent(&bus, &helper, &done("one", "a", &ran()));
    assert_eq!(ids(&bus, None), ["two", "big"], "a tick hid an open plan");
    sent(&bus, &author(), &finish("big"));
    sent(&bus, &author(), &finish("two"));
    sent(&bus, &helper, &done("one", "a", &ran()));
    sent(&bus, &helper, &finish("one"));
    assert_eq!(ids(&bus, None), ["two"], "one is not the latest finished");
    assert_eq!(ids(&profile.open(), Some("vessel-12")).len(), 4);
    bus.follow(&canvas(&[]));
    assert_eq!(ids(&bus, None), Vec::<String>::new());
}

#[test]
fn a_name_shows_every_match_and_the_list_shows_current_names() {
    let profile = Profile::new();
    let bus = profile.open();
    bus.follow(&canvas(&[
        ("vessel-1", "Graph-Design"),
        ("vessel-2", "docs"),
        ("vessel-3", "gone"),
    ]));
    let [graph_design, docs, gone] =
        ["vessel-1", "vessel-2", "vessel-3"].map(|id| bus.sender(&VesselId(id.into())));
    sent(&bus, &graph_design, &one("first"));
    sent(&bus, &docs, &one("notes"));
    sent(&bus, &gone, &one("left-open"));
    sent(&bus, &Sender::Voyager, &one("tour"));
    sent(&bus, &graph_design, &one("second"));

    bus.follow(&canvas(&[("vessel-1", "renamed")]));
    assert_eq!(
        lines(&bus, None)["picture"],
        json!([
            "renamed (vessel-1): Git graph, round one (second), 0 of 1 done",
            "Voyager: Git graph, round one (tour), 0 of 1 done",
            "gone (vessel-3): Git graph, round one (left-open), 0 of 1 done, not placed",
            "docs (vessel-2): Git graph, round one (notes), 0 of 1 done, not placed",
            "renamed (vessel-1): Git graph, round one (first), 0 of 1 done",
        ])
    );
    for name in ["graph-design", "RENAMED", "vessel-1"] {
        assert_eq!(ids(&bus, Some(name)), ["second", "first"], "{name}");
    }
    for (name, found) in [("Voyager", "tour"), ("docs", "notes"), ("NOTES", "notes")] {
        assert_eq!(ids(&bus, Some(name)), [found], "{name}");
    }
    assert_eq!(
        bus.plans(Some("nobody")).unwrap_err(),
        "No plan or agent is called \"nobody\". The names are renamed, Voyager, gone, docs"
    );
}

#[test]
fn a_vessel_taken_off_the_canvas_keeps_its_name_and_is_not_placed() {
    let profile = Profile::new();
    let bus = profile.open();
    let seats = canvas(&[("vessel-12", "graph-design"), ("vessel-3", "helper")]);
    bus.follow(&seats);
    sent(&bus, &author(), &one("done-with"));
    sent(&bus, &author(), &finish("done-with"));
    assert_eq!(ids(&bus, None), ["done-with"]);
    let id = PlacementId("portal-vessel-12".into());
    bus.follow(&after(&seats, Action::RemovePlacement { id }));
    assert_eq!(ids(&bus, None), Vec::<String>::new());
    sent(&bus, &author(), &one("open"));
    assert_eq!(
        lines(&bus, None)["picture"],
        json!(["graph-design (vessel-12): Git graph, round one (open), 0 of 1 done, not placed"])
    );
}

#[test]
fn a_vessel_in_a_closed_fleet_or_voyage_is_not_placed() {
    let profile = Profile::new();
    let bus = profile.open();
    let seats = canvas(&[("vessel-12", "graph-design")]);
    let voyage = &seats.voyages[0];
    let fleet = voyage.fleets[0].id.clone();
    let voyage_id = voyage.id.clone();
    bus.follow(&seats);
    for (seat, plan) in [
        (&voyage.fleets[0].placements[0], "fleet"),
        (&voyage.portals[0], "portal"),
    ] {
        sent(&bus, &bus.sender(&seat.vessel), &one(plan));
        sent(&bus, &bus.sender(&seat.vessel), &finish(plan));
    }
    assert_eq!(ids(&bus, None), ["portal", "fleet"]);
    let closed = after(&seats, Action::CloseFleet { id: fleet });
    bus.follow(&closed);
    assert_eq!(ids(&bus, None), ["portal"]);
    let mut twice = Layout::clone(&closed);
    let open = voyage.fleets[0].clone();
    for fleets in [
        [open.clone(), closed.voyages[0].fleets[0].clone()],
        [closed.voyages[0].fleets[0].clone(), open],
    ] {
        twice.voyages[0].fleets = fleets.into();
        bus.follow(&Arc::new(twice.clone()));
        assert_eq!(ids(&bus, None), ["portal", "fleet"]);
    }
    bus.follow(&after(&seats, Action::CloseVoyage { id: voyage_id }));
    assert_eq!(ids(&bus, None), Vec::<String>::new());
}

#[test]
fn a_step_shows_what_an_item_is_doing_and_who_did_it_when_not_the_owner() {
    let profile = Profile::new();
    let bus = profile.open();
    let helper = vessel("vessel-3");
    let steps = [
        ("proofs", json!({"is":"done","proof":[ran()]})),
        ("limits", json!({"is":"started"})),
        ("docs", json!({"is":"blocked","on":"A review"})),
        ("speed", json!({"is":"reopened","why":"Slow"})),
    ];
    let own = [
        "vessel-12: Git graph, round one (git-graph), 1 of 4 done, not placed",
        "  done: Two proofs (proofs). Ran cargo test, exit 0",
        "  started: Script limits (limits)",
        "  blocked: Example docs (docs). A review",
        "  reopened: Draw under a second (speed). Slow",
    ];
    let helped = [
        ". Ticked by vessel-3. Ticked earlier: Ran cargo test, exit 0",
        ". Started by vessel-3",
        ". Marked blocked by vessel-3",
        ". Reopened by vessel-3",
    ];
    sent(&bus, &author(), &graph());
    for (item, now) in &steps {
        sent(&bus, &author(), &step(item, now));
    }
    assert_eq!(lines(&bus, Some("git-graph"))["picture"], json!(own));
    for (item, now) in &steps {
        sent(&bus, &helper, &step(item, now));
    }
    let mut wanted = own.map(str::to_owned);
    for (line, note) in wanted[1..].iter_mut().zip(helped) {
        line.push_str(note);
    }
    assert_eq!(lines(&bus, Some("git-graph"))["picture"], json!(wanted));
}

#[test]
fn a_drop_an_addition_and_a_finish_by_another_agent_say_who_did_it() {
    let profile = Profile::new();
    let bus = profile.open();
    let helper = vessel("vessel-3");
    sent(&bus, &author(), &graph());
    sent(&bus, &helper, &drop_item("git-graph", "docs", "Round two"));
    sent(&bus, &helper, &add("review", "Ask for a review"));
    sent(&bus, &helper, &finish("git-graph"));
    assert_eq!(
        printed_line(&bus, "docs"),
        "dropped: Example docs (docs). Round two. Dropped by vessel-3"
    );
    assert_eq!(
        printed_line(&bus, "review"),
        "never done, added: Ask for a review (review). Added by vessel-3"
    );
    assert_eq!(
        heading(&bus),
        "vessel-12: Git graph, round one (git-graph), 0 of 4 done, 4 never done, 1 dropped, 1 added, finished by vessel-3, not placed"
    );
    sent(&bus, &author(), &add("own", "My own"));
    sent(&bus, &author(), &finish("git-graph"));
    assert_eq!(printed_line(&bus, "own"), "never done, added: My own (own)");
    assert!(heading(&bus).ends_with("finished, not placed"));
}

#[test]
fn a_dropped_item_that_comes_back_keeps_why_it_was_dropped_and_by_whom() {
    let from = author();
    let helper = vessel("vessel-3");
    let again = json!({"kind":"plan","id":"git-graph","title":"T","items":[{"id":"docs","text":"Example docs"}]});
    for (back, label) in [
        (step("docs", &json!({"is":"started"})), "started"),
        (add("docs", "Example docs"), "open"),
        (again, "open"),
    ] {
        let profile = Profile::new();
        let bus = profile.open();
        sent(&bus, &from, &graph());
        sent(&bus, &helper, &drop_item("git-graph", "docs", "Round two"));
        sent(&bus, &from, &back);
        assert_eq!(
            printed_line(&bus, "docs"),
            format!("{label}: Example docs (docs). Dropped earlier by vessel-3: Round two"),
            "{back}"
        );
        assert_eq!(
            item(&only(&bus, "git-graph"), "docs").added_by,
            None,
            "{back}"
        );
        sent(&bus, &from, &drop_item("git-graph", "docs", "No time"));
        sent(&bus, &from, &drop_item("git-graph", "docs", "No need"));
        assert_eq!(
            printed_line(&bus, "docs"),
            "dropped: Example docs (docs). No need. Dropped earlier by vessel-3: Round two. Dropped earlier: No time",
            "{back}"
        );
    }
}

#[test]
fn an_item_put_back_by_another_agent_shows_its_new_words_and_who_put_it_back() {
    let profile = Profile::new();
    let bus = profile.open();
    let helper = vessel("vessel-3");
    sent(&bus, &author(), &graph());
    sent(
        &bus,
        &author(),
        &drop_item("git-graph", "docs", "Not wanted"),
    );
    sent(&bus, &helper, &add("docs", "Write docs anyway"));
    let rest = "Write docs anyway (docs). Put back by vessel-3. Dropped earlier: Not wanted. First said: Example docs";
    assert_eq!(printed_line(&bus, "docs"), format!("open: {rest}"));
    sent(&bus, &author(), &finish("git-graph"));
    assert_eq!(printed_line(&bus, "docs"), format!("never done: {rest}"));
}

#[test]
fn a_done_item_left_out_of_a_second_send_stays_done_with_its_proof() {
    let profile = Profile::new();
    let bus = profile.open();
    sent(&bus, &author(), &graph());
    sent(&bus, &author(), &done("git-graph", "proofs", &ran()));
    let rest = plan("git-graph", &[("limits", "Script limits")]);
    sent(&bus, &author(), &rest);
    assert_eq!(
        printed_line(&bus, "proofs"),
        "done: Two proofs (proofs). Ran cargo test, exit 0"
    );
    assert_eq!(
        printed_line(&bus, "docs"),
        "dropped: Example docs (docs). No reason given"
    );
    assert!(heading(&bus).contains("1 of 2 done, 2 dropped"));
}

#[test]
fn new_work_opens_a_finished_plan_again_and_a_late_tick_or_drop_does_not() {
    let profile = Profile::new();
    let bus = profile.open();
    let from = author();
    sent(&bus, &from, &graph());
    for back in [
        step("speed", &json!({"is":"started"})),
        step("speed", &json!({"is":"blocked","on":"A review"})),
        step("speed", &json!({"is":"reopened","why":"It broke"})),
        add("review", "Ask for a review"),
    ] {
        sent(&bus, &from, &finish("git-graph"));
        assert!(only(&bus, "git-graph").finished.is_some());
        sent(&bus, &from, &back);
        assert_eq!(only(&bus, "git-graph").finished, None, "{back}");
    }
    assert_eq!(
        printed_line(&bus, "speed"),
        "reopened: Draw under a second (speed). It broke"
    );
    sent(&bus, &from, &finish("git-graph"));
    let finished = only(&bus, "git-graph").finished;
    sent(&bus, &from, &done("git-graph", "proofs", &ran()));
    sent(&bus, &from, &drop_item("git-graph", "docs", "Round two"));
    let after = only(&bus, "git-graph");
    assert!(finished.is_some() && after.finished == finished);
    let tally = after.tally();
    assert_eq!((tally.done, tally.never_done, tally.dropped), (1, 3, 1));
}

#[test]
fn a_never_done_item_keeps_why_it_was_blocked_or_reopened() {
    let profile = Profile::new();
    let bus = profile.open();
    let from = author();
    sent(&bus, &from, &graph());
    for (item, now) in [
        ("limits", json!({"is":"started"})),
        ("docs", json!({"is":"blocked","on":"A review"})),
        ("speed", json!({"is":"reopened","why":"It broke on main"})),
    ] {
        sent(&bus, &from, &step(item, &now));
    }
    sent(&bus, &from, &finish("git-graph"));
    for (item, line) in [
        ("proofs", "never done: Two proofs (proofs)"),
        ("limits", "never done: Script limits (limits)"),
        (
            "docs",
            "never done: Example docs (docs). Was blocked: A review",
        ),
        (
            "speed",
            "never done: Draw under a second (speed). Was reopened: It broke on main",
        ),
    ] {
        assert_eq!(printed_line(&bus, item), line);
    }
}

#[test]
fn a_failing_check_still_ticks_the_item_and_the_heading_counts_it() {
    let profile = Profile::new();
    let bus = profile.open();
    let failed = json!({"kind":"ran","command":"cargo test","exit":101});
    sent(&bus, &author(), &graph());
    sent(&bus, &author(), &done("git-graph", "proofs", &ran()));
    sent(&bus, &author(), &done("git-graph", "speed", &failed));
    assert!(heading(&bus).contains("2 of 4 done, 1 with a failing check, not placed"));
    assert_eq!(
        printed_line(&bus, "speed"),
        "done, with a failing check: Draw under a second (speed). Ran cargo test, exit 101"
    );
}

#[test]
fn the_check_the_folder_and_the_time_of_the_first_finish_are_read_back() {
    let profile = Profile::new();
    let bus = profile.open();
    let from = author();
    let checked = json!({"kind":"plan","id":"git-graph","title":"T","folder":"/work","items":[
        {"id":"proofs","text":"Two proofs","check":"Both run on a display"}]});
    sent(&bus, &from, &checked);
    let folder = Folder::try_from(PathBuf::from("/work")).unwrap();
    assert_eq!(only(&bus, "git-graph").folder, Some(folder));
    assert_eq!(
        printed_line(&bus, "proofs"),
        "open: Two proofs (proofs). Check: Both run on a display"
    );
    sent(&bus, &from, &finish("git-graph"));
    std::thread::sleep(std::time::Duration::from_millis(5));
    sent(&bus, &vessel("vessel-3"), &finish("git-graph"));
    let entries = profile.entries();
    assert!(entries[1].at_ms < entries[2].at_ms);
    let read = only(&bus, "git-graph");
    assert_eq!(read.changed_ms, entries[2].at_ms);
    assert_eq!(
        read.finished,
        Some(Finished {
            at_ms: entries[1].at_ms,
            by: from
        })
    );
}

#[test]
fn a_refusal_names_the_latest_ten_and_counts_the_rest() {
    let profile = Profile::new();
    let bus = profile.open();
    for number in 1..=12 {
        let from = vessel(&format!("vessel-{number}"));
        sent(&bus, &from, &one(&format!("plan-{number}")));
        sent(&bus, &from, &one(&format!("more-{number}")));
    }
    let message = refusal(&bus, &author(), &finish("nothing"));
    assert!(
        message.contains(
            "The plans are more-12, plan-12, more-11, plan-11, more-10, plan-10, more-9, plan-9, more-8, plan-8 and 14 more"
        ),
        "{message}"
    );
    let names: Vec<String> = (3..=12).rev().map(|at| format!("vessel-{at}")).collect();
    assert!(
        bus.plans(Some("nobody"))
            .unwrap_err()
            .contains(&format!("The names are {} and 2 more", names.join(", ")))
    );
}

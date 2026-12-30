use super::reading::{heading, ids, printed_line, step};
use super::*;

fn take(plan: &str) -> Value {
    json!({"kind":"take","plan":plan})
}

fn worded(text: &str, check: Option<&str>) -> Value {
    let mut item = json!({"id":"proofs","text":text});
    if let Some(check) = check {
        item["check"] = json!(check);
    }
    json!({"kind":"plan","id":"git-graph","title":"Git graph, round one","items":[item]})
}

#[test]
fn a_tick_stays_readable_with_its_proof_whatever_replaces_it() {
    let failed = json!({"kind":"ran","command":"cargo test","exit":101});
    let looked = json!({"kind":"unchecked","why":"Looked fine"});
    for (next, line) in [
        (
            step("proofs", &json!({"is":"started"})),
            "started: Two proofs (proofs). Started by vessel-3",
        ),
        (
            step("proofs", &json!({"is":"blocked","on":"A review"})),
            "blocked: Two proofs (proofs). A review. Marked blocked by vessel-3",
        ),
        (
            step("proofs", &json!({"is":"reopened","why":"It broke"})),
            "reopened: Two proofs (proofs). It broke. Reopened by vessel-3",
        ),
        (
            drop_item("git-graph", "proofs", "Not needed"),
            "dropped: Two proofs (proofs). Not needed. Dropped by vessel-3",
        ),
        (
            done("git-graph", "proofs", &looked),
            "done, not checked: Two proofs (proofs). Looked fine. Ticked by vessel-3",
        ),
    ] {
        let profile = Profile::new();
        let bus = profile.open();
        sent(&bus, &author(), &graph());
        sent(&bus, &author(), &done("git-graph", "proofs", &failed));
        sent(&bus, &vessel("vessel-3"), &next);
        assert_eq!(
            printed_line(&bus, "proofs"),
            format!("{line}. Ticked earlier, with a failing check: Ran cargo test, exit 101")
        );
    }
}

#[test]
fn every_tick_and_drop_of_an_item_is_kept_in_the_order_they_came() {
    let profile = Profile::new();
    let bus = profile.open();
    let helper = vessel("vessel-3");
    sent(&bus, &author(), &graph());
    let looked = json!({"kind":"unchecked","why":"Looked fine"});
    sent(&bus, &helper, &done("git-graph", "proofs", &looked));
    sent(
        &bus,
        &author(),
        &drop_item("git-graph", "proofs", "Round two"),
    );
    sent(&bus, &helper, &step("proofs", &json!({"is":"started"})));
    sent(&bus, &author(), &done("git-graph", "proofs", &ran()));
    assert_eq!(
        printed_line(&bus, "proofs"),
        "done: Two proofs (proofs). Ran cargo test, exit 0. Ticked earlier by vessel-3, not checked: Looked fine. Dropped earlier: Round two"
    );
}

#[test]
fn a_changed_item_shows_its_first_words_and_what_its_tick_was_for() {
    let cold = "It opens in a second on a cold start";
    let seen = json!({"kind":"seen","what":"1.9 s"});
    let head = "vessel-12: Git graph, round one (git-graph), 1 of 1 done";
    for (first, again, outdated, line) in [
        (
            worded("Ship it", Some(cold)),
            worded("Ship it", Some("It opens")),
            true,
            "done: Ship it (proofs). Check: It opens. Saw 1.9 s. Ticked when the check was: It opens in a second on a cold start. First check: It opens in a second on a cold start",
        ),
        (
            worded("Ship it", Some(cold)),
            worded("Ship it", None),
            true,
            "done: Ship it (proofs). Saw 1.9 s. Ticked when the check was: It opens in a second on a cold start. First check: It opens in a second on a cold start",
        ),
        (
            worded("Ship it", None),
            worded("Ship it", Some(cold)),
            true,
            "done: Ship it (proofs). Check: It opens in a second on a cold start. Saw 1.9 s. Ticked when it had no check",
        ),
        (
            worded("Fix the crash", None),
            worded("Fix the slow start", None),
            true,
            "done: Fix the slow start (proofs). Saw 1.9 s. Ticked when it said: Fix the crash. First said: Fix the crash",
        ),
        (
            worded("Ship it", Some(cold)),
            worded("Ship it", Some(cold)),
            false,
            "done: Ship it (proofs). Check: It opens in a second on a cold start. Saw 1.9 s",
        ),
    ] {
        let profile = Profile::new();
        let bus = profile.open();
        sent(&bus, &author(), &first);
        sent(&bus, &author(), &done("git-graph", "proofs", &seen));
        sent(&bus, &author(), &again);
        assert_eq!(printed_line(&bus, "proofs"), line);
        let counted = if outdated {
            ", 1 changed since the tick"
        } else {
            ""
        };
        assert_eq!(heading(&bus), format!("{head}{counted}, not placed"));
        sent(&bus, &author(), &done("git-graph", "proofs", &seen));
        assert_eq!(heading(&bus), format!("{head}, not placed"));
        sent(&bus, &author(), &first);
        assert!(!printed_line(&bus, "proofs").contains("First "));
    }
}

#[test]
fn a_taken_plan_says_who_it_was_taken_from() {
    let profile = Profile::new();
    let bus = profile.open();
    let (second, third) = (vessel("vessel-3"), vessel("vessel-4"));
    sent(&bus, &author(), &one("git-graph"));
    sent(&bus, &author(), &take("git-graph"));
    assert!(!heading(&bus).contains("taken"));
    sent(&bus, &second, &take("git-graph"));
    sent(&bus, &second, &one("git-graph"));
    assert_eq!(
        heading(&bus),
        "vessel-3: Git graph, round one (git-graph), 0 of 1 done, taken from vessel-12, not placed"
    );
    sent(&bus, &third, &take("git-graph"));
    assert_eq!(
        lines(&profile.open(), None)["picture"],
        json!([
            "vessel-4: Git graph, round one (git-graph), 0 of 1 done, taken from vessel-12 and then vessel-3, not placed"
        ])
    );
}

#[test]
fn a_name_finds_every_plan_it_touched_in_any_way() {
    let review = json!([{"id":"review","text":"Ask for a review"}]);
    for touch in [
        step("a", &json!({"is":"started"})),
        json!({"kind":"change","plan":"git-graph","add":review}),
        drop_item("git-graph", "a", "No need"),
        finish("git-graph"),
        take("git-graph"),
    ] {
        let profile = Profile::new();
        let bus = profile.open();
        bus.follow(&canvas(&[("vessel-3", "helper"), ("vessel-12", "owner")]));
        let [owner, helper] = ["vessel-12", "vessel-3"].map(|id| bus.sender(&VesselId(id.into())));
        sent(&bus, &owner, &one("git-graph"));
        sent(&bus, &owner, &one("untouched"));
        sent(&bus, &helper, &touch);
        sent(&bus, &owner, &step("a", &json!({"is":"blocked","on":"It"})));
        if touch["kind"] == "take" {
            sent(&bus, &owner, &take("git-graph"));
        }
        let bus = profile.open();
        bus.follow(&canvas(&[("vessel-3", "renamed")]));
        for name in ["helper", "Renamed", "vessel-3"] {
            assert_eq!(ids(&bus, Some(name)), ["git-graph"], "{name}: {touch}");
        }
        assert_eq!(ids(&bus, Some("owner")), ["git-graph", "untouched"]);
        assert_eq!(
            bus.plans(Some("nobody")).unwrap_err(),
            "No plan or agent is called \"nobody\". The names are renamed, owner"
        );
    }
}

#[test]
fn a_name_shows_its_open_plans_and_latest_ten_finished_ones_and_the_ids_of_the_rest() {
    let profile = Profile::new();
    let bus = profile.open();
    let finished =
        |count: std::ops::RangeInclusive<usize>| count.rev().map(|number| format!("plan-{number}"));
    sent(&bus, &author(), &one("oldest"));
    for number in 1..=12 {
        let id = format!("plan-{number}");
        sent(&bus, &author(), &one(&id));
        sent(&bus, &author(), &finish(&id));
        if number == 10 {
            assert!(
                lines(&bus, Some("vessel-12"))["picture"]
                    .to_string()
                    .contains("plan-1)")
            );
            assert!(
                !lines(&bus, Some("vessel-12"))["picture"]
                    .to_string()
                    .contains("also finished")
            );
        }
    }
    let shown: Vec<String> = finished(3..=12).chain(["oldest".into()]).collect();
    assert_eq!(ids(&bus, Some("vessel-12")), shown);
    let told = |name: &str| lines(&bus, Some(name))["picture"].clone();
    let last = |name: &str| told(name).as_array().unwrap().last().unwrap().clone();
    assert_eq!(last("vessel-12"), "also finished: plan-2, plan-1");
    sent(&bus, &author(), &step_of("plan-1"));
    assert_eq!(last("vessel-12"), "also finished: plan-2");
    assert_eq!(told("plan-2").as_array().unwrap().len(), 2);
    assert_eq!(last("plan-2"), "  never done: A (a)");
    bus.follow(&canvas(&[("vessel-12", "plan-2")]));
    let both = bus.plans(Some("plan-2")).unwrap();
    assert_eq!((both.plans.len(), both.more_finished), (13, Vec::new()));
}

fn step_of(plan: &str) -> Value {
    json!({"kind":"step","plan":plan,"item":"a","now":{"is":"started"}})
}

#[test]
fn the_owner_has_the_name_it_last_sent_an_entry_under() {
    let profile = Profile::new();
    let bus = profile.open();
    let named = |name: &str| {
        bus.follow(&canvas(&[("vessel-12", name)]));
        bus.sender(&VesselId("vessel-12".into()))
    };
    sent(&bus, &named("graph-design"), &one("git-graph"));
    sent(
        &bus,
        &named("renamed"),
        &step("a", &json!({"is":"started"})),
    );
    let gone = profile.open();
    assert_eq!(
        heading(&gone),
        "renamed (vessel-12): Git graph, round one (git-graph), 0 of 1 done, not placed"
    );
    for name in ["graph-design", "renamed"] {
        assert_eq!(ids(&gone, Some(name)), ["git-graph"], "{name}");
    }
}

#[test]
fn a_named_plan_tells_its_folder_and_when_it_last_changed() {
    let profile = Profile::new();
    let bus = profile.open();
    let mut plan = one("git-graph");
    sent(&bus, &author(), &plan);
    let second = |bus: &Bus| {
        let listing = bus.plans(Some("git-graph")).unwrap();
        let told = printed(Some("git-graph"), &listing, &bus.session);
        serde_json::to_value(told).unwrap()["picture"][1].clone()
    };
    let at = |entry: usize| utc::minute(profile.entries()[entry].at_ms);
    assert_eq!(second(&bus), format!("  last changed {}", at(0)));
    plan["folder"] = json!("/work/graph");
    sent(&bus, &author(), &plan);
    assert_eq!(
        second(&bus),
        format!("  last changed {}, folder /work/graph", at(1))
    );
}

#[test]
fn a_plan_sent_again_with_a_new_title_says_what_it_was_first_called() {
    let profile = Profile::new();
    let bus = profile.open();
    let mut entry = one("fix");
    sent(&bus, &author(), &entry);
    sent(&bus, &author(), &done("fix", "a", &ran()));
    let head = |title: &str| format!("vessel-12: {title} (fix), 1 of 1 done");
    let told = |bus: &Bus| lines(bus, None)["picture"][0].clone();
    assert_eq!(told(&bus), head("Git graph, round one") + ", not placed");
    for title in ["Fix the crash", "Fix the slow start"] {
        entry["title"] = title.into();
        sent(&bus, &author(), &entry);
        let changed = head(title) + ", first called Git graph, round one, not placed";
        assert_eq!(told(&bus), changed);
        assert_eq!(told(&profile.open()), changed);
    }
}

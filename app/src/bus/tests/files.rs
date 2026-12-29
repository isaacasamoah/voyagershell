use super::*;
use std::os::unix::fs::PermissionsExt;

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn step_to(plan: &str) -> Value {
    done(plan, "proofs", &ran())
}

fn append(profile: &Profile, text: &str) {
    let mut held = profile.held();
    held.extend_from_slice(text.as_bytes());
    fs::write(profile.month(), held).unwrap();
}

#[test]
fn reading_a_torn_record_changes_nothing_and_the_next_entry_starts_its_own_line() {
    let profile = Profile::new();
    sent(&profile.open(), &author(), &graph());
    append(&profile, "{\"id\":\"torn");
    let torn = profile.held();
    mode(&profile.month(), 0o400);
    let bus = profile.open();
    assert!(unread(&bus).contains("line 2 of"));
    let message = refusal(&bus, &author(), &step_to("git-graph"));
    let month = profile.month().display().to_string();
    assert!(
        message.starts_with(&format!("{month} could not be written: "))
            && message.ends_with("Nothing was saved"),
        "{message}"
    );
    assert_eq!(profile.held(), torn);

    mode(&profile.month(), 0o600);
    sent(&bus, &author(), &step_to("git-graph"));
    sent(&bus, &author(), &finish("git-graph"));
    let held = String::from_utf8(profile.held()).unwrap();
    let written: Vec<&str> = held.lines().collect();
    assert_eq!((written.len(), written[1]), (4, "{\"id\":\"torn"));
    assert!(unread(&profile.open()).starts_with("1 line of the record"));
}

#[test]
fn the_folder_is_synced_again_when_the_first_sync_of_an_empty_month_failed() {
    let profile = Profile::new();
    let folder = profile.0.join(store::FOLDER);
    fs::create_dir(&folder).unwrap();
    let bus = profile.open();
    for _ in 0..2 {
        assert!(bus.plans(None).unwrap().plans.is_empty());
        mode(&folder, 0o300);
        let message = refusal(&bus, &author(), &graph());
        mode(&folder, 0o700);
        assert!(message.contains("could not be written"), "{message}");
        assert!(profile.held().is_empty());
    }
    sent(&bus, &author(), &graph());
    mode(&folder, 0o300);
    let second = bus.send(author(), request("second", &finish("git-graph")));
    mode(&folder, 0o700);
    assert!(second.is_ok(), "{second:?}");
}

#[test]
fn a_month_file_is_private_and_holds_the_entries_of_its_own_month() {
    let profile = Profile::new();
    sent(&profile.open(), &author(), &graph());
    let mode = fs::metadata(profile.month()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    let mut entry = profile.entries().remove(0);
    let elsewhere = Profile::new();
    let mut store = store::Store::open(&elsewhere.0).unwrap().store;
    for (at_ms, month) in [
        (1_798_761_599_999, "2026-12.jsonl"),
        (1_798_761_600_000, "2027-01.jsonl"),
    ] {
        entry.at_ms = at_ms;
        store.append(&entry).unwrap();
        let written = fs::read(elsewhere.0.join(store::FOLDER).join(month)).unwrap();
        assert_eq!(serde_json::from_slice::<Entry>(&written).unwrap(), entry);
    }
}

#[test]
fn entries_kept_in_two_months_are_read_in_the_order_they_were_sent() {
    let profile = Profile::new();
    let bus = profile.open();
    let from = author();
    sent(&bus, &from, &graph());
    sent(&bus, &from, &drop_item("git-graph", "docs", "Round two"));
    let back = json!({"kind":"change","plan":"git-graph","add":[{"id":"docs","text":"Docs"}]});
    sent(&bus, &from, &back);
    sent(&bus, &from, &finish("git-graph"));
    let whole = lines(&bus, Some("git-graph"));

    let held = String::from_utf8(profile.held()).unwrap();
    fs::remove_file(profile.month()).unwrap();
    let folder = profile.0.join(store::FOLDER);
    for (month, odd) in [("2026-11.jsonl", 0), ("2026-12.jsonl", 1)] {
        let half = held.lines().skip(odd).step_by(2);
        let half: String = half.map(|line| format!("{line}\n")).collect();
        fs::write(folder.join(month), half).unwrap();
    }
    assert_eq!(lines(&profile.open(), Some("git-graph")), whole);
}

#[test]
fn an_unread_line_is_told_with_its_file_its_place_and_its_reason() {
    let profile = Profile::new();
    let bus = profile.open();
    sent(&bus, &author(), &graph());
    let mut lost = profile.entries().remove(0);
    lost.id.number += 1;
    lost.say = request("lost", &finish("lost")).say;
    append(
        &profile,
        &format!("{}\n", serde_json::to_string(&lost).unwrap()),
    );
    let month = profile.month().display().to_string();
    let bus = profile.open();
    let told = unread(&bus);
    assert_eq!(
        told,
        format!(
            "1 line of the record can't be read. The first is line 2 of {month}: There is no plan \"lost\". The plans are git-graph"
        )
    );
    assert_eq!(lines(&bus, None)["unread"], told);
    assert_eq!(
        bus.plans(Some("nobody")).unwrap_err(),
        format!("No plan or agent is called \"nobody\". The names are vessel-12. {told}")
    );

    let held = profile.held();
    fs::write(profile.month(), [&held, &b"{\"id\":4}\n"[..]].concat()).unwrap();
    let after = unread(&profile.open());
    assert!(
        after.starts_with(&format!(
            "2 lines of the record can't be read. The first is line 2 of {month}: There is no plan"
        )),
        "{after}"
    );
    fs::write(profile.month(), [&b"{\"id\":4}\n"[..], &held].concat()).unwrap();
    let told = unread(&profile.open());
    assert!(
        told.starts_with(&format!(
            "2 lines of the record can't be read. The first is line 1 of {month}: invalid type: integer `4`"
        )),
        "{told}"
    );
}

#[test]
fn a_record_that_cannot_be_read_names_the_file() {
    let profile = Profile::new();
    let month = profile.0.join(store::FOLDER).join("2026-12.jsonl");
    fs::create_dir_all(&month).unwrap();
    let bus = profile.open();
    let wanted = format!("{} could not be read: ", month.display());
    let message = bus.plans(None).unwrap_err();
    assert!(message.starts_with(&wanted), "{message}");
    let message = refusal(&bus, &author(), &graph());
    assert!(
        message.starts_with(&wanted) && message.ends_with("Nothing was saved"),
        "{message}"
    );
}

#[test]
fn the_command_that_reads_a_plan_can_be_pasted_into_a_shell() {
    for (id, command) in [
        ("git-graph_1.2", "voyager agents git-graph_1.2"),
        ("git graph", "voyager agents 'git graph'"),
        ("isaac's; ls", r"voyager agents 'isaac'\''s; ls'"),
    ] {
        assert_eq!(reading(&request("one", &finish(id)).say), command);
    }
}

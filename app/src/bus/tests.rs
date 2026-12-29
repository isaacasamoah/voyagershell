use super::*;
use crate::alone::alone;
use serde_json::{Value, json};
use std::fs;
use voyager_contract::{
    Action, Axis, Placement, PlacementId, PortalLayout, Split, SplitShare,
    bus::{ItemState, ItemView, PlanView, Proof, Settled, Unfinished},
};

mod files;
mod history;
mod reading;
mod saved;
mod sending;

const SESSION: &str = "voyager-test";

struct Profile(PathBuf);

impl Profile {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "voyager-bus-{}-{}-{}",
            std::process::id(),
            now_ms(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn open(&self) -> Bus {
        self.open_in(SESSION)
    }

    fn open_in(&self, session: &str) -> Bus {
        Bus::open(Some(&self.0), session)
    }

    fn entries(&self) -> Vec<Entry> {
        self.held()
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).unwrap())
            .collect()
    }

    fn month(&self) -> PathBuf {
        let months: Vec<PathBuf> = fs::read_dir(self.0.join(store::FOLDER))
            .unwrap()
            .map(|file| file.unwrap().path())
            .collect();
        assert_eq!(months.len(), 1, "{months:?}");
        months[0].clone()
    }

    fn held(&self) -> Vec<u8> {
        fs::read(self.month()).unwrap()
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn vessel(id: &str) -> Sender {
    Sender::Vessel(VesselSender {
        vessel: VesselId(id.into()),
        session: SessionName(SESSION.into()),
        name: None,
    })
}

fn author() -> Sender {
    vessel("vessel-12")
}

fn request(id: &str, entry: &Value) -> SendRequest {
    SendRequest {
        request_id: id.into(),
        say: serde_json::from_str(&entry.to_string()).unwrap(),
    }
}

fn sent(bus: &Bus, from: &Sender, entry: &Value) -> EntryId {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let id = format!(
        "request-{}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    bus.send(from.clone(), request(&id, entry)).unwrap()
}

fn refusal(bus: &Bus, from: &Sender, entry: &Value) -> String {
    match bus.send(from.clone(), request("refused", entry)) {
        Err(CallError::Rejected(message)) => message,
        other => panic!("{entry} was not refused: {other:?}"),
    }
}

fn one(id: &str) -> Value {
    plan(id, &[("a", "A")])
}

fn plan(id: &str, items: &[(&str, &str)]) -> Value {
    let items: Vec<Value> = items
        .iter()
        .map(|(id, text)| json!({"id":id,"text":text}))
        .collect();
    json!({"kind":"plan","id":id,"title":"Git graph, round one","items":items})
}

fn graph() -> Value {
    plan(
        "git-graph",
        &[
            ("proofs", "Two proofs"),
            ("limits", "Script limits"),
            ("docs", "Example docs"),
            ("speed", "Draw under a second"),
        ],
    )
}

fn done(plan: &str, item: &str, proof: &Value) -> Value {
    json!({"kind":"step","plan":plan,"item":item,"now":{"is":"done","proof":[proof]}})
}

fn ran() -> Value {
    json!({"kind":"ran","command":"cargo test","exit":0})
}

fn finish(plan: &str) -> Value {
    json!({"kind":"finish","plan":plan})
}

fn drop_item(plan: &str, item: &str, why: &str) -> Value {
    json!({"kind":"change","plan":plan,"drop":[{"item":item,"why":why}]})
}

fn only(bus: &Bus, name: &str) -> PlanView {
    let Listing {
        mut plans, unread, ..
    } = bus.plans(Some(name)).unwrap();
    assert_eq!((plans.len(), unread), (1, None), "{plans:?}");
    plans.remove(0)
}

fn item<'a>(plan: &'a PlanView, id: &str) -> &'a ItemView {
    plan.items
        .iter()
        .find(|view| view.item.id.as_str() == id)
        .unwrap_or_else(|| panic!("no item {id} in {plan:?}"))
}

fn dropped(why: Option<&str>) -> ItemState {
    ItemState::Settled(Settled::Dropped {
        why: why.map(|why| Line::try_from(why.to_owned()).unwrap()),
    })
}

fn open() -> ItemState {
    ItemState::Unfinished(Unfinished::Open { reopened: None })
}

fn is_done(view: &ItemView) -> bool {
    matches!(view.state, ItemState::Settled(Settled::Done { .. }))
}

fn unread(bus: &Bus) -> String {
    bus.plans(None).unwrap().unread.unwrap_or_default()
}

fn lines(bus: &Bus, named: Option<&str>) -> Value {
    let listing = bus.plans(named).unwrap();
    let mut told = serde_json::to_value(printed(named, &listing, &bus.session)).unwrap();
    let picture = told["picture"].as_array_mut().unwrap();
    picture.retain(|line| !line.as_str().unwrap().starts_with("  last changed "));
    told
}

fn canvas(seats: &[(&str, &str)]) -> Arc<Layout> {
    let mut model = crate::workspace::Model::default();
    model
        .apply(Action::CreateVoyage {
            name: "Work".into(),
            cwd: "/work".into(),
        })
        .unwrap();
    let voyage = &mut model.layout.voyages[0];
    for (vessel, name) in seats {
        let id = PlacementId(format!("portal-{vessel}"));
        voyage.portals.push(Placement {
            id: id.clone(),
            vessel: VesselId((*vessel).into()),
            name: (*name).into(),
            name_origin: voyager_contract::NameOrigin::Deliberate,
            hidden: false,
        });
        let column = voyage
            .portal_layout
            .get_or_insert_with(PortalLayout::default);
        let leaf = Split::Leaf { placement: id };
        column.root = Some(match column.root.take() {
            None => leaf,
            Some(first) => Split::Branch {
                axis: Axis::Vertical,
                share: SplitShare::default(),
                first: Box::new(first),
                second: Box::new(leaf),
            },
        });
    }
    Arc::new(model.layout)
}

fn worked_through(bus: &Bus) {
    let from = author();
    sent(bus, &from, &graph());
    sent(bus, &from, &done("git-graph", "proofs", &ran()));
    sent(
        bus,
        &from,
        &done(
            "git-graph",
            "limits",
            &json!({"kind":"unchecked","why":"No display here"}),
        ),
    );
    sent(
        bus,
        &from,
        &drop_item("git-graph", "docs", "Moved to round two"),
    );
    sent(bus, &from, &finish("git-graph"));
}

#[test]
fn a_plan_reads_the_same_after_a_restart() {
    let profile = Profile::new();
    let bus = profile.open();
    bus.follow(&canvas(&[("vessel-12", "graph-design")]));
    worked_through(&bus);
    let before = lines(&bus, Some("graph-design"));
    assert_eq!(
        before,
        json!({"kind":"agents","picture":[
            "graph-design (vessel-12): Git graph, round one (git-graph), 2 of 3 done, 1 not checked, 1 never done, 1 dropped, finished",
            "  done: Two proofs (proofs). Ran cargo test, exit 0",
            "  done, not checked: Script limits (limits). No display here",
            "  dropped: Example docs (docs). Moved to round two",
            "  never done: Draw under a second (speed)",
        ]})
    );
    let again = profile.open();
    again.follow(&canvas(&[("vessel-12", "graph-design")]));
    assert_eq!(lines(&again, Some("graph-design")), before);
}

#[test]
fn a_repeated_request_keeps_its_entry_and_saves_nothing_even_after_a_restart() {
    let profile = Profile::new();
    let bus = profile.open();
    let first = bus.send(author(), request("once", &graph())).unwrap();
    let held = profile.held();
    assert_eq!(
        bus.send(author(), request("once", &graph())).unwrap(),
        first
    );
    let again = profile.open();
    let mut renamed = author();
    if let Sender::Vessel(sender) = &mut renamed {
        sender.name = Some(Line::try_from("renamed".to_owned()).unwrap());
    }
    assert_eq!(
        again.send(renamed, request("once", &graph())).unwrap(),
        first
    );
    assert_eq!(profile.held(), held);
    let other = again
        .send(
            vessel("vessel-13"),
            request("once", &plan("other", &[("a", "A")])),
        )
        .unwrap();
    assert_eq!(
        (other.number, other.profile),
        (first.number + 1, first.profile)
    );
}

#[test]
fn a_torn_last_line_stays_and_what_follows_it_is_still_read() {
    let profile = Profile::new();
    let first = sent(&profile.open(), &author(), &graph());
    let mut torn = profile.held();
    torn.extend_from_slice("{\"id\":\"torn \u{e9}".as_bytes());
    torn.pop();
    fs::write(profile.month(), &torn).unwrap();

    let bus = profile.open();
    let second = sent(&bus, &author(), &done("git-graph", "proofs", &ran()));
    assert_eq!(second.number, first.number + 1);
    let held = profile.held();
    assert!(
        held.starts_with(&[torn.as_slice(), b"\n"].concat()),
        "nothing before the new entry was changed"
    );

    let Listing { plans, unread, .. } = profile.open().plans(None).unwrap();
    assert!(unread.unwrap().starts_with("1 line of the record"));
    assert_eq!(plans.len(), 1);
    assert!(is_done(item(&plans[0], "proofs")));
}

#[test]
fn a_line_from_a_newer_build_is_counted_and_keeps_its_number() {
    let profile = Profile::new();
    let first = sent(&profile.open(), &author(), &graph());
    let mut held = profile.held();
    let newer = format!(
        "{{\"id\":\"{}-9\",\"atMs\":1,\"say\":{{\"kind\":\"wave\"}}}}\n",
        first.profile.as_str()
    );
    held.extend_from_slice(newer.as_bytes());
    fs::write(profile.month(), &held).unwrap();

    let bus = profile.open();
    let next = sent(&bus, &author(), &finish("git-graph"));
    assert_eq!((next.number, next.profile), (10, first.profile));
    let told = unread(&bus);
    assert!(
        told.starts_with("1 line of the record can't be read") && told.contains("line 2 of"),
        "{told}"
    );
    assert_eq!(lines(&bus, None)["unread"], told);
    assert!(profile.held().starts_with(&held));
}

#[test]
fn numbers_and_the_profile_id_carry_on_from_earlier_months() {
    let source = Profile::new();
    let first = sent(&source.open(), &author(), &graph());
    let profile = Profile::new();
    fs::create_dir(profile.0.join(store::FOLDER)).unwrap();
    fs::write(
        profile.0.join(store::FOLDER).join("2000-01.jsonl"),
        source.held(),
    )
    .unwrap();
    let next = sent(&profile.open(), &author(), &finish("git-graph"));
    assert_eq!(
        (next.number, next.profile),
        (first.number + 1, first.profile)
    );
}

#[test]
fn the_record_is_in_a_private_folder_one_entry_on_each_line() {
    use std::os::unix::fs::PermissionsExt;
    let profile = Profile::new();
    let bus = profile.open();
    let from = author();
    let id = sent(&bus, &from, &graph());
    sent(&bus, &from, &finish("git-graph"));
    let mode = fs::metadata(profile.0.join(store::FOLDER))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
    let entries = profile.entries();
    assert_eq!(entries.len(), 2);
    assert_eq!((&entries[0].id, &entries[0].from), (&id, &from));
}

struct FileLimit(libc::rlimit);

impl FileLimit {
    fn at(bytes: u64) -> Self {
        let mut before = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        unsafe {
            libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
            assert_eq!(libc::getrlimit(libc::RLIMIT_FSIZE, &mut before), 0);
            let limit = libc::rlimit {
                rlim_cur: bytes,
                rlim_max: before.rlim_max,
            };
            assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &limit), 0);
        }
        Self(before)
    }
}

impl Drop for FileLimit {
    fn drop(&mut self) {
        unsafe {
            libc::setrlimit(libc::RLIMIT_FSIZE, &self.0);
        }
    }
}

#[test]
fn a_write_that_fails_partway_is_cut_back_and_refused() {
    alone(|| {
        let profile = Profile::new();
        let bus = profile.open();
        sent(&bus, &author(), &graph());
        let held = profile.held();
        let step = done("git-graph", "proofs", &ran());
        {
            let _limit = FileLimit::at(held.len() as u64 + 20);
            let message = refusal(&bus, &author(), &step);
            assert!(
                message.contains("could not be written") && message.ends_with("Nothing was saved"),
                "{message}"
            );
        }
        assert_eq!(profile.held(), held);
        assert_eq!(item(&only(&bus, "git-graph"), "proofs").state, open());
        bus.send(author(), request("refused", &step)).unwrap();
        assert!(is_done(item(&only(&profile.open(), "git-graph"), "proofs")));
    });
}

#[test]
fn a_write_that_cannot_be_cut_back_is_unknown_and_the_record_is_read_again() {
    let profile = Profile::new();
    let bus = Bus::unloaded(Some(&profile.0), SESSION);
    sent(&bus, &author(), &graph());
    let month = profile.month();
    let aside = profile.0.join("aside");
    fs::rename(&month, &aside).unwrap();
    std::os::unix::fs::symlink("/dev/full", &month).unwrap();

    let step = done("git-graph", "proofs", &ran());
    let outcome = bus.send(author(), request("full", &step));
    let Err(CallError::Unconfirmed(message)) = outcome else {
        panic!("a write that could not be undone reported {outcome:?}");
    };
    assert!(
        message.contains("Run voyager agents git-graph before"),
        "{message}"
    );

    fs::remove_file(&month).unwrap();
    let mut other = fs::read(&aside).unwrap();
    other.extend_from_slice(b"another build wrote here\n");
    fs::write(&month, other).unwrap();
    assert!(
        unread(&bus).starts_with("1 line of the record"),
        "the record was read from disk again"
    );
    bus.send(author(), request("full", &step)).unwrap();
}

#[test]
fn a_plan_sent_again_drops_what_it_leaves_out_and_marks_what_it_adds() {
    let profile = Profile::new();
    let bus = profile.open();
    let from = author();
    sent(&bus, &from, &graph());
    sent(&bus, &from, &done("git-graph", "proofs", &ran()));
    sent(&bus, &from, &drop_item("git-graph", "docs", "Round two"));
    sent(
        &bus,
        &from,
        &json!({"kind":"step","plan":"git-graph","item":"speed","now":{"is":"started"}}),
    );
    let submitted = only(&bus, "git-graph").submitted_ms;

    sent(
        &bus,
        &from,
        &plan(
            "git-graph",
            &[("proofs", "Three proofs"), ("review", "Ask for review")],
        ),
    );
    let again = only(&bus, "git-graph");
    assert_eq!(again.submitted_ms, submitted);
    assert_eq!(again.items.len(), 5, "{again:?}");
    let proofs = item(&again, "proofs");
    assert_eq!(proofs.item.text.as_str(), "Three proofs");
    assert_eq!(proofs.first.text.as_str(), "Two proofs");
    assert!(is_done(proofs) && proofs.added_by.is_none());
    let review = item(&again, "review");
    assert_eq!(
        (&review.added_by, &review.state),
        (&Some(from.clone()), &open())
    );
    assert_eq!(item(&again, "limits").state, dropped(None));
    assert_eq!(item(&again, "speed").state, dropped(None));
    assert_eq!(item(&again, "docs").state, dropped(Some("Round two")));

    sent(
        &bus,
        &from,
        &plan(
            "git-graph",
            &[("docs", "Example docs"), ("proofs", "Two proofs")],
        ),
    );
    let back = only(&bus, "git-graph");
    assert_eq!(item(&back, "docs").state, open());
    assert_eq!(item(&back, "docs").added_by, None);
    let proofs = item(&back, "proofs");
    assert_eq!(proofs.item, proofs.first);
    assert_eq!(item(&back, "review").state, dropped(None));
}

#[test]
fn a_change_adds_and_drops_items_and_a_dropped_one_can_come_back() {
    let profile = Profile::new();
    let bus = profile.open();
    let from = author();
    sent(&bus, &from, &graph());
    sent(&bus, &from, &drop_item("git-graph", "docs", "Round two"));
    sent(
        &bus,
        &from,
        &json!({"kind":"change","plan":"git-graph","add":[{"id":"docs","text":"Example docs"},{"id":"review","text":"Ask for review"}]}),
    );
    let changed = only(&bus, "git-graph");
    assert_eq!(item(&changed, "docs").state, open());
    assert_eq!(item(&changed, "docs").added_by, None);
    assert_eq!(item(&changed, "review").added_by, Some(from));
}

#[test]
fn every_kind_of_proof_reads_back_and_one_unchecked_proof_among_checks_is_said() {
    let profile = Profile::new();
    let bus = profile.open();
    let from = author();
    sent(&bus, &from, &plan("p", &[("a", "Ship it")]));
    let proofs = json!([
        {"kind":"commit","folder":"/work","hash":"abc1234"},
        {"kind":"link","url":"https://example.invalid/1"},
        {"kind":"unchecked","why":"Not tried on a Mac"},
    ]);
    sent(
        &bus,
        &from,
        &json!({"kind":"step","plan":"p","item":"a","now":{"is":"done","proof":proofs}}),
    );
    assert_eq!(
        lines(&bus, Some("p"))["picture"][1],
        "  done: Ship it (a). Commit abc1234 in /work. Link https://example.invalid/1. Not checked: Not tried on a Mac"
    );
    let read = only(&bus, "p");
    let ItemState::Settled(Settled::Done { proof, .. }) = &item(&read, "a").state else {
        panic!("the item is not done");
    };
    assert!(matches!(proof.as_slice(), [_, _, Proof::Unchecked { .. }]));
}

#[test]
fn a_plan_belongs_to_its_sender_until_another_takes_it() {
    let profile = Profile::new();
    let bus = profile.open();
    bus.follow(&canvas(&[("vessel-12", "graph-design")]));
    let from = bus.sender(&VesselId("vessel-12".into()));
    let other = vessel("vessel-13");
    sent(&bus, &from, &graph());
    let held = profile.held();
    let message = refusal(&bus, &other, &plan("git-graph", &[("a", "A")]));
    assert!(
        message.contains("belongs to graph-design (vessel-12)")
            && message.contains("Send take for it first, or pick another id"),
        "{message}"
    );
    assert_eq!(profile.held(), held);

    sent(&bus, &other, &json!({"kind":"take","plan":"git-graph"}));
    sent(&bus, &other, &graph());
    assert_eq!(only(&bus, "git-graph").owner, other);
    assert!(refusal(&bus, &from, &graph()).contains("belongs to vessel-13"));
}

#[test]
fn an_entry_that_cannot_apply_is_refused_with_what_exists_and_saved_nowhere() {
    let profile = Profile::new();
    let bus = profile.open();
    let from = author();
    assert_eq!(
        refusal(&bus, &from, &finish("git-graph")),
        "There is no plan \"git-graph\"; no plan has been sent yet. Nothing was saved. Run voyager --skill for an example of each kind"
    );
    assert!(!profile.0.join(store::FOLDER).exists());
    sent(&bus, &from, &graph());
    sent(&bus, &from, &one("over"));
    sent(&bus, &from, &finish("over"));
    let held = profile.held();
    for (entry, reason) in [
        (finish("nothing"), "The plans are over, git-graph"),
        (
            done("git-graph", "nothing", &ran()),
            "has no item \"nothing\"; its items are proofs, limits, docs, speed",
        ),
        (
            drop_item("git-graph", "nothing", "No need"),
            "has no item \"nothing\"",
        ),
        (
            plan("new", &[("a", "A"), ("a", "B")]),
            "Item \"a\" is in this entry twice",
        ),
        (
            json!({"kind":"change","plan":"git-graph","add":[{"id":"proofs","text":"Again"}]}),
            "already has item \"proofs\"",
        ),
        (
            json!({"kind":"change","plan":"git-graph","add":[{"id":"x","text":"X"}],"drop":[{"item":"x","why":"No"}]}),
            "Item \"x\" is in this entry twice",
        ),
        (
            json!({"kind":"change","plan":"git-graph","drop":[{"item":"docs","why":"No"},{"item":"docs","why":"No need"}]}),
            "Item \"docs\" is in this entry twice",
        ),
        (
            json!({"kind":"change","plan":"git-graph"}),
            "This change adds nothing and drops nothing",
        ),
        (
            one("over"),
            "Plan \"over\" is finished. Pick another id for new work, or go on with that plan by sending change or a step",
        ),
    ] {
        let message = refusal(&bus, &from, &entry);
        assert!(message.contains(reason), "{entry}: {message}");
        assert_eq!(profile.held(), held, "{entry}");
    }
    let message = refusal(&bus, &vessel("vessel-3"), &one("over"));
    assert!(
        message.starts_with(
            "Plan \"over\" belongs to vessel-12 and is finished. Pick another id for new work, or go on with that plan by sending change or a step"
        ),
        "{message}"
    );
    assert_eq!(profile.held(), held);
}

#[test]
fn an_app_with_no_profile_refuses_with_a_plain_reason() {
    let bus = Bus::open(None, SESSION);
    let message = refusal(&bus, &author(), &graph());
    assert_eq!(
        message,
        "Plans are kept in a profile, and this app has none. Nothing was saved"
    );
    assert!(bus.plans(None).unwrap_err().contains("this app has none"));
}

#[test]
fn every_example_in_the_guide_is_accepted_in_order() {
    let guide = crate::voyager::cli::guide(false);
    let examples: Vec<&str> = guide
        .lines()
        .filter_map(|line| line.strip_prefix("voyager send '"))
        .map(|line| line.strip_suffix('\'').unwrap())
        .collect();
    let profile = Profile::new();
    let bus = profile.open();
    let mut kinds = std::collections::BTreeSet::new();
    for example in &examples {
        let entry: Value = serde_json::from_str(example).unwrap();
        kinds.insert(entry["kind"].as_str().unwrap().to_owned());
        sent(&bus, &author(), &entry);
    }
    assert_eq!(
        kinds.into_iter().collect::<Vec<_>>(),
        ["change", "finish", "plan", "step", "take"]
    );
    let shown = only(&bus, "git-graph");
    assert!(shown.folder.is_some() && item(&shown, "proofs").item.check.is_some());
    assert!(guide.contains("After a `voyager send`, read `voyager agents <plan>`"));
    let read = guide
        .lines()
        .find_map(|line| line.strip_prefix("voyager agents "))
        .expect("the guide shows how to read one agent");
    assert!(!bus.plans(Some(read)).unwrap().plans.is_empty(), "{read}");
}

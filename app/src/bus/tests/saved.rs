use super::*;
use std::collections::BTreeSet;

const SAVED: &str = r#"{"id":"4b37fff9a226130d-1","atMs":1798537332398,"requestId":"send-1","from":{"vessel":"content-12","session":"voyager-main","name":"graph-design"},"say":{"kind":"plan","id":"git-graph","title":"Git graph, round one","items":[{"id":"proofs","text":"Two proofs","check":"Both run on a display"},{"id":"limits","text":"Limits for big repositories"},{"id":"keys","text":"Keyboard paths"},{"id":"docs","text":"A page of docs"},{"id":"speed","text":"Draw in a second"}],"folder":"/home/me/graph"}}
{"id":"4b37fff9a226130d-2","atMs":1798537332399,"requestId":"send-2","from":{"vessel":"content-12","session":"voyager-main","name":"graph-design"},"say":{"kind":"step","plan":"git-graph","item":"proofs","now":{"is":"done","proof":[{"kind":"ran","command":"cargo test\n  --locked","exit":0},{"kind":"commit","folder":"/home/me/graph","hash":"a1b2c3d4"}]}}}
{"id":"4b37fff9a226130d-3","atMs":1798537332400,"requestId":"send-3","from":"voyager","say":{"kind":"step","plan":"git-graph","item":"limits","now":{"is":"done","proof":[{"kind":"link","url":"https://example.invalid/1"},{"kind":"seen","what":"0.4 s"},{"kind":"unchecked","why":"Not tried on a Mac"}]}}}
{"id":"4b37fff9a226130d-4","atMs":1798537332401,"requestId":"send-4","from":{"vessel":"content-3","session":"voyager-main"},"say":{"kind":"step","plan":"git-graph","item":"limits","now":{"is":"started"}}}
{"id":"4b37fff9a226130d-5","atMs":1798537332402,"requestId":"send-5","from":{"vessel":"content-3","session":"voyager-main"},"say":{"kind":"step","plan":"git-graph","item":"keys","now":{"is":"blocked","on":"The key map"}}}
{"id":"4b37fff9a226130d-6","atMs":1798537332403,"requestId":"send-6","from":{"vessel":"content-12","session":"voyager-main","name":"graph-design"},"say":{"kind":"step","plan":"git-graph","item":"speed","now":{"is":"reopened","why":"It is slow on main"}}}
{"id":"4b37fff9a226130d-7","atMs":1798537332404,"requestId":"send-7","from":{"vessel":"content-3","session":"voyager-main"},"say":{"kind":"change","plan":"git-graph","add":[{"id":"zoom","text":"Zoom to a commit"}],"drop":[{"item":"docs","why":"Round two"}]}}
{"id":"4b37fff9a226130d-8","atMs":1798540932405,"requestId":"send-8","from":{"vessel":"content-12","session":"voyager-main","name":"graph-design"},"say":{"kind":"finish","plan":"git-graph"}}
{"id":"4b37fff9a226130d-9","atMs":1798544532406,"requestId":"send-9","from":"voyager","say":{"kind":"take","plan":"git-graph"}}
"#;

fn named_in(schema: &Value, names: &mut BTreeSet<String>) {
    if let Some(kind) = schema["const"].as_str() {
        names.insert(format!(":\"{kind}\""));
    }
    if let Some(fields) = schema["properties"].as_object() {
        names.extend(fields.keys().map(|field| format!("\"{field}\":")));
    }
    match schema {
        Value::Object(inner) => inner.values().for_each(|inner| named_in(inner, names)),
        Value::Array(inner) => inner.iter().for_each(|inner| named_in(inner, names)),
        _ => {}
    }
}

#[test]
fn saved_lines_of_every_kind_step_proof_and_sender_read_exactly_the_same() {
    let mut names = BTreeSet::new();
    for (schema, types) in [
        (
            include_str!("../../../../contract/generated/socketRequest.schema.json"),
            &["Say", "Item", "Dropped", "Step", "Proof"][..],
        ),
        (
            include_str!("../../../../contract/generated/socketReply.schema.json"),
            &["Sender", "VesselSender"],
        ),
    ] {
        let schema: Value = serde_json::from_str(schema).unwrap();
        for name in types {
            assert!(schema["definitions"][name].is_object(), "{name}");
            named_in(&schema["definitions"][name], &mut names);
        }
    }
    for name in &names {
        assert!(SAVED.contains(name), "no saved line holds {name}");
    }
    for line in SAVED.lines() {
        let entry: Entry = serde_json::from_str(line).unwrap();
        assert_eq!(serde_json::to_string(&entry).unwrap(), line);
    }

    let profile = Profile::new();
    let folder = profile.0.join(store::FOLDER);
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("2026-12.jsonl"), SAVED).unwrap();
    let bus = profile.open_in("voyager-main");
    let listing = bus.plans(Some("git-graph")).unwrap();
    let told = printed(Some("git-graph"), &listing, &bus.session);
    assert_eq!(
        serde_json::to_value(told).unwrap(),
        json!({"kind":"agents","picture":[
            "Voyager: Git graph, round one (git-graph), 1 of 5 done, 4 never done, 1 dropped, 1 added, finished by graph-design (content-12), taken from graph-design (content-12)",
            "  last changed 2026-12-29 11:42 UTC, folder /home/me/graph",
            "  done: Two proofs (proofs). Check: Both run on a display. Ran cargo test --locked, exit 0. Commit a1b2c3d4 in /home/me/graph. Ticked by graph-design (content-12)",
            "  never done: Limits for big repositories (limits). Started by content-3. Ticked earlier: Link https://example.invalid/1. Saw 0.4 s. Not checked: Not tried on a Mac",
            "  never done: Keyboard paths (keys). Was blocked: The key map. Marked blocked by content-3",
            "  dropped: A page of docs (docs). Round two. Dropped by content-3",
            "  never done: Draw in a second (speed). Was reopened: It is slow on main. Reopened by graph-design (content-12)",
            "  never done, added: Zoom to a commit (zoom). Added by content-3",
        ]})
    );
}

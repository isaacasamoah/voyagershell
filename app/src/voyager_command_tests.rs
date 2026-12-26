use super::*;
use std::collections::BTreeSet;
use voyager_contract::place::Place;

fn operation(action: &Action) -> String {
    serde_json::to_value(action).unwrap()["operation"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn kind(value: &impl serde::Serialize) -> String {
    serde_json::to_value(value).unwrap()["kind"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn request_schema() -> serde_json::Value {
    serde_json::from_str(include_str!("../../contract/generated/request.schema.json")).unwrap()
}

fn schema_operations() -> BTreeSet<String> {
    fn walk(value: &serde_json::Value, found: &mut BTreeSet<String>) {
        match value {
            serde_json::Value::Object(object) => {
                if let Some(name) = object
                    .get("properties")
                    .and_then(|properties| properties.get("operation"))
                    .and_then(|operation| operation.get("const"))
                    .and_then(serde_json::Value::as_str)
                {
                    found.insert(name.to_owned());
                }
                object.values().for_each(|child| walk(child, found));
            }
            serde_json::Value::Array(items) => items.iter().for_each(|child| walk(child, found)),
            _ => {}
        }
    }
    let mut found = BTreeSet::new();
    walk(&request_schema(), &mut found);
    found
}

fn schema_kinds(definition: &str) -> BTreeSet<String> {
    request_schema()["definitions"][definition]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .map(|variant| {
            variant["properties"]["kind"]["const"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

fn workspace_rows() -> impl Iterator<Item = (&'static Row, Vec<Action>)> {
    ROWS.iter().filter_map(|row| match row.way {
        Way::Workspace(actions) => Some((row, actions())),
        Way::Label | Way::Tool(_) => None,
    })
}

fn vessel_cells(actions: &[Action]) -> Vec<(String, String)> {
    actions
        .iter()
        .filter_map(|action| match action {
            Action::CreateVessel {
                destination: ContentDestination::Placement { owner, insertion },
                ..
            } => Some((kind(owner), kind(insertion))),
            _ => None,
        })
        .collect()
}

fn named_kinds(uses: &str, definition: &str) -> BTreeSet<String> {
    let schema = schema_kinds(definition);
    let named: BTreeSet<String> = uses
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|word| schema.contains(*word))
        .map(str::to_owned)
        .collect();
    if named.is_empty() { schema } else { named }
}

#[test]
fn every_operation_in_the_generated_request_schema_has_a_row() {
    let listed: BTreeSet<String> = workspace_rows()
        .flat_map(|(_, actions)| actions.iter().map(operation).collect::<Vec<_>>())
        .collect();
    let schema = schema_operations();
    let missing: Vec<_> = schema.difference(&listed).collect();
    assert!(missing.is_empty(), "no row for {missing:?}");
    assert!(!schema.is_empty());
    assert!(listed.is_subset(&schema));
}

#[test]
fn each_row_names_exactly_the_operations_it_was_decided_from() {
    let schema = schema_operations();
    for (row, actions) in workspace_rows() {
        let named: BTreeSet<String> = row
            .uses
            .split('`')
            .skip(1)
            .step_by(2)
            .filter(|word| schema.contains(*word))
            .map(str::to_owned)
            .collect();
        let decided: BTreeSet<String> = actions.iter().map(operation).collect();
        if row.uses == "The person" {
            assert!(named.is_empty());
        } else {
            assert_eq!(named, decided, "{}", row.want);
        }
    }
}

#[test]
fn every_variant_a_row_decides_is_offered_to_the_same_callers() {
    for (row, actions) in workspace_rows() {
        let callers: BTreeSet<_> = actions.iter().map(Who::of).collect();
        assert_eq!(callers.len(), 1, "{}: {callers:?}", row.want);
    }
}

#[test]
fn the_rows_decide_every_owner_and_insertion_of_a_new_vessel_exactly_once() {
    let owner_kinds: BTreeSet<String> = owners().iter().map(kind).collect();
    let insertion_kinds: BTreeSet<String> = insertions().iter().map(kind).collect();
    assert_eq!(owner_kinds, schema_kinds("PlacementOwner"));
    assert_eq!(insertion_kinds, schema_kinds("PlacementInsertion"));
    let decided: Vec<(String, String)> = workspace_rows()
        .flat_map(|(_, actions)| vessel_cells(&actions))
        .collect();
    let grid: BTreeSet<(String, String)> = owner_kinds
        .iter()
        .flat_map(|owner| {
            insertion_kinds
                .iter()
                .map(move |insertion| (owner.clone(), insertion.clone()))
        })
        .collect();
    assert_eq!(decided.len(), grid.len(), "{decided:?}");
    assert_eq!(decided.into_iter().collect::<BTreeSet<_>>(), grid);
}

#[test]
fn a_row_for_creating_a_vessel_decides_exactly_the_variants_it_names() {
    for (row, actions) in workspace_rows() {
        let decided: BTreeSet<(String, String)> = vessel_cells(&actions).into_iter().collect();
        if decided.is_empty() {
            continue;
        }
        let named: BTreeSet<(String, String)> = named_kinds(row.uses, "PlacementOwner")
            .into_iter()
            .flat_map(|owner| {
                named_kinds(row.uses, "PlacementInsertion")
                    .into_iter()
                    .map(move |insertion| (owner.clone(), insertion))
            })
            .collect();
        assert_eq!(decided, named, "{}", row.want);
    }
}

#[test]
fn the_rename_row_decides_every_target_a_rename_may_name() {
    let targets: BTreeSet<String> = rename_targets().iter().map(kind).collect();
    assert_eq!(targets, schema_kinds("RenameTarget"));
    let decided: Vec<String> = workspace_rows()
        .flat_map(|(_, actions)| actions)
        .filter_map(|action| match action {
            Action::Rename { target, .. } => Some(kind(&target)),
            _ => None,
        })
        .collect();
    assert_eq!(decided.len(), targets.len(), "{decided:?}");
    assert_eq!(decided.into_iter().collect::<BTreeSet<_>>(), targets);
}

#[test]
fn a_command_row_names_the_command_it_was_decided_from() {
    for row in ROWS {
        if let Way::Tool(request) = row.way {
            let command = serde_json::to_value(request()).unwrap()["command"]
                .as_str()
                .unwrap()
                .to_owned();
            assert_eq!(row.uses, format!("`voyager do {command}`"), "{}", row.want);
        }
    }
}

#[test]
fn a_label_row_names_a_label_the_app_places_as_decided() {
    let decided = [
        (
            "Add a terminal or agent Vessel to a Fleet",
            Place::Fleet {
                id: fleet(),
                beside: None,
            },
        ),
        (
            "Split a placement with a terminal or agent Vessel",
            Place::Fleet {
                id: fleet(),
                beside: Some((Side::Right, placement())),
            },
        ),
    ];
    assert_eq!(
        ROWS.iter()
            .filter(|row| matches!(row.way, Way::Label))
            .count(),
        decided.len()
    );
    for (want, place) in decided {
        let row = ROWS.iter().find(|row| row.want == want).expect(want);
        assert!(matches!(row.way, Way::Label), "{want}");
        let label = row
            .uses
            .split_once("voyager.place=")
            .and_then(|(_, rest)| rest.split('`').next())
            .expect(want)
            .replace("<fleet id>", &fleet().0)
            .replace("<side>", "right")
            .replace("<placement id>", &placement().0);
        assert_eq!(label.parse::<Place>(), Ok(place), "{want}");
    }
}

#[test]
fn each_row_says_what_the_socket_decides_for_its_callers() {
    let decided = [
        ("Add a terminal or agent Vessel to a Fleet", Who::AnyVessel),
        (
            "Split a placement with a terminal or agent Vessel",
            Who::AnyVessel,
        ),
        ("Read the whole workspace", Who::AnyVessel),
        (
            "Make an empty Fleet, or rename a Voyage, Fleet, Vessel or Portal",
            Who::AnyVessel,
        ),
        ("Move a Voyage, a Fleet or a placement", Who::AnyVessel),
        ("Take a placement off the canvas", Who::AnyVessel),
        (
            "Split a placement with a Vessel of any ready type",
            Who::AnyVessel,
        ),
        ("Open a Fleet or Voyage", Who::AnyVessel),
        (
            "Make a Fleet that holds one new Vessel of any ready type",
            Who::Voyager,
        ),
        (
            "Add a Vessel of any ready type to a Fleet without naming a placement",
            Who::Voyager,
        ),
        ("Maximize or restore a placement", Who::Voyager),
        ("Resize a split", Who::Voyager),
        ("Take the user to a Vessel", Who::Voyager),
        ("Add a Vessel to a Portal column", Who::Voyager),
        ("Hide or reveal a placement", Who::Voyager),
        (
            "Create a Voyage, close or reopen a Voyage or Fleet, change the canvas, save or load an arrangement",
            Who::Voyager,
        ),
        ("Any other workspace operation", Who::Voyager),
        (
            "Look at a part of the workspace without moving the person",
            Who::Voyager,
        ),
        ("Read or act on a Vessel's content", Who::Voyager),
        ("List, create, open or remove a Git worktree", Who::Voyager),
        (
            "Confirm or cancel a Voyage close, or move the view to a placement",
            Who::Person,
        ),
    ];
    assert_eq!(decided.len(), ROWS.len());
    for (want, who) in decided {
        let row = ROWS.iter().find(|row| row.want == want).expect(want);
        assert_eq!(row.who(), who, "{want}");
    }
}

#[test]
fn the_shipped_guide_carries_the_table_decided_by_the_socket() {
    let text = guide();
    assert!(!text.contains(TABLE));
    assert!(!text.contains(EXAMPLE));
    assert!(text.contains(&format!("```json\n{FLAG}```")));
    for line in [
        "| You want to | Use | Who may |",
        "| Read the whole workspace | `inspect` | any Vessel |",
        "| Split a placement with a Vessel of any ready type | `create-vessel` with a `fleet` owner and a `beside` insertion | any Vessel |",
        "| Add a Vessel of any ready type to a Fleet without naming a placement | `create-vessel` with a `fleet` owner and an `empty` insertion | Voyager only |",
        "| Take the user to a Vessel | `dock` | Voyager only |",
        "| Confirm or cancel a Voyage close, or move the view to a placement | The person | the person |",
    ] {
        assert!(text.lines().any(|shown| shown == line), "{line}");
    }
    assert!(text.contains(&table()));
    assert_eq!(table().lines().count(), ROWS.len() + 2);
}

#[test]
fn a_refusal_lists_the_operations_the_table_offers_to_every_vessel() {
    assert_eq!(
        offered_to_every_vessel(),
        "inspect, create-fleet, rename, move-voyage, move-fleet, move-placement, remove-placement, create-vessel with a fleet owner and a beside insertion, select-fleet and select-voyage"
    );
}

#[test]
fn the_guide_says_who_may_use_an_operation_only_in_its_table() {
    for phrase in [
        "offered only",
        "offered to",
        "only to Voyager",
        "only Voyager",
        "Any Vessel may",
        "from any other Vessel",
        "From any other Vessel",
    ] {
        assert!(!GUIDE.contains(phrase), "{phrase}");
    }
}

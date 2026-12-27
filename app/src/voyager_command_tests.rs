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
        if let Way::Tool(requests) = row.way {
            for request in requests() {
                let line = command_line(&request).expect(row.want);
                let command = row.uses.replace('`', "");
                assert!(line.starts_with(&format!("{command} '{{")), "{line}");
            }
        }
    }
}

#[test]
fn a_label_row_names_a_label_the_app_places_as_decided() {
    let decided = [
        (
            "Add a terminal or agent Vessel to a Fleet",
            Place::Fleet {
                id: FleetId("fleet-1".into()),
                beside: None,
            },
        ),
        (
            "Add a terminal or agent Vessel as a Portal",
            Place::Portal {
                voyage: VoyageId("voyage-1".into()),
            },
        ),
        (
            "Split a placement with a terminal or agent Vessel",
            Place::Fleet {
                id: FleetId("fleet-1".into()),
                beside: Some((Side::Right, PlacementId("placement-1".into()))),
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
            .replace("<voyage id>", "voyage-1")
            .replace("<fleet id>", "fleet-1")
            .replace("<side>", "right")
            .replace("<placement id>", "placement-1");
        assert_eq!(label.parse::<Place>(), Ok(place), "{want}");
    }
}

#[test]
fn a_refusal_lists_the_operations_the_table_offers_to_every_vessel() {
    assert_eq!(
        offered_to_every_vessel(),
        "inspect, create-fleet, rename, move-voyage, move-fleet, move-placement, remove-placement, create-vessel with a fleet owner and a beside insertion, select-fleet and select-voyage"
    );
}

#[test]
fn each_row_says_what_the_socket_decides_for_its_callers() {
    let decided: Vec<(&str, Who)> = ROWS.iter().map(|row| (row.uses, row.who())).collect();
    assert_eq!(
        decided,
        [
            (
                "`hc run --label voyager.place=fleet:<fleet id>`",
                Who::AnyVessel
            ),
            (
                "`hc run --label voyager.place=portal:<voyage id>`",
                Who::AnyVessel
            ),
            (
                "`hc run --label voyager.place=fleet:<fleet id>:<side>:<placement id>`",
                Who::AnyVessel
            ),
            ("`inspect`", Who::AnyVessel),
            ("`create-fleet`, `rename`", Who::AnyVessel),
            (
                "`move-voyage`, `move-fleet`, `move-placement`",
                Who::AnyVessel
            ),
            ("`remove-placement`", Who::AnyVessel),
            (
                "`create-vessel` with a `fleet` owner and a `beside` insertion",
                Who::AnyVessel
            ),
            ("`select-fleet`, `select-voyage`", Who::AnyVessel),
            ("`create-fleet-with-vessel`", Who::Voyager),
            (
                "`create-vessel` with a `fleet` owner and an `empty` insertion",
                Who::Voyager
            ),
            ("`set-placement-maximized`", Who::Voyager),
            ("`resize-placement-split`", Who::Voyager),
            ("`dock`", Who::Voyager),
            ("`create-vessel` with a `portals` owner", Who::Voyager),
            ("`set-placement-hidden`, `reveal-placement`", Who::Voyager),
            (
                "`create-voyage`, `close-voyage`, `reopen-voyage`, `close-fleet`, `reopen-fleet`, `update-canvas`, `save-arrangement`, `load-arrangement`",
                Who::Voyager
            ),
            (
                "`home`, `set-sidebar`, `set-portal-presentation`, `start-new-shell`, `reopen-placement`, `remove-arrangement`, `create-voyage-from-source`, `remove-vessel-package`, `restore-vessel-package`",
                Who::Voyager
            ),
            ("`voyager do peek`", Who::Voyager),
            ("`voyager do vessel`", Who::Voyager),
            ("`voyager do worktree`", Who::Voyager),
            ("The person", Who::Person),
        ]
    );
}

#[test]
fn any_vessel_may_send_every_change_and_label_in_the_guide() {
    let text = guide(false);
    assert!(text.contains(&format!("```json\n{FLAG}```")));
    let changes: Vec<Request> = text
        .lines()
        .filter_map(|line| line.strip_prefix("voyager do workspace '"))
        .map(|line| {
            let json = line.trim_end_matches('\'').replace("<version>", "1");
            serde_json::from_str(&json).unwrap_or_else(|error| panic!("{line}: {error}"))
        })
        .collect();
    assert!(!changes.is_empty());
    for change in &changes {
        assert_eq!(Who::of(&change.action), Who::AnyVessel, "{change:?}");
    }
    let labels: Vec<String> = text
        .split("--label voyager.place=")
        .skip(1)
        .map(|rest| {
            rest.replace("<fleet id>", "fleet-1")
                .replace("<placement id>", "placement-1")
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_owned()
        })
        .collect();
    assert!(!labels.is_empty());
    for label in labels {
        assert!(label.parse::<Place>().is_ok(), "{label}");
    }
}

#[test]
fn voyager_reads_every_change_with_the_guide_and_another_vessel_asks_for_it() {
    assert!(guide(true).starts_with(&guide(false)));
    assert!(guide(true).ends_with(&help()));
    assert!(!guide(false).contains(&help()));
    for (row, _) in workspace_rows().filter(|(row, _)| row.who() != Who::Person) {
        for example in row.examples() {
            assert!(help().contains(&example), "{example}");
        }
    }
}

use super::*;
use std::collections::BTreeSet;

fn operation(action: &Action) -> String {
    serde_json::to_value(action).unwrap()["operation"]
        .as_str()
        .unwrap()
        .to_owned()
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
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../contract/generated/request.schema.json")).unwrap();
    let mut found = BTreeSet::new();
    walk(&schema, &mut found);
    found
}

fn workspace_rows() -> impl Iterator<Item = (&'static Row, Vec<Action>)> {
    ROWS.iter().filter_map(|row| match row.way {
        Way::Workspace(actions) => Some((row, actions())),
        Way::Core | Way::OnlyVoyager => None,
    })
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
fn every_operation_in_a_row_is_offered_to_the_same_callers() {
    for (row, actions) in workspace_rows() {
        let callers: BTreeSet<_> = actions
            .iter()
            .map(|action| Who::of(action).words())
            .collect();
        assert_eq!(callers.len(), 1, "{}: {callers:?}", row.want);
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
        "| Split a placement with a Vessel of any ready type | `create-vessel` with a `beside` insertion | any Vessel |",
        "| Add a Vessel of any ready type to a Fleet without naming a placement | `create-vessel` with an `empty` insertion | Voyager only |",
        "| Take the user to a Vessel | `dock` | Voyager only |",
        "| Confirm or cancel a Voyage close, or move the view to a placement | The person | the person |",
    ] {
        assert!(text.lines().any(|shown| shown == line), "{line}");
    }
    assert_eq!(
        text.lines().filter(|line| line.starts_with("| ")).count(),
        ROWS.len() + 1
    );
}

#[test]
fn the_guide_does_not_ask_other_vessels_to_run_the_focus_hook() {
    let text = guide();
    assert!(!text.contains("focus --hook"));
    assert!(!text.contains("UserPromptSubmit"));
}

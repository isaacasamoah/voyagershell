use serde_json::{Value, json};
use voyager_contract::layout_document::{Reading, read, write};
use voyager_contract::{Handoff, Layout, Transcript, Vessel};

fn vessel_json() -> Value {
    json!({"id": "voyager", "typeId": "terminal", "cwd": "/w", "backend": null})
}

fn found() -> Handoff {
    Handoff {
        from: "claude".into(),
        id: "abc-123".into(),
        transcript: Transcript::Found {
            path: "/scratch/projects/-w/abc-123.jsonl".into(),
        },
    }
}

fn missing() -> Handoff {
    Handoff {
        from: "codex".into(),
        id: "thread-1".into(),
        transcript: Transcript::NotFound {
            looked_in: "/scratch/sessions".into(),
        },
    }
}

#[test]
fn a_handoff_round_trips_in_both_lookup_results() {
    for handoff in [found(), missing()] {
        let mut raw = vessel_json();
        raw["handoff"] = serde_json::to_value(&handoff).unwrap();
        let vessel: Vessel = serde_json::from_value(raw).unwrap();
        assert_eq!(vessel.handoff, Some(handoff.clone()));
        let again: Vessel = serde_json::from_value(serde_json::to_value(&vessel).unwrap()).unwrap();
        assert_eq!(again, vessel);
    }
}

#[test]
fn the_handoff_is_written_in_the_agreed_shape() {
    assert_eq!(
        serde_json::to_value(found()).unwrap(),
        json!({"from":"claude","id":"abc-123","transcript":{"kind":"found","path":"/scratch/projects/-w/abc-123.jsonl"}})
    );
    assert_eq!(
        serde_json::to_value(missing()).unwrap(),
        json!({"from":"codex","id":"thread-1","transcript":{"kind":"not-found","lookedIn":"/scratch/sessions"}})
    );
}

#[test]
fn a_vessel_without_a_handoff_reads_as_none_and_writes_no_field() {
    let vessel: Vessel = serde_json::from_value(vessel_json()).unwrap();
    assert_eq!(vessel.handoff, None);
    assert!(
        serde_json::to_value(&vessel)
            .unwrap()
            .get("handoff")
            .is_none()
    );
}

#[test]
fn an_empty_handoff_or_a_stray_field_in_it_is_refused() {
    let mut raw = vessel_json();
    raw["handoff"] = json!({"from": "claude", "id": "a", "transcript": {"kind": "found", "path": "p"}, "extra": 1});
    assert!(serde_json::from_value::<Vessel>(raw).is_err());
    let mut raw = vessel_json();
    raw["handoff"] = json!({});
    assert!(serde_json::from_value::<Vessel>(raw).is_err());
}

fn layout_with(vessel: Value) -> Value {
    let mut value = serde_json::to_value(Layout::default()).unwrap();
    value["voyages"] = json!([{
        "id": "voyage-1", "name": "Work", "closedOrder": "0",
        "fleets": [{
            "id": "fleet-1", "name": "One",
            "placements": [{"id": "placement-1", "vessel": "voyager", "name": "Voyager"}],
            "root": {"kind": "leaf", "placement": "placement-1"}
        }],
        "portals": []
    }]);
    value["vessels"] = json!([vessel]);
    value["selectedVoyage"] = json!("voyage-1");
    value["selectedFleet"] = json!("fleet-1");
    value
}

#[test]
fn an_old_layout_without_the_field_still_loads_and_a_saved_handoff_survives_a_reload() {
    let (layout, kept) = match read(layout_with(vessel_json())) {
        Reading::Open { layout, kept } => (*layout, kept),
        other => panic!("{other:?}"),
    };
    assert_eq!(layout.vessels[0].handoff, None);
    let mut layout = layout;
    layout.vessels[0].handoff = Some(found());
    let saved = write(&layout, &kept).unwrap();
    assert_eq!(
        saved["vessels"][0]["handoff"]["transcript"]["kind"],
        "found"
    );
    let reopened = match read(saved) {
        Reading::Open { layout, .. } => *layout,
        other => panic!("{other:?}"),
    };
    assert_eq!(reopened.vessels[0].handoff, Some(found()));
}

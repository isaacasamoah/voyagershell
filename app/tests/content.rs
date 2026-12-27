use std::fs;
use voyager_app::content::{Owner, discover_all, open_registry};

const MANIFEST: &str = r#"{
  "contract": 1, "id": "tally", "name": "Tally", "version": 1,
  "state": {
    "schema": {"type": "object", "additionalProperties": false, "required": ["count"],
      "properties": {"count": {"type": "number"}}},
    "initial": {"count": 0}
  },
  "actions": {"copy": {"rebase": "always", "effect": [{"op": "set", "path": "count", "value": "count"}]}},
  "view": {"source": "view.vx"}
}"#;

#[test]
fn a_manifest_package_is_admitted_kept_through_a_bad_edit_and_removed_without_touching_data() {
    let profile =
        std::env::temp_dir().join(format!("voyager-manifest-owner-{}", std::process::id()));
    let _ = fs::remove_dir_all(&profile);
    let package = profile.join("vessels/tally");
    fs::create_dir_all(&package).unwrap();
    fs::write(package.join("manifest.json"), MANIFEST).unwrap();
    fs::write(package.join("view.vx"), "<column/>").unwrap();
    let mut owner = Owner::open(&profile).unwrap();
    let data = profile.join("data/instance.json");
    fs::write(&data, "kept").unwrap();
    owner.require_available("tally").unwrap();
    assert_eq!(
        owner.require_available("nothing").unwrap_err(),
        "Unsupported Vessel type"
    );
    fs::write(
        package.join("manifest.json"),
        MANIFEST.replace("\"value\": \"count\"", "\"value\": \"count == 0\""),
    )
    .unwrap();
    owner.require_available("tally").unwrap();
    let catalog = discover_all(&open_registry(profile.join("vessels"))).unwrap();
    let tally = catalog
        .types
        .iter()
        .find(|kind| kind.type_id == "tally")
        .unwrap();
    assert_eq!(tally.problems.len(), 1);
    owner.remove_package("tally").unwrap();
    assert_eq!(
        owner.require_available("tally").unwrap_err(),
        "Vessel package is removed"
    );
    assert!(!package.exists());
    owner.restore_package("tally").unwrap();
    owner.require_available("tally").unwrap();
    assert_eq!(fs::read(&data).unwrap(), b"kept");
    fs::remove_dir_all(profile).unwrap();
}

#[test]
fn an_oversize_catalogue_marks_each_entry_with_state_unavailable_and_keeps_the_built_in_types() {
    use voyager_app::content::ENVELOPE_LIMIT;
    use voyager_contract::content::Availability;
    let profile =
        std::env::temp_dir().join(format!("voyager-oversize-catalogue-{}", std::process::id()));
    let _ = fs::remove_dir_all(&profile);
    let padding = "x".repeat(ENVELOPE_LIMIT / 2);
    let add = |name: &str| {
        let package = profile.join("vessels").join(name);
        fs::create_dir_all(&package).unwrap();
        let mut manifest: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
        manifest["id"] = name.into();
        manifest["state"]["schema"]["description"] = padding.as_str().into();
        fs::write(package.join("manifest.json"), manifest.to_string()).unwrap();
        fs::write(package.join("view.vx"), "<column/>").unwrap();
    };
    add("tally-a");
    let small = discover_all(&open_registry(profile.join("vessels"))).unwrap();
    let alone = small
        .types
        .iter()
        .find(|kind| kind.type_id == "tally-a")
        .unwrap();
    assert_eq!(alone.availability, Availability::Ready);
    assert!(alone.state.is_some() && alone.actions.is_some());
    add("tally-b");
    add("tally-c");
    let catalog = discover_all(&open_registry(profile.join("vessels"))).unwrap();
    let ids: Vec<&str> = catalog
        .types
        .iter()
        .map(|kind| kind.type_id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "terminal", "agent", "agents", "tally-a", "tally-b", "tally-c"
        ]
    );
    for kind in &catalog.types[..3] {
        assert_eq!(kind.availability, Availability::Ready, "{}", kind.type_id);
        assert!(kind.actions.is_some(), "{}", kind.type_id);
    }
    for kind in &catalog.types[3..] {
        assert!(
            matches!(kind.availability, Availability::Unavailable { .. }),
            "{}",
            kind.type_id
        );
        assert!(
            kind.state.is_none() && kind.actions.is_none(),
            "{}",
            kind.type_id
        );
    }
    fs::remove_dir_all(profile).unwrap();
}

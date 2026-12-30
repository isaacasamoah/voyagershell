use super::{
    package::read_bounded,
    problem::{Problem, section, valid_type_id},
};
use serde_json::{Map, Value};
use std::path::Path;

pub(crate) const FILE: &str = "vessel.json";
pub const ENTRY: &str = "main.js";
const TOOLKIT_FILE: &str = "gpui-shell.json";
const FIELDS: &[&str] = &["name", "data"];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VesselPackage {
    pub name: String,
    pub data: Map<String, Value>,
}

pub(crate) fn check(
    folder: &Path,
    type_id: &str,
    limit: usize,
    reserved: fn(&str) -> bool,
) -> Result<VesselPackage, Vec<Problem>> {
    let mut problems = Vec::new();
    if !valid_type_id(type_id) {
        problems.push(Problem::new(
            "folder",
            format!(
                "\"{type_id}\" is not a type id, which is up to 64 lowercase letters, digits, \".\", \"-\" or \"_\""
            ),
        ));
    } else if reserved(type_id) {
        problems.push(Problem::new(
            "folder",
            format!("\"{type_id}\" is a built-in Vessel type"),
        ));
    }
    let fields = fields(folder, limit, &mut problems);
    if !folder.join(ENTRY).is_file() {
        problems.push(Problem::new(ENTRY, "is missing"));
    }
    if has_toolkit_file(folder) {
        problems.push(Problem::new(
            TOOLKIT_FILE,
            format!("can't be in a Vessel package, which is only {FILE} and its scripts"),
        ));
    }
    match fields {
        Some(package) if problems.is_empty() => Ok(package),
        _ => Err(problems),
    }
}

pub(crate) fn has_toolkit_file(folder: &Path) -> bool {
    folder.join(TOOLKIT_FILE).exists()
}

fn fields(folder: &Path, limit: usize, problems: &mut Vec<Problem>) -> Option<VesselPackage> {
    let parsed = read_bounded(&folder.join(FILE), limit).and_then(|bytes| {
        serde_json::from_slice::<Value>(&bytes).map_err(|error| format!("not valid JSON: {error}"))
    });
    let map = match parsed {
        Ok(Value::Object(map)) => map,
        Ok(_) => {
            problems.push(Problem::new(FILE, "must be a JSON object"));
            return None;
        }
        Err(error) => {
            problems.push(Problem::new(FILE, error));
            return None;
        }
    };
    for key in map.keys().filter(|key| !FIELDS.contains(&key.as_str())) {
        problems.push(Problem::new(
            key,
            format!("unknown field (fields: {})", FIELDS.join(", ")),
        ));
    }
    if !map.contains_key("name") {
        problems.push(Problem::new("name", "is required"));
    }
    let name = section::<String>(map.get("name"), "name", problems);
    if name.as_ref().is_some_and(|name| name.trim().is_empty()) {
        problems.push(Problem::new("name", "is blank"));
    }
    let data = section::<Map<String, Value>>(map.get("data"), "data", problems);
    Some(VesselPackage {
        name: name?,
        data: data.unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use crate::content::{
        Access, Binding, InstalledType, Owner, read_script_package,
        requests::{bind, run},
    };
    use serde_json::json;
    use std::{
        fs,
        path::{Path, PathBuf},
    };
    use voyager_contract::{
        Action, ContentDestination, PlacementInsertion, PlacementOwner,
        content::{Availability, Description, Request, Response, Version},
    };

    const COUNTER: &str = r#"{"name": "Counter", "data": {"step": 2}}"#;

    struct Profile(PathBuf);

    impl Profile {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "voyager-script-package-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("vessels")).unwrap();
            Self(root)
        }

        fn package(&self, folder: &str, vessel_json: &str) -> PathBuf {
            let dir = self.0.join("vessels").join(folder);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("vessel.json"), vessel_json).unwrap();
            fs::write(dir.join("main.js"), "export default () => null;").unwrap();
            dir
        }
    }

    impl Drop for Profile {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn listed(owner: &Owner, type_id: &str) -> Description {
        owner
            .vessel_types()
            .catalog()
            .unwrap()
            .types
            .into_iter()
            .find(|kind| kind.type_id == type_id)
            .unwrap()
    }

    fn script(owner: &Owner, type_id: &str) -> Result<String, String> {
        match owner.vessel_types().installed(type_id) {
            Ok(InstalledType::Script(folder)) => read_script_package(&folder).map(|read| read.name),
            other => panic!("{type_id} is not a script package: {other:?}"),
        }
    }

    fn problem(folder: &Path) -> String {
        read_script_package(folder).unwrap_err()
    }

    #[test]
    fn a_package_supplies_its_name_and_starting_data() {
        let profile = Profile::new("reads");
        let read = read_script_package(&profile.package("counter", COUNTER)).unwrap();
        assert_eq!(read.name, "Counter");
        assert_eq!(json!(read.data), json!({"step": 2}));
        let bare = read_script_package(&profile.package("bare", r#"{"name": "Bare"}"#));
        assert!(bare.unwrap().data.is_empty());
    }

    #[test]
    fn each_mistake_is_reported_against_the_field_that_has_it() {
        let profile = Profile::new("fields");
        for (folder, text, wanted) in [
            (
                "wrong",
                r#"{"name": 3}"#,
                "name: invalid type: integer `3`, expected a string",
            ),
            (
                "unknown",
                r#"{"name": "C", "colour": 1}"#,
                "colour: unknown field (fields: name, data)",
            ),
            ("unnamed", r#"{"data": {}}"#, "name: is required"),
            (
                "listed",
                r#"{"name": "C", "data": []}"#,
                "data: invalid type: sequence, expected a map",
            ),
            ("array", "[]", "vessel.json: must be a JSON object"),
            ("empty", r#"{"name": ""}"#, "name: is blank"),
            ("blank", r#"{"name": " \t"}"#, "name: is blank"),
        ] {
            assert_eq!(problem(&profile.package(folder, text)), wanted, "{folder}");
        }
        assert!(
            problem(&profile.package("broken", "{")).starts_with("vessel.json: not valid JSON: ")
        );
        let scriptless = profile.package("scriptless", COUNTER);
        fs::remove_file(scriptless.join("main.js")).unwrap();
        assert_eq!(problem(&scriptless), "main.js: is missing");
        assert!(
            problem(&profile.package("My Counter", COUNTER))
                .starts_with("folder: \"My Counter\" is not a type id")
        );
        assert_eq!(
            problem(&profile.package("agent", COUNTER)),
            "folder: \"agent\" is a built-in Vessel type"
        );
    }

    #[test]
    fn a_broken_edit_keeps_the_last_good_name_offered() {
        let profile = Profile::new("lastgood");
        profile.package("counter", COUNTER);
        let owner = Owner::open(&profile.0).unwrap();
        let good = listed(&owner, "counter");
        assert_eq!(good.availability, Availability::Ready);
        assert_eq!(good.name, "Counter");
        assert!(good.state.is_none() && good.actions.is_none());
        assert!(good.problems.is_empty());
        profile.package("counter", r#"{"name": 3}"#);
        let kept = listed(&owner, "counter");
        assert_eq!(kept.availability, Availability::Ready);
        assert_eq!(kept.name, "Counter");
        assert_eq!(
            kept.problems,
            ["name: invalid type: integer `3`, expected a string"]
        );
        owner.require_available("counter").unwrap();
        assert!(script(&owner, "counter").unwrap_err().starts_with("name: "));

        profile.package("draft", r#"{"name": 3}"#);
        let never = listed(&owner, "draft");
        assert!(
            matches!(&never.availability, Availability::Unavailable { reason }
                if reason.starts_with("Vessel package has 1 problem: name: ")),
            "{:?}",
            never.availability
        );
        assert!(script(&owner, "draft").is_err());
    }

    #[test]
    fn a_script_that_appears_beside_an_unchanged_vessel_json_is_noticed() {
        let profile = Profile::new("appears");
        let dir = profile.package("counter", COUNTER);
        fs::remove_file(dir.join("main.js")).unwrap();
        let owner = Owner::open(&profile.0).unwrap();
        assert!(script(&owner, "counter").is_err());
        fs::write(dir.join("main.js"), "export default () => null;").unwrap();
        assert_eq!(script(&owner, "counter").unwrap(), "Counter");
    }

    #[test]
    fn a_toolkit_file_that_could_run_git_is_refused_by_name() {
        let profile = Profile::new("toolkit");
        let dir = profile.package("counter", COUNTER);
        let owner = Owner::open(&profile.0).unwrap();
        assert!(listed(&owner, "counter").problems.is_empty());
        let file = dir.join("gpui-shell.json");
        fs::write(&file, r#"{"dependencies": {"kit": "git://host/kit"}}"#).unwrap();
        let wanted = "gpui-shell.json: can't be in a Vessel package, which is only vessel.json and its scripts";
        assert_eq!(problem(&dir), wanted);
        assert_eq!(listed(&owner, "counter").problems, [wanted]);
        fs::remove_file(file).unwrap();
        assert_eq!(script(&owner, "counter").unwrap(), "Counter");
        assert!(listed(&owner, "counter").problems.is_empty());
    }

    #[test]
    fn a_folder_with_vessel_json_is_a_script_package_beside_a_manifest() {
        let profile = Profile::new("both");
        let dir = profile.package("counter", COUNTER);
        fs::write(dir.join("manifest.json"), "{}").unwrap();
        let owner = Owner::open(&profile.0).unwrap();
        assert_eq!(script(&owner, "counter").unwrap(), "Counter");
        assert!(listed(&owner, "counter").problems.is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_script_package_is_removed_and_restored() {
        let profile = Profile::new("removal");
        profile.package("counter", COUNTER);
        let mut owner = Owner::open(&profile.0).unwrap();
        owner.remove_package("counter").unwrap();
        assert_eq!(
            owner.vessel_types().installed("counter"),
            Err(Some("Counter".into()))
        );
        let removed = listed(&owner, "counter");
        assert_eq!(removed.availability, Availability::Removed);
        owner.restore_package("counter").unwrap();
        assert_eq!(script(&owner, "counter").unwrap(), "Counter");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_manifest_type_works_while_a_script_folder_named_for_it_does_not() {
        let manifest = include_str!("../../../content/examples/flag.json");
        for folder in ["before", "later"] {
            let profile = Profile::new(folder);
            let dir = profile.0.join("vessels").join(folder);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("manifest.json"), manifest).unwrap();
            fs::write(dir.join("view.vx"), "").unwrap();
            let mut owner = Owner::open(&profile.0).unwrap();
            let works = |owner: &Owner| {
                owner.require_available("flag").unwrap();
                matches!(
                    owner.vessel_types().installed("flag"),
                    Ok(InstalledType::Manifest(_))
                )
            };
            profile.package("flag", r#"{"name": 3}"#);
            assert!(works(&owner), "{folder} beside a script that never loaded");
            owner.remove_package("flag").unwrap();
            assert!(
                owner.require_available("flag").is_err(),
                "Remove took the broken script and left {folder} working"
            );
            owner.restore_package("flag").unwrap();
            assert!(works(&owner), "{folder} restored beside a broken script");
            profile.package("flag", COUNTER);
            assert_eq!(script(&owner, "flag").unwrap(), "Counter");
            owner.remove_package("flag").unwrap();
            assert!(works(&owner), "{folder} beside a removed script");
            owner.remove_package("flag").unwrap();
            assert!(owner.require_available("flag").is_err());
            assert!(owner.remove_package("flag").is_err());
            owner.restore_package("flag").unwrap();
            assert_eq!(script(&owner, "flag").unwrap(), "Counter");
            owner.restore_package(folder).unwrap();
            owner.remove_package("flag").unwrap();
            assert!(works(&owner), "{folder} restored after the script");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_script_named_for_a_removed_manifest_type_can_be_removed_too() {
        let profile = Profile::new("both-removed");
        let dir = profile.0.join("vessels/older");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("manifest.json"),
            include_str!("../../../content/examples/flag.json"),
        )
        .unwrap();
        fs::write(dir.join("view.vx"), "").unwrap();
        let mut owner = Owner::open(&profile.0).unwrap();
        owner.remove_package("flag").unwrap();
        profile.package("flag", COUNTER);
        assert_eq!(script(&owner, "flag").unwrap(), "Counter");
        owner.remove_package("flag").unwrap();
        owner.restore_package("flag").unwrap();
        assert_eq!(script(&owner, "flag").unwrap(), "Counter");
        owner.restore_package("older").unwrap();
        assert!(profile.0.join("vessels/older").exists());
    }

    #[test]
    fn a_folder_named_for_a_built_in_type_leaves_that_type_alone() {
        let profile = Profile::new("shadow");
        profile.package("terminal", COUNTER);
        let owner = Owner::open(&profile.0).unwrap();
        owner.require_available("terminal").unwrap();
        assert_eq!(owner.vessel_types().installed("terminal"), Err(None));
        let catalog = owner.vessel_types().catalog().unwrap();
        assert!(
            catalog
                .types
                .iter()
                .any(|kind| kind.problems == ["folder: \"terminal\" is a built-in Vessel type"])
        );
    }

    #[test]
    fn a_script_vessel_has_no_content_actions() {
        let profile = Profile::new("actions");
        profile.package("counter", COUNTER);
        let mut owner = Owner::open(&profile.0).unwrap();
        let mut model = crate::workspace::Model::default();
        model
            .apply(Action::CreateVoyage {
                name: "Test".into(),
                cwd: profile.0.to_string_lossy().into_owned(),
            })
            .unwrap();
        model
            .apply(Action::CreateVessel {
                launch: None,
                type_id: "counter".into(),
                destination: ContentDestination::Placement {
                    owner: PlacementOwner::Portals {
                        voyage: model.layout.voyages[0].id.clone(),
                    },
                    insertion: PlacementInsertion::Empty,
                },
            })
            .unwrap();
        let id = model.layout.vessels.last().unwrap().id.clone();
        let layout = std::sync::Arc::new(model.layout);
        let refusal = "This Vessel's type has no content actions";
        assert_eq!(bind(&mut owner, &layout, &id).unwrap_err(), refusal);
        let answered = run(
            &mut owner,
            &layout,
            1,
            &Access::View(Binding(id.clone())),
            Request::Inspect {
                version: Version::V1,
                request_id: "inspect".into(),
                vessel_id: id,
            },
        );
        assert!(
            matches!(&answered, Response::Rejected { message, .. } if message == refusal),
            "{answered:?}"
        );
    }
}

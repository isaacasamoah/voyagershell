use std::{collections::BTreeMap, fs, path::Path};
use voyager_app::client::open_profile;
use voyager_app::content::Shipped;

fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let name = path.strip_prefix(root).unwrap().display().to_string();
                found.insert(name, fs::read(&path).unwrap());
            }
        }
    }
    found
}

#[test]
fn a_profile_opens_when_its_vessels_folder_is_a_link_to_one_that_is_not_there() {
    let profile = std::env::temp_dir().join(format!("voyager-profile-link-{}", std::process::id()));
    let _ = fs::remove_dir_all(&profile);
    fs::create_dir_all(&profile).unwrap();
    std::os::unix::fs::symlink("elsewhere", profile.join("vessels")).unwrap();
    let shipped = [("canvas/late.json", "{}"), ("vessels/graph/main.js", "1")];
    let shipped = shipped.map(|(path, text)| Shipped {
        path,
        bytes: text.as_bytes(),
    });
    drop(open_profile(&profile, &shipped).unwrap());
    assert!(profile.join("canvas/late.json").is_file());
    fs::create_dir(profile.join("elsewhere")).unwrap();
    drop(open_profile(&profile, &shipped).unwrap());
    assert!(profile.join("elsewhere/graph/main.js").is_file());
    fs::remove_dir_all(profile).unwrap();
}

#[test]
fn a_second_open_of_a_profile_is_refused_before_any_content_write() {
    let profile = std::env::temp_dir().join(format!("voyager-profile-open-{}", std::process::id()));
    let _ = fs::remove_dir_all(&profile);
    fs::create_dir_all(&profile).unwrap();
    let first = open_profile(&profile, &[]).unwrap();
    let before = files(&profile);
    let shipped = [Shipped {
        path: "canvas/late.json",
        bytes: b"{}",
    }];
    let refusal = open_profile(&profile, &shipped).err().unwrap();
    assert!(refusal.contains("already running"), "{refusal}");
    assert_eq!(
        files(&profile),
        before,
        "A refused second open changed the profile"
    );
    drop(first);
    let second = open_profile(&profile, &shipped).unwrap();
    assert!(profile.join("canvas/late.json").is_file());
    drop(second);
    fs::remove_dir_all(profile).unwrap();
}

use std::{fs, io, path::Path};

const FILE: &str = "AGENTS.md";
const TEXT: &str = include_str!("profile_agents.md");
const MARK: &str = "<!-- VoyagerShell writes this file each time it starts";

pub(crate) fn write(profile: &Path) -> io::Result<()> {
    let path = profile.join(FILE);
    match fs::read(&path) {
        Ok(current) if current == TEXT.as_bytes() || !current.starts_with(MARK.as_bytes()) => {
            return Ok(());
        }
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let staged = profile.join(".AGENTS.md.new");
    fs::write(&staged, TEXT)?;
    fs::rename(&staged, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_rewrites_its_own_file_and_leaves_a_persons_alone() {
        let profile = std::env::temp_dir().join(format!("voyager-agents-{}", std::process::id()));
        let _ = fs::remove_dir_all(&profile);
        fs::create_dir_all(&profile).unwrap();
        let path = profile.join(FILE);
        write(&profile).unwrap();
        let first = fs::read_to_string(&path).unwrap();
        assert!(first.contains("voyager --skill"));
        fs::write(&path, format!("{MARK}, in an older build. -->\n")).unwrap();
        write(&profile).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), first);
        fs::write(&path, "# My notes\n").unwrap();
        write(&profile).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "# My notes\n");
        assert_eq!(fs::read_dir(&profile).unwrap().count(), 1);
        fs::remove_dir_all(profile).unwrap();
    }
}

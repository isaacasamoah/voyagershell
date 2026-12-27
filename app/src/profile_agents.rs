use std::{
    fs,
    io::{self, Write as _},
    path::Path,
};

const FILE: &str = "AGENTS.md";
const TEXT: &str = include_str!("profile_agents.md");
const MARK: &str = "<!-- VoyagerShell writes this file each time it starts";

pub(crate) fn write(profile: &Path) -> io::Result<()> {
    let path = profile.join(FILE);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => create(&path),
        Err(error) => Err(error),
        Ok(entry) if entry.is_file() => refresh(profile, &path),
        Ok(_) => Ok(()),
    }
}

fn create(path: &Path) -> io::Result<()> {
    match fs::File::create_new(path) {
        Ok(mut file) => file.write_all(TEXT.as_bytes()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

fn refresh(profile: &Path, path: &Path) -> io::Result<()> {
    let current = fs::read(path)?;
    if current == TEXT.as_bytes() || !current.starts_with(MARK.as_bytes()) {
        return Ok(());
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

    #[cfg(unix)]
    #[test]
    fn a_link_stays_a_link_and_nothing_is_written_through_it() {
        let root = std::env::temp_dir().join(format!("voyager-agents-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let profile = root.join("profile");
        fs::create_dir_all(&profile).unwrap();
        let target = root.join("dotfiles.md");
        let path = profile.join(FILE);
        std::os::unix::fs::symlink(&target, &path).unwrap();
        write(&profile).unwrap();
        assert_eq!(fs::read_link(&path).unwrap(), target);
        assert!(!target.exists());
        let older = format!("{MARK}, in an older build. -->\n");
        fs::write(&target, &older).unwrap();
        write(&profile).unwrap();
        assert_eq!(fs::read_link(&path).unwrap(), target);
        assert_eq!(fs::read_to_string(&target).unwrap(), older);
        fs::remove_dir_all(root).unwrap();
    }
}

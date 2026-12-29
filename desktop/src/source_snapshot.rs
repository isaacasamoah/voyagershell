use anyhow::{Context as _, Result};
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::Hasher,
    io::{self, Read},
    path::{Path, PathBuf},
};

pub fn source_snapshot(package: &Path) -> Result<Vec<(PathBuf, u64)>> {
    let mut pending = vec![package.to_path_buf()];
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        let entries = match fs::read_dir(&directory) {
            Err(error) if directory == package => {
                return Err(error)
                    .with_context(|| format!("Reading source directory {}", package.display()));
            }
            entries => entries.into_iter().flatten().flatten(),
        };
        for entry in entries {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || name == "node_modules" || name == "target" {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                pending.push(path);
            } else if is_script(&path)
                && path.is_file()
                && let Ok(hash) = content_hash(&path)
            {
                files.push((path, hash));
            }
        }
    }
    files.sort_unstable();
    Ok(files)
}

fn is_script(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "js" || extension == "mjs" || extension == "cjs")
}

fn content_hash(path: &Path) -> io::Result<u64> {
    let mut file = fs::File::open(path)?;
    let mut hash = DefaultHasher::new();
    let mut buffer = [0; 8192];
    loop {
        match file.read(&mut buffer)? {
            0 => return Ok(hash.finish()),
            count => hash.write(&buffer[..count]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::source_snapshot;
    use std::fs;

    #[test]
    fn source_snapshot_tracks_edits_additions_and_removals() {
        let directory =
            std::env::temp_dir().join(format!("voyager-source-snapshot-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let long = |end: &str| format!("{}{end}", " ".repeat(1 << 20));
        fs::write(directory.join("main.js"), long("one")).unwrap();
        let initial = source_snapshot(&directory).unwrap();
        fs::write(directory.join("main.js"), long("two")).unwrap();
        let edited = source_snapshot(&directory).unwrap();
        fs::write(directory.join("helper.mjs"), b"helper").unwrap();
        let added = source_snapshot(&directory).unwrap();
        fs::remove_file(directory.join("helper.mjs")).unwrap();
        let removed = source_snapshot(&directory).unwrap();
        fs::remove_dir_all(directory).unwrap();
        assert_ne!(initial, edited);
        assert_ne!(edited, added);
        assert_eq!(edited, removed);
    }

    #[test]
    fn source_snapshot_reads_a_folder_of_any_shape() {
        let package =
            std::env::temp_dir().join(format!("voyager-source-shape-{}", std::process::id()));
        let _ = fs::remove_dir_all(&package);
        let deep = package.join("a/".repeat(40));
        let wide = package.join("wide");
        fs::create_dir_all(&deep).unwrap();
        fs::create_dir_all(&wide).unwrap();
        fs::write(deep.join("deep.cjs"), b"one").unwrap();
        for index in 0..5000 {
            fs::write(wide.join(format!("{index}.js")), b"").unwrap();
        }
        let initial = source_snapshot(&package).unwrap();
        fs::write(deep.join("deep.cjs"), b"two").unwrap();
        let edited = source_snapshot(&package).unwrap();
        fs::remove_dir_all(package).unwrap();
        assert_eq!(initial.len(), 5001);
        assert_ne!(initial, edited);
    }

    #[cfg(unix)]
    #[test]
    fn source_snapshot_skips_what_it_may_not_read() {
        use std::os::unix::fs::PermissionsExt;
        let package =
            std::env::temp_dir().join(format!("voyager-source-closed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&package);
        let closed = package.join("closed");
        fs::create_dir_all(&closed).unwrap();
        fs::write(package.join("main.js"), b"one").unwrap();
        fs::write(closed.join("inside.js"), b"one").unwrap();
        let mode = |mode| fs::set_permissions(&closed, fs::Permissions::from_mode(mode)).unwrap();
        mode(0o000);
        let read = source_snapshot(&package);
        mode(0o700);
        let opened = source_snapshot(&package).unwrap();
        fs::remove_dir_all(&package).unwrap();
        let paths = |files: Vec<(std::path::PathBuf, u64)>| {
            files.into_iter().map(|(path, _)| path).collect::<Vec<_>>()
        };
        assert_eq!(paths(read.unwrap()), [package.join("main.js")]);
        assert_eq!(
            paths(opened),
            [closed.join("inside.js"), package.join("main.js")]
        );
    }

    #[cfg(unix)]
    #[test]
    fn source_snapshot_follows_a_link_to_a_file_and_not_to_a_folder() {
        use std::os::unix::fs::symlink;
        let root =
            std::env::temp_dir().join(format!("voyager-source-links-{}", std::process::id()));
        let package = root.join("package");
        let elsewhere = root.join("elsewhere");
        fs::create_dir_all(&package).unwrap();
        fs::create_dir_all(&elsewhere).unwrap();
        fs::write(elsewhere.join("real.js"), b"one").unwrap();
        symlink(elsewhere.join("real.js"), package.join("main.js")).unwrap();
        symlink(&elsewhere, package.join("folder")).unwrap();
        symlink(elsewhere.join("gone.js"), package.join("gone.js")).unwrap();
        let initial = source_snapshot(&package).unwrap();
        fs::write(elsewhere.join("real.js"), b"two").unwrap();
        let edited = source_snapshot(&package).unwrap();
        fs::remove_dir_all(root).unwrap();
        let paths: Vec<_> = initial.iter().map(|(path, _)| path.clone()).collect();
        assert_eq!(paths, [package.join("main.js")]);
        assert_ne!(initial, edited);
    }
}

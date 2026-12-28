use std::{
    collections::BTreeSet,
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    thread,
};

const PROGRAMS: &str = "VOYAGER_TEST_PROGRAMS";

pub fn alone(body: impl FnOnce()) {
    if alone_process() {
        body();
        return;
    }
    rerun(&mut Command::new(test_binary()));
}

pub fn alone_with_program(name: &str, body: impl FnOnce()) {
    if alone_process()
        && let Some(folder) = env::var_os(PROGRAMS)
    {
        executable(&Path::new(&folder).join(name), "");
        body();
        return;
    }
    let folder = env::temp_dir().join(format!(
        "voyager-test-programs-{}-{}",
        std::process::id(),
        test_name().replace("::", "-")
    ));
    fs::create_dir_all(&folder).unwrap();
    let path = env::join_paths(
        std::iter::once(folder.clone())
            .chain(env::split_paths(&env::var_os("PATH").unwrap_or_default())),
    )
    .unwrap();
    rerun(
        Command::new(test_binary())
            .env(PROGRAMS, &folder)
            .env("PATH", path),
    );
    fs::remove_dir_all(folder).unwrap();
}

fn test_binary() -> PathBuf {
    env::current_exe().expect("The test binary's path")
}

fn test_name() -> String {
    thread::current()
        .name()
        .expect("The test harness names each test's thread after the test")
        .to_owned()
}

fn rerun(command: &mut Command) {
    let test = test_name();
    let output = command
        .args([
            test.as_str(),
            "--exact",
            "--test-threads",
            "1",
            "--nocapture",
        ])
        .output()
        .expect("The test binary starts again");
    let printed = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && printed.contains("test result: ok. 1 passed"),
        "{test} alone in its own process:\n{printed}{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

pub fn executable(path: &Path, text: impl AsRef<[u8]>) {
    must_run_alone(&format!("makes {} executable", path.display()));
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

pub fn must_run_alone(what: &str) {
    assert!(
        alone_process(),
        "{} {what} in a test process shared with other tests, so its test body runs inside alone",
        thread::current().name().unwrap_or("A thread")
    );
}

fn alone_process() -> bool {
    let arguments: Vec<String> = env::args().skip(1).collect();
    arguments.iter().any(|argument| argument == "--exact")
        && arguments
            .windows(2)
            .any(|pair| pair[0] == "--test-threads" && pair[1] == "1")
}

const SET_BY_HAND: [(&str, &str, &str); 5] = [
    (
        "tests/voice_engine.rs",
        "fs::set_permissions(&server, fs::Permissions::from_mode(0o755))",
        "run later by Core, not run by the test",
    ),
    (
        "tests/voyager_start.rs",
        "std::fs::set_permissions(&stand_in, std::fs::Permissions::from_mode(0o755))",
        "run later by Core, not run by the test",
    ),
    (
        "tests/voyager_reply.rs",
        "std::fs::set_permissions(&stand_in, std::fs::Permissions::from_mode(0o755))",
        "run later by Core, not run by the test",
    ),
    (
        "tests/voyager_unbound.rs",
        "std::fs::set_permissions(&stand_in, std::fs::Permissions::from_mode(0o755))",
        "run later by Core, not run by the test",
    ),
    (
        "src/core_session.rs",
        "std::os::unix::fs::PermissionsExt::from_mode(0o700),",
        "a private runtime folder, not a file",
    ),
];

fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

fn test_only_modules(files: &[(PathBuf, String)]) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for (_, text) in files {
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        for pair in lines.windows(2) {
            if pair[0] == "#[cfg(test)]"
                && let Some(name) = pair[1]
                    .strip_prefix("mod ")
                    .and_then(|rest| rest.strip_suffix(';'))
            {
                names.insert(format!("{name}.rs"));
            }
        }
    }
    names
}

fn test_lines(relative: &Path, text: &str, whole: &BTreeSet<String>) -> usize {
    let name = relative.file_name().unwrap().to_string_lossy();
    if name.ends_with("tests.rs")
        || whole.contains(name.as_ref())
        || relative.iter().any(|part| part == "tests")
    {
        return 0;
    }
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    lines
        .windows(2)
        .position(|pair| {
            pair[0] == "#[cfg(test)]"
                && pair[1]
                    .trim_start_matches("pub(crate) ")
                    .strip_prefix("mod ")
                    .is_some_and(|rest| rest.ends_with('{'))
        })
        .unwrap_or(lines.len())
}

fn sets_an_executable_bit(line: &str) -> bool {
    line.split("mode(0o").skip(1).any(|mode| {
        u32::from_str_radix(&mode[..mode.find(')').unwrap_or(0)], 8)
            .is_ok_and(|mode| mode & 0o111 != 0)
    })
}

#[test]
fn only_executable_sets_an_executable_bit_in_test_code() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut paths = Vec::new();
    sources(&root.join("src"), &mut paths);
    sources(&root.join("tests"), &mut paths);
    let files: Vec<(PathBuf, String)> = paths
        .into_iter()
        .filter(|path| !path.ends_with("src/alone.rs"))
        .map(|path| {
            let text = fs::read_to_string(&path).unwrap();
            (path, text)
        })
        .collect();
    let whole = test_only_modules(&files);
    let mut found = Vec::new();
    let mut listed = BTreeSet::new();
    for (path, text) in &files {
        let relative = path.strip_prefix(&root).unwrap();
        let start = test_lines(relative, text, &whole);
        let relative = relative.to_string_lossy();
        for (number, line) in text.lines().enumerate().skip(start) {
            if !sets_an_executable_bit(line) {
                continue;
            }
            match SET_BY_HAND
                .iter()
                .find(|(file, text, _)| relative == *file && line.contains(text))
            {
                Some((file, text, _)) => {
                    listed.insert((*file, *text));
                }
                None => found.push(format!("{relative}:{}", number + 1)),
            }
        }
    }
    assert!(
        found.is_empty(),
        "Set an executable bit in test code only with alone::executable inside alone: {found:?}"
    );
    let stale: Vec<_> = SET_BY_HAND
        .iter()
        .filter(|(file, text, _)| !listed.contains(&(*file, *text)))
        .collect();
    assert!(
        stale.is_empty(),
        "Listed lines no longer in the source: {stale:?}"
    );
}

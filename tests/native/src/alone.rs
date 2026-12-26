use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeSet,
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    thread,
};

pub fn alone(body: impl FnOnce() -> Result<()>) -> Result<()> {
    alone_with(&[], body)
}

pub fn alone_with(environment: &[(&str, &str)], body: impl FnOnce() -> Result<()>) -> Result<()> {
    if alone_process() {
        return body();
    }
    let test = thread::current()
        .name()
        .map(str::to_owned)
        .context("The test harness names each test's thread after the test")?;
    let output = Command::new(env::current_exe()?)
        .args([
            test.as_str(),
            "--exact",
            "--test-threads",
            "1",
            "--nocapture",
        ])
        .envs(environment.iter().copied())
        .output()
        .context("The test binary starts again")?;
    let printed = String::from_utf8_lossy(&output.stdout);
    ensure!(
        output.status.success() && printed.contains("test result: ok. 1 passed"),
        "{test} alone in its own process:\n{printed}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

pub fn executable(path: &Path, text: impl AsRef<[u8]>) -> Result<()> {
    ensure!(
        alone_process(),
        "{} makes {} executable in a test process shared with other tests, so its test body runs inside alone",
        thread::current().name().unwrap_or("A thread"),
        path.display()
    );
    fs::write(path, text)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    Ok(())
}

fn alone_process() -> bool {
    let arguments: Vec<String> = env::args().skip(1).collect();
    arguments.iter().any(|argument| argument == "--exact")
        && arguments
            .windows(2)
            .any(|pair| pair[0] == "--test-threads" && pair[1] == "1")
}

fn sources(folder: &Path, found: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            sources(&path, found)?;
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
    Ok(())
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
    let name = relative
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    if name.ends_with("tests.rs") || whole.contains(&name) {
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
fn only_executable_sets_an_executable_bit_in_test_code() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut paths = Vec::new();
    sources(&root.join("src"), &mut paths)?;
    let mut files = Vec::new();
    for path in paths {
        if !path.ends_with("src/alone.rs") {
            let text = fs::read_to_string(&path)?;
            files.push((path, text));
        }
    }
    let whole = test_only_modules(&files);
    let mut found = Vec::new();
    for (path, text) in &files {
        let relative = path.strip_prefix(&root)?;
        let start = test_lines(relative, text, &whole);
        for (number, line) in text.lines().enumerate().skip(start) {
            if sets_an_executable_bit(line) {
                found.push(format!("{}:{}", relative.display(), number + 1));
            }
        }
    }
    ensure!(
        found.is_empty(),
        "Set an executable bit in test code only with alone::executable inside alone: {found:?}"
    );
    Ok(())
}

use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    thread,
};

pub fn alone(body: impl FnOnce() -> Result<()>) -> Result<()> {
    let test = test()?;
    if running_alone(&test) {
        return body();
    }
    let output = Command::new(env::current_exe()?)
        .args([
            test.as_str(),
            "--exact",
            "--test-threads",
            "1",
            "--nocapture",
        ])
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
    let test = test()?;
    ensure!(
        running_alone(&test),
        "{test} makes {} executable, so its body runs inside alone",
        path.display()
    );
    fs::write(path, text)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    Ok(())
}

fn test() -> Result<String> {
    thread::current()
        .name()
        .map(str::to_owned)
        .context("The test harness names each test's thread after the test")
}

fn running_alone(test: &str) -> bool {
    let arguments: Vec<String> = env::args().collect();
    arguments.iter().any(|argument| argument == "--exact")
        && arguments.iter().any(|argument| argument == test)
}

fn executable_modes(folder: &Path, found: &mut Vec<String>) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            executable_modes(&path, found)?;
        } else if path.extension().is_some_and(|extension| extension == "rs")
            && !path.ends_with("alone.rs")
        {
            let text = fs::read_to_string(&path)?;
            let tests = text
                .lines()
                .position(|line| {
                    line.trim_start().trim_start_matches("pub(crate) ") == "mod tests {"
                })
                .unwrap_or(usize::MAX);
            for (number, line) in text.lines().enumerate().skip(tests) {
                if line.split("mode(0o").skip(1).any(|mode| {
                    u32::from_str_radix(&mode[..mode.find(')').unwrap_or(0)], 8)
                        .is_ok_and(|mode| mode & 0o011 != 0)
                }) {
                    found.push(format!("{}:{}", path.display(), number + 1));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn only_executable_makes_a_test_file_executable() -> Result<()> {
    let mut found = Vec::new();
    executable_modes(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut found,
    )?;
    ensure!(
        found.is_empty(),
        "Make test files executable with alone::executable inside alone: {found:?}"
    );
    Ok(())
}

use anyhow::{Context, Result, ensure};
use std::io::Write;
use std::process::{Command, Stdio};

fn starting(command: &Command) -> String {
    format!("could not start {}", command.get_program().display())
}

pub fn run(command: &mut Command) -> Result<()> {
    let status = command.status().with_context(|| starting(command))?;
    ensure!(status.success(), "{command:?} failed: {status}");
    Ok(())
}

pub fn output(command: &mut Command) -> Result<Vec<u8>> {
    let output = command
        .stderr(Stdio::inherit())
        .output()
        .with_context(|| starting(command))?;
    ensure!(
        output.status.success(),
        "{command:?} failed: {}",
        output.status
    );
    Ok(output.stdout)
}

pub fn read(command: &mut Command) -> Result<String> {
    Ok(String::from_utf8_lossy(&output(command)?).into_owned())
}

pub fn feed(command: &mut Command, input: &[u8]) -> Result<()> {
    let mut child = command
        .stdin(Stdio::piped())
        .spawn()
        .with_context(|| starting(command))?;
    let written = child
        .stdin
        .take()
        .context("the child has no input")?
        .write_all(input);
    let status = child.wait()?;
    ensure!(status.success(), "{command:?} failed: {status}");
    Ok(written?)
}

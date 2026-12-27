use anyhow::{Context, Result};
use std::path::Path;
use std::process::ExitCode;
use voyager_sdk::{Host, Mode, PINS, Sdk};

fn run() -> Result<ExitCode> {
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR")
        .context("CARGO_MANIFEST_DIR is not set; run desktop/prepare-sdk")?;
    let root = Path::new(&manifest)
        .ancestors()
        .nth(2)
        .context("the preparer is not in desktop/sdk of a checkout")?;
    let host = Host::current(root)?;
    let sdk = Sdk::new(&PINS, &host)?;
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        [] => sdk.prepare(Mode::Prepare)?,
        ["--check"] => sdk.prepare(Mode::Check)?,
        ["--test"] => return Ok(ExitCode::from(sdk.test(&mut std::io::stdout())?)),
        _ => anyhow::bail!("Usage: desktop/prepare-sdk [--check | --test]"),
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    run().unwrap_or_else(|error| {
        eprintln!("{error:#}");
        ExitCode::FAILURE
    })
}

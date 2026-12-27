use crate::{Host, Mode, PINS, Sdk};
use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::ExitCode;

fn run() -> Result<u8> {
    let bootstrap = std::env::var_os("CARGO_MANIFEST_DIR")
        .context("CARGO_MANIFEST_DIR is not set; run desktop/prepare-sdk")?;
    let root = Path::new(&bootstrap)
        .ancestors()
        .nth(3)
        .context("the preparer is not in desktop/sdk/bootstrap of a checkout")?;
    let host = Host::current(root)?;
    let sdk = Sdk::new(&PINS, &host)?;
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        [] => sdk.prepare(Mode::Prepare)?,
        ["--check"] => sdk.prepare(Mode::Check)?,
        ["--test"] => return sdk.test(&mut std::io::stdout()),
        _ => bail!("Usage: desktop/prepare-sdk [--check | --test]"),
    }
    Ok(0)
}

pub fn command_line() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

use crate::command::read;
use crate::{Sdk, toolchain};
use anyhow::{Context, Result, ensure};
use std::process::Command;

#[derive(Clone, Copy, Debug)]
pub struct ZigPackage<'a> {
    pub url: &'a str,
    pub hash: &'a str,
}

impl Sdk<'_> {
    pub(crate) fn fetch_zig_package(&self) -> Result<()> {
        let ZigPackage { url, hash } = self.pins.zig_package;
        let cache = &self.host.zig_cache;
        if cache.join("p").join(format!("{hash}.tar.gz")).exists() {
            return Ok(());
        }
        let zig = toolchain::zig(&self.host.path).context("zig is not on PATH")?;
        let fetched = read(
            Command::new(zig)
                .args(["fetch", url])
                .env("ZIG_GLOBAL_CACHE_DIR", cache),
        )
        .with_context(|| {
            format!(
                "Zig could not download {url}, which the terminal library needs. \
                 Run desktop/prepare-sdk again when that address answers"
            )
        })?;
        ensure!(
            fetched.trim() == hash,
            "{url} is Zig package {}, not the pinned {hash}",
            fetched.trim()
        );
        Ok(())
    }
}

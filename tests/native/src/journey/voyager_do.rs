use super::docking_and_keyboard_focus::voyager_caller;
use crate::native::{Native, bound_terminal, now_millis};
use crate::sandbox::COMMAND;
use anyhow::{Context as _, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::cell::Cell;
use voyager_contract::Layout;

const RUN: &str = "\"$0\" do \"$1\" \"$2\"; echo \"exit=$?\"";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Called {
    pub(super) family: String,
    pub(super) request: Value,
    pub(super) reply: Value,
    pub(super) exit: i32,
    pub(super) sent_at_ms: u64,
    pub(super) round_trip_ms: u64,
}

impl Called {
    pub(super) fn answer(&self) -> &Value {
        &self.reply["reply"]
    }

    pub(super) fn message(&self) -> &str {
        self.answer()["message"].as_str().unwrap_or_default()
    }

    pub(super) fn status(&self) -> Option<&str> {
        self.answer()["status"].as_str()
    }

    pub(super) fn applied(&self) -> bool {
        self.status() == Some("applied") && self.exit == 0
    }

    pub(super) fn refused_because(&self, reason: &str) -> bool {
        self.status() == Some("refused") && self.exit == 1 && self.message().contains(reason)
    }

    pub(super) fn version(&self) -> &Value {
        &self.answer()["version"]
    }

    pub(super) fn layout(&self) -> Result<Layout> {
        serde_json::from_value(self.answer()["layout"].clone())
            .context("Voyager's reply holds no contract Layout")
    }
}

pub(super) struct Voyager {
    caller: String,
    journey: &'static str,
    sent: Cell<u64>,
}

impl Voyager {
    pub(super) fn bound(native: &Native, journey: &'static str) -> Result<Self> {
        let terminal = bound_terminal(native).context("voyager.json names no terminal")?;
        Ok(Self {
            caller: voyager_caller(&terminal),
            journey,
            sent: Cell::new(0),
        })
    }

    pub(super) fn call(&self, native: &Native, family: &str, request: Value) -> Result<Called> {
        let line = request.to_string();
        let sent_at_ms = now_millis();
        let printed = native.system.execute(
            "env",
            &[&self.caller, "sh", "-c", RUN, COMMAND, family, &line],
            None,
        )?;
        let round_trip_ms = now_millis().saturating_sub(sent_at_ms);
        let (body, last) = printed.rsplit_once('\n').unwrap_or(("", printed.as_str()));
        let exit = last
            .strip_prefix("exit=")
            .and_then(|code| code.trim().parse().ok())
            .context("voyager do printed no exit code")?;
        ensure!(
            !body.trim().is_empty(),
            "voyager do {family} printed no reply and exited {exit}"
        );
        Ok(Called {
            family: family.into(),
            request,
            reply: serde_json::from_str(body)
                .context("voyager do printed a reply that is not JSON")?,
            exit,
            sent_at_ms,
            round_trip_ms,
        })
    }

    pub(super) fn workspace(
        &self,
        native: &Native,
        version: &Value,
        action: Value,
    ) -> Result<Called> {
        let sent = self.sent.get() + 1;
        self.sent.set(sent);
        self.call(
            native,
            "workspace",
            json!({"requestId":format!("{}-{sent}", self.journey),"expectedVersion":version,"action":action}),
        )
    }

    pub(super) fn inspect(&self, native: &Native) -> Result<Called> {
        self.workspace(native, &json!("0"), json!({"operation":"inspect"}))
    }
}

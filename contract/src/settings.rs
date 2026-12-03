use schemars::{JsonSchema, Schema, generate::SchemaSettings};
use serde::{Deserialize, Serialize};

pub const CHANGED: &str = "settings.json changed since Settings opened; showing the new version";
pub const BROKEN: &str = "settings.json has an error: fix it first";

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(
    description = "VoyagerShell's settings. A missing file or key means the default, and the app never writes defaults out."
)]
pub struct Settings {
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    #[schemars(description = "The schema that editors use to check this file.")]
    pub schema: Option<String>,
    #[serde(default, skip_serializing_if = "VoyagerSettings::is_empty")]
    #[schemars(description = "Settings for Voyager, the app's own agent.")]
    pub voyager: VoyagerSettings,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VoyagerSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "The agent Voyager runs on: claude or codex. It takes effect at Voyager's next start. Without it, the kind of the voyager entry in launches.json decides, and then Claude."
    )]
    pub agent: Option<VoyagerAgent>,
}

impl VoyagerSettings {
    fn is_empty(&self) -> bool {
        self.agent.is_none()
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VoyagerAgent {
    Claude,
    Codex,
}

impl VoyagerAgent {
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunningOn {
    pub agent: Option<VoyagerAgent>,
    pub running: bool,
}

impl RunningOn {
    pub fn line(self, chosen: VoyagerAgent) -> String {
        match (self.agent, self.running) {
            (Some(running), true) if running == chosen => {
                format!("Voyager is running on {}.", running.name())
            }
            (Some(running), true) => format!(
                "Voyager is still running on {}. Restart Voyager to switch to {}, and {} picks up from this conversation.",
                running.name(),
                chosen.name(),
                chosen.name()
            ),
            _ => "Voyager is not running.".into(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct View {
    pub revision: String,
    pub settings: Settings,
    pub agent: VoyagerAgent,
    pub error: Option<String>,
    pub path: String,
    pub running_on: RunningOn,
    pub status: String,
}

pub fn schema() -> Schema {
    SchemaSettings::draft07()
        .into_generator()
        .into_root_schema_for::<Settings>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use VoyagerAgent::{Claude, Codex};

    fn on(agent: Option<VoyagerAgent>, running: bool) -> RunningOn {
        RunningOn { agent, running }
    }

    #[test]
    fn the_running_on_line_names_the_running_agent_and_the_switch() {
        assert_eq!(
            on(Some(Claude), true).line(Claude),
            "Voyager is running on Claude."
        );
        assert_eq!(
            on(Some(Codex), true).line(Codex),
            "Voyager is running on Codex."
        );
        assert_eq!(
            on(Some(Claude), true).line(Codex),
            "Voyager is still running on Claude. Restart Voyager to switch to Codex, and Codex picks up from this conversation."
        );
        assert_eq!(
            on(Some(Codex), true).line(Claude),
            "Voyager is still running on Codex. Restart Voyager to switch to Claude, and Claude picks up from this conversation."
        );
        assert_eq!(
            on(Some(Codex), false).line(Claude),
            "Voyager is not running."
        );
        assert_eq!(on(None, false).line(Codex), "Voyager is not running.");
    }

    #[test]
    fn an_empty_file_and_an_unknown_key_parse_as_written() {
        assert_eq!(
            serde_json::from_str::<Settings>("{}").unwrap(),
            Settings::default()
        );
        assert_eq!(serde_json::to_string(&Settings::default()).unwrap(), "{}");
        let chosen: Settings = serde_json::from_str(
            r#"{"$schema":"settings.schema.json","voyager":{"agent":"codex"}}"#,
        )
        .unwrap();
        assert_eq!(chosen.voyager.agent, Some(Codex));
        assert!(serde_json::from_str::<Settings>(r#"{"voyager":{"agnet":"codex"}}"#).is_err());
        assert!(serde_json::from_str::<Settings>(r#"{"voyager":{"agent":"gemini"}}"#).is_err());
    }
}

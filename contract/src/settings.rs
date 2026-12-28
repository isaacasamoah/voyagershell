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
    #[serde(default, skip_serializing_if = "VoiceSettings::is_empty")]
    #[schemars(
        description = "Settings for voice. A VOYAGER_VOICE_ or VOYAGER_OMNI_ variable, where one is named below, wins over its key while it is set."
    )]
    pub voice: VoiceSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "Keeps the avatar still, as the system's reduced motion setting does. It takes effect at the app's next start. VOYAGER_REDUCED_MOTION, when set, turns it on."
    )]
    pub reduced_motion: Option<bool>,
}

fn unformatted_integer(schema: &mut Schema) {
    schema.remove("format");
    schema.insert("maximum".into(), serde_json::json!(u32::MAX));
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VoiceSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "Whether the microphone stays open while Voyager speaks, so that speech stops it. Without it, auto, which is open only with headphones. A change applies while the app runs. VOYAGER_VOICE_TALK_OVER wins."
    )]
    pub talk_over: Option<TalkOver>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "The voice Voyager speaks with. Without it, female. It takes effect at the app's next start."
    )]
    pub speaker: Option<SpokenVoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "The number of the voice model's layers to run on the GPU. Without it, 0. It takes effect at the app's next start. VOYAGER_OMNI_GPU_LAYERS wins.",
        transform = unformatted_integer
    )]
    pub gpu_layers: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "The llama.cpp server that runs the voice engine. A relative path starts in this file's folder, and a leading ~/ is the home folder. Without it, llama-server in the engine folder. It takes effect at the app's next start. VOYAGER_OMNI_SERVER wins."
    )]
    pub server: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "The folder that holds the voice engine and its model. A relative path starts in this file's folder, and a leading ~/ is the home folder. Without it, voyager/voice/omni in the cache folder. It takes effect at the app's next start. VOYAGER_OMNI_DIR wins."
    )]
    pub engine_folder: Option<String>,
}

impl VoiceSettings {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum TalkOver {
    #[default]
    Auto,
    On,
    Off,
}

impl TalkOver {
    pub fn keeps_microphone_open(self, headphones: impl FnOnce() -> bool) -> bool {
        match self {
            Self::On => true,
            Self::Off => false,
            Self::Auto => headphones(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SpokenVoice {
    #[default]
    Female,
    Male,
}

impl SpokenVoice {
    pub fn name(self) -> &'static str {
        match self {
            Self::Female => "female",
            Self::Male => "male",
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VoyagerSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "The id of the agent Voyager runs on, one of the choices Settings shows. It takes effect at Voyager's next start. Without it, the kind of the voyager entry in launches.json decides, and then the default agent."
    )]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "The file that says who Voyager is and how it talks, at most 6000 characters. A relative path starts in this file's folder. Without it, voyager.md. An edit applies from the next message from the app."
    )]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "The file that says how Voyager answers out loud, at most 2000 characters. A relative path starts in this file's folder. Without it, voice.md. An edit applies from the next message from the app."
    )]
    pub voice_prompt: Option<String>,
}

impl VoyagerSettings {
    fn is_empty(&self) -> bool {
        self.agent.is_none() && self.prompt.is_none() && self.voice_prompt.is_none()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunningOn {
    pub agent: Option<Choice>,
    pub running: bool,
}

impl RunningOn {
    pub fn line(&self, chosen: &Choice) -> String {
        match (&self.agent, self.running) {
            (Some(running), true) if running.id == chosen.id => {
                format!("Voyager is running on {}.", running.name)
            }
            (Some(running), true) => format!(
                "Voyager is still running on {}. Restart Voyager to switch to {}, and {} picks up from this conversation.",
                running.name, chosen.name, chosen.name
            ),
            _ => "Voyager is not running.".into(),
        }
    }
}

pub const RESTART_BUTTON: &str = "Restart Voyager after this turn";
pub const RESTART_CANCEL: &str = "Cancel restart";
pub const RESTART_WAITING: &str = "Restart waits for Voyager's turn to end.";
pub const RESTART_STOPPING: &str = "Restart is stopping Voyager.";
pub const RESTART_REFUSED: &str =
    "Restart refused: Voyager's terminal now runs another program. Nothing was stopped.";
pub const RESTART_UNREAD: &str =
    "Restart not confirmed: the app got no answer. Nothing was stopped.";

pub fn restart_starting(agent: &str) -> String {
    format!("Restart is starting Voyager on {agent}.")
}

pub fn restart_unstopped(program: &str) -> String {
    format!("Restart not confirmed: the app still reports {program} running. Nothing was started.")
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RestartPhase {
    Waiting,
    Stopping,
    Starting,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Restart {
    pub button: String,
    pub phase: Option<RestartPhase>,
    pub line: Option<String>,
    pub cancel: Option<String>,
}

impl Restart {
    pub fn waiting() -> Self {
        Self {
            cancel: Some(RESTART_CANCEL.into()),
            ..Self::pending(RestartPhase::Waiting, RESTART_WAITING.into())
        }
    }

    pub fn stopping() -> Self {
        Self::pending(RestartPhase::Stopping, RESTART_STOPPING.into())
    }

    pub fn starting(agent: &str) -> Self {
        Self::pending(RestartPhase::Starting, restart_starting(agent))
    }

    pub fn settled(line: Option<String>) -> Self {
        Self {
            button: RESTART_BUTTON.into(),
            phase: None,
            line,
            cancel: None,
        }
    }

    fn pending(phase: RestartPhase, line: String) -> Self {
        Self {
            phase: Some(phase),
            ..Self::settled(Some(line))
        }
    }
}

impl Default for Restart {
    fn default() -> Self {
        Self::settled(None)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct View {
    pub revision: String,
    pub settings: Settings,
    pub agent: String,
    pub choices: Vec<Choice>,
    pub error: Option<String>,
    pub path: String,
    pub running_on: RunningOn,
    pub status: String,
    pub restart: Restart,
}

pub fn schema() -> Schema {
    SchemaSettings::draft07()
        .into_generator()
        .into_root_schema_for::<Settings>()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(id: &str) -> Choice {
        Choice {
            id: id.into(),
            name: id.to_uppercase(),
        }
    }

    fn on(agent: Option<&str>, running: bool) -> RunningOn {
        RunningOn {
            agent: agent.map(choice),
            running,
        }
    }

    #[test]
    fn the_running_on_line_names_the_running_agent_and_the_switch() {
        let (one, two) = (choice("one"), choice("two"));
        assert_eq!(
            on(Some("one"), true).line(&one),
            "Voyager is running on ONE."
        );
        assert_eq!(
            on(Some("one"), true).line(&two),
            "Voyager is still running on ONE. Restart Voyager to switch to TWO, and TWO picks up from this conversation."
        );
        assert_eq!(on(Some("two"), false).line(&one), "Voyager is not running.");
        assert_eq!(on(None, false).line(&two), "Voyager is not running.");
    }

    #[test]
    fn a_pending_restart_shows_its_phase_line_and_only_the_wait_offers_cancel() {
        let waiting = Restart::waiting();
        assert_eq!(waiting.phase, Some(RestartPhase::Waiting));
        assert_eq!(waiting.line.as_deref(), Some(RESTART_WAITING));
        assert_eq!(waiting.cancel.as_deref(), Some(RESTART_CANCEL));
        let stopping = Restart::stopping();
        assert_eq!(stopping.phase, Some(RestartPhase::Stopping));
        assert_eq!(stopping.line.as_deref(), Some(RESTART_STOPPING));
        assert_eq!(stopping.cancel, None);
        let starting = Restart::starting("TWO");
        assert_eq!(starting.phase, Some(RestartPhase::Starting));
        assert_eq!(starting.line, Some(restart_starting("TWO")));
        assert!(starting.line.is_some_and(|line| line.contains("TWO")));
        assert_eq!(starting.cancel, None);
    }

    #[test]
    fn a_settled_restart_keeps_the_button_and_shows_only_its_result_line() {
        assert_eq!(
            Restart::default(),
            Restart {
                button: RESTART_BUTTON.into(),
                phase: None,
                line: None,
                cancel: None,
            }
        );
        let refused = Restart::settled(Some(RESTART_REFUSED.into()));
        assert_eq!(refused.phase, None);
        assert_eq!(refused.line.as_deref(), Some(RESTART_REFUSED));
        assert_eq!(refused.cancel, None);
        for pending in [
            Restart::waiting(),
            Restart::stopping(),
            Restart::starting("TWO"),
        ] {
            assert_eq!(pending.button, RESTART_BUTTON);
        }
        assert!(restart_unstopped("a-program").contains("a-program"));
    }

    #[test]
    fn an_empty_file_and_an_unknown_key_parse_as_written() {
        assert_eq!(
            serde_json::from_str::<Settings>("{}").unwrap(),
            Settings::default()
        );
        assert_eq!(serde_json::to_string(&Settings::default()).unwrap(), "{}");
        let chosen: Settings =
            serde_json::from_str(r#"{"$schema":"settings.schema.json","voyager":{"agent":"one"}}"#)
                .unwrap();
        assert_eq!(chosen.voyager.agent.as_deref(), Some("one"));
        assert!(serde_json::from_str::<Settings>(r#"{"voyager":{"agnet":"one"}}"#).is_err());
    }
}

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};
use voyager_contract::settings::{Settings, SpokenVoice, TalkOver};

pub const TALK_OVER_VARIABLE: &str = "VOYAGER_VOICE_TALK_OVER";
pub const REDUCED_MOTION_VARIABLE: &str = "VOYAGER_REDUCED_MOTION";
pub const GPU_LAYERS_VARIABLE: &str = "VOYAGER_OMNI_GPU_LAYERS";
pub const SERVER_VARIABLE: &str = "VOYAGER_OMNI_SERVER";
pub const DIRECTORY_VARIABLE: &str = "VOYAGER_OMNI_DIR";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Overrides {
    talk_over: Option<TalkOver>,
    gpu_layers: Option<u32>,
    server: Option<PathBuf>,
    engine_folder: Option<PathBuf>,
    reduced_motion: Option<bool>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Choices {
    pub talk_over: TalkOver,
    pub speaker: SpokenVoice,
    pub gpu_layers: u32,
    pub server: Option<Configured>,
    pub engine_folder: Option<Configured>,
    pub reduced_motion: bool,
}

pub type Configured = (PathBuf, &'static str);

fn in_file(written: &str, folder: &Path, home: Option<&Path>) -> PathBuf {
    match (written.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => folder.join(written),
    }
}

fn talk_over(value: &str) -> Option<TalkOver> {
    match value.to_ascii_lowercase().as_str() {
        "auto" => Some(TalkOver::Auto),
        "on" => Some(TalkOver::On),
        "off" => Some(TalkOver::Off),
        _ => None,
    }
}

impl Overrides {
    pub fn from_environment() -> Self {
        Self::read(|name| std::env::var_os(name))
    }

    pub fn read(variable: impl Fn(&str) -> Option<OsString>) -> Self {
        Self {
            talk_over: variable(TALK_OVER_VARIABLE).map(|value| {
                let value = value.to_string_lossy();
                talk_over(&value).unwrap_or_else(|| {
                    eprintln!("{TALK_OVER_VARIABLE} is '{value}'; using auto");
                    TalkOver::Auto
                })
            }),
            gpu_layers: variable(GPU_LAYERS_VARIABLE)
                .map(|value| value.to_str().and_then(|v| v.parse().ok()).unwrap_or(0)),
            server: variable(SERVER_VARIABLE).map(PathBuf::from),
            engine_folder: variable(DIRECTORY_VARIABLE).map(PathBuf::from),
            reduced_motion: variable(REDUCED_MOTION_VARIABLE).map(|_| true),
        }
    }

    pub(super) fn talk_over(&self, settings: &Settings) -> TalkOver {
        self.talk_over
            .or(settings.voice.talk_over)
            .unwrap_or_default()
    }

    pub(super) fn resolve(&self, settings: &Settings, folder: &Path) -> Choices {
        let voice = &settings.voice;
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let chosen = |set: &Option<PathBuf>,
                      variable: &'static str,
                      written: &Option<String>,
                      key: &'static str| {
            set.clone().map(|path| (path, variable)).or_else(|| {
                written
                    .as_deref()
                    .map(|path| (in_file(path, folder, home.as_deref()), key))
            })
        };
        Choices {
            talk_over: self.talk_over(settings),
            speaker: voice.speaker.unwrap_or_default(),
            gpu_layers: self.gpu_layers.or(voice.gpu_layers).unwrap_or(0),
            server: chosen(
                &self.server,
                SERVER_VARIABLE,
                &voice.server,
                "voice.server in settings.json",
            ),
            engine_folder: chosen(
                &self.engine_folder,
                DIRECTORY_VARIABLE,
                &voice.engine_folder,
                "voice.engineFolder in settings.json",
            ),
            reduced_motion: self
                .reduced_motion
                .or(settings.reduced_motion)
                .unwrap_or(false),
        }
    }
}

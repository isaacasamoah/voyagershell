use crate::Context;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Frame {
    #[schemars(transform = number)]
    pub sequence: u64,
    pub window: Window,
    pub dock: Context,
    #[serde(rename = "dockFocus", default, skip_serializing_if = "Option::is_none")]
    pub dock_focus: Option<Context>,
    pub prepared: bool,
    pub elements: Vec<Element>,
    pub ambiguous: Vec<Element>,
}

fn number(schema: &mut schemars::Schema) {
    schema.remove("format");
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Window {
    #[schemars(transform = number)]
    pub width: f32,
    #[schemars(transform = number)]
    pub height: f32,
    #[schemars(transform = number)]
    pub scale: f32,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Element {
    pub role: Role,
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub bounds: Rect,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Rect {
    #[schemars(transform = number)]
    pub x: f32,
    #[schemars(transform = number)]
    pub y: f32,
    #[schemars(transform = number)]
    pub width: f32,
    #[schemars(transform = number)]
    pub height: f32,
}

macro_rules! roles {
    ($($variant:ident => $name:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, Ord, PartialEq, PartialOrd, Serialize)]
        pub enum Role {
            $(#[serde(rename = $name)] $variant),+
        }

        impl Role {
            pub const NAMES: &'static [&'static str] = &[$($name),+];

            pub fn parse(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

roles! {
    VoyageName => "voyage-name",
    FleetName => "fleet-name",
    VesselName => "vessel-name",
    PortalName => "portal-name",
    Terminal => "terminal",
    SplitRight => "split-right",
    SplitBottom => "split-bottom",
    SidebarToggle => "sidebar-toggle",
    CreateAgents => "create-agents",
    CreateManifest => "create-manifest",
    ManifestState => "manifest-state",
    ManifestAction => "manifest-action",
    CreateWorker => "create-worker",
    CreateVoyage => "create-voyage",
    CreateFleet => "create-fleet",
    NameEditor => "name-editor",
    Avatar => "avatar",
    CloseVoyage => "close-voyage",
    RecentVoyages => "recent-voyages",
    ReopenVoyage => "reopen-voyage",
    SaveLayout => "save-layout",
    LoadLayout => "load-layout",
    VoyageCloseEntry => "voyage-close-entry",
    VoyageCloseCancel => "voyage-close-cancel",
    VoyageCloseConfirm => "voyage-close-confirm",
    VoyageCloseStatus => "voyage-close-status",
    HomeNavigation => "home-navigation",
    StopSession => "stop-session",
    StopSessionConfirm => "stop-session-confirm",
    Settings => "settings",
    SettingsSection => "settings-section",
    SettingsAgent => "settings-agent",
    SettingsStatus => "settings-status",
    SettingsRestart => "settings-restart",
    SettingsRestartLine => "settings-restart-line",
    SettingsRestartCancel => "settings-restart-cancel",
    SettingsError => "settings-error",
    SettingsPath => "settings-path",
    TogglePortals => "toggle-portals",
    ClosePanel => "close-panel",
    HiddenPanels => "hidden-panels",
    ReopenPlacement => "reopen-placement",
    WorkspaceDock => "workspace-dock",
    PortalArea => "portal-area",
    ChatToggle => "chat-toggle",
    ChatComposer => "chat-composer",
    ChatSend => "chat-send",
    ChatMessages => "chat-messages",
    ChatMessage => "chat-message",
    ChatStatus => "chat-status",
    ChatError => "chat-error",
    VoiceControl => "voice-control",
    WorkspaceStatus => "workspace-status",
    StatusRow => "status-row",
    HostStatus => "host-status",
    WorkspaceRefresh => "workspace-refresh",
    SplitDivider => "split-divider",
    MaximizePanel => "maximize-panel",
    FocusedVessel => "focused-vessel",
    MovePreview => "move-preview",
    ProfileUpdate => "profile-update",
    RestartOffer => "restart-offer",
    RestartNow => "restart-now",
    RestartLater => "restart-later",
    WindowMinimize => "window-minimize",
    WindowMaximize => "window-maximize",
    WindowClose => "window-close",
    WindowDrag => "window-drag",
    FleetDrop => "fleet-drop",
    AgentsRow => "agents-row",
    AgentsGroup => "agents-group",
    NewWorktree => "new-worktree",
    RemoveWorktree => "remove-worktree",
    WorktreeConfirm => "worktree-confirm",
    WorktreeCancel => "worktree-cancel",
    WorktreeStatus => "worktree-status",
}

#[cfg(test)]
mod tests {
    use super::{Element, Frame, Rect, Role, Window};
    use crate::Context;
    use schemars::generate::SchemaSettings;

    fn written() -> Frame {
        let bounds = Rect {
            x: 12.0,
            y: 40.0,
            width: 180.0,
            height: 28.0,
        };
        Frame {
            sequence: 12,
            window: Window {
                width: 1450.0,
                height: 940.0,
                scale: 2.0,
            },
            dock: Context::Workspace,
            dock_focus: Some(Context::Workspace),
            prepared: true,
            elements: vec![Element {
                role: Role::CreateFleet,
                key: "voyage-1".into(),
                label: Some("Voyager".into()),
                bounds,
            }],
            ambiguous: vec![Element {
                role: Role::CreateFleet,
                key: "voyage-2".into(),
                label: None,
                bounds,
            }],
        }
    }

    #[test]
    fn the_generated_frame_schema_is_the_shape_the_app_writes() {
        let generated: serde_json::Value =
            serde_json::from_str(include_str!("../generated/inspectionFrame.schema.json")).unwrap();
        let schema = SchemaSettings::draft07()
            .into_generator()
            .into_root_schema_for::<Frame>();
        assert_eq!(serde_json::to_value(schema).unwrap(), generated);
        let frame = serde_json::to_value(written()).unwrap();
        let declared = generated["properties"].as_object().unwrap();
        for key in frame.as_object().unwrap().keys() {
            assert!(declared.contains_key(key), "{key}");
        }
        assert_eq!(serde_json::from_value::<Frame>(frame).unwrap(), written());
    }
}

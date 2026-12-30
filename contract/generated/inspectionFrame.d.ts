export type Role =
  | "voyage-name"
  | "fleet-name"
  | "vessel-name"
  | "portal-name"
  | "terminal"
  | "split-right"
  | "split-bottom"
  | "sidebar-toggle"
  | "create-agents"
  | "create-manifest"
  | "manifest-state"
  | "manifest-action"
  | "create-worker"
  | "create-voyage"
  | "create-fleet"
  | "name-editor"
  | "avatar"
  | "close-voyage"
  | "recent-voyages"
  | "reopen-voyage"
  | "save-layout"
  | "load-layout"
  | "voyage-close-entry"
  | "voyage-close-cancel"
  | "voyage-close-confirm"
  | "voyage-close-status"
  | "home-navigation"
  | "stop-session"
  | "stop-session-confirm"
  | "settings"
  | "settings-section"
  | "settings-agent"
  | "settings-status"
  | "settings-restart"
  | "settings-restart-line"
  | "settings-restart-cancel"
  | "settings-error"
  | "settings-path"
  | "toggle-portals"
  | "close-panel"
  | "hidden-panels"
  | "reopen-placement"
  | "workspace-dock"
  | "portal-area"
  | "chat-toggle"
  | "chat-composer"
  | "chat-send"
  | "chat-messages"
  | "chat-message"
  | "chat-status"
  | "chat-error"
  | "voice-control"
  | "workspace-status"
  | "status-row"
  | "host-status"
  | "workspace-refresh"
  | "split-divider"
  | "maximize-panel"
  | "focused-vessel"
  | "move-preview"
  | "profile-update"
  | "restart-offer"
  | "restart-now"
  | "restart-later"
  | "window-minimize"
  | "window-maximize"
  | "window-close"
  | "window-drag"
  | "fleet-drop"
  | "agents-row"
  | "agents-group"
  | "new-worktree"
  | "remove-worktree"
  | "worktree-confirm"
  | "worktree-cancel"
  | "worktree-status"
  | "vessel-part"
  | "vessel-problem"
  | "vessel-reload";
export type Context =
  | {
      kind: "workspace";
    }
  | {
      id: string;
      kind: "voyage";
    }
  | {
      id: string;
      kind: "fleet";
    }
  | {
      id: string;
      kind: "vessel";
    }
  | {
      id: string;
      kind: "portal";
    };

export interface Frame {
  ambiguous: Element[];
  dock: Context;
  dockFocus?: Context | null;
  elements: Element[];
  prepared: boolean;
  sequence: number;
  window: Window;
  [k: string]: unknown;
}
export interface Element {
  bounds: Rect;
  key: string;
  label?: string | null;
  role: Role;
  [k: string]: unknown;
}
export interface Rect {
  height: number;
  width: number;
  x: number;
  y: number;
  [k: string]: unknown;
}
export interface Window {
  height: number;
  scale: number;
  width: number;
  [k: string]: unknown;
}

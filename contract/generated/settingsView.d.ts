export type VoyagerAgent = "claude" | "codex";

export interface View {
  agent: VoyagerAgent;
  error?: string | null;
  path: string;
  revision: string;
  runningOn: RunningOn;
  settings: Settings;
  status: string;
}
export interface RunningOn {
  agent?: VoyagerAgent | null;
  running: boolean;
}
/**
 * VoyagerShell's settings. A missing file or key means the default, and the app never writes defaults out.
 */
export interface Settings {
  /**
   * The schema that editors use to check this file.
   */
  $schema?: string | null;
  /**
   * Settings for Voyager, the app's own agent.
   */
  voyager?: VoyagerSettings;
}
export interface VoyagerSettings {
  /**
   * The agent Voyager runs on: claude or codex. It takes effect at Voyager's next start. Without it, the kind of the voyager entry in launches.json decides, and then Claude.
   */
  agent?: VoyagerAgent | null;
}

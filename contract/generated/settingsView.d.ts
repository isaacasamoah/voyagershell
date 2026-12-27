export type RestartPhase = "waiting" | "stopping" | "starting";

export interface View {
  agent: string;
  choices: Choice[];
  error?: string | null;
  path: string;
  restart: Restart;
  revision: string;
  runningOn: RunningOn;
  settings: Settings;
  status: string;
}
export interface Choice {
  id: string;
  name: string;
}
export interface Restart {
  button: string;
  cancel?: string | null;
  line?: string | null;
  phase?: RestartPhase | null;
}
export interface RunningOn {
  agent?: Choice | null;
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
   * The id of the agent Voyager runs on, one of the choices Settings shows. It takes effect at Voyager's next start. Without it, the kind of the voyager entry in launches.json decides, and then the default agent.
   */
  agent?: string | null;
  /**
   * The file that says who Voyager is and how it talks, at most 6000 characters. A relative path starts in this file's folder. Without it, voyager.md. An edit applies from the next message from the app.
   */
  prompt?: string | null;
  /**
   * The file that says how Voyager answers out loud, at most 2000 characters. A relative path starts in this file's folder. Without it, voice.md. An edit applies from the next message from the app.
   */
  voicePrompt?: string | null;
}

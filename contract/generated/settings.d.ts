/**
 * VoyagerShell's settings. A missing file or key means the default, and the app never writes defaults out.
 */
export interface Settings {
  /**
   * The schema that editors use to check this file.
   */
  $schema?: string | null;
  /**
   * The orchestration file VoyagerShell reads, such as a copy kept with your own setup. A relative path starts from the profile folder. Without it, orchestration.toml in the profile folder.
   */
  orchestrationFile?: string | null;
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
}

export type RestartPhase = "waiting" | "stopping" | "starting";
export type SpokenVoice = "female" | "male";
export type TalkOver = "auto" | "on" | "off";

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
   * Keeps the avatar still, as the system's reduced motion setting does. It takes effect at the app's next start. VOYAGER_REDUCED_MOTION, when set, turns it on.
   */
  reducedMotion?: boolean | null;
  /**
   * Settings for voice. A VOYAGER_VOICE_ or VOYAGER_OMNI_ variable, where one is named below, wins over its key while it is set.
   */
  voice?: VoiceSettings;
  /**
   * Settings for Voyager, the app's own agent.
   */
  voyager?: VoyagerSettings;
}
export interface VoiceSettings {
  /**
   * The folder that holds the voice engine and its model. A relative path starts in this file's folder, and a leading ~/ is the home folder. Without it, voyager/voice/omni in the cache folder. It takes effect at the app's next start. VOYAGER_OMNI_DIR wins.
   */
  engineFolder?: string | null;
  /**
   * The number of the voice model's layers to run on the GPU. Without it, 0. It takes effect at the app's next start. VOYAGER_OMNI_GPU_LAYERS wins.
   */
  gpuLayers?: number | null;
  /**
   * The llama.cpp server that runs the voice engine. A relative path starts in this file's folder, and a leading ~/ is the home folder. Without it, llama-server in the engine folder. It takes effect at the app's next start. VOYAGER_OMNI_SERVER wins.
   */
  server?: string | null;
  /**
   * The voice Voyager speaks with. Without it, female. It takes effect at the app's next start.
   */
  speaker?: SpokenVoice | null;
  /**
   * Whether the microphone stays open while Voyager speaks, so that speech stops it. Without it, auto, which is open only with headphones. A change applies while the app runs. VOYAGER_VOICE_TALK_OVER wins.
   */
  talkOver?: TalkOver | null;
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

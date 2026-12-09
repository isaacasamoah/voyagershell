export type Role = "user" | "assistant";
export type Phase = "idle" | "working";

export interface Snapshot {
  error?: string | null;
  messages: Message[];
  omitted: string;
  phase: Phase;
  version: string;
}
export interface Message {
  id: string;
  role: Role;
  text: string;
}

import { workspaceObservation as validateObservation } from "./validate.js";
import type { Layout } from "../../contract/generated/response";
import type { WorkspaceObservation } from "../../contract/generated/workspaceObservation";

export type ShownBranches = Map<string | null, string>;

export function observed(
  raw: string,
  version: string,
  active: string | null,
  layout: Layout | null,
): WorkspaceObservation | null {
  const value: unknown = JSON.parse(raw);
  if (!validateObservation(value)) throw Error("Invalid workspace observation");
  if (value.version !== version || value.active !== active) return null;
  if (
    value.panels.some(
      (panel) =>
        !layout?.vessels.some(
          (content) =>
            content.id === panel.vesselId &&
            (content.backend || null) === panel.backend,
        ),
    )
  )
    throw Error("Workspace observation belongs to different content");
  return value;
}

export function branchText(observation: WorkspaceObservation | null): string {
  const branch = observation?.branch;
  return branch?.kind === "named"
    ? branch.name
    : branch?.kind === "detached"
      ? "Detached HEAD"
      : "Branch unavailable";
}

export function branchLabel(
  shown: ShownBranches,
  active: string | null,
): string {
  return shown.get(active) ?? "Reading branch";
}

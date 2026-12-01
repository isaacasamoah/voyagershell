import { workspaceObservation as validateObservation } from "./validate.js";
import type { Layout } from "../../contract/generated/response";
import type { WorkspaceObservation } from "../../contract/generated/workspaceObservation";

export type ShownBranch = { active: string | null; label: string };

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

export function shownBranch(
  observation: WorkspaceObservation | null,
  active: string | null,
): ShownBranch {
  const branch = observation?.branch;
  const label =
    branch?.kind === "named"
      ? branch.name
      : branch?.kind === "detached"
        ? "Detached HEAD"
        : "Branch unavailable";
  return { active, label };
}

export function branchLabel(
  shown: ShownBranch | null,
  active: string | null,
): string {
  return shown && shown.active === active ? shown.label : "Reading branch";
}

import { workspaceObservation as validateObservation } from "./validate.js";
export function observed(raw, version, active, layout) {
  const value = JSON.parse(raw);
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
export function branchText(observation) {
  const branch = observation?.branch;
  return branch?.kind === "named"
    ? branch.name
    : branch?.kind === "detached"
      ? "Detached HEAD"
      : "Branch unavailable";
}
export function branchLabel(shown, active) {
  return shown.get(active) ?? "Reading branch";
}

import { TerminalState } from "voyager_native";
import { invoke, openTerminal } from "./workspace.js";
import { errorMessage } from "./status.js";
import { openOrRetry, reopens, terminalStatus } from "./terminal-open.js";
import { shownPanels, terminalBacked } from "./panels.js";
import type { AsyncContext } from "gpui-kit";
import type { Vessel } from "../../contract/generated/response";
import type { TerminalResponse } from "../../contract/generated/terminalResponse";
import type { Opening } from "./terminal-open.js";
import type { CanvasSurface } from "./canvas-surface.js";

type Host = Pick<
  CanvasSurface,
  "acceptSnapshot" | "fresh" | "layout" | "prepare" | "status" | "version"
>;

export class TerminalViews {
  terminals = new Map<string, TerminalState>();
  openings = new Map<string, Opening>();
  created: ReadonlySet<string> = new Set();

  constructor(private canvas: Host) {}

  async prepare(
    task: AsyncContext,
    existingOnly = false,
    retry: Set<string> = new Set(),
    allowed: Set<string> = new Set(),
  ): Promise<void> {
    const layout = this.canvas.layout;
    if (!layout) throw Error("Workspace snapshot is unavailable.");
    for (const id of this.created) allowed.add(id);
    const errors: string[] = [];
    const visited = new Set<string>();
    for (const vessel of shownPanels(layout)) {
      visited.add(vessel.vessel);
      const content = layout.vessels.find((item) => item.id === vessel.vessel);
      if (!content || !terminalBacked(content.typeId)) continue;
      const opening = this.openings.get(vessel.vessel);
      if (allowed.has(vessel.vessel) && reopens(content, opening)) {
        this.openings.delete(vessel.vessel);
        this.terminals.delete(vessel.vessel);
      }
      if (
        content?.backend &&
        !content.startPending &&
        this.openings.get(vessel.vessel)?.status === "unbound"
      )
        this.openings.delete(vessel.vessel);
      if (
        existingOnly &&
        (!content?.backend || content.startPending) &&
        !retry.has(vessel.vessel) &&
        !allowed.has(vessel.vessel)
      ) {
        if (!this.openings.has(vessel.vessel))
          this.openings.set(vessel.vessel, { status: "unbound" });
        continue;
      }
      if (this.openings.has(vessel.vessel)) continue;
      this.openings.set(vessel.vessel, {
        status: "pending",
        intent: content.shellIntent,
      });
      let opened: TerminalResponse;
      try {
        opened = await openOrRetry(
          () => openTerminal(vessel.vessel, this.canvas.version),
          async () => {
            const current = await invoke(
              { operation: "inspect" },
              this.canvas.version,
            );
            this.canvas.acceptSnapshot(current, task);
            const usable = current.status === "applied" && current.fresh;
            return usable ? this.canvas.layout : null;
          },
          content,
        );
      } catch (error) {
        this.openings.set(vessel.vessel, {
          status: "uncertain",
          message: errorMessage(error),
          intent: content.shellIntent,
        });
        this.canvas.fresh = false;
        throw error;
      }
      this.openings.set(vessel.vessel, {
        ...opened,
        intent: content.shellIntent,
      });
      if (opened.status === "applied")
        this.terminals.set(vessel.vessel, TerminalState.new(vessel.vessel));
      const current = await invoke(
        { operation: "inspect" },
        this.canvas.version,
      );
      this.canvas.acceptSnapshot(current, task);
      if (current.status !== "applied" || !current.fresh)
        throw Error(
          this.canvas.status ||
            "Workspace refresh is unconfirmed after the terminal request.",
        );
      if (
        opened.status !== "applied" &&
        !(opened.status === "rejected" && opened.reason === "ended")
      )
        errors.push(opened.message || opened.status);
      task.notify();
    }
    if (
      this.canvas.layout &&
      shownPanels(this.canvas.layout).some(
        (panel) => !visited.has(panel.vessel),
      )
    )
      await this.canvas.prepare(task, existingOnly, retry, allowed);
    if (errors.length) throw Error(errors[0]);
  }

  terminalStatus(content: Vessel): string {
    return terminalStatus(content, this.openings.get(content.id));
  }
}

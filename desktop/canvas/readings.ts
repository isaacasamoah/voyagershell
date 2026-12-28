import {
  context_facts,
  reported_activity,
  refresh_activity,
  workspace_observation,
} from "voyager_workspace";
import {
  contextFacts as validateFacts,
  reportedActivity as validateReportedActivity,
} from "./validate.js";
import { errorMessage } from "./status.js";
import { inspectProcesses } from "./processes.js";
import { observed, branchText } from "./observation.js";
import { agentsShown } from "./agents.js";
import { typeLabel } from "./panels.js";
import type { ShownBranches } from "./observation.js";
import type { AsyncContext, Context as UIContext } from "gpui-kit";
import type { Placement } from "../../contract/generated/response";
import type { ProcessInfo } from "../../contract/generated/processResponse";
import type { Projection as ActivityProjection } from "../../contract/generated/reportedActivity";
import type { WorkspaceObservation } from "../../contract/generated/workspaceObservation";
import type { Facts } from "../../contract/generated/contextFacts";
import type { CanvasSurface } from "./canvas-surface.js";

const PROCESS_QUIET_MS = 250;

type ObservationHost = Pick<
  CanvasSurface,
  "activePlacement" | "contentName" | "layout" | "readObservation" | "version"
>;

type ContextHost = Pick<CanvasSurface, "layout" | "version">;

type ProcessHost = Pick<CanvasSurface, "readProcesses" | "version">;

type ActivityHost = Pick<CanvasSurface, "layout" | "readProcesses" | "status">;

export class Observations {
  observation: WorkspaceObservation | null = null;
  branches: ShownBranches = new Map();
  observedPanels: WorkspaceObservation["panels"] = [];
  observationRead = 0;

  constructor(private canvas: ObservationHost) {}

  async readObservation(
    cx: AsyncContext,
  ): Promise<WorkspaceObservation | null> {
    if (!this.canvas.layout) return null;
    const version = this.canvas.version;
    const active = this.canvas.activePlacement()?.id || null;
    const read = ++this.observationRead;
    let result: WorkspaceObservation | null = null;
    try {
      const raw = await workspace_observation(version, active);
      result = observed(raw, version, active, this.canvas.layout);
      if (!result) return null;
    } catch (_) {
      result = null;
    }
    if (
      version !== this.canvas.version ||
      active !== (this.canvas.activePlacement()?.id || null)
    )
      return read === this.observationRead
        ? this.canvas.readObservation(cx)
        : null;
    if (read === this.observationRead) {
      const branch = branchText(result);
      const changed =
        JSON.stringify(result) !== JSON.stringify(this.observation) ||
        branch !== this.branches.get(active) ||
        JSON.stringify(result?.panels || []) !==
          JSON.stringify(this.observedPanels);
      this.observation = result;
      this.observedPanels = result?.panels || [];
      this.branches.set(active, branch);
      if (changed) cx.notify();
    }
    return result;
  }

  contentName(placement: Placement): string {
    return (
      (placement.nameOrigin === "automatic" ? this.observedPanels : [])?.find(
        (panel) => panel.placementId === placement.id,
      )?.effectiveName || placement.name
    );
  }

  panelLabel(placement: Placement): string {
    const observed = this.observedPanels?.find(
      (panel) => panel.placementId === placement.id,
    );
    const content = this.canvas.layout?.vessels.find(
      (item) => item.id === placement.vessel,
    );
    const directory = observed?.directory;
    const path =
      directory && directory.kind !== "unavailable"
        ? directory.path
        : content?.cwd;
    const folder = path
      ?.replace(/[\\/]+$/, "")
      .split(/[\\/]/)
      .pop();
    const program = observed?.program || typeLabel(content?.typeId);
    const name = this.canvas.contentName(placement);
    return [program, folder, name !== folder ? name : null]
      .filter(Boolean)
      .join(" · ");
  }
}

export class ContextReading {
  contextFacts: Facts | null = null;
  contextRead = 0;

  constructor(private canvas: ContextHost) {}

  async readContext(cx: AsyncContext) {
    if (!this.canvas.layout) return;
    const version = this.canvas.version;
    const scope = JSON.stringify(this.canvas.layout.context);
    const read = (this.contextRead = (this.contextRead ?? 0) + 1);
    let facts: Facts | null = null;
    try {
      const value: unknown = JSON.parse(await context_facts());
      if (!validateFacts(value)) throw Error("Invalid context metadata");
      if (
        value.version !== this.canvas.version ||
        JSON.stringify(value.scope) !==
          JSON.stringify(this.canvas.layout.context)
      )
        return;
      facts = value;
    } catch (_) {
      facts = null;
    }
    if (
      read !== this.contextRead ||
      version !== this.canvas.version ||
      scope !== JSON.stringify(this.canvas.layout?.context)
    )
      return;
    if (JSON.stringify(this.contextFacts) !== JSON.stringify(facts)) {
      this.contextFacts = facts;
      cx.notify();
    }
  }
}

export class ProcessReading {
  processes: ProcessInfo[] = [];
  processPending = false;
  processStale = false;
  processError = "Loading agent status";
  private processRead: {
    version: string;
    pending: Promise<ProcessInfo[]>;
  } | null = null;

  constructor(private canvas: ProcessHost) {}

  async readProcesses(cx: AsyncContext) {
    this.processStale = this.processPending;
    if (this.processPending) return;
    const version = this.canvas.version;
    this.processPending = true;
    try {
      const observed = await this.processSnapshot(version);
      if (
        this.canvas.version === version &&
        (this.processError ||
          JSON.stringify(this.processes) !== JSON.stringify(observed))
      ) {
        this.processes = observed;
        this.processError = "";
        cx.notify();
      }
    } catch (error) {
      if (this.canvas.version === version) {
        const message = errorMessage(error);
        if (this.processes.length || this.processError !== message) {
          this.processes = [];
          this.processError = message;
          cx.notify();
        }
      }
    } finally {
      if (this.processStale) await cx.sleep(PROCESS_QUIET_MS);
      this.processPending = false;
    }
    if (this.processStale) await this.canvas.readProcesses(cx);
  }

  async processSnapshot(version: string): Promise<ProcessInfo[]> {
    if (this.processRead?.version === version) return this.processRead.pending;
    const read = { version, pending: inspectProcesses(version) };
    this.processRead = read;
    try {
      return await read.pending;
    } finally {
      if (this.processRead === read) this.processRead = null;
    }
  }
}

export class ActivityReading {
  activityRevision = "";
  reportedActivity: ActivityProjection["terminals"] = {};
  activityLimit: string | null = null;

  constructor(private canvas: ActivityHost) {}

  refreshActivity(cx: UIContext) {
    cx.spawn(async (task) => {
      try {
        await refresh_activity();
      } catch (error) {
        this.canvas.status = errorMessage(error);
      }
      task.notify();
    });
  }

  readActivity(revision: string, cx: UIContext) {
    if (this.activityRevision === revision) return;
    const value: unknown = JSON.parse(reported_activity());
    if (!validateReportedActivity(value))
      throw Error("Invalid reported activity");
    this.reportedActivity = value.terminals;
    this.activityLimit = value.limited
      ? (value.reason ?? "Bound terminal observation limit exceeded")
      : null;
    this.activityRevision = revision;
    if (agentsShown(this.canvas.layout))
      cx.spawn((task) => this.canvas.readProcesses(task));
  }
}

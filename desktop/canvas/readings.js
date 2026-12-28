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
const PROCESS_QUIET_MS = 250;
export class Observations {
  constructor(canvas) {
    this.canvas = canvas;
    this.observation = null;
    this.branches = new Map();
    this.observedPanels = [];
    this.observationRead = 0;
  }
  async readObservation(cx) {
    if (!this.canvas.layout) return null;
    const version = this.canvas.version;
    const active = this.canvas.activePlacement()?.id || null;
    const read = ++this.observationRead;
    let result = null;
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
  contentName(placement) {
    return (
      (placement.nameOrigin === "automatic" ? this.observedPanels : [])?.find(
        (panel) => panel.placementId === placement.id,
      )?.effectiveName || placement.name
    );
  }
  panelLabel(placement) {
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
  constructor(canvas) {
    this.canvas = canvas;
    this.contextFacts = null;
    this.contextRead = 0;
  }
  async readContext(cx) {
    if (!this.canvas.layout) return;
    const version = this.canvas.version;
    const scope = JSON.stringify(this.canvas.layout.context);
    const read = (this.contextRead = (this.contextRead ?? 0) + 1);
    let facts = null;
    try {
      const value = JSON.parse(await context_facts());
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
  constructor(canvas) {
    this.canvas = canvas;
    this.processes = [];
    this.processPending = false;
    this.processStale = false;
    this.processError = "Loading agent status";
    this.processRead = null;
  }
  async readProcesses(cx) {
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
  async processSnapshot(version) {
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
  constructor(canvas) {
    this.canvas = canvas;
    this.activityRevision = "";
    this.reportedActivity = {};
    this.activityLimit = null;
  }
  refreshActivity(cx) {
    cx.spawn(async (task) => {
      try {
        await refresh_activity();
      } catch (error) {
        this.canvas.status = errorMessage(error);
      }
      task.notify();
    });
  }
  readActivity(revision, cx) {
    if (this.activityRevision === revision) return;
    const value = JSON.parse(reported_activity());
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

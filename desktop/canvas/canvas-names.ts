import {
  closedFleetItems,
  closedVoyageItems,
  fleetMenu,
  sidebarToggle,
} from "./voyage-menus.js";
import type { ArrangementDrag } from "./arrangement-drag.js";
import type { CanvasSurface } from "./canvas-surface.js";
import type { Creating } from "./creating.js";
import type { Naming } from "./naming.js";
import type {
  ActivityReading,
  ContextReading,
  Observations,
  ProcessReading,
} from "./readings.js";
import type { Shortcuts } from "./shortcut-actions.js";
import type { TerminalViews } from "./terminal-views.js";

export type CanvasNames = Pick<
  CanvasSurface,
  | "drag"
  | "startDrag"
  | "moveDrag"
  | "targetDrag"
  | "finishDrag"
  | "editing"
  | "afterRename"
  | "names"
  | "layoutName"
  | "savingLayout"
  | "pendingLayout"
  | "closeName"
  | "saveName"
  | "editName"
  | "saveLayout"
  | "observation"
  | "branches"
  | "observedPanels"
  | "observationRead"
  | "readObservation"
  | "contentName"
  | "panelLabel"
  | "contextFacts"
  | "contextRead"
  | "readContext"
  | "processes"
  | "processPending"
  | "processStale"
  | "processError"
  | "readProcesses"
  | "activityRevision"
  | "reportedActivity"
  | "activityLimit"
  | "refreshActivity"
  | "readActivity"
  | "creation"
  | "fleetChoice"
  | "directorySource"
  | "createVoyage"
  | "openFleetChoices"
  | "fleetCreationControl"
  | "hiddenChoices"
  | "creationControl"
  | "openSplit"
  | "splitControl"
  | "splitPreview"
  | "togglePortals"
  | "terminals"
  | "openings"
  | "created"
  | "prepare"
  | "terminalStatus"
  | "pendingShortcuts"
  | "maximizeShortcut"
  | "shortcut"
  | "flushShortcuts"
  | "dispatchShortcut"
  | "closedVoyageItems"
  | "closedFleetItems"
  | "fleetMenu"
  | "sidebarToggle"
>;

type Owners = {
  dragging: ArrangementDrag;
  naming: Naming;
  observations: Observations;
  contextReading: ContextReading;
  processReading: ProcessReading;
  activityReading: ActivityReading;
  creating: Creating;
  terminalViews: TerminalViews;
  shortcuts: Shortcuts;
};

export function keepMemberNames(
  canvas: Owners &
    Parameters<typeof fleetMenu>[0] &
    Parameters<typeof sidebarToggle>[0],
): void {
  const {
    dragging,
    naming,
    observations,
    contextReading,
    processReading,
    activityReading,
    creating,
    terminalViews,
    shortcuts,
  } = canvas;
  const names: CanvasNames = {
    get drag() {
      return dragging.drag;
    },
    set drag(value) {
      dragging.drag = value;
    },
    startDrag: dragging.startDrag.bind(dragging),
    moveDrag: dragging.moveDrag.bind(dragging),
    targetDrag: dragging.targetDrag.bind(dragging),
    finishDrag: dragging.finishDrag.bind(dragging),
    get editing() {
      return naming.editing;
    },
    set editing(value) {
      naming.editing = value;
    },
    get afterRename() {
      return naming.afterRename;
    },
    set afterRename(value) {
      naming.afterRename = value;
    },
    get names() {
      return naming.names;
    },
    set names(value) {
      naming.names = value;
    },
    get layoutName() {
      return naming.layoutName;
    },
    set layoutName(value) {
      naming.layoutName = value;
    },
    get savingLayout() {
      return naming.savingLayout;
    },
    set savingLayout(value) {
      naming.savingLayout = value;
    },
    get pendingLayout() {
      return naming.pendingLayout;
    },
    set pendingLayout(value) {
      naming.pendingLayout = value;
    },
    closeName: naming.closeName.bind(naming),
    saveName: naming.saveName.bind(naming),
    editName: naming.editName.bind(naming),
    saveLayout: naming.saveLayout.bind(naming),
    get observation() {
      return observations.observation;
    },
    set observation(value) {
      observations.observation = value;
    },
    get branches() {
      return observations.branches;
    },
    set branches(value) {
      observations.branches = value;
    },
    get observedPanels() {
      return observations.observedPanels;
    },
    set observedPanels(value) {
      observations.observedPanels = value;
    },
    get observationRead() {
      return observations.observationRead;
    },
    set observationRead(value) {
      observations.observationRead = value;
    },
    readObservation: observations.readObservation.bind(observations),
    contentName: observations.contentName.bind(observations),
    panelLabel: observations.panelLabel.bind(observations),
    get contextFacts() {
      return contextReading.contextFacts;
    },
    set contextFacts(value) {
      contextReading.contextFacts = value;
    },
    get contextRead() {
      return contextReading.contextRead;
    },
    set contextRead(value) {
      contextReading.contextRead = value;
    },
    readContext: contextReading.readContext.bind(contextReading),
    get processes() {
      return processReading.processes;
    },
    set processes(value) {
      processReading.processes = value;
    },
    get processPending() {
      return processReading.processPending;
    },
    set processPending(value) {
      processReading.processPending = value;
    },
    get processStale() {
      return processReading.processStale;
    },
    set processStale(value) {
      processReading.processStale = value;
    },
    get processError() {
      return processReading.processError;
    },
    set processError(value) {
      processReading.processError = value;
    },
    readProcesses: processReading.readProcesses.bind(processReading),
    get activityRevision() {
      return activityReading.activityRevision;
    },
    set activityRevision(value) {
      activityReading.activityRevision = value;
    },
    get reportedActivity() {
      return activityReading.reportedActivity;
    },
    set reportedActivity(value) {
      activityReading.reportedActivity = value;
    },
    get activityLimit() {
      return activityReading.activityLimit;
    },
    set activityLimit(value) {
      activityReading.activityLimit = value;
    },
    refreshActivity: activityReading.refreshActivity.bind(activityReading),
    readActivity: activityReading.readActivity.bind(activityReading),
    get creation() {
      return creating.creation;
    },
    set creation(value) {
      creating.creation = value;
    },
    get fleetChoice() {
      return creating.fleetChoice;
    },
    set fleetChoice(value) {
      creating.fleetChoice = value;
    },
    directorySource: creating.directorySource.bind(creating),
    createVoyage: creating.createVoyage.bind(creating),
    openFleetChoices: creating.openFleetChoices.bind(creating),
    fleetCreationControl: creating.fleetCreationControl.bind(creating),
    hiddenChoices: creating.hiddenChoices.bind(creating),
    creationControl: creating.creationControl.bind(creating),
    openSplit: creating.openSplit.bind(creating),
    splitControl: creating.splitControl.bind(creating),
    splitPreview: creating.splitPreview.bind(creating),
    togglePortals: creating.togglePortals.bind(creating),
    get terminals() {
      return terminalViews.terminals;
    },
    set terminals(value) {
      terminalViews.terminals = value;
    },
    get openings() {
      return terminalViews.openings;
    },
    set openings(value) {
      terminalViews.openings = value;
    },
    get created() {
      return terminalViews.created;
    },
    set created(value) {
      terminalViews.created = value;
    },
    prepare: terminalViews.prepare.bind(terminalViews),
    terminalStatus: terminalViews.terminalStatus.bind(terminalViews),
    get pendingShortcuts() {
      return shortcuts.pendingShortcuts;
    },
    set pendingShortcuts(value) {
      shortcuts.pendingShortcuts = value;
    },
    maximizeShortcut: shortcuts.maximizeShortcut.bind(shortcuts),
    shortcut: shortcuts.shortcut.bind(shortcuts),
    flushShortcuts: shortcuts.flushShortcuts.bind(shortcuts),
    dispatchShortcut: shortcuts.dispatchShortcut.bind(shortcuts),
    closedVoyageItems: () => closedVoyageItems(canvas),
    closedFleetItems: (voyage) => closedFleetItems(canvas, voyage),
    fleetMenu: (fleet, voyage) => fleetMenu(canvas, fleet, voyage),
    sidebarToggle: () => sidebarToggle(canvas),
  };
  const moved = Object.entries(Object.getOwnPropertyDescriptors(names));
  Object.defineProperties(
    canvas,
    Object.fromEntries(
      moved.filter(([name, member]) => member.get || !(name in canvas)),
    ),
  );
}

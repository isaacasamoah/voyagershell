import type {
  AsyncContext,
  Context as UIContext,
  FocusHandle,
  KeyEvent,
  MouseButtonEvent,
  MouseMoveEvent,
  NativeElement,
} from "gpui-kit";
import type { NameState, TerminalState } from "voyager_native";
import type { notice } from "voyager_workspace";
import type {
  Action,
  DirectorySource,
  RenameTarget,
} from "../../contract/generated/request";
import type {
  Context as DockContext,
  Fleet,
  Layout,
  Placement,
  PlacementOwner,
  Reply,
  Response,
  Split,
  Vessel,
  Voyage,
} from "../../contract/generated/response";
import type { Facts } from "../../contract/generated/contextFacts";
import type { ProcessInfo } from "../../contract/generated/processResponse";
import type { Projection as ActivityProjection } from "../../contract/generated/reportedActivity";
import type { WorkspaceObservation } from "../../contract/generated/workspaceObservation";
import type { Chat } from "./chat.js";
import type {
  CreationDestination,
  CreationPicker,
  HiddenChoices,
} from "./creation.js";
import type { MenuItem, WorkspaceMenu } from "./menu.js";
import type { ShownBranches } from "./observation.js";
import type { PanelGroup } from "./panels.js";
import type { Opening } from "./terminal-open.js";
import type { WorktreeControls } from "./worktrees.js";

export type Editing = {
  target: RenameTarget;
  state: NameState;
  saving: boolean;
  pending?: boolean;
  name?: string;
  unconfirmed?: string;
};
export type Name = { focus: FocusHandle; name: string };
export type LayoutName = {
  state: NameState;
  owner: PlacementOwner;
  submitted: boolean;
};
export type AfterRename = Action | null | undefined;
export type PendingLayout =
  Extract<Action, { operation: "save-arrangement" }> | null | undefined;
export type Drag = {
  kind: "vessel" | "fleet" | "voyage";
  id: string;
  version: string;
  voyage: string | null | undefined;
  fleet: string | null | undefined;
  x: number;
  y: number;
  moved: boolean;
  target?: string;
  side?: "left" | "right" | "top" | "bottom" | boolean;
  bounds?: { x: number; y: number; width: number; height: number };
};

type Side = "left" | "right" | "top" | "bottom";
type Destination = Extract<
  Action,
  { operation: "create-vessel" }
>["destination"];

export type CanvasSurface = {
  version: Response["version"];
  layout: Layout | null;
  busy: boolean;
  fresh: boolean;
  status: string;
  sidebar: boolean;
  focus: FocusHandle;
  chat: Chat;
  menus: WorkspaceMenu;
  worktrees: WorktreeControls;
  dockReceipt: string;
  refreshRequested: boolean;
  automaticRefresh: boolean;
  workspaceNotice: ReturnType<typeof notice>;
  hoveredPanel: string | null;
  hoveredFleet: string | null;
  collapsedGroups: Set<string>;
  recentOpen: boolean;
  splitSession: string;
  readonly focused: string | null;

  drag: Drag | null;
  startDrag(
    kind: Drag["kind"],
    id: string,
    event: MouseButtonEvent,
    cx: UIContext,
  ): void;
  moveDrag(x: number, y: number, cx: UIContext): void;
  targetDrag(
    kind: Drag["kind"],
    id: string,
    event: MouseMoveEvent,
    cx: UIContext,
  ): void;
  finishDrag(x: number, y: number, cx: UIContext): void;

  editing: Editing | null | undefined;
  afterRename: AfterRename;
  names: Map<string, Name>;
  layoutName: LayoutName | null | undefined;
  savingLayout: boolean | undefined;
  pendingLayout: PendingLayout;
  closeName(editing: Editing, cx: UIContext): void;
  saveName(editing: Editing, cx: UIContext): void;
  editName(target: RenameTarget, value: string, cx: UIContext): void;
  saveLayout(owner: PlacementOwner, cx: UIContext): void;

  observation: WorkspaceObservation | null;
  branches: ShownBranches;
  observedPanels: WorkspaceObservation["panels"];
  observationRead: number;
  readObservation(cx: AsyncContext): Promise<WorkspaceObservation | null>;
  contentName(placement: Placement): string;
  panelLabel(placement: Placement): string;

  contextFacts: Facts | null;
  contextRead: number;
  readContext(cx: AsyncContext): Promise<void>;

  processes: ProcessInfo[];
  processPending: boolean;
  processStale: boolean;
  processError: string;
  readProcesses(cx: AsyncContext): Promise<void>;

  activityRevision: string;
  reportedActivity: ActivityProjection["terminals"];
  activityLimit: string | null;
  refreshActivity(cx: UIContext): void;
  readActivity(revision: string, cx: UIContext): void;

  creation: CreationPicker | undefined;
  fleetChoice: {
    destination: Extract<CreationDestination, { kind: "new-fleet" }>;
    version: string;
  } | null;
  directorySource(observed: WorkspaceObservation): DirectorySource;
  createVoyage(cx: UIContext): void;
  openFleetChoices(voyage: Voyage, cx: UIContext): void;
  fleetCreationControl(voyage: Voyage, trigger: NativeElement): NativeElement;
  hiddenChoices(
    destination: Destination,
    version: string,
  ): Promise<HiddenChoices>;
  creationControl(
    id: string,
    destination: Destination,
    trigger: NativeElement,
    triggerOpens?: boolean,
  ): NativeElement;
  openSplit(
    group: PanelGroup,
    id: string | undefined,
    side: Side,
    cx: UIContext,
  ): void;
  splitControl(
    panel: Placement,
    group: PanelGroup,
    side: "right" | "bottom",
  ): NativeElement;
  splitPreview(panel: Placement): NativeElement[];
  togglePortals(voyage: Voyage, cx: UIContext): void;

  terminals: Map<string, TerminalState>;
  openings: Map<string, Opening>;
  created: ReadonlySet<string>;
  prepare(
    task: AsyncContext,
    existingOnly?: boolean,
    retry?: Set<string>,
    allowed?: Set<string>,
  ): Promise<void>;
  terminalStatus(content: Vessel): string;

  pendingShortcuts: string[];
  maximizeShortcut(id: string, event: KeyEvent, cx: UIContext): void;
  shortcut(event: KeyEvent, cx: UIContext): void;
  flushShortcuts(cx: UIContext, applied: boolean): void;
  dispatchShortcut(key: string, cx: UIContext): void;

  closedVoyageItems(): MenuItem[];
  closedFleetItems(voyage: Voyage): MenuItem[];
  fleetMenu(fleet: Fleet, voyage: Voyage): MenuItem[];
  sidebarToggle(): NativeElement;

  run(
    action: Action,
    cx: UIContext,
    done?: (result: Reply | null, cx: AsyncContext) => void,
    expectedVersion?: string,
    prepareContents?: boolean,
  ): void;
  acceptSnapshot(result: Reply, task: AsyncContext, action?: Action): boolean;
  activePlacement(): Placement | undefined;
  panelGroup(id: string): PanelGroup | undefined;
  compactPortalContext(): boolean;
  action(
    label: string,
    action: Action | null,
    selected?: boolean,
    rename?: RenameTarget | null,
    displayLabel?: string,
  ): NativeElement;
  contextMenu(
    id: string,
    trigger: NativeElement,
    items: MenuItem[],
  ): NativeElement;
  statusView(): NativeElement;
  target(
    id: string,
    scope: DockContext,
    child: NativeElement,
    fallback?: boolean,
  ): NativeElement;
};

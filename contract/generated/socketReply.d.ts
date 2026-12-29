export type SocketReply =
  | {
      kind: "status";
      status: VesselStatus;
    }
  | {
      kind: "overview";
      overview: Overview;
    }
  | {
      focus: Focus;
      instructions?: string | null;
      kind: "focus";
      source?: TurnKind | null;
    }
  | {
      kind: "noted";
    }
  | {
      kind: "workspace";
      reply: Reply;
    }
  | {
      kind: "vessel";
      response: Response2;
    }
  | {
      kind: "worktree";
      response: Response3;
    }
  | {
      entry: string;
      kind: "sent";
    }
  | {
      kind: "agents";
      listing: Listing;
    }
  | {
      kind: "refused";
      message: string;
    }
  | {
      kind: "uncertain";
      message: string;
    };
export type PlacementOwner =
  | {
      id: string;
      kind: "fleet";
    }
  | {
      kind: "portals";
      voyage: string;
    };
export type ActivityState = "unknown" | "working" | "blocked" | "idle" | "done" | "error";
export type Context =
  | {
      kind: "workspace";
    }
  | {
      id: string;
      kind: "voyage";
    }
  | {
      id: string;
      kind: "fleet";
    }
  | {
      id: string;
      kind: "vessel";
    }
  | {
      id: string;
      kind: "portal";
    };
export type TurnKind = "spoken" | "chat" | "app" | "typed";
export type Reply = Response | Unanswered;
export type Phase = "ready" | "saving" | "incomplete" | "closed";
export type Split =
  | {
      kind: "leaf";
      placement: string;
    }
  | {
      axis: Axis;
      first: Split;
      kind: "branch";
      second: Split;
      share?: SplitShare;
    };
export type Axis = "horizontal" | "vertical";
export type SplitShare = number;
export type PortalMode = "overlay" | "make-room";
export type Node =
  | {
      children: Node[];
      kind: "row";
      size?: Size;
    }
  | {
      children: Node[];
      kind: "column";
      size?: Size;
    }
  | {
      children: Node[];
      kind: "stack";
      selected: number;
      size?: Size;
    }
  | {
      kind: "block";
      region: Region;
      size?: Size;
    };
export type Size =
  | {
      kind: "fill";
    }
  | {
      kind: "content";
    }
  | {
      kind: "fixed";
      pixels: number;
    };
export type Region = "sidebar" | "fleet-strip" | "active-fleet" | "portals" | "context-bar";
export type NameOrigin = "automatic" | "deliberate";
export type Transcript =
  | {
      kind: "found";
      path: string;
    }
  | {
      kind: "not-found";
      lookedIn: string;
    };
export type Launch =
  | {
      kind: "terminal";
    }
  | {
      argv: string[];
      kind: "program";
    };
export type WorkspaceView = "home" | "fleet";
export type Outcome = "applied" | "refused" | "uncertain";
export type Unapplied = "refused" | "uncertain";
export type Response2 =
  | {
      message: string;
      requestId: string;
      revision?: string | null;
      status: "limited";
      version: Version;
      vesselId: string;
      warningPresent: boolean;
    }
  | {
      requestId: string;
      schemaDeclared: boolean;
      stateSchema?: unknown;
      status: "described";
      version: Version;
      vesselId: string;
    }
  | {
      requestId: string;
      snapshot: StateSnapshot;
      status: "state";
      version: Version;
      vesselId: string;
    }
  | {
      requestId: string;
      snapshot: StateSnapshot;
      status: "invoked";
      version: Version;
      vesselId: string;
    }
  | {
      expectedRevision?: string | null;
      message: string;
      requestId: string;
      status: "rejected";
      version: Version;
      vesselId: string;
    }
  | {
      expectedRevision: string;
      message: string;
      requestId: string;
      status: "uncertain";
      version: Version;
      vesselId: string;
    };
export type Version = "1";
export type Status = "applied" | "rejected" | "uncertain";
export type PlanId = string;
export type Sender = "voyager" | VesselSender;
export type Line = string;
export type Settled =
  | {
      is: "done";
      of: Item;
      proof: Proofs;
    }
  | {
      is: "dropped";
      why?: Line | null;
    };
export type ItemId = string;
export type Proof =
  | {
      command: Command;
      exit: number;
      kind: "ran";
    }
  | {
      folder: string;
      hash: CommitHash;
      kind: "commit";
    }
  | {
      kind: "link";
      url: Url;
    }
  | {
      kind: "seen";
      what: Line;
    }
  | {
      kind: "unchecked";
      why: Line;
    };
export type Command = string;
export type CommitHash = string;
export type Url = string;
export type Proofs = Proof[];
export type ItemState = Unfinished | Settled;
export type Unfinished =
  | {
      is: "open";
      reopened?: Line | null;
    }
  | {
      is: "started";
    }
  | {
      is: "blocked";
      on: Line;
    };

export interface VesselStatus {
  placements: VesselPlacement[];
  terminal: string;
  version: string;
  vessel: string;
}
export interface VesselPlacement {
  name: string;
  owner: PlacementOwner;
  placement: string;
  voyage: string;
}
export interface Overview {
  profile?: string | null;
  status: VesselStatus;
  voyages: VoyageOverview[];
}
export interface VoyageOverview {
  fleets: FleetOverview[];
  id: string;
  name: string;
  portals: PortalsOverview;
  selected: boolean;
}
export interface FleetOverview {
  id: string;
  name: string;
  onScreen: boolean;
  pieces: PieceOverview[];
}
export interface PieceOverview {
  activity?: ActivityState | null;
  name: string;
  onScreen: boolean;
  placement: string;
  terminal?: string | null;
  typeId: string;
  you?: boolean;
}
export interface PortalsOverview {
  pieces: PieceOverview[];
  visible: boolean;
}
export interface Focus {
  cwd?: string | null;
  path: string[];
  revision: string;
  scope: Context;
}
export interface Response {
  closePlan?: Plan | null;
  createdVessels: string[];
  createdWorkspace: boolean;
  fresh: boolean;
  layout: Layout;
  message?: string | null;
  requestId: string;
  status: Outcome;
  version: string;
}
export interface Plan {
  entries: Entry[];
  id: string;
  message?: string | null;
  name: string;
  phase: Phase;
  uncommittedChanges?: number | null;
  version: string;
  voyage: string;
}
export interface Entry {
  name: string;
  pid?: number | null;
  terminal?: string | null;
  typeId: string;
  vessel: string;
}
export interface Layout {
  arrangements?: Arrangement[];
  canvas?: Canvas;
  context: Context;
  home?: Voyage | null;
  lastVessels?: LastVessel[];
  migrations?: string[];
  navigation?: LastUsed[];
  nextId: string;
  selectedFleet?: string | null;
  selectedVoyage?: string | null;
  vessels: Vessel[];
  view?: WorkspaceView & string;
  voyages: Voyage[];
}
export interface Arrangement {
  name: string;
  owner: PlacementOwner;
  root?: Split | null;
}
export interface Canvas {
  portalMode?: PortalMode & string;
  root: Node;
  sidebarCollapsed?: boolean;
}
export interface Voyage {
  closed?: boolean;
  closedOrder?: string;
  cwd?: string | null;
  fleets: Fleet[];
  id: string;
  name: string;
  nameOrigin?: NameOrigin & string;
  portalLayout?: PortalLayout | null;
  portals: Placement[];
  primaryPlacement?: string | null;
}
export interface Fleet {
  closed?: boolean;
  id: string;
  maximizedPlacement?: string | null;
  name: string;
  placements: Placement[];
  root?: Split | null;
}
export interface Placement {
  hidden?: boolean;
  id: string;
  name: string;
  nameOrigin?: NameOrigin;
  vessel: string;
}
export interface PortalLayout {
  maximizedPlacement?: string | null;
  mode: PortalMode;
  root?: Split | null;
  visible: boolean;
  width: number;
}
export interface LastVessel {
  fleet: string;
  vessel: string;
}
export interface LastUsed {
  fleet: string;
  voyage: string;
}
export interface Vessel {
  adopted?: boolean;
  backend?: string | null;
  configuration?: {
    [k: string]: unknown;
  } | null;
  cwd: string;
  handoff?: Handoff | null;
  id: string;
  launch?: Launch | null;
  shellIntent?: string | null;
  startPending?: string | null;
  typeId: string;
}
export interface Handoff {
  from: string;
  id: string;
  transcript: Transcript;
}
export interface Unanswered {
  message: string;
  requestId: string;
  status: Unapplied;
}
export interface StateSnapshot {
  revision: string;
  state: unknown;
  vesselId: string;
}
export interface Response3 {
  checkouts: Checkout[];
  message?: string | null;
  requestId: string;
  status: Status;
}
export interface Checkout {
  branch?: string | null;
  commonDir: string;
  dirty?: boolean | null;
  locked: boolean;
  main: boolean;
  path: string;
  prunable: boolean;
}
export interface Listing {
  moreFinished?: PlanId[];
  plans: PlanView[];
  unread?: string | null;
}
export interface PlanView {
  changedMs: number;
  finished?: Finished | null;
  firstTitle: Line;
  folder?: string | null;
  id: PlanId;
  items: ItemView[];
  owner: Sender;
  placed: boolean;
  submittedMs: number;
  takenFrom?: Sender[];
  title: Line;
}
export interface Finished {
  atMs: number;
  by: Sender;
}
export interface VesselSender {
  name?: Line | null;
  session: string;
  vessel: string;
}
export interface ItemView {
  addedBy?: Sender | null;
  by: Sender;
  earlier?: Earlier[];
  first: Item;
  item: Item;
  state: ItemState;
}
export interface Earlier {
  by: Sender;
  was: Settled;
}
export interface Item {
  check?: Line | null;
  id: ItemId;
  text: Line;
}

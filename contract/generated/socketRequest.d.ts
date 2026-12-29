export type SocketRequest =
  | {
      command: "status";
    }
  | {
      command: "overview";
    }
  | {
      command: "focus";
      prompt?: string | null;
      text?: string | null;
    }
  | {
      command: "reply";
      event: ReplyEvent;
    }
  | {
      command: "workspace";
      request: Request;
    }
  | {
      command: "peek";
      target: Context;
    }
  | {
      command: "vessel";
      request: VesselRequest;
    }
  | {
      command: "worktree";
      request: Request2;
    }
  | {
      command: "send";
      request: SendRequest;
    }
  | {
      command: "agents";
      named?: string | null;
    };
export type ReplyEvent =
  | {
      index: number;
      kind: "text";
      last: boolean;
      message: string;
      text: string;
      turn: string;
    }
  | {
      kind: "turn-end";
      text: string;
      turn: string;
    }
  | {
      error: string;
      kind: "turn-failed";
      turn?: string | null;
    }
  | {
      error: string;
      event: string;
      kind: "unreadable";
    };
export type Action =
  | {
      operation: "inspect";
    }
  | {
      operation: "home";
    }
  | {
      canvas: Canvas;
      operation: "update-canvas";
    }
  | {
      collapsed: boolean;
      operation: "set-sidebar";
    }
  | {
      name: string;
      operation: "save-arrangement";
      owner: PlacementOwner;
    }
  | {
      name: string;
      operation: "load-arrangement";
      owner: PlacementOwner;
    }
  | {
      cwd: string;
      name: string;
      operation: "create-voyage";
    }
  | {
      operation: "create-voyage-from-source";
      source: DirectorySource;
    }
  | {
      name: string;
      operation: "create-fleet";
      voyage: string;
    }
  | {
      launch?: LaunchRecord | null;
      name: string;
      operation: "create-fleet-with-vessel";
      source: DirectorySource;
      typeId: string;
      voyage: string;
    }
  | {
      destination: ContentDestination;
      launch?: LaunchRecord | null;
      operation: "create-vessel";
      typeId: string;
    }
  | {
      expectedBackend: string;
      operation: "start-new-shell";
      vesselId: string;
    }
  | {
      operation: "remove-vessel-package";
      typeId: string;
    }
  | {
      operation: "restore-vessel-package";
      typeId: string;
    }
  | {
      name: string;
      operation: "rename";
      target: RenameTarget;
    }
  | {
      operation: "resize-placement-split";
      owner: PlacementOwner;
      /**
       * @maxItems 128
       */
      path: SplitChild[];
      share: SplitShare;
    }
  | {
      id: string;
      operation: "move-placement";
      side: Side;
      target: string;
    }
  | {
      before: boolean;
      id: string;
      operation: "move-voyage";
      target: string;
    }
  | {
      before: boolean;
      id: string;
      operation: "move-fleet";
      target: string;
    }
  | {
      id: string;
      operation: "select-voyage";
    }
  | {
      id: string;
      operation: "close-voyage";
    }
  | {
      id: string;
      operation: "confirm-voyage-close";
      plan: string;
    }
  | {
      id: string;
      operation: "cancel-voyage-close";
      plan: string;
    }
  | {
      id: string;
      operation: "reopen-voyage";
    }
  | {
      id: string;
      operation: "select-fleet";
    }
  | {
      id: string;
      operation: "focus-vessel";
    }
  | {
      id: string;
      operation: "close-fleet";
    }
  | {
      id: string;
      operation: "reopen-fleet";
    }
  | {
      id: string;
      operation: "reveal-placement";
    }
  | {
      destination: ContentDestination;
      id: string;
      operation: "reopen-placement";
    }
  | {
      context: Context;
      operation: "dock";
    }
  | {
      id: string;
      maximized: boolean;
      operation: "set-placement-maximized";
    }
  | {
      hidden: boolean;
      id: string;
      operation: "set-placement-hidden";
    }
  | {
      id: string;
      operation: "remove-placement";
    }
  | {
      name: string;
      operation: "remove-arrangement";
      owner: PlacementOwner;
    }
  | {
      mode?: PortalMode | null;
      operation: "set-portal-presentation";
      visible?: boolean | null;
      voyage: string;
      width?: number | null;
    };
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
export type PlacementOwner =
  | {
      id: string;
      kind: "fleet";
    }
  | {
      kind: "portals";
      voyage: string;
    };
export type DirectorySource =
  | {
      backend: string;
      cwd: string;
      kind: "live";
      placementId: string;
      vesselId: string;
    }
  | {
      cwd: string;
      kind: "voyage";
      voyageId: string;
    }
  | {
      cwd: string;
      kind: "starting";
      placementId: string;
      vesselId: string;
    };
export type Effort = "low" | "medium" | "high" | "xhigh" | "max" | "ultra";
export type Permissions = "yolo" | "workspace-write" | "read-only";
export type ContentDestination = {
  insertion: PlacementInsertion;
  kind: "placement";
  owner: PlacementOwner;
};
export type PlacementInsertion =
  | {
      kind: "empty";
    }
  | {
      id: string;
      kind: "beside";
      side: Side;
    };
export type Side = "left" | "right" | "top" | "bottom";
export type RenameTarget =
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
export type SplitChild = "first" | "second";
export type SplitShare = number;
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
export type Action2 =
  | {
      operation: "describe";
      vesselId: string;
    }
  | {
      operation: "inspect";
      vesselId: string;
    }
  | {
      action: string;
      args: unknown;
      expectedRevision: string;
      operation: "invoke";
      vesselId: string;
    };
export type Action3 =
  | {
      operation: "list";
    }
  | {
      base: string;
      branch: string;
      name: string;
      operation: "create";
    }
  | {
      operation: "open";
      path: string;
    }
  | {
      operation: "remove";
      path: string;
    };
export type Say =
  | {
      folder?: string | null;
      id: PlanId;
      items: Item[];
      kind: "plan";
      title: Line;
    }
  | {
      item: ItemId;
      kind: "step";
      now: Step;
      plan: PlanId;
    }
  | {
      add?: Item[];
      drop?: Dropped[];
      kind: "change";
      plan: PlanId;
    }
  | {
      kind: "finish";
      plan: PlanId;
    }
  | {
      kind: "take";
      plan: PlanId;
    };
export type PlanId = string;
export type Line = string;
export type ItemId = string;
export type Step =
  | {
      is: "started";
    }
  | {
      is: "done";
      proof: Proofs;
    }
  | {
      is: "blocked";
      on: Line;
    }
  | {
      is: "reopened";
      why: Line;
    };
export type Proof =
  | {
      command: Command;
      exit: number;
      kind: "ran";
    }
  | {
      folder: string;
      hash: Line;
      kind: "commit";
    }
  | {
      kind: "link";
      url: Line;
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
export type Proofs = Proof[];
export type Receiver =
  | ("person" | "voyager")
  | {
      vessel: string;
    }
  | {
      role: RoleName;
    };
export type RoleName = string;

export interface Request {
  action: Action;
  expectedVersion: string;
  requestId: string;
}
export interface Canvas {
  portalMode?: PortalMode & string;
  root: Node;
  sidebarCollapsed?: boolean;
}
export interface LaunchRecord {
  argv?: string[] | null;
  effort?: Effort | null;
  kind: string;
  model?: string | null;
  network?: boolean;
  permissions?: Permissions | null;
}
export interface VesselRequest {
  action: Action2;
  expectedVersion: string;
  requestId: string;
}
export interface Request2 {
  action: Action3;
  expectedVersion: string;
  requestId: string;
  voyage: string;
}
export interface SendRequest {
  draft: Draft;
  requestId: string;
}
export interface Draft {
  about?: string | null;
  say: Say;
  to?: Receiver | null;
}
export interface Item {
  check?: Line | null;
  id: ItemId;
  text: Line;
}
export interface Dropped {
  item: ItemId;
  why: Line;
}

import { div, svg } from "gpui-kit";
import { Button } from "gpui-base";
import { Marker } from "voyager_native";
import { CreationPicker } from "./creation.js";
import { errorMessage } from "./status.js";
import {
  currentVoyage,
  hiddenPanels,
  panelGroups,
  visiblePanels,
} from "./panels.js";
import type { Context as UIContext, NativeElement } from "gpui-kit";
import type { Action, DirectorySource } from "../../contract/generated/request";
import type { Placement, Voyage } from "../../contract/generated/response";
import type { ProcessInfo } from "../../contract/generated/processResponse";
import type { WorkspaceObservation } from "../../contract/generated/workspaceObservation";
import type { CreationDestination, HiddenChoices } from "./creation.js";
import type { PanelGroup } from "./panels.js";
import type { ProcessReading } from "./readings.js";
import type { CanvasSurface } from "./canvas-surface.js";

type Host = Pick<
  CanvasSurface,
  | "busy"
  | "creationControl"
  | "directorySource"
  | "editing"
  | "hiddenChoices"
  | "hoveredPanel"
  | "layout"
  | "layoutName"
  | "openFleetChoices"
  | "readObservation"
  | "run"
  | "status"
  | "version"
>;

export class Creating {
  creation: CreationPicker | undefined;
  fleetChoice: {
    destination: Extract<CreationDestination, { kind: "new-fleet" }>;
    version: string;
  } | null = null;

  constructor(
    private canvas: Host,
    private processReading: Pick<ProcessReading, "processSnapshot">,
  ) {}

  directorySource(observed: WorkspaceObservation): DirectorySource {
    const directory = observed.directory;
    if (directory.kind === "unavailable")
      throw Error("Working directory is unavailable");
    const panel = observed.panels.find(
      (item) => item.placementId === observed.active,
    );
    if (directory.kind === "live" && panel?.backend)
      return {
        kind: "live",
        placementId: panel.placementId,
        vesselId: panel.vesselId,
        backend: panel.backend,
        cwd: directory.path,
      };
    if (directory.kind === "starting" && panel)
      return {
        kind: "starting",
        placementId: panel.placementId,
        vesselId: panel.vesselId,
        cwd: directory.path,
      };
    const voyage = this.canvas.layout && currentVoyage(this.canvas.layout);
    if (directory.kind === "voyage" && voyage)
      return { kind: "voyage", voyageId: voyage.id, cwd: directory.path };
    throw Error("Working directory source changed");
  }

  createVoyage(cx: UIContext) {
    cx.spawn(async (task) => {
      try {
        const observed = await this.canvas.readObservation(task);
        if (!observed) throw Error("Working directory changed; try again");
        this.canvas.run(
          {
            operation: "create-voyage-from-source",
            source: this.canvas.directorySource(observed),
          },
          task,
        );
      } catch (error) {
        this.canvas.status = errorMessage(error);
        task.notify();
      }
    });
  }

  openFleetChoices(voyage: Voyage, cx: UIContext) {
    cx.spawn(async (task) => {
      try {
        const observed = await this.canvas.readObservation(task);
        if (!observed || this.canvas.layout?.selectedVoyage !== voyage.id)
          throw Error("Select this Voyage before creating a Fleet");
        const destination = {
          kind: "new-fleet" as const,
          voyage: voyage.id,
          name: `Fleet ${voyage.fleets.length + 1}`,
          source: this.canvas.directorySource(observed),
        };
        this.fleetChoice = { destination, version: observed.version };
        this.creation ||= new CreationPicker();
        this.creation.open(
          `fleet-choices-${voyage.id}`,
          destination,
          observed.version,
          task,
        );
      } catch (error) {
        this.canvas.status = errorMessage(error);
        task.notify();
      }
    });
  }

  fleetCreationControl(voyage: Voyage, trigger: NativeElement): NativeElement {
    trigger.on_click((_event, cx) => this.canvas.openFleetChoices(voyage, cx));
    const choice = this.fleetChoice;
    if (!choice || choice.destination.voyage !== voyage.id || !this.creation)
      return trigger;
    return this.creation.render(
      `fleet-choices-${voyage.id}`,
      choice.destination,
      choice.version,
      (action, version, cx) => {
        if (version !== this.canvas.version) {
          this.canvas.status = "Workspace changed; reopen the Fleet choices";
          cx.notify();
          return;
        }
        this.canvas.run(action, cx);
      },
      trigger,
      undefined,
      false,
    );
  }

  async hiddenChoices(
    destination: Extract<Action, { operation: "create-vessel" }>["destination"],
    version: string,
  ): Promise<HiddenChoices> {
    let observed: ProcessInfo[] = [];
    let error: string | undefined;
    try {
      observed = await this.processReading.processSnapshot(version);
    } catch (failure) {
      error = `Running viewers unavailable: ${errorMessage(failure)}`;
    }
    if (!this.canvas.layout || this.canvas.version !== version)
      throw Error("Workspace changed; reopen the content chooser.");
    return {
      panels: hiddenPanels(this.canvas.layout, destination, observed),
      error,
    };
  }

  creationControl(
    id: string,
    destination: Extract<Action, { operation: "create-vessel" }>["destination"],
    trigger: NativeElement,
    triggerOpens = true,
  ): NativeElement {
    const creation = (this.creation ??= new CreationPicker());
    return creation.render(
      id,
      destination,
      this.canvas.version,
      (action, version, cx) => {
        if (this.canvas.busy) {
          this.canvas.status =
            "Wait for the pending workspace request. No Vessel was created.";
          cx.notify();
          return;
        }
        this.canvas.run(action, cx, undefined, version);
      },
      trigger,
      () => this.canvas.hiddenChoices(destination, this.canvas.version),
      triggerOpens,
      (destination, cx) => {
        if (
          destination.kind !== "placement" ||
          destination.owner.kind !== "portals"
        )
          return;
        const owner = destination.owner;
        const group =
          this.canvas.layout &&
          panelGroups(this.canvas.layout).find(
            (item) =>
              item.owner.kind === "portals" &&
              item.owner.voyage === owner.voyage,
          );
        if (group?.voyage.portalLayout?.visible && !visiblePanels(group).length)
          this.canvas.run(
            {
              operation: "set-portal-presentation",
              voyage: owner.voyage,
              visible: false,
            },
            cx,
          );
      },
    );
  }

  openSplit(
    group: PanelGroup,
    id: string | undefined,
    side: "left" | "right" | "top" | "bottom",
    cx: UIContext,
  ) {
    if (this.canvas.busy || this.canvas.editing || this.canvas.layoutName)
      return;
    const insertion = id
      ? { kind: "beside" as const, id, side }
      : { kind: "empty" as const };
    const destination = {
      kind: "placement" as const,
      owner: group.owner,
      insertion,
    };
    (this.creation ??= new CreationPicker()).open(
      id ? `split-${id}-${side}` : `empty-${JSON.stringify(group.owner)}`,
      destination,
      this.canvas.version,
      cx,
      () => this.canvas.hiddenChoices(destination, this.canvas.version),
    );
  }

  splitControl(
    panel: Placement,
    group: PanelGroup,
    side: "right" | "bottom",
  ): NativeElement {
    const entity = group.owner.kind === "portals" ? "Portal" : "Vessel";
    const id = `split-${panel.id}-${side}`;
    return this.canvas.creationControl(
      id,
      {
        kind: "placement",
        owner: group.owner,
        insertion: { kind: "beside", id: panel.id, side },
      },
      Button.new(id)
        .child(Marker.new(`split-${side}`, panel.id))
        .accessibility_label(`Split ${entity} ${side}`)
        .tooltip(
          side === "right" ? "Split side by side" : "Split above and below",
        )
        .opacity(
          this.canvas.hoveredPanel === panel.id ||
            this.creation?.current?.id === id
            ? 1
            : 0,
        )
        .hover((element) => element.opacity(1))
        .focus((element) => element.opacity(1))
        .w(22)
        .h(22)
        .p(4)
        .child(
          svg(
            side === "right" ? "split-horizontal.svg" : "split-vertical.svg",
          ).size(12),
        ),
    );
  }

  splitPreview(panel: Placement): NativeElement[] {
    const edges: NativeElement[] = [];
    const opening = this.creation?.current;
    if (
      opening?.destination.kind === "placement" &&
      opening.destination.insertion.kind === "beside" &&
      opening.destination.insertion.id === panel.id
    ) {
      const side = opening.destination.insertion.side;
      edges.unshift(
        div()
          .absolute()
          .left(side === "right" ? "50%" : 0)
          .top(side === "bottom" ? "50%" : 0)
          .w(side === "left" || side === "right" ? "50%" : "100%")
          .h(side === "top" || side === "bottom" ? "50%" : "100%")
          .bg("#b3d2e514")
          .border_1()
          .border_color("#b3d2e540"),
      );
    }
    return edges;
  }

  togglePortals(voyage: Voyage, cx: UIContext) {
    const column = voyage.portalLayout;
    if (!column) return;
    const visible = !column.visible;
    this.canvas.run(
      { operation: "set-portal-presentation", voyage: voyage.id, visible },
      cx,
      (result, task) => {
        if (
          !visible ||
          result?.status !== "applied" ||
          !result.fresh ||
          result.version !== this.canvas.version
        )
          return;
        const group = panelGroups(result.layout).find(
          (item) =>
            item.owner.kind === "portals" && item.owner.voyage === voyage.id,
        );
        if (
          !group ||
          visiblePanels(group).length ||
          !group.voyage.portalLayout?.visible ||
          !this.canvas.layout ||
          currentVoyage(this.canvas.layout)?.id !== voyage.id
        )
          return;
        const destination = {
          kind: "placement" as const,
          owner: group.owner,
          insertion: { kind: "empty" as const },
        };
        (this.creation ??= new CreationPicker()).open(
          `portal-choices-${voyage.id}`,
          destination,
          result.version,
          task,
          () => this.canvas.hiddenChoices(destination, result.version),
        );
      },
    );
  }
}

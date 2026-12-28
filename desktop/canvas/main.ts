import { View, div } from "gpui-kit";
import { Button } from "gpui-base";
import { projection } from "voyager_theme";
import { Layer, Target, PortalArea } from "voyager_avatar";
import { take_animation_notice, window_epoch } from "voyager_avatar";
import { invoke } from "./workspace.js";
import { ArrangementDrag } from "./arrangement-drag.js";
import { keepMemberNames } from "./canvas-names.js";
import { Creating } from "./creating.js";
import { Naming } from "./naming.js";
import {
  ActivityReading,
  ContextReading,
  Observations,
  ProcessReading,
} from "./readings.js";
import { Shortcuts } from "./shortcut-actions.js";
import { TerminalViews } from "./terminal-views.js";
import type { CanvasNames } from "./canvas-names.js";
import type { CanvasSurface } from "./canvas-surface.js";
import { request_id, notice as workspace_notice } from "voyager_workspace";
import { Name, ArrangementCapture } from "voyager_native";
import { Split as NativeSplit, Column } from "voyager_native";
import { Occluding, Marker, Prepared } from "voyager_native";
import { Chat } from "./chat.js";
import { errorMessage, outcome, startingNotice, statusLine } from "./status.js";
import { composeRegions } from "./regions.js";
import { agentsShown } from "./agents.js";
import { ownCreated } from "./terminal-open.js";
import {
  acceptDockResult,
  focusSwitched,
  followDockNotice,
  inspectNotice,
  listening,
  focusedPlacement,
  moveFocus,
  refocus,
  renderPanel,
} from "./panel-view.js";
import {
  renderSidebar,
  renderFleets,
  renderContext,
  renderNameEditor,
  renderName,
} from "./navigation-view.js";
import { WorkspaceMenu } from "./menu.js";
import { VoyageClose } from "./voyage-close.js";
import { WorktreeControls } from "./worktrees.js";
import {
  activeGroups,
  currentVoyage,
  openingPlacement,
  panelGroups,
  shownPanels,
  visiblePanels,
} from "./panels.js";
import type { PanelGroup } from "./panels.js";
import type { MenuItem } from "./menu.js";

import type {
  AsyncContext,
  Context as UIContext,
  FocusHandle,
  NativeElement,
} from "gpui-kit";
import type { Action, RenameTarget } from "../../contract/generated/request";
import type {
  Context as DockContext,
  Fleet,
  Layout,
  Reply,
  Response,
  Voyage,
  Split,
  Placement,
} from "../../contract/generated/response";

const CONTEXT_REFRESH_MS = 3000;
type VesselContext = Extract<DockContext, { kind: "vessel" | "portal" }>;

type PresentationAction = Extract<
  Action,
  { operation: "remove-placement" | "set-portal-presentation" }
>;

export default interface Canvas extends CanvasNames {}
export default class Canvas extends View implements CanvasSurface {
  dragging = new ArrangementDrag(this);
  naming = new Naming(this);
  observations = new Observations(this);
  contextReading = new ContextReading(this);
  processReading = new ProcessReading(this);
  activityReading = new ActivityReading(this);
  creating = new Creating(this, this.processReading);
  terminalViews = new TerminalViews(this);
  shortcuts = new Shortcuts(this);
  private readonly named = keepMemberNames(this);
  declare menus: WorkspaceMenu;
  worktrees = new WorktreeControls();
  declare expandedVoyages: Set<string>;
  declare version: Response["version"];
  declare sidebar: boolean;
  declare dockReceipt: string;
  declare dockEpoch: string;
  declare layout: Layout | null;
  declare busy: boolean;
  declare pendingPresentation: {
    action: PresentationAction;
    target: string;
    done?: (result: Reply | null, cx: AsyncContext) => void;
  } | null;
  declare fresh: boolean;
  declare focus: FocusHandle;
  declare status: string;
  declare animationNotice: string | undefined;
  declare chat: Chat;
  declare refreshRequested: boolean;
  closeVoyage = new VoyageClose();
  declare workspaceNotice: ReturnType<typeof workspace_notice>;
  declare automaticRefresh: boolean;
  declare hoveredPanel: string | null;
  declare hoveredFleet: string | null;
  declare collapsedGroups: Set<string>;
  declare recentOpen: boolean;
  declare splitReset: number;
  declare splitSession: string;
  init(_props: unknown, cx: AsyncContext) {
    this.menus = new WorkspaceMenu();
    this.expandedVoyages = new Set();
    this.chat = new Chat(cx);
    this.version = "0";
    this.sidebar = true;
    this.collapsedGroups = new Set(["agents"]);
    this.recentOpen = false;
    this.dockReceipt = "";
    this.dockEpoch = "";
    this.layout = null;
    this.busy = false;
    this.pendingPresentation = null;
    this.fresh = false;
    this.focus = cx.focus_handle();
    this.refreshRequested = false;
    this.workspaceNotice = startingNotice();
    this.automaticRefresh = false;
    this.status = "Opening workspace";
    this.hoveredPanel = null;
    this.hoveredFleet = null;
    this.splitReset = 0;
    this.splitSession = request_id();
    this.run({ operation: "inspect" }, cx);
    this.startContext(cx);
  }

  startContext(cx: AsyncContext) {
    cx.spawn(async (task) => {
      while (true) {
        await this.readContext(task);
        await this.readObservation(task);
        if (agentsShown(this.layout)) await this.readProcesses(task);
        await task.sleep(CONTEXT_REFRESH_MS);
      }
    });
  }

  get focused(): string | null {
    return focusedPlacement(this);
  }

  activePlacement(): Placement | undefined {
    if (!this.layout) return;
    const shown = shownPanels(this.layout);
    return shown.find((panel) => panel.id === this.focused) || shown[0];
  }

  presentationTarget(action: PresentationAction): string | null {
    if (!this.layout) return null;
    const groups = panelGroups(this.layout).filter(
      (group) => !group.voyage.closed,
    );
    if (action.operation === "set-portal-presentation") {
      const group = groups.find(
        (item) =>
          item.owner.kind === "portals" && item.owner.voyage === action.voyage,
      );
      return group
        ? JSON.stringify([group.owner, group.voyage.portalLayout])
        : null;
    }
    const group = groups.find((item) =>
      visiblePanels(item).some((panel) => panel.id === action.id),
    );
    const panel = group?.members.find((item) => item.id === action.id);
    return group && panel
      ? JSON.stringify([
          group.owner,
          group.root,
          group.maximizedPlacement,
          panel.vessel,
        ])
      : null;
  }

  finishPresentation(cx: UIContext, ready: boolean) {
    const pending = this.pendingPresentation;
    if (!pending || (ready && this.busy)) return;
    this.pendingPresentation = null;
    if (!ready) {
      this.status =
        `${this.status} The waiting panel action was not sent.`.trim();
    } else if (this.presentationTarget(pending.action) !== pending.target) {
      this.status = "The panel changed. Its waiting action was not sent.";
    } else {
      this.run(pending.action, cx, pending.done, this.version);
    }
  }

  run(
    action: Action,
    cx: UIContext,
    done?: (result: Reply | null, cx: AsyncContext) => void,
    expectedVersion: string = this.version,
    prepareContents = true,
  ) {
    this.drag = null;
    if (this.busy) {
      if (
        action.operation === "resize-placement-split" ||
        (action.operation === "set-portal-presentation" &&
          action.width !== undefined)
      ) {
        this.splitReset += 1;
        this.status =
          "Resize was not saved while another workspace request was pending.";
        cx.notify();
        return;
      }
      if (
        action.operation === "remove-placement" ||
        action.operation === "set-portal-presentation"
      ) {
        const target = this.presentationTarget(action);
        if (expectedVersion !== this.version || target === null) {
          this.status = "The panel changed. Reopen its controls.";
        } else if (this.pendingPresentation) {
          this.status =
            "A panel action is already waiting for workspace preparation.";
        } else {
          this.pendingPresentation = { action: { ...action }, target, done };
          this.status =
            "Finishing workspace preparation before the panel action.";
        }
        cx.notify();
        return;
      }
      if (action.operation === "save-arrangement" && this.savingLayout) {
        this.pendingLayout = action;
      } else if (this.editing?.saving || this.savingLayout) {
        if (
          ["home", "select-voyage", "select-fleet"].includes(action.operation)
        )
          this.afterRename = action;
        else this.status = "Wait for the name change to finish.";
        cx.notify();
      } else if (action.operation !== "inspect") {
        this.status =
          "Workspace preparation is pending. This action was not sent.";
        cx.notify();
      }
      return;
    }
    const retryRefusals = !this.automaticRefresh;
    if (action.operation === "inspect") this.refreshRequested = false;
    const changesSelection = [
      "create-voyage-from-source",
      "create-fleet-with-vessel",
      "close-fleet",
      "reopen-fleet",
      "close-voyage",
      "reopen-voyage",
      "create-fleet",
      "create-voyage",
    ].includes(action.operation);
    const oldLayout = this.layout;
    const maximization =
      action.operation === "set-placement-maximized" ? action : null;
    const creating =
      ["create-vessel", "reopen-placement"].includes(action.operation) &&
      "destination" in action
        ? action
        : null;
    const oldGroups = oldLayout ? activeGroups(oldLayout) : [];
    const splitMaximized = Boolean(
      creating &&
      oldGroups.find(
        (group) =>
          JSON.stringify(group.owner) ===
          JSON.stringify(creating.destination.owner),
      )?.maximizedPlacement,
    );
    const transferFocus =
      (changesSelection || Boolean(maximization) || splitMaximized) &&
      oldGroups
        .flatMap((group) => visiblePanels(group, true))
        .some(
          (panel) => this.terminals.get(panel.vessel)?.rememberFocus() === true,
        );
    this.busy = true;
    const dockEpoch = action.operation === "dock" ? window_epoch() : "";
    const previousContents = new Set(
      this.layout?.vessels?.map((item) => item.id) || [],
    );
    cx.spawn(async (task) => {
      let result: Reply | null = null;
      let accepted = false;
      let prepared = false;
      try {
        result = await invoke(action, expectedVersion);
        accepted = this.acceptSnapshot(result, task, action);
        if (
          accepted &&
          action.operation === "dock" &&
          result.status === "applied"
        ) {
          this.dockReceipt = result.requestId;
          this.dockEpoch = dockEpoch;
        }
        const retry = new Set<string>();
        if (
          prepareContents &&
          accepted &&
          retryRefusals &&
          action.operation === "inspect" &&
          result.status === "applied" &&
          result.fresh
        ) {
          for (const [content, outcome] of this.openings)
            if (outcome.status === "rejected") {
              this.openings.delete(content);
              if (outcome.reason !== "ended") retry.add(content);
            }
        }
        if (
          prepareContents &&
          accepted &&
          result.status === "applied" &&
          result.fresh
        ) {
          try {
            const allowed = ownCreated(action, previousContents, result.layout);
            await this.prepare(task, !result.createdWorkspace, retry, allowed);
            prepared = true;
            const current = this.layout;
            const shown = shownPanels(current);
            const created = shown.find(
              (panel) => !previousContents.has(panel.vessel),
            );
            const opened = openingPlacement(current);
            if (changesSelection) moveFocus(this, "opening", task);
            else if (creating && created)
              moveFocus(this, { placement: created.id }, task);
            if (transferFocus) {
              const target = maximization
                ? shown.find((panel) => panel.id === maximization.id)
                : splitMaximized
                  ? created
                  : opened;
              if (target && (maximization || splitMaximized))
                moveFocus(this, { placement: target.id }, task);
              if (target) this.terminals.get(target.vessel)?.focusIfUnchanged();
            }
          } catch (error) {
            this.status = errorMessage(error);
          }
        }
        if (accepted) focusSwitched(this, action, result, task);
      } catch (error) {
        this.status = errorMessage(error);
        this.fresh = false;
        this.splitReset += 1;
      }
      this.busy = false;
      try {
        if (done) done(result, task);
        if (result?.status === "applied" && this.fresh) {
          if (this.pendingLayout) {
            const next = this.pendingLayout;
            this.pendingLayout = null;
            this.run(next, task, () => {
              this.savingLayout = false;
            });
          } else if (this.editing?.pending) {
            this.editing.pending = false;
            this.saveName(this.editing, task);
          } else if (this.afterRename) {
            const next = this.afterRename;
            this.afterRename = null;
            this.run(next, task);
          }
        } else {
          if (this.pendingLayout) {
            this.pendingLayout = null;
            this.savingLayout = false;
            this.status += " Layout was not saved.";
          }
          if (this.editing?.pending) {
            this.editing.pending = false;
            this.editing.saving = false;
            this.status += " Rename was not sent.";
          }
          this.afterRename = null;
        }
        this.finishPresentation(
          task,
          accepted &&
            result?.status === "applied" &&
            this.fresh &&
            (prepared || !prepareContents),
        );
        task.notify();
        if (!prepared) this.pendingShortcuts = [];
      } finally {
        if (!this.busy) followDockNotice(this, task);
        if (!this.busy && this.refreshRequested) inspectNotice(this, task);
      }
      if (!this.busy) this.flushShortcuts(task, prepared);
    });
    cx.notify();
  }

  acceptSnapshot(result: Reply, task: AsyncContext, action?: Action) {
    this.drag = null;
    if (!("layout" in result)) {
      this.status = outcome(result);
      if (result.status === "uncertain") this.fresh = false;
      this.splitReset += 1;
      return false;
    }
    if (BigInt(result.version) < BigInt(this.version)) {
      if (result.status !== "applied") this.status = outcome(result);
      return false;
    }
    if (this.menus) this.menus.current = null;
    if (this.creation) this.creation.current = null;
    this.version = result.version;
    this.splitReset += 1;
    this.layout = result.layout;
    this.created = new Set(result.createdVessels);
    if (!this.focused && result.layout.view === "fleet")
      moveFocus(this, "opening", task);
    if (
      this.focused &&
      !shownPanels(result.layout).some((panel) => panel.id === this.focused) &&
      !this.chat?.open &&
      !this.editing &&
      !this.layoutName &&
      !window.has_active_dialog()
    ) {
      moveFocus(this, "opening", task);
      refocus(this, task, action, result);
    }
    this.closeVoyage.observe(result.closePlan);
    for (const voyage of result.layout.voyages.filter((item) => !item.closed))
      if (voyage.cwd)
        this.worktrees?.inspect(voyage.id, voyage.cwd, result.version, task);
    this.observedPanels = (this.observedPanels || []).filter((panel) =>
      panelGroups(result.layout).some((group) =>
        group.members.some(
          (placement) =>
            placement.id === panel.placementId &&
            placement.vessel === panel.vesselId &&
            result.layout.vessels.some(
              (content) =>
                content.id === panel.vesselId &&
                (content.backend || null) === panel.backend,
            ),
        ),
      ),
    );
    task.spawn((cx) => this.readProcesses(cx));
    this.observation = null;
    task.spawn((cx) => this.readObservation(cx));
    this.sidebar = !result.layout.canvas?.sidebarCollapsed;
    if (
      this.contextFacts?.version !== result.version ||
      JSON.stringify(this.contextFacts?.scope) !==
        JSON.stringify(result.layout.context)
    ) {
      this.contextFacts = null;
      task.spawn((cx) => this.readContext(cx));
    }
    this.fresh = result.fresh;
    this.status = outcome(result, this);
    const retain = (target: RenameTarget, name: string) => {
      const key = JSON.stringify(target);
      const retained = this.names.get(key);
      if (retained) retained.name = name;
      else this.names.set(key, { focus: task.focus_handle(), name });
    };
    for (const voyage of [
      ...this.layout.voyages,
      ...(this.layout.home ? [this.layout.home] : []),
    ]) {
      retain({ kind: "voyage", id: voyage.id }, voyage.name);
      for (const portal of voyage.portals)
        retain({ kind: "portal", id: portal.id }, this.contentName(portal));
      for (const fleet of voyage.fleets) {
        retain({ kind: "fleet", id: fleet.id }, fleet.name);
        for (const vessel of fleet.placements)
          retain({ kind: "vessel", id: vessel.id }, this.contentName(vessel));
      }
    }
    return true;
  }

  target(
    id: string,
    scope: DockContext,
    child: NativeElement,
    fallback = false,
  ): NativeElement {
    return Target.new(id, { scope: JSON.stringify(scope), fallback }).child(
      child,
    );
  }

  layer(shell: NativeElement, layout: Layout): NativeElement {
    return Layer.new("avatar-layer", {
      dockReceipt: this.dockReceipt,
      dockEpoch: this.dockEpoch,
      version: this.version,
      scope: JSON.stringify(layout.context),
      layoutKey: JSON.stringify([
        this.sidebar,
        layout.view,
        layout.selectedVoyage,
        layout.selectedFleet,
        this.version,
      ]),
    }).child(shell);
  }

  visibleVessels(fleet: Fleet | undefined): Placement[] {
    return fleet
      ? visiblePanels({ root: fleet.root ?? null, members: fleet.placements })
      : [];
  }

  displayedVessels(fleet: Fleet | undefined): Placement[] {
    return fleet
      ? visiblePanels(
          {
            root: fleet.root ?? null,
            members: fleet.placements,
            maximizedPlacement: fleet.maximizedPlacement,
          },
          true,
        )
      : [];
  }

  panelGroup(id: string): PanelGroup | undefined {
    return this.layout
      ? panelGroups(this.layout).find((group) =>
          group.members.some((panel) => panel.id === id),
        )
      : undefined;
  }

  action(
    label: string,
    action: Action | null,
    selected = false,
    rename: RenameTarget | null = null,
    displayLabel = label,
  ): NativeElement {
    const colors = projection();
    const key = JSON.stringify(rename);
    const focus = this.names.get(key)?.focus;
    const fleet = rename?.kind === "fleet";
    const voyage = rename?.kind === "voyage";
    const placement = rename?.kind === "vessel" || rename?.kind === "portal";
    if (rename && this.editing && key === JSON.stringify(this.editing.target))
      return renderNameEditor(this, this.editing.state, rename.id);
    const button = Button.new(`navigation-${key}-${JSON.stringify(action)}`)
      .justify_start()
      .line_height(1.618034)
      .role("button")
      .accessibility_label(
        action?.operation === "create-fleet" ? "Create Fleet" : label,
      )
      .h(fleet ? 45 : placement ? 35 : 38)
      .px(fleet ? 15 : 10)
      .py(0)
      .rounded(fleet ? 0 : 5)
      .overflow_hidden()
      .whitespace_nowrap()
      .tooltip(label)
      .text_size(fleet ? 11 : placement ? 10 : 13)
      .text_color(selected ? "#ded8ef" : colors.muted)
      .bg("#00000000")
      .on_click((event, cx) => {
        if (focus) focus.focus();
        else if (!["create-fleet", "inspect"].includes(action?.operation || ""))
          this.focus.focus();
        if (event.click_count === 2 && rename) this.editName(rename, label, cx);
        else if (action) {
          if (label === "Refresh" && action.operation === "inspect")
            this.refreshActivity(cx);
          this.run(action, cx);
        }
      })
      .children(renderName(rename, displayLabel));
    if (voyage) button.flex_1().min_w(0).px(0);
    if (["create-fleet", "inspect"].includes(action?.operation || ""))
      button.on_mouse_down("left", (_event, cx) => cx.stop_propagation());
    if (focus)
      button
        .track_focus(focus)
        .tab_stop(true)
        .on_key_down((event, cx) => {
          if (event.key === "f2" && rename) {
            this.editName(rename, label, cx);
            cx.stop_propagation();
          }
        });
    return button;
  }

  contextMenu(
    id: string,
    trigger: NativeElement,
    items: MenuItem[],
  ): NativeElement {
    if (this.editing || this.layoutName || !items.length) return trigger;
    return this.menus.render(
      id,
      this.version,
      trigger,
      items.map((item) => ({
        ...item,
        choose: (version, cx) => {
          if (version !== this.version) {
            this.status = "The layout changed. Open the menu again.";
            cx.notify();
            return;
          }
          item.choose(version, cx);
        },
      })),
    );
  }

  statusView(): NativeElement {
    return statusLine(
      this.status || this.worktrees?.status || "",
      this.action("Refresh", { operation: "inspect" }),
    );
  }

  pane(
    tree: Split | null,
    group: PanelGroup,
    path: Extract<Action, { operation: "resize-placement-split" }>["path"] = [],
    members = new Map(group.members.map((panel) => [panel.id, panel])),
  ): NativeElement | null {
    if (!tree) return null;
    if (tree.kind === "leaf") {
      const panel = members.get(tree.placement);
      if (!panel) throw Error("Split placement is unavailable.");
      if (panel.hidden) return null;
      return this.content(
        panel,
        {
          kind: group.owner.kind === "portals" ? "portal" : "vessel",
          id: panel.id,
        },
        group,
      );
    }
    const first = this.pane(tree.first, group, [...path, "first"], members);
    const second = this.pane(tree.second, group, [...path, "second"], members);
    if (!first || !second) return first || second;
    return NativeSplit.new(
      JSON.stringify([this.splitSession, group.owner, path]),
      tree.axis,
      tree.share ?? 5000,
      this.version,
      this.splitReset,
      (revision, share, cx) =>
        this.run(
          {
            operation: "resize-placement-split",
            owner: group.owner,
            path,
            share,
          },
          cx,
          (result, task) => {
            if (result?.status === "applied") return;
            const message = this.status;
            this.run({ operation: "inspect" }, task, () => {
              this.status = message;
            });
          },
          revision,
        ),
    )
      .flex_1()
      .min_w(0)
      .min_h(0)
      .child(first)
      .child(second);
  }

  content(
    placement: Placement,
    scope: VesselContext,
    group: PanelGroup,
  ): NativeElement {
    return renderPanel(this, placement, scope, group);
  }

  sidebarRegion(layout: Layout, voyage: Voyage | undefined): NativeElement {
    return renderSidebar(this, layout, voyage);
  }

  fleetRegion(
    layout: Layout,
    voyage: Voyage | undefined,
    fleet: Fleet | undefined,
  ): NativeElement {
    return renderFleets(this, layout, voyage, fleet);
  }

  groupRegion(group: PanelGroup): NativeElement {
    const root = group.maximizedPlacement
      ? { kind: "leaf" as const, placement: group.maximizedPlacement }
      : group.root;
    const panel = this.pane(root, group);
    const body = div()
      .relative()
      .flex()
      .flex_col()
      .flex_1()
      .min_w(0)
      .min_h(0)
      .p(8);
    if (
      this.layoutName &&
      JSON.stringify(this.layoutName.owner) === JSON.stringify(group.owner) &&
      (group.owner.kind === "portals" || this.layout?.view === "home")
    )
      body.child(Name.new(this.layoutName.state).w(160).h(29));
    if (panel) return body.child(panel);
    if (group.owner.kind === "portals") return body;
    const id = `empty-${JSON.stringify(group.owner)}`;
    const trigger = Button.new(`choose-${id}`)
      .accessibility_label("Choose Vessel content")
      .h(28)
      .px(10)
      .text_size(12)
      .child("Choose content");
    const empty = body
      .items_center()
      .justify_center()
      .child(
        this.creationControl(
          id,
          {
            kind: "placement",
            owner: group.owner,
            insertion: { kind: "empty" },
          },
          trigger,
        ),
      );
    return empty;
  }

  activeRegion(layout: Layout, fleet: Fleet | undefined): NativeElement {
    const group = activeGroups(layout).find(
      (group) => group.owner.kind === "fleet" && group.owner.id === fleet?.id,
    );
    return group ? this.groupRegion(group) : div().flex_1();
  }

  compactPortalContext(): boolean {
    const layout = this.layout;
    const voyage = layout && currentVoyage(layout);
    const context = layout?.context;
    return (
      context?.kind === "portal" &&
      !voyage?.portalLayout?.visible &&
      Boolean(voyage?.portals.some((panel) => panel.id === context.id))
    );
  }

  portalColumn(
    underlay: NativeElement,
    panels: NativeElement,
    voyage: Voyage,
  ): NativeElement {
    const column = voyage.portalLayout;
    if (!column) throw Error("Portal presentation is unavailable.");
    const revision = this.version;
    const split = Column.new(
      `portal-column-${this.splitSession}-${voyage.id}`,
      column.width,
      revision,
      this.splitReset,
      (version, width, cx) =>
        this.run(
          { operation: "set-portal-presentation", voyage: voyage.id, width },
          cx,
          undefined,
          version,
        ),
    )
      .min_w(0)
      .min_h(0)
      .flex_1();
    if (column.mode === "make-room") return split.child(underlay).child(panels);
    return div()
      .relative()
      .flex()
      .flex_1()
      .min_w(0)
      .min_h(0)
      .child(underlay)
      .child(
        split
          .absolute()
          .left(0)
          .right(0)
          .top(0)
          .bottom(0)
          .child(div().size_full())
          .child(panels),
      );
  }

  contextRegion(
    layout: Layout,
    voyage: Voyage | undefined,
    fleet: Fleet | undefined,
  ): NativeElement {
    return renderContext(this, layout, voyage, fleet);
  }

  render(cx: UIContext): NativeElement {
    const animationNotice = take_animation_notice();
    if (animationNotice !== null) {
      if (animationNotice || this.status === this.animationNotice)
        this.status = animationNotice;
      this.animationNotice = animationNotice;
    }
    try {
      acceptDockResult(this, cx);
    } catch (error) {
      this.status = errorMessage(error);
    }
    const ownerNotice = workspace_notice();
    if (ownerNotice.activityRevision !== undefined) {
      try {
        this.readActivity(ownerNotice.activityRevision, cx);
      } catch (error) {
        this.status = errorMessage(error);
      }
    }
    const colors = projection();
    const shell = div()
      .track_focus(this.focus)
      .on_key_down((event, cx) => {
        if (event.key === "escape" && this.drag) {
          this.drag = null;
          cx.notify();
          cx.stop_propagation();
          return;
        }
        if (event.key === "escape" && this.layoutName) {
          const { state } = this.layoutName;
          this.layoutName = null;
          state.release();
          cx.notify();
          cx.stop_propagation();
          return;
        }
        if (event.key === "escape" && this.editing && !this.editing.saving) {
          const retained = this.names.get(JSON.stringify(this.editing.target));
          if (!retained) throw Error("Rename target has no retained focus.");
          this.closeName(this.editing, cx);
          retained.focus.focus();
          cx.stop_propagation();
          return;
        }
        this.shortcut(event, cx);
      })
      .relative()
      .flex()
      .w_full()
      .h_full()
      .text_size(13)
      .bg(colors.background)
      .text_color(colors.foreground)
      .child(Prepared.new(!this.busy))
      .child(listening(this));
    const layout = this.layout;
    if (!layout?.canvas || (!layout.voyages.length && !layout.home))
      return shell
        .flex_col()
        .p(24)
        .child(this.status || "Workspace canvas unavailable")
        .child(Marker.new("workspace-status", "", this.status || ""))
        .child(this.action("Refresh", { operation: "inspect" }));
    const canvas = layout.canvas;
    const voyage = currentVoyage(layout);
    const fleet =
      layout.view === "home"
        ? voyage?.fleets[0]
        : voyage?.fleets.find((item) => item.id === layout.selectedFleet);
    shell.child(
      composeRegions(
        canvas,
        (region) => {
          switch (region) {
            case "sidebar":
              return this.sidebarRegion(layout, voyage);
            case "fleet-strip":
              return this.fleetRegion(layout, voyage, fleet);
            case "active-fleet":
              return this.activeRegion(layout, fleet);
            case "context-bar":
              return this.contextRegion(layout, voyage, fleet);
            case "portals": {
              if (!voyage?.portalLayout?.visible) return null;
              const group = panelGroups(layout).find(
                (group) =>
                  group.owner.kind === "portals" &&
                  group.owner.voyage === voyage.id,
              );
              if (!group) return null;
              return div()
                .flex()
                .flex_col()
                .size_full()
                .bg(colors.background)
                .child(
                  PortalArea.new(`portal-area-${voyage.id}`, {})
                    .child(this.groupRegion(group))
                    .child(Marker.new("portal-area", voyage.id)),
                );
            }
          }
        },
        (underlay, panels) => {
          if (!voyage) throw Error("Portal owner is unavailable.");
          return this.portalColumn(underlay, panels, voyage);
        },
      ),
    );
    if (!this.sidebar && this.chat.present) {
      const chat = this.chat.render(colors, layout.context, true);
      if (chat)
        shell.child(
          Occluding.new().absolute().left(52).top(48).w(256).h(380).child(chat),
        );
    }
    if (this.drag)
      shell.child(
        ArrangementCapture.new((kind, x, y, task) => {
          if (!this.drag) return;
          if (kind === "cancel") {
            this.drag = null;
            task.notify();
            return;
          }
          if (kind === "move") this.moveDrag(x, y, task);
          else this.finishDrag(x, y, task);
        }),
      );
    return this.layer(shell, layout);
  }
}

import { div, svg } from "gpui-kit";
import { Button } from "gpui-base";
import { Marker, NoticeListener, Terminal } from "voyager_native";
import { agentsView } from "./agents.js";
import { Vessel } from "voyager_content_view";
import { projection } from "voyager_theme";
import { take_result } from "voyager_avatar";
import { notice as workspace_notice } from "voyager_workspace";
import { response as validateResponse } from "./validate.js";
import { activityBadge } from "./activity.js";
import { panelFrame } from "./regions.js";
import {
  keyboardPlacement,
  openingPlacement,
  shownPanels,
  terminalBacked,
  visiblePanels,
} from "./panels.js";
import { invoke } from "./workspace.js";
import { processIcon } from "./process-icons.js";
import {
  changedBesidesRevision,
  holding,
  noticed,
  released,
} from "./status.js";
import type { CanvasSurface } from "./canvas-surface.js";
import { layoutItems } from "./menu.js";
import type { MenuItem } from "./menu.js";
import type { PanelGroup } from "./panels.js";
import type {
  AsyncContext,
  Context as UIContext,
  NativeElement,
} from "gpui-kit";
import type { Action } from "../../contract/generated/request";
import type {
  Context,
  Placement,
  Reply,
  Response,
} from "../../contract/generated/response";

export type PanelHost = Pick<
  CanvasSurface,
  | "acceptSnapshot"
  | "action"
  | "activityLimit"
  | "automaticRefresh"
  | "busy"
  | "chat"
  | "collapsedGroups"
  | "contentName"
  | "contextMenu"
  | "dockReceipt"
  | "drag"
  | "editName"
  | "editing"
  | "focus"
  | "focused"
  | "fresh"
  | "hoveredPanel"
  | "layout"
  | "layoutName"
  | "maximizeShortcut"
  | "observedPanels"
  | "openSplit"
  | "openings"
  | "panelLabel"
  | "processError"
  | "processes"
  | "readObservation"
  | "refreshRequested"
  | "reportedActivity"
  | "run"
  | "saveLayout"
  | "splitControl"
  | "splitPreview"
  | "status"
  | "startDrag"
  | "target"
  | "targetDrag"
  | "terminalStatus"
  | "terminals"
  | "version"
  | "workspaceNotice"
>;

function noteFocus(
  workspace: PanelHost,
  id: string,
  cx: UIContext | AsyncContext,
) {
  if (workspace.layout?.view !== "fleet") return;
  cx.spawn(() =>
    invoke({ operation: "focus-vessel", id }, workspace.version).catch(
      () => null,
    ),
  );
}

const VOYAGER_VESSEL = "voyager";

const seenDocks = new WeakMap<PanelHost, string>();

function unopened(workspace: PanelHost) {
  const layout = workspace.layout;
  return Boolean(
    layout &&
    shownPanels(layout).some((panel) => {
      const content = layout.vessels.find((item) => item.id === panel.vessel);
      return (
        content &&
        terminalBacked(content.typeId) &&
        !workspace.openings.has(panel.vessel)
      );
    }),
  );
}

export function inspectNotice(workspace: PanelHost, cx: UIContext) {
  const notice = workspace_notice();
  const changed = changedBesidesRevision(notice, workspace.workspaceNotice);
  workspace.workspaceNotice = notice;
  workspace.refreshRequested = false;
  if (
    !changed &&
    BigInt(notice.revision) <= BigInt(workspace.version) &&
    !unopened(workspace)
  )
    return;
  workspace.automaticRefresh = true;
  try {
    workspace.run({ operation: "inspect" }, cx);
  } finally {
    workspace.automaticRefresh = false;
  }
}

export function giveKeyboardBack(
  workspace: PanelHost,
  cx: UIContext | AsyncContext,
) {
  cx.spawn(async (task) => {
    await Promise.resolve();
    focusDocked(workspace, task);
  });
}

export function inspectOutsideRender(
  workspace: PanelHost,
  cx: UIContext | AsyncContext,
) {
  cx.spawn(async (task) => {
    await Promise.resolve();
    if (!workspace.busy) inspectNotice(workspace, task);
  });
}

export function acceptDockResult(workspace: PanelHost, cx: UIContext) {
  const raw = take_result();
  if (raw !== null) {
    const result: unknown = JSON.parse(raw);
    if (!validateResponse(result)) throw Error("Invalid native dock response");
    if (workspace.acceptSnapshot(result, cx) && result.status === "applied") {
      workspace.dockReceipt = result.requestId;
      workspace.refreshRequested = true;
      giveKeyboardBack(workspace, cx);
      inspectOutsideRender(workspace, cx);
    }
  }
}

export function listening(workspace: PanelHost): NativeElement {
  noticed(workspace);
  const arrived = (cx: UIContext) => noticeArrived(workspace, cx);
  if (!holding(workspace)) return NoticeListener.new(arrived);
  return NoticeListener.new(arrived, (cx) => {
    released(workspace);
    cx.notify();
  });
}

export function noticeArrived(workspace: PanelHost, cx: UIContext) {
  const notice = workspace_notice();
  if (
    notice.revision !== workspace.workspaceNotice.revision ||
    changedBesidesRevision(notice, workspace.workspaceNotice)
  )
    workspace.refreshRequested = true;
  followDockNotice(workspace, cx);
  if (workspace.refreshRequested) inspectOutsideRender(workspace, cx);
}

export function followDockNotice(workspace: PanelHost, cx: UIContext) {
  if (workspace.busy) return;
  const dock = workspace_notice().dockRevision;
  const seen = seenDocks.get(workspace);
  if (seen === undefined) seenDocks.set(workspace, dock);
  else if (seen !== dock) followDock(workspace, seen, dock, cx);
}

function followDock(
  workspace: PanelHost,
  seen: string,
  dock: string,
  cx: UIContext,
) {
  seenDocks.set(workspace, dock);
  cx.spawn(async (task) => {
    await Promise.resolve();
    if (workspace.busy) {
      if (seenDocks.get(workspace) === dock) seenDocks.set(workspace, seen);
      return;
    }
    workspace.run({ operation: "inspect" }, task, (_result, done) =>
      focusDocked(workspace, done),
    );
  });
}

function focusDocked(workspace: PanelHost, cx: AsyncContext) {
  const home = workspace.layout?.context.kind === "workspace";
  if (!home) moveFocus(workspace, "opening", cx);
  if (workspace.chat?.open || workspace.editing || window.has_active_dialog())
    return;
  const target = home
    ? shownPanels(workspace.layout).find(
        (panel) => panel.id === focusedPlacement(workspace),
      )
    : workspace.layout
      ? openingPlacement(workspace.layout)
      : undefined;
  const terminal = target && workspace.terminals.get(target.vessel);
  if (terminal && !terminal.focused()) terminal.focus();
}

const SWITCHES: Action["operation"][] = ["select-fleet", "select-voyage"];

function switched(action: Action, result: Reply) {
  return SWITCHES.includes(action.operation) && result.status === "applied";
}

export function focusSwitched(
  workspace: PanelHost,
  action: Action,
  result: Reply,
  cx: AsyncContext,
) {
  if (!switched(action, result)) return;
  moveFocus(workspace, "keyboard", cx);
  const target = shownPanels(workspace.layout).find(
    (panel) => panel.id === focusedPlacement(workspace),
  );
  const terminal = target && workspace.terminals.get(target.vessel);
  if (workspace.editing || workspace.layoutName || window.has_active_dialog())
    return;
  if (workspace.chat?.open) workspace.chat.input.focus();
  else if (!terminal) refocus(workspace, cx);
  else if (!terminal.focused()) terminal.focus();
}

const focusedPlacements = new WeakMap<PanelHost, string | null>();

export function focusedPlacement(workspace: PanelHost): string | null {
  return focusedPlacements.get(workspace) ?? null;
}

export function refocus(
  workspace: PanelHost,
  cx: UIContext | AsyncContext,
  action?: Action,
  result?: Reply,
) {
  if (action && result && switched(action, result)) return;
  const target = workspace.focused;
  cx.spawn(async () => {
    await Promise.resolve();
    if (
      workspace.focused === target &&
      !workspace.chat?.open &&
      !workspace.editing &&
      !workspace.layoutName &&
      !window.has_active_dialog()
    )
      workspace.focus.focus();
  });
}

export function moveFocus(
  workspace: PanelHost,
  target: { placement: string } | "opening" | "keyboard",
  cx: UIContext | AsyncContext,
): boolean {
  const layout = workspace.layout;
  const id =
    target === "opening"
      ? (openingPlacement(layout)?.id ?? null)
      : target === "keyboard"
        ? ((
            keyboardPlacement(layout, (panel) =>
              workspace.terminals.has(panel.vessel),
            ) ?? openingPlacement(layout)
          )?.id ?? null)
        : target.placement;
  const changed = id !== focusedPlacement(workspace);
  focusedPlacements.set(workspace, id);
  if (id && changed && typeof target === "object") noteFocus(workspace, id, cx);
  return changed;
}

export function renderPanel(
  workspace: PanelHost,
  placement: Placement,
  scope: Extract<Context, { kind: "vessel" | "portal" }>,
  group: PanelGroup,
): NativeElement {
  const colors = projection();
  const content = workspace.layout?.vessels.find(
    (item) => item.id === placement.vessel,
  );
  if (!content) throw Error("Placement content is unavailable.");
  const terminal = workspace.terminals.get(content.id);
  const opening = workspace.openings.get(content.id);
  const startShell: Extract<Action, { operation: "start-new-shell" }> | null =
    opening?.status === "rejected" &&
    opening.reason === "ended" &&
    content.backend &&
    !content.startPending
      ? {
          operation: "start-new-shell",
          vesselId: content.id,
          expectedBackend: content.backend,
        }
      : null;
  const activity = content.backend
    ? workspace.reportedActivity?.[content.backend]
    : null;
  const badge = activityBadge(activity || undefined, workspace.activityLimit);
  const maximized = group.maximizedPlacement === placement.id;
  const canMaximize = visiblePanels(group).length > 1;
  const entity = scope.kind === "portal" ? "Portal" : "Vessel";
  const title = workspace
    .action(
      workspace.contentName(placement),
      null,
      false,
      scope,
      workspace.panelLabel(placement),
    )
    .w_full()
    .min_w(0)
    .px(0);
  if (!workspace.editing) title.truncate();
  const menu: MenuItem[] = [
    {
      label: "Rename",
      choose: (_version, cx) => workspace.editName(scope, placement.name, cx),
    },
    ...(["right", "bottom"] as const).map((side) => ({
      label: side === "right" ? "Split side by side" : "Split above and below",
      choose: (_version: string, cx: UIContext) =>
        workspace.openSplit(group, placement.id, side, cx),
    })),
    ...(maximized || canMaximize
      ? [
          {
            label: `${maximized ? "Restore" : "Maximize"} ${entity}`,
            choose: (version: string, cx: UIContext) => {
              moveFocus(workspace, { placement: placement.id }, cx);
              workspace.run(
                {
                  operation: "set-placement-maximized",
                  id: placement.id,
                  maximized: !maximized,
                },
                cx,
                undefined,
                version,
              );
            },
          },
        ]
      : []),
    {
      label: `Close ${entity}`,
      choose: (version, cx) =>
        workspace.run(
          { operation: "remove-placement", id: placement.id },
          cx,
          undefined,
          version,
        ),
    },
    ...(scope.kind === "portal" ? layoutItems(workspace, group) : []),
  ];
  return workspace.target(
    `${scope.kind}-${placement.id}`,
    scope,
    panelFrame(
      div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(0)
        .min_h(0)
        .rounded(3)
        .bg(colors.background)
        .on_hover((hovered, cx) => {
          if (hovered) workspace.hoveredPanel = placement.id;
          else if (workspace.hoveredPanel === placement.id)
            workspace.hoveredPanel = null;
          cx.notify();
        })
        .on_mouse_down("left", (_event, cx) => {
          if (moveFocus(workspace, { placement: placement.id }, cx))
            cx.spawn((task) => workspace.readObservation(task));
          cx.notify();
        })
        .on_key_down((event, cx) => {
          workspace.maximizeShortcut(placement.id, event, cx);
        })
        .on_mouse_move((event, cx) => {
          workspace.targetDrag("vessel", placement.id, event, cx);
        })
        .child(
          div()
            .flex()
            .items_center()
            .min_w(0)
            .h(30)
            .flex_shrink_0()
            .px(5)
            .child(
              div()
                .flex_1()
                .min_w(20)
                .child(
                  workspace.contextMenu(
                    `panel-${placement.id}`,
                    div()
                      .w_full()
                      .min_w(0)
                      .overflow_hidden()
                      .flex()
                      .items_center()
                      .gap(6)
                      .text_size(11)
                      .text_color(colors.muted)
                      .on_mouse_down("left", (event, cx) => {
                        workspace.startDrag("vessel", placement.id, event, cx);
                      })
                      .child(
                        processIcon(
                          workspace.observedPanels?.find(
                            (panel) => panel.placementId === placement.id,
                          )?.program || content.typeId,
                        ),
                      )
                      .child(div().flex_1().min_w(0).child(title))
                      .children(
                        terminalBacked(content.typeId) && badge.label
                          ? [
                              div()
                                .text_size(9)
                                .text_color(colors.muted)
                                .accessibility_label(badge.hint)
                                .tooltip(badge.hint)
                                .child(badge.label),
                            ]
                          : [],
                      ),
                    menu,
                  ),
                ),
            )
            .child(
              div()
                .flex()
                .flex_shrink_0()
                .child(workspace.splitControl(placement, group, "right"))
                .child(workspace.splitControl(placement, group, "bottom"))
                .child(
                  Button.new(`maximize-${placement.id}`)
                    .accessibility_label(
                      `${maximized ? "Restore" : "Maximize"} ${entity}`,
                    )
                    .tooltip(`${maximized ? "Restore" : "Maximize"} ${entity}`)
                    .disabled(!maximized && !canMaximize)
                    .opacity(workspace.hoveredPanel === placement.id ? 1 : 0)
                    .hover((element) => element.opacity(1))
                    .focus((element) => element.opacity(1))
                    .w(22)
                    .h(22)
                    .flex_shrink_0()
                    .p(4)
                    .on_mouse_down("left", (_event, cx) =>
                      cx.stop_propagation(),
                    )
                    .child(
                      svg(maximized ? "restore.svg" : "maximize.svg").size(12),
                    )
                    .child(Marker.new("maximize-panel", placement.id))
                    .on_click((_event, cx) => {
                      moveFocus(workspace, { placement: placement.id }, cx);
                      workspace.run(
                        {
                          operation: "set-placement-maximized",
                          id: placement.id,
                          maximized: !maximized,
                        },
                        cx,
                      );
                    }),
                )
                .child(
                  Button.new(`close-${placement.id}`)
                    .accessibility_label(`Close ${entity} ${placement.name}`)
                    .tooltip("Close viewer. The process keeps running.")
                    .opacity(workspace.hoveredPanel === placement.id ? 1 : 0)
                    .hover((element) => element.opacity(1))
                    .focus((element) => element.opacity(1))
                    .w(22)
                    .h(22)
                    .flex_shrink_0()
                    .p(4)
                    .on_mouse_down("left", (_event, cx) =>
                      cx.stop_propagation(),
                    )
                    .child(svg("close.svg").size(12))
                    .child(Marker.new("close-panel", placement.id))
                    .on_click((_event, cx) =>
                      workspace.run(
                        { operation: "remove-placement", id: placement.id },
                        cx,
                      ),
                    ),
                ),
            ),
        )
        .child(
          div()
            .flex_1()
            .min_h(0)
            .children(
              terminalBacked(content.typeId) && terminal
                ? [Marker.new("terminal", placement.id)]
                : [],
            )
            .children(
              workspace.focused === placement.id
                ? [Marker.new("focused-vessel", placement.id)]
                : [],
            )
            .child(
              content.typeId === "agents"
                ? agentsView(
                    workspace.layout!,
                    workspace.processes,
                    workspace.reportedActivity,
                    (id, cx) =>
                      workspace.run({ operation: "reveal-placement", id }, cx),
                    workspace.processError,
                    {
                      collapsed: workspace.collapsedGroups,
                      toggle: (id, cx) => {
                        if (!workspace.collapsedGroups.delete(id))
                          workspace.collapsedGroups.add(id);
                        cx.notify();
                      },
                    },
                    group.owner,
                  )
                : content.typeId !== "terminal"
                  ? Vessel.new(content.id, {
                      vesselId: content.id,
                      typeId: content.typeId,
                    })
                  : terminal
                    ? Terminal.new(terminal).size_full()
                    : div()
                        .p(20)
                        .text_size(12)
                        .text_color(colors.muted)
                        .child(workspace.terminalStatus(content))
                        .children(
                          startShell
                            ? [
                                Button.new(`start-shell-${placement.id}`)
                                  .accessibility_label(
                                    content.id === VOYAGER_VESSEL
                                      ? "Resume"
                                      : "Start new shell",
                                  )
                                  .disabled(workspace.busy || !workspace.fresh)
                                  .child(
                                    content.id === VOYAGER_VESSEL
                                      ? "Resume"
                                      : "Start new shell",
                                  )
                                  .on_click((_event, cx) =>
                                    workspace.run(startShell, cx),
                                  ),
                              ]
                            : [],
                        ),
            ),
        )
        .children(workspace.splitPreview(placement))
        .children(
          workspace.drag?.kind === "vessel" &&
            workspace.drag.target === placement.id &&
            workspace.drag.bounds
            ? [
                div()
                  .absolute()
                  .left(
                    workspace.drag.side === "right"
                      ? workspace.drag.bounds.width / 2
                      : 0,
                  )
                  .top(
                    workspace.drag.side === "bottom"
                      ? workspace.drag.bounds.height / 2
                      : 0,
                  )
                  .w(
                    workspace.drag.side === "left" ||
                      workspace.drag.side === "right"
                      ? workspace.drag.bounds.width / 2
                      : workspace.drag.bounds.width,
                  )
                  .h(
                    workspace.drag.side === "top" ||
                      workspace.drag.side === "bottom"
                      ? workspace.drag.bounds.height / 2
                      : workspace.drag.bounds.height,
                  )
                  .bg("#b3d2e525")
                  .child(Marker.new("move-preview", placement.id)),
              ]
            : [],
        ),
      workspace.focused === placement.id,
      workspace.drag?.kind === "vessel" &&
        (workspace.drag.id === placement.id ||
          workspace.drag.target === placement.id),
    ),
  );
}

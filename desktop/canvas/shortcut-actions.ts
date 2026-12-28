import { isMaximizeShortcut, shortcutOf } from "./shortcuts.js";
import { settingsDialog } from "./settings.js";
import { activeGroups, currentVoyage, visiblePanels } from "./panels.js";
import type { Context as UIContext, KeyEvent } from "gpui-kit";
import type { CanvasSurface } from "./canvas-surface.js";

type Host = Pick<
  CanvasSurface,
  | "busy"
  | "dispatchShortcut"
  | "editing"
  | "focused"
  | "layout"
  | "layoutName"
  | "menus"
  | "openFleetChoices"
  | "openSplit"
  | "panelGroup"
  | "run"
  | "status"
  | "togglePortals"
>;

export class Shortcuts {
  pendingShortcuts: string[] = [];

  constructor(private canvas: Host) {}

  maximizeShortcut(id: string, event: KeyEvent, cx: UIContext) {
    if (
      this.canvas.editing ||
      this.canvas.layoutName ||
      this.canvas.menus?.current
    )
      return;
    if (!isMaximizeShortcut(event)) return;
    const group = this.canvas.panelGroup(id);
    if (
      !group ||
      visiblePanels(group).length < 2 ||
      !visiblePanels(group, true).some((panel) => panel.id === id)
    )
      return;
    cx.stop_propagation();
    if (this.canvas.busy) {
      this.canvas.status =
        "Maximize was not changed while another workspace request was pending.";
      cx.notify();
      return;
    }
    this.canvas.run(
      {
        operation: "set-placement-maximized",
        id,
        maximized: group.maximizedPlacement !== id,
      },
      cx,
    );
  }

  shortcut(event: KeyEvent, cx: UIContext) {
    if (
      this.canvas.editing ||
      this.canvas.layoutName ||
      this.canvas.menus?.current
    )
      return;
    const shortcut = shortcutOf(event);
    if (!shortcut) return;
    if (shortcut.kind === "portals") {
      const voyage = this.canvas.layout
        ? currentVoyage(this.canvas.layout)
        : undefined;
      if (!voyage?.portalLayout) return;
      if (shortcut.presentation)
        this.canvas.run(
          {
            operation: "set-portal-presentation",
            voyage: voyage.id,
            mode:
              voyage.portalLayout.mode === "overlay" ? "make-room" : "overlay",
          },
          cx,
        );
      else this.canvas.togglePortals(voyage, cx);
    } else if (shortcut.kind === "settings") settingsDialog.show();
    else if (this.canvas.busy) this.pendingShortcuts.push(shortcut.key);
    else this.canvas.dispatchShortcut(shortcut.key, cx);
    cx.stop_propagation();
  }

  flushShortcuts(cx: UIContext, applied: boolean) {
    if (!applied) this.pendingShortcuts = [];
    while (!this.canvas.busy && this.pendingShortcuts.length) {
      const key = this.pendingShortcuts.shift();
      if (key) this.canvas.dispatchShortcut(key, cx);
    }
  }

  dispatchShortcut(key: string, cx: UIContext) {
    const layout = this.canvas.layout;
    if (!layout) return;
    const voyage = currentVoyage(layout);
    if (!voyage) return;
    if (key === "t") {
      if (layout.view === "home") return;
      this.canvas.openFleetChoices(voyage, cx);
      return;
    }
    const groups = activeGroups(layout);
    const group =
      groups.find((group) =>
        visiblePanels(group, true).some(
          (panel) => panel.id === this.canvas.focused,
        ),
      ) || groups[0];
    if (!group) return;
    const panels = visiblePanels(group, true);
    const panel =
      panels.find((panel) => panel.id === this.canvas.focused) || panels[0];
    this.canvas.openSplit(
      group,
      panel?.id,
      key === "o" ? "right" : "bottom",
      cx,
    );
  }
}

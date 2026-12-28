import { svg } from "gpui-kit";
import { Button } from "gpui-base";
import { Marker } from "voyager_native";
import { layoutItems } from "./menu.js";
import { panelGroups } from "./panels.js";
import type { NativeElement } from "gpui-kit";
import type { Fleet, Voyage } from "../../contract/generated/response";
import type { MenuItem } from "./menu.js";
import type { CanvasSurface } from "./canvas-surface.js";

type ReopenHost = Pick<CanvasSurface, "layout" | "run" | "worktrees">;

type FleetHost = ReopenHost &
  Pick<
    CanvasSurface,
    "closedFleetItems" | "editName" | "openFleetChoices" | "saveLayout"
  >;
type SidebarHost = Pick<CanvasSurface, "run" | "sidebar">;

export function closedVoyageItems(canvas: ReopenHost): MenuItem[] {
  return (canvas.layout?.voyages || [])
    .filter((item) => item.closed && canvas.worktrees.available(item.cwd))
    .sort((a, b) => {
      const first = BigInt(a.closedOrder || "0");
      const second = BigInt(b.closedOrder || "0");
      return first === second ? 0 : first > second ? -1 : 1;
    })
    .slice(0, 10)
    .map((item) => ({
      label: `Reopen ${item.name}`,
      marker: { role: "reopen-voyage", key: item.id },
      choose: (version, cx) =>
        canvas.run(
          { operation: "reopen-voyage", id: item.id },
          cx,
          undefined,
          version,
        ),
    }));
}

export function closedFleetItems(
  canvas: Pick<ReopenHost, "run">,
  voyage: Voyage,
): MenuItem[] {
  return voyage.fleets
    .filter((item) => item.closed)
    .map((item) => ({
      label: `Reopen ${item.name}`,
      choose: (version, cx) =>
        canvas.run(
          { operation: "reopen-fleet", id: item.id },
          cx,
          undefined,
          version,
        ),
    }));
}

export function fleetMenu(
  canvas: FleetHost,
  fleet: Fleet,
  voyage: Voyage,
): MenuItem[] {
  const items: MenuItem[] = [
    {
      label: "Rename",
      choose: (_version, cx) =>
        canvas.editName({ kind: "fleet", id: fleet.id }, fleet.name, cx),
    },
    {
      label: "New Fleet",
      choose: (_version, cx) => canvas.openFleetChoices(voyage, cx),
    },
  ];
  if (voyage.id !== canvas.layout?.home?.id)
    items.push({
      label: "Close",
      choose: (version, cx) =>
        canvas.run(
          { operation: "close-fleet", id: fleet.id },
          cx,
          undefined,
          version,
        ),
    });
  items.push(...canvas.closedFleetItems(voyage));
  const group = canvas.layout
    ? panelGroups(canvas.layout).find(
        (group) => group.owner.kind === "fleet" && group.owner.id === fleet.id,
      )
    : undefined;
  return group ? [...items, ...layoutItems(canvas, group)] : items;
}

export function sidebarToggle(canvas: SidebarHost): NativeElement {
  return Button.new("toggle-sidebar")
    .child(Marker.new("sidebar-toggle"))
    .accessibility_label(canvas.sidebar ? "Collapse sidebar" : "Expand sidebar")
    .tooltip(canvas.sidebar ? "Collapse sidebar" : "Expand sidebar")
    .w(32)
    .h(32)
    .p(5)
    .child(
      svg(canvas.sidebar ? "sidebar-collapse.svg" : "sidebar.svg").size(17),
    )
    .on_click((_event, cx) =>
      canvas.run({ operation: "set-sidebar", collapsed: canvas.sidebar }, cx),
    );
}

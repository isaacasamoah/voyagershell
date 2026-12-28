import { svg } from "gpui-kit";
import { Button } from "gpui-base";
import { Marker } from "voyager_native";
import { layoutItems } from "./menu.js";
import { panelGroups } from "./panels.js";
export function closedVoyageItems(canvas) {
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
export function closedFleetItems(canvas, voyage) {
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
export function fleetMenu(canvas, fleet, voyage) {
  const items = [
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
  items.push(...closedFleetItems(canvas, voyage));
  const group = canvas.layout
    ? panelGroups(canvas.layout).find(
        (group) => group.owner.kind === "fleet" && group.owner.id === fleet.id,
      )
    : undefined;
  return group ? [...items, ...layoutItems(canvas, group)] : items;
}
export function sidebarToggle(canvas) {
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

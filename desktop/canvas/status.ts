import { div } from "gpui-kit";
import { Marker, Status } from "voyager_native";
import {
  notice,
  take_placement_notice,
  voyager_unbound,
} from "voyager_workspace";
import type { NativeElement } from "gpui-kit";
import type { Reply } from "../../contract/generated/response";

export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

type Notice = {
  closeRevision: string;
  navigationRevision: string;
  packageRevision: string;
};

export function startingNotice(): ReturnType<typeof notice> {
  return {
    revision: "0",
    closeRevision: "0",
    navigationRevision: "0",
    dockRevision: "0",
    packageRevision: "0",
    activityRevision: "0",
  };
}

export function changedBesidesRevision(next: Notice, seen: Notice): boolean {
  return (
    next.closeRevision !== seen.closeRevision ||
    next.navigationRevision !== seen.navigationRevision ||
    next.packageRevision !== seen.packageRevision
  );
}

let held: string | null = null;

export function outcome(reply: Reply, shown?: { status: string }): string {
  if (reply.status === "refused")
    return `Refused. ${reply.message || "Nothing changed."}`;
  if (reply.status === "uncertain")
    return `Uncertain. ${reply.message || "The result was not confirmed."}`;
  const said = reply.message || "";
  return !said && shown && holding(shown) ? shown.status : said;
}

export function noticed(owner: { status: string }): string {
  const taken = take_placement_notice();
  if (taken !== null) {
    owner.status = taken;
    held = taken;
  }
  return owner.status;
}

export function holding(owner: { status: string }): boolean {
  return held !== null && owner.status === held;
}

export function released(owner: { status: string }): void {
  if (holding(owner)) owner.status = "";
  held = null;
}

export function unboundLine(): string {
  return voyager_unbound() ?? "";
}

export function statusLine(
  text: string,
  refresh: NativeElement,
): NativeElement {
  const shown = text || unboundLine();
  const view = div()
    .flex()
    .flex_col()
    .px(12)
    .py(6)
    .child(
      Status.new("workspace-status", shown).text_size(11).text_color("#ffcad3"),
    )
    .child(refresh.child(Marker.new("workspace-refresh")));
  return shown ? view.child(Marker.new("workspace-status", "", shown)) : view;
}

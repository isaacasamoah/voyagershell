import { NameState } from "voyager_native";
import type { Context as UIContext } from "gpui-kit";
import type { RenameTarget } from "../../contract/generated/request";
import type { PlacementOwner as Owner } from "../../contract/generated/response";
import type {
  CanvasSurface,
  Editing,
  LayoutName,
  Name,
  PendingLayout,
  AfterRename,
} from "./canvas-surface.js";

type Host = Pick<
  CanvasSurface,
  "busy" | "closeName" | "fresh" | "run" | "saveName" | "status"
>;

export class Naming {
  editing: Editing | null | undefined;
  afterRename: AfterRename;
  names = new Map<string, Name>();
  layoutName: LayoutName | null | undefined;
  savingLayout: boolean | undefined;
  pendingLayout: PendingLayout;

  constructor(private canvas: Host) {}

  closeName(editing: Editing, cx: UIContext) {
    if (this.editing !== editing) return;
    this.editing = null;
    editing.state.release();
    cx.notify();
  }

  saveName(editing: Editing, cx: UIContext) {
    if (editing.name === undefined) throw Error("No submitted name.");
    this.canvas.run(
      { operation: "rename", target: editing.target, name: editing.name },
      cx,
      (result, cx) => {
        editing.saving = false;
        if (result?.status === "applied") this.canvas.closeName(editing, cx);
        else if (!result || result.status === "uncertain")
          editing.unconfirmed = editing.name;
      },
    );
  }

  editName(target: RenameTarget, value: string, cx: UIContext) {
    if (this.editing) return;
    const state = NameState.new(value);
    const editing: Editing = { target, state, saving: false };
    this.editing = editing;
    const finish: Parameters<NameState["on"]>[1] = (_event, cx) => {
      if (this.editing !== editing || editing.saving) return;
      editing.name = state.value().trim();
      const retained = this.names.get(JSON.stringify(target));
      if (!retained) throw Error("Rename target has no retained name.");
      const current = retained.name;
      if (!editing.name || editing.name === current) {
        if (!editing.name) this.canvas.status = "A name is required.";
        this.canvas.closeName(editing, cx);
        return;
      }
      if (editing.name === editing.unconfirmed || !this.canvas.fresh) {
        this.canvas.status =
          "Name change not confirmed. Refresh before a new edit.";
        cx.notify();
        return;
      }
      editing.saving = true;
      if (this.canvas.busy) editing.pending = true;
      else this.canvas.saveName(editing, cx);
    };
    state.on("submit", finish);
    state.on("blur", finish);
    state.focus();
    cx.notify();
  }

  saveLayout(owner: Owner, cx: UIContext) {
    if (this.layoutName || this.savingLayout) return;
    const state = NameState.new("");
    const editing = { state, owner, submitted: false };
    this.layoutName = editing;
    const finish = (_event: unknown, task: UIContext) => {
      if (this.layoutName !== editing || editing.submitted) return;
      editing.submitted = true;
      const name = state.value().trim();
      this.layoutName = null;
      state.release();
      if (name) {
        this.savingLayout = true;
        this.canvas.run(
          { operation: "save-arrangement", owner, name },
          task,
          () => {
            this.savingLayout = false;
          },
        );
      } else this.canvas.status = "A layout name is required.";
      task.notify();
    };
    state.on("submit", finish);
    state.on("blur", finish);
    state.focus();
    cx.notify();
  }
}

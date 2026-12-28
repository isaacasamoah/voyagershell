export class ArrangementDrag {
  constructor(canvas) {
    this.canvas = canvas;
    this.drag = null;
  }
  startDrag(kind, id, event, cx) {
    if (this.canvas.busy || this.canvas.editing || !this.canvas.layout) return;
    this.drag = {
      kind,
      id,
      version: this.canvas.version,
      voyage: this.canvas.layout.selectedVoyage,
      fleet: this.canvas.layout.selectedFleet,
      x: event.position.x,
      y: event.position.y,
      moved: false,
    };
    cx.notify();
  }
  moveDrag(x, y, cx) {
    if (
      this.drag &&
      !this.drag.moved &&
      Math.hypot(x - this.drag.x, y - this.drag.y) > 7
    ) {
      this.canvas.focus.focus();
      this.drag.moved = true;
      cx.notify();
    }
  }
  targetDrag(kind, id, event, cx) {
    if (!this.drag?.moved || this.drag.kind !== kind || this.drag.id === id)
      return;
    if (kind === "vessel") {
      const origin = this.canvas.panelGroup(this.drag.id);
      const destination = this.canvas.panelGroup(id);
      if (
        !origin ||
        !destination ||
        JSON.stringify(origin.owner) !== JSON.stringify(destination.owner)
      ) {
        if (this.drag.target) {
          this.drag.target = undefined;
          this.drag.bounds = undefined;
          cx.notify();
        }
        return;
      }
    }
    const { x, y, width, height } = event.bounds;
    if (width <= 0 || height <= 0) return;
    let side;
    if (kind === "vessel") {
      const distances = [
        (event.position.x - x) / width,
        1 - (event.position.x - x) / width,
        (event.position.y - y) / height,
        1 - (event.position.y - y) / height,
      ];
      side = ["left", "right", "top", "bottom"][
        distances.indexOf(Math.min(...distances))
      ];
    } else {
      side =
        kind === "voyage"
          ? event.position.y < y + height / 2
          : event.position.x < x + width / 2;
    }
    if (this.drag.target !== id || this.drag.side !== side) {
      Object.assign(this.drag, {
        target: id,
        side,
        bounds: { x, y, width, height },
      });
      cx.notify();
    } else this.drag.bounds = { x, y, width, height };
  }
  finishDrag(x, y, cx) {
    if (!this.drag) return;
    const { kind, id, moved, target, side, bounds, version, voyage, fleet } =
      this.drag;
    this.drag = null;
    if (
      moved &&
      version === this.canvas.version &&
      voyage === this.canvas.layout?.selectedVoyage &&
      fleet === this.canvas.layout?.selectedFleet &&
      target &&
      bounds &&
      ((kind === "vessel" && typeof side === "string") ||
        (kind !== "vessel" && typeof side === "boolean")) &&
      x >= bounds.x &&
      x < bounds.x + bounds.width &&
      y >= bounds.y &&
      y < bounds.y + bounds.height
    ) {
      this.canvas.run(
        kind === "vessel" && typeof side === "string"
          ? { operation: "move-placement", id, target, side }
          : {
              operation: kind === "voyage" ? "move-voyage" : "move-fleet",
              id,
              target,
              before: side === true,
            },
        cx,
      );
    }
    cx.notify();
  }
}

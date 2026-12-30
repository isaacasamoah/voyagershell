import { View, div } from "gpui-kit";
import { Button } from "gpui-base";
import { Marker } from "voyager_native";
import {
  ended,
  folder,
  forget,
  openTerminal,
  output,
  programs,
  read,
  show,
  start,
} from "vessel";

const ASKS =
  'echo ran >> ran; printf "Continue? "; read answer; echo "$answer" >> answered';
const LATER = "echo waiting > later; until [ -e go ]; do sleep 0.1; done";
const WAITS = "echo $$ > reading; exec sleep 600";

export default class extends View {
  init(_props, cx) {
    this.listed = [];
    this.watched = new Set();
    this.ended = 0;
    this.said = "";
    this.list(cx);
  }

  list(cx) {
    cx.spawn(async (cx) => {
      this.listed = await programs();
      for (const { id } of this.listed) this.watch(id, cx);
      cx.notify();
    });
  }

  watch(id, cx) {
    if (this.watched.has(id)) return;
    this.watched.add(id);
    cx.spawn(async (cx) => {
      await ended(id);
      this.ended += 1;
      this.list(cx);
    });
  }

  press(key, work) {
    return Button.new(key)
      .w(80)
      .h(28)
      .child(key)
      .child(Marker.new("vessel-part", key))
      .on_click((_event, cx) => {
        cx.spawn(async (cx) => {
          this.said = await work();
          this.list(cx);
        });
      });
  }

  words(key, shown) {
    return div()
      .h(24)
      .child(shown)
      .child(Marker.new("vessel-part", key, shown));
  }

  render() {
    const lives = this.listed
      .map(({ life }) => life.state)
      .sort()
      .join(" ");
    const running = () =>
      this.listed.filter(({ life }) => life.state === "running").pop().id;
    return div()
      .flex()
      .flex_col()
      .gap(8)
      .p(12)
      .child(this.words("programs", `[${lives}] ended ${this.ended}`))
      .child(this.words("said", this.said))
      .child(
        this.press("start", async () => {
          const started = await start("sh", ["-c", ASKS], folder());
          return `started ${started.life.state}`;
        }),
      )
      .child(
        this.press(
          "show",
          async () => `shown ${(await show(running())).state}`,
        ),
      )
      .child(
        this.press("forget", async () => {
          await forget(running());
          return "forgot";
        }),
      )
      .child(
        this.press("open", async () => {
          await openTerminal(`${folder()}/notes`, []);
          return "opened";
        }),
      )
      .child(
        this.press("later", async () => {
          await output(read("sh", ["-c", LATER], folder()));
          await openTerminal(folder(), []);
          return "opened later";
        }),
      )
      .child(
        this.press("read", async () => {
          output(read("sh", ["-c", WAITS], folder()));
          return "reading";
        }),
      );
  }
}

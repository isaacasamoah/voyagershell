import { View, div } from "gpui-kit";
import { Button } from "gpui-base";
import { Marker } from "voyager_native";
import { data } from "vessel";

const WORD = "Count";

export default class extends View {
  init(_props, cx) {
    this.step = JSON.parse(data()).step;
    this.count = 0;
  }
  render() {
    const shown = `${WORD} ${this.count}`;
    return div()
      .flex()
      .flex_col()
      .gap(8)
      .p(12)
      .child(
        div()
          .h(24)
          .child(shown)
          .child(Marker.new("vessel-part", "counter", shown)),
      )
      .child(
        Button.new("add")
          .w(80)
          .h(28)
          .child("Add")
          .child(Marker.new("vessel-part", "counter-add"))
          .on_click((_event, cx) => {
            this.count += this.step;
            cx.notify();
          }),
      );
  }
}

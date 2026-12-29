import { div, View } from "gpui-kit";
import { Button } from "gpui-base";
import { data } from "vessel";

const { step } = JSON.parse(data());

export default class Tally extends View {
  init() {
    this.count = 0;
  }

  render() {
    return div()
      .flex()
      .flex_col()
      .gap(8)
      .p(12)
      .child(`Count: ${this.count}`)
      .child(
        Button.new("add")
          .child(`Add ${step}`)
          .on_click((_event, cx) => {
            this.count += step;
            cx.notify();
          }),
      );
  }
}

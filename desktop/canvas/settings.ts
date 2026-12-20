import { div } from "gpui-kit";
import { Button } from "gpui-base";
import { Marker } from "voyager_native";
import {
  cancel_restart,
  restart_voyager,
  settings,
  settings_change,
} from "voyager_workspace";
import { settingsView as validateView } from "./validate.js";
import { errorMessage } from "./status.js";
import { actionButton, dialogActions } from "./ui.js";
import type { NativeElement } from "gpui-kit";
import type { View } from "../../contract/generated/settingsView";

function read(): View {
  const view: unknown = JSON.parse(settings());
  if (!validateView(view)) throw Error("Invalid settings from the application");
  return view;
}

class Settings {
  private open = false;
  private revision = "";
  private refusal = "";

  show(): void {
    if (this.open) return;
    this.open = true;
    this.refusal = "";
    window.open_dialog(() => this.render() || div(), {
      escape_dismissable: false,
      backdrop_dismissable: false,
    });
    window.refresh();
  }

  private close(): void {
    this.open = false;
    window.close_dialog();
    window.refresh();
  }

  private ask(effect: () => void): void {
    try {
      effect();
      this.refusal = "";
    } catch (error) {
      this.refusal = errorMessage(error);
    }
    window.refresh();
  }

  private choose(value: string): void {
    this.ask(() => {
      const view: unknown = JSON.parse(
        settings_change(this.revision, "voyager.agent", value),
      );
      if (!validateView(view))
        throw Error("Invalid settings from the application");
    });
  }

  private restart(view: View): NativeElement {
    const { button, phase, line, cancel } = view.restart;
    const section = div()
      .flex()
      .flex_col()
      .gap(6)
      .child(
        div()
          .flex()
          .child(
            actionButton("settings-restart", button)
              .child(button)
              .child(Marker.new("settings-restart", "", phase ?? ""))
              .on_click(() => this.ask(restart_voyager)),
          ),
      );
    if (!line) return section;
    const under = div()
      .flex()
      .items_center()
      .gap(8)
      .child(
        div()
          .text_size(12)
          .child(line)
          .child(Marker.new("settings-restart-line", "", line)),
      );
    if (cancel)
      under.child(
        actionButton("settings-restart-cancel", cancel)
          .child(cancel)
          .child(Marker.new("settings-restart-cancel"))
          .on_click(() => this.ask(cancel_restart)),
      );
    return section.child(under);
  }

  render(): NativeElement | null {
    if (!this.open) return null;
    let view: View;
    try {
      view = read();
    } catch (error) {
      return this.frame(
        div()
          .text_size(12)
          .child(errorMessage(error))
          .child(Marker.new("settings-error", "", errorMessage(error))),
      );
    }
    if (view.revision !== this.revision) this.refusal = "";
    this.revision = view.revision;
    const content = div()
      .flex_1()
      .flex()
      .flex_col()
      .gap(10)
      .child(div().text_size(14).child("Agent"))
      .child(
        div()
          .flex()
          .gap(8)
          .children(
            view.choices.map(({ id: value, name }) =>
              actionButton(`settings-agent-${value}`, `Voyager agent ${name}`)
                .child(view.agent === value ? `${name} (chosen)` : name)
                .child(
                  Marker.new(
                    "settings-agent",
                    value,
                    view.agent === value ? "chosen" : "",
                  ),
                )
                .on_click(() => this.choose(value)),
            ),
          ),
      )
      .child(
        div()
          .text_size(12)
          .child(view.status)
          .child(Marker.new("settings-status", "", view.status)),
      )
      .child(this.restart(view))
      .child(
        div()
          .text_size(11)
          .child(view.path)
          .child(Marker.new("settings-path", "", view.path)),
      )
      .child(
        div()
          .text_size(11)
          .child(view.orchestration.path)
          .child(
            Marker.new(
              "settings-orchestration-path",
              "",
              view.orchestration.path,
            ),
          ),
      );
    if (view.orchestration.error)
      content.child(
        div()
          .text_size(12)
          .text_color("#e8a0a0")
          .child(view.orchestration.error)
          .child(
            Marker.new(
              "settings-orchestration-error",
              "",
              view.orchestration.error,
            ),
          ),
      );
    const message = view.error ?? this.refusal;
    if (message)
      content.child(
        div()
          .text_size(12)
          .text_color("#e8a0a0")
          .child(message)
          .child(Marker.new("settings-error", "", message)),
      );
    return this.frame(content);
  }

  private frame(content: NativeElement): NativeElement {
    return div()
      .id("settings-dialog")
      .role("dialog")
      .accessibility_label("Settings")
      .w(560)
      .p(16)
      .flex()
      .flex_col()
      .gap(10)
      .rounded(10)
      .border_1()
      .border_color("#c0b1f030")
      .bg("#17191d")
      .text_color("#ded8ef")
      .on_key_down((event, cx) => {
        if (event.key === "escape") {
          this.close();
          cx.stop_propagation();
        }
      })
      .child(Marker.new("settings", "dialog"))
      .child(div().text_size(14).child("Settings"))
      .child(
        div()
          .flex()
          .gap(16)
          .child(
            div()
              .w(120)
              .flex_shrink_0()
              .flex()
              .flex_col()
              .child(
                Button.new("settings-section-voyager")
                  .accessibility_label("Voyager settings")
                  .h(28)
                  .px(10)
                  .justify_start()
                  .rounded(4)
                  .bg("#c0b1f014")
                  .text_size(13)
                  .child("Voyager")
                  .child(Marker.new("settings-section", "voyager")),
              ),
          )
          .child(content),
      )
      .child(
        dialogActions().child(
          actionButton("settings-close", "Close settings")
            .child("Close")
            .on_click(() => this.close()),
        ),
      );
  }
}

export const settingsDialog = new Settings();

import { div, svg } from "gpui-kit";
import { Button } from "gpui-base";
import {
  Composer,
  ComposerState,
  ComposerMarker,
  Marker,
  MeasureHeight,
  FollowScroll,
} from "voyager_native";
import { observe, send } from "./conversation.js";
import type { AsyncContext, Context, NativeElement } from "gpui-kit";
import type { Context as DockContext } from "../../contract/generated/response";
import type { Snapshot } from "../../contract/generated/conversationSnapshot";
import type { projection } from "voyager_theme";

export class Chat {
  open: boolean;
  present: boolean;
  transition: number;
  heights: Record<string, number>;
  observing: boolean;
  outgoing: string[];
  sentAfter: string | undefined;
  state: Snapshot | null;
  error: string;
  input: ComposerState;
  constructor(cx: AsyncContext) {
    this.open = false;
    this.present = false;
    this.transition = 0;
    this.heights = {};
    this.observing = false;
    this.outgoing = [];
    this.sentAfter = undefined;
    this.state = null;
    this.error = "";
    this.input = ComposerState.new("Message Voyager");
    this.input.on("submit", (_event, cx) => this.submit(cx));
  }

  toggle(cx: Context) {
    this.open = !this.open;
    const transition = ++this.transition;
    if (this.open) {
      this.present = true;
      this.input.focus();
    } else
      cx.spawn(async (task) => {
        await task.sleep(180);
        if (!this.open && this.transition === transition) {
          this.present = false;
          task.notify();
        }
      });
    if (this.open && !this.observing) {
      this.observing = true;
      cx.spawn(async (task) => {
        try {
          while (this.open) {
            const next = await observe(this.state?.version ?? null);
            if (next) {
              this.state = next;
              task.notify();
            }
            await task.sleep(50);
          }
        } catch (error) {
          this.error = error instanceof Error ? error.message : String(error);
          task.notify();
        }
        this.observing = false;
      });
    }
    cx.notify();
  }

  submit(cx: Context) {
    const text = this.input.value();
    if (!text.trim()) return;
    this.input.set_value("");
    this.error = "";
    if (this.outgoing.push(text) === 1)
      cx.spawn((task) => this.sendOutgoing(task));
    cx.notify();
  }

  async sendOutgoing(task: AsyncContext) {
    while (this.outgoing.length) {
      let refused = false;
      this.sentAfter = this.lastUserMessage();
      try {
        const result = await send({
          operation: "send",
          text: this.outgoing[0]!,
        });
        if (result.delivery !== "accepted")
          this.error = result.error || "Request refused";
        refused = result.delivery === "rejected";
      } catch (error) {
        this.error = error instanceof Error ? error.message : String(error);
        refused = true;
      }
      if (refused) this.returnToComposer();
      else {
        this.state = await observe(null).catch(() => this.state);
        this.outgoing.shift();
      }
      task.notify();
    }
  }

  lastUserMessage(): string | undefined {
    return this.state?.messages.findLast(({ role }) => role === "user")?.id;
  }

  waiting(): string[] {
    const last = this.lastUserMessage();
    const recorded = last && last !== this.sentAfter;
    return this.outgoing.slice(recorded ? 1 : 0);
  }

  returnToComposer() {
    const words = [...this.outgoing.splice(0), this.input.value()];
    this.input.set_value(words.filter(Boolean).join(" "));
  }

  toggleView(colors: ReturnType<typeof projection>): NativeElement {
    return Button.new("chat-toggle")
      .accessibility_label(this.open ? "Close chat" : "Chat")
      .w(24)
      .h(24)
      .p(3)
      .rounded(5)
      .text_color(this.open ? colors.accent : colors.muted)
      .child(Marker.new("chat-toggle"))
      .on_click((_event, cx) => this.toggle(cx))
      .child(svg("chat.svg").w(18).h(16));
  }

  measure(
    region: "sidebar" | "heading" | "navigation" | "messages",
    height: number,
    cx: Context,
  ) {
    if (
      !Number.isFinite(height) ||
      height <= 0 ||
      Math.abs((this.heights[region] || 0) - height) < 0.5
    )
      return;
    this.heights[region] = height;
    cx.notify();
  }

  availableHeight(): number {
    return Math.max(
      0,
      (this.heights.sidebar || 0) -
        (this.heights.heading || 0) -
        (this.heights.navigation || 0),
    );
  }

  render(
    colors: ReturnType<typeof projection>,
    _context: DockContext,
    compact = false,
  ): NativeElement | null {
    const panel = div()
      .id("voyager-chat")
      .flex()
      .flex_col()
      .w_full()
      .flex_shrink_0()
      .h(
        this.open
          ? Math.min(
              Math.max(48, Math.min(320, this.availableHeight())),
              48 + (this.heights.messages || 0),
            )
          : 0,
      )
      .min_h(0)
      .opacity(this.open ? 1 : 0)
      .transition("height", 180)
      .transition("opacity", 180)
      .overflow_hidden()
      .bg(compact ? "#16181c" : "#00000000");
    if (!this.present) return panel;
    const messages = div()
      .flex()
      .flex_col()
      .w_full()
      .min_h(1)
      .px(12)
      .py(4)
      .gap(10);
    const waiting = this.waiting().map((text, place) => ({
      id: `waiting-${place}`,
      role: "user",
      text,
    }));
    for (const message of [...(this.state?.messages || []), ...waiting]) {
      messages.child(
        div()
          .flex()
          .flex_col()
          .gap(5)
          .child(
            div()
              .text_size(8)
              .text_color(colors.muted)
              .child(message.role === "user" ? "You" : "Voyager"),
          )
          .child(
            div()
              .text_size(11)
              .line_height(1.8)
              .text_color(colors.foreground)
              .child(message.text),
          )
          .child(Marker.new("chat-message", message.id, message.text)),
      );
    }
    const phase = this.state?.phase || "idle";
    const active = phase === "working";
    if (active) {
      const thinking = "Thinking…";
      messages.child(
        div()
          .text_size(10)
          .text_color(colors.muted)
          .child(thinking)
          .child(Marker.new("chat-status", "", thinking)),
      );
    }
    const error = this.error || this.state?.error;
    if (error)
      messages.child(
        div()
          .text_size(11)
          .text_color(colors.foreground)
          .child(error)
          .child(Marker.new("chat-error", "", error)),
      );
    if (this.state && this.state.omitted !== "0")
      messages.child(
        div()
          .text_size(10)
          .text_color(colors.muted)
          .child("Showing recent messages"),
      );
    panel.child(
      div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(0)
        .child(
          FollowScroll.new(
            "voyager-chat-messages",
            `${this.state?.version || "0"}:${this.heights.messages || 0}:${this.heights.sidebar || 0}`,
          )
            .flex_1()
            .min_h(0)
            .child(
              MeasureHeight.new("chat-message-content", (height, cx) =>
                this.measure("messages", height, cx),
              )
                .flex_shrink_0()
                .child(messages),
            ),
        )
        .child(Marker.new("chat-messages")),
    );
    return panel.child(
      div()
        .flex()
        .items_center()
        .h(32)
        .flex_shrink_0()
        .mx(12)
        .mt(4)
        .mb(8)
        .px(5)
        .border_1()
        .border_color("#ffffff14")
        .rounded(8)
        .child(Composer.new(this.input).flex_1().min_w(0))
        .child(ComposerMarker.new(this.input))
        .child(
          Button.new("chat-send")
            .accessibility_label("Send")
            .tooltip("Send")
            .w(24)
            .h(24)
            .p(0)
            .justify_center()
            .text_size(15)
            .text_color(colors.muted)
            .on_click((_event, cx) => this.submit(cx))
            .child("↑")
            .child(Marker.new("chat-send", "", "Send")),
        ),
    );
  }
}

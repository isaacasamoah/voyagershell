import { View, div } from "gpui-kit";
import { Button, Scrollbar, v_virtual_list } from "gpui-base";
import { Marker } from "voyager_native";
import { cancel, data, folder, output, read } from "vessel";
import { LOG, age, agesChanged, commits } from "./commits.js";

const ROW = 24;
const SHORT = 7;
const LOOK_EVERY = 1500;
const AGES_EVERY = 60;

async function listing(id) {
  const { output: text, error, end } = await output(id);
  if (end.state === "exited" && end.code === 0)
    return { listed: commits(text) };
  const ended =
    end.state === "exited" ? `git ended with code ${end.code}` : end.why;
  return { failure: error.trim() || ended };
}

function mark(key, words) {
  return Marker.new("vessel-part", key, words);
}

function button(key, words, pressed, cx) {
  const { colors, radius } = cx.theme();
  return Button.new(key)
    .px(12)
    .py(4)
    .border_1()
    .border_color(colors.border)
    .rounded(radius.sm)
    .cursor_pointer()
    .child(words)
    .child(mark(key))
    .on_click((_event, cx) => pressed(cx));
}

function note(words, action) {
  const said = words ? div().child(words).child(mark("note", words)) : null;
  return div()
    .flex()
    .flex_col()
    .items_start()
    .gap(8)
    .p(12)
    .when(said, (column) => column.child(said))
    .when(action, (column) => column.child(action));
}

function row(commit, index, now, cx) {
  const { colors, typography } = cx.theme();
  const short = commit.hash.slice(0, SHORT);
  const when = age(commit.time, now);
  return div()
    .flex()
    .items_center()
    .gap(12)
    .w_full()
    .h(ROW)
    .px(12)
    .child(
      div()
        .w(64)
        .flex_shrink_0()
        .font_family(typography.mono)
        .text_color(colors.muted_foreground)
        .child(short),
    )
    .child(div().flex_1().min_w(0).truncate().child(commit.subject))
    .child(
      div()
        .w(140)
        .flex_shrink_0()
        .truncate()
        .text_color(colors.muted_foreground)
        .child(commit.author),
    )
    .child(
      div()
        .w(64)
        .flex_shrink_0()
        .text_right()
        .text_color(colors.muted_foreground)
        .child(when),
    )
    .child(
      mark(
        `commit-${index}`,
        [short, commit.subject, commit.author, when].join("\t"),
      ),
    );
}

export default class GitGraph extends View {
  init(_props, cx) {
    this.folder = data().folder ?? folder();
    this.aged = 0;
    cx.spawn(async (cx) => {
      for (;;) {
        await cx.sleep(LOOK_EVERY);
        this.freshenAges(cx);
      }
    });
    this.load(cx);
  }

  freshenAges(cx) {
    const now = Date.now() / 1000;
    if (now - this.aged < AGES_EVERY) return;
    if (!agesChanged(this.shown.listed ?? [], this.drawn, now)) return;
    this.aged = now;
    cx.notify();
  }

  load(cx) {
    const id = read("git", LOG, this.folder);
    this.shown = { reading: id };
    cx.spawn(async (cx) => {
      const shown = await listing(id);
      if (this.shown.reading !== id) return;
      this.shown = shown;
      cx.notify();
    });
    cx.notify();
  }

  stop(cx) {
    cancel(this.shown.reading);
    this.shown = {};
    cx.notify();
  }

  list(listed, cx) {
    const now = Date.now() / 1000;
    this.drawn = now;
    return div()
      .relative()
      .size_full()
      .child(
        v_virtual_list(
          "commits",
          listed.length,
          ROW,
          (index) => listed[index].hash,
          ({ start, end }) =>
            listed
              .slice(start, end)
              .map((commit, at) => row(commit, start + at, now, cx)),
        ).size_full(),
      )
      .child(Scrollbar.vertical("commits").absolute().inset_0());
  }

  body(cx) {
    const { reading, failure, listed } = this.shown;
    if (listed?.length) return this.list(listed, cx);
    if (listed) return note("No commits yet");
    if (failure) return note(failure);
    if (reading)
      return note(
        "Reading Git",
        button("cancel", "Cancel", (cx) => this.stop(cx), cx),
      );
    return note(
      null,
      button("read-again", "Read again", (cx) => this.load(cx), cx),
    );
  }

  render(cx) {
    const { colors } = cx.theme();
    return div().size_full().text_color(colors.foreground).child(this.body(cx));
  }
}

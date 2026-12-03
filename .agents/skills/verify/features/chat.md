# Chat

## Sub-features

The chat panel opens from the sidebar with an empty composer. A typed message
is sent with Return to the bound Voyager, marked as a chat message, through the
same Voyager adapter send that voice uses. Voyager's answer is drawn whole when
its turn ends. The chat follows the newest answer, keeps its draft and messages
when the sidebar collapses, when it closes and opens again and on Home, stops
Voyager's answer with Interrupt, and draws a failed turn with its error.

## How to get to it (user POV)

Open the isolated fixture app with the sidebar open. Open the chat, type a
message and press Return. Watch the answer arrive. Scroll up, collapse the
sidebar, open Home, then send a long message and press Interrupt.

## Driving it with the maintained fixture

Follow the exact doctor and run commands in ../SKILL.md with `--journey chat`.
The Rust journey in tests/native/src/journey/chat.rs owns the recipe. The app
starts the stand-in Voyager in tests/native/src/agent.rs as Voyager's terminal.
It answers a `[chat]` line by running the app's own prompt, display and stop
hooks. A message with the word `hold` streams two parts and waits for the next
line or Escape, `long` gets a 30-line answer and `fail` gets a failed turn. The
chat owner is app/src/chat.rs, the host module is desktop/src/chat.rs and the
panel is desktop/canvas/chat.ts.

- `open-chat` clicks `chat-toggle`. The app has bound a live Voyager, the
  composer is drawn and empty, the send control reads Send, no message is drawn
  and nothing was sent to Voyager.
- `send-message` types a message and presses Return. Voyager's terminal hears
  `[chat] <message>` once, the composer clears, and the message and the answer
  are each drawn once.
- `scroll-and-follow` gets a 30-line answer, drawn at the end of the chat with
  the first message scrolled out. The wheel brings the first message back
  without changing the workspace, and the next answer is drawn at the end again.
- `answer-drawn-whole` (the control case) holds Voyager's answer after two
  parts. While it streams, no part is drawn and the chat shows Thinking and
  Interrupt. A second message releases it. The whole answer is drawn once, and
  the second message gets its own answer.
- `collapse-and-reopen` types a draft and collapses the sidebar, closes and
  reopens the chat and expands the sidebar. The draft and the latest message are
  kept each time.
- `home-with-chat-open` opens Home. The chat stays open with the same draft and
  latest message, and the dock does not move.
- `interrupt` sends the kept draft, which holds Voyager's answer, and clicks
  Interrupt. Voyager's terminal reports the interrupt, Send is drawn again, no
  part of the stopped answer is drawn and nothing more is sent.
- `failed-turn-is-drawn` gets a failed turn, drawn once as "That didn't work."
  and its error.
- `rename-while-voyager-works` holds an answer and renames the selected Fleet.
  The saved name is the typed name while the answer is still in progress, and
  the rename sends nothing to Voyager.
- `typed-reply-only-in-chat` types a line into Voyager's terminal with `hc send`.
  Voyager answers it, and the chat does not change.
- `peek-stays-here` creates a second Fleet, goes back to the first and runs
  `voyager do peek` twice from Voyager's terminal. Each read names the other
  Fleet, and the selected Fleet, the dock, the view and the remembered Vessels
  do not change.

`send-message` observes `sendToHeardMs`, from Return to Voyager's terminal
showing the message. It includes the terminal read, so it compares builds, not
absolute latency.

## Negative control

tests/native/controls/chat.patch makes the chat draw a chat turn's first part
before the turn ends. A candidate built with it must fail `answer-drawn-whole`
on the expectation `while the answer streams, no part of it is drawn, and the
chat shows Thinking and Interrupt`.

tests/native/controls/chat-follow.patch fixes the follow revision in
desktop/canvas/chat.ts and the compiled chat.js, so a new answer no longer
scrolls into view. A candidate built with it must fail `scroll-and-follow` on
the expectation `a long answer is drawn at the end of the chat, with the first
message scrolled out of view`.

tests/native/controls/rename-keeps-keyboard.patch lets a Fleet selection,
answered after the name editor opened, give the keyboard to the open chat, in
desktop/canvas/panel-view.ts and in the compiled panel-view.js. A candidate
built with it must fail `rename-while-voyager-works` on the expectation `the
Fleet's saved name is the typed name while Voyager's turn is still in progress`.

The `interrupt` case has no control of its own.

## Gotchas

The stand-in Voyager reads its terminal byte by byte, so a bare Escape reaches
it at once, as it reaches Claude. Ctrl-D on an empty line still ends it. The
`interrupt` case tells the stopped answer from the earlier held answer, which
has the same two parts, by comparing the drawn chat with its view before the
click. The chat window's refusal when the `voyager`
command is missing is driven by the voyager-command journey's
`chat-says-why-nothing-was-sent`, because only that journey starts the app
without the command. No real model is called. Linux evidence does not
establish another platform.

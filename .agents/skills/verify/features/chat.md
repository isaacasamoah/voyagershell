# Chat

## Sub-features

The chat panel opens from the sidebar with an empty composer. A typed message
is sent with Return to the bound Voyager, marked as a chat message, through the
same Voyager adapter send that voice uses. Voyager's answer is drawn whole when
its turn ends. The chat follows the newest answer, keeps its draft and messages
when the sidebar collapses, when it closes and opens again and on Home, and
draws a failed turn with its error. It has no Interrupt. A message sent while
Voyager works goes the same way as the first.

## How to get to it (user POV)

Open the isolated fixture app with the sidebar open. Open the chat, type a
message and press Return. Watch the answer arrive. Scroll up, collapse the
sidebar and open Home.

## Driving it with the maintained fixture

Follow the exact doctor and run commands in ../SKILL.md with `--journey chat`.
The Rust journey in tests/native/src/journey/chat.rs owns the recipe. The app
starts the stand-in Voyager in tests/native/src/agent.rs as Voyager's terminal.
It answers a `[chat]` line by running the app's own prompt, display and stop
hooks. A message with the word `hold` streams two parts and waits up to 8 s for
the next line or Escape. A `[chat]` line that comes while it waits runs the
prompt hook under the running turn's prompt id, as Claude Code does. With the
word `fold` as well, one answer then covers both messages. Without it, the held
answer ends and the next line is answered in a turn of its own that has no
prompt event, as Claude Code does. `long` gets a 30-line answer and `fail` gets
a failed turn. The
chat owner is app/src/chat.rs, the host module is desktop/src/chat.rs and the
panel is desktop/canvas/chat.ts.

- `opening-the-chat-shows-an-empty-composer-and-sends-nothing` clicks `chat-toggle`. The app has bound a live Voyager, the
  composer is drawn and empty, the send control reads Send, no message is drawn
  and nothing was sent to Voyager.
- `a-sent-message-reaches-voyager-once-and-its-answer-is-drawn-below` types a message and presses Return. Voyager's terminal hears
  `[chat] <message>` once, the composer clears, and the message and the answer
  are each drawn once.
- `the-chat-follows-new-answers-and-the-wheel-scrolls-back` gets a 30-line answer, drawn at the end of the chat with
  the first message scrolled out. The wheel brings the first message back
  without changing the workspace, and the next answer is drawn at the end again.
- `a-streaming-answer-is-hidden-under-thinking-until-drawn-whole` (the control case) holds Voyager's answer after two
  parts. While it streams, no part is drawn and the chat shows Thinking and
  Send. When the turn ends, the whole answer is drawn once and Thinking is gone.
- `a-message-sent-mid-turn-reaches-voyager-and-gets-its-own-answer` sends a second message while an
  answer is held. Voyager reads it while the first answer still runs, nothing
  stops that answer, and it is drawn whole. The chat then shows Thinking again
  while a turn of its own answers the second message, and that answer is drawn
  after the first.
- `a-message-folded-into-the-running-turn-gets-one-answer-for-both` sends a second message while a `fold`
  answer is held. Voyager reads it mid-turn, one answer covering both is drawn
  once after both messages, nothing follows it, and Thinking is gone.
- `collapsing-the-sidebar-or-reopening-the-chat-keeps-the-draft` types a draft and collapses the sidebar, closes and
  reopens the chat and expands the sidebar. The draft and the latest message are
  kept each time.
- `opening-home-keeps-the-chat-draft-and-the-dock-unchanged` opens Home. The chat stays open with the same draft and
  latest message, and the dock does not move. It then clears the draft.
- `a-failed-turn-is-drawn-with-its-error-and-send-returns` gets a failed turn, drawn once as "That didn't work."
  and its error.
- `renaming-a-fleet-mid-turn-saves-at-once-and-sends-voyager-nothing` holds an answer and renames the selected Fleet.
  The saved name is the typed name while the answer is still in progress, and
  the rename sends nothing to Voyager.
- `answers-to-lines-typed-in-voyagers-terminal-stay-out-of-the-chat` types a line into Voyager's terminal with `hc send`.
  Voyager answers it, and the chat does not change.
- `voyager-peeking-another-fleet-leaves-the-selection-and-dock-unchanged` creates a second Fleet, goes back to the first and runs
  `voyager do peek` twice from Voyager's terminal. Each read names the other
  Fleet, and the selected Fleet, the dock, the view and the remembered Vessels
  do not change.

`a-sent-message-reaches-voyager-once-and-its-answer-is-drawn-below` observes `sendToHeardMs`, from Return to Voyager's terminal
showing the message. It includes the terminal read, so it compares builds, not
absolute latency.

The `voyager-on-codex` journey's `a-second-chat-message-joins-the-running-turn-without-stopping-it` covers chat
messages sent while a Codex Voyager's turn runs a command.

## Gotchas

The stand-in Voyager reads its terminal byte by byte, so a bare Escape reaches
it at once, as it reaches Claude. Ctrl-D on an empty line still ends it. The
chat window's refusal when the `voyager`
command is missing is driven by the missing-voyager-command journey's
`chat-says-why-nothing-was-sent`, because only that journey starts the app
without the command. No real model is called. Linux evidence does not
establish another platform.

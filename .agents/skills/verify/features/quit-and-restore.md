# Quit and restore

## Sub-features

Ctrl+Q and closing the window both quit and keep. The app closes and leaves
Core, the shells and the saved layout as they were. A warm relaunch, with Core
still running, reattaches the same shells and keeps their screens. A cold
restart, after Core has stopped as it would after a reboot, brings back the
Voyages, Fleets, Vessels, names and selection, and starts a new plain shell for
each Vessel of the selected Fleet. Stop session, from the Home button's context
menu, stops Core and every program it started, then closes the app.

## How to get to it (user POV)

Open the isolated fixture app and type a command into the first terminal.
Press Ctrl+Q. Open the app again with the same profile and type again. Start
a command that keeps printing, quit while it prints, and open the app again.
Close the window and open the app again. Quit, stop Core, and open the app
once more. Right-click Home, choose Stop session… and confirm.

## Driving it with the maintained fixture

Follow the exact doctor and run commands in ../SKILL.md with
`--journey quit-and-restore`. The Rust journey in
tests/native/src/journey/quit_restore.rs owns the recipe. The app quits in
desktop/src/quit.rs through the owner's `Lifecycle` in app/src/client_owner.rs and
decides which terminals to keep or start again in
app/src/families/terminal/lifecycle.rs.

- `launch-starts-exactly-one-voyager-with-a-fresh-session` runs before any chat opens. Core must list one live
  Voyager, a program run as `-n voyager` with a session id. `voyager.json` must
  name it, and the saved Voyager Vessel must hold it and be a Portal on Home.
- `quitting-the-app-leaves-core-and-every-shell-running` prints `QUIT-42`, presses Ctrl+Q, and reads Core with no app
  running. Core, the shell, Core's live terminals and the layout document with
  its version must all be unchanged. It records `quitMillis`, the time from
  sending Ctrl+Q to seeing the app process exit.
- `relaunching-reattaches-to-the-same-shells-with-their-earlier-output` launches again. Core's live terminals, the document and
  its version must be the same as before Quit. Core must still hold `QUIT-42`
  for that terminal, read through `terminal.read`. The Fleet tabs, Vessels and terminals must be drawn with
  the avatar docked where the document says, and `AFTER-42` must reach the same
  shell.
- `a-program-labelled-while-quit-appears-as-a-vessel-after-relaunch` quits, starts a Core terminal labelled
  `voyager.place=fleet:<selected Fleet>` while the app is closed, and launches
  again. The labelled terminal must be drawn as a Vessel of that Fleet, every
  Vessel of the selected Fleet must draw its terminal, and the first terminal
  must still hold `QUIT-42`. The app adopts that terminal in the same instant
  the canvas opens its first terminal, which is the startup race behind a
  refused open ("Layout changed; inspect before opening a terminal").
  The adopted Vessel is also the one the app closes after a cold restart, so
  `a-core-restart-keeps-the-layout-and-starts-new-shells` expects the saved document without the adopted
  Vessel's place in the split, and draws and checks only the other Vessels.
- `relaunch-rebinds-to-the-real-voyager-when-its-saved-terminal-is-wrong` closes the app, writes the id of another
  live terminal into `voyager.json` and launches again. The file must name the
  verified Voyager again, no second Voyager may start, and the planted terminal
  must still run.
- `an-ended-voyager-resumes-its-session-on-the-next-launch` closes the app, kills Voyager's terminal in Core
  and launches again. One live Voyager must run with `--resume` and the session
  that ended, and `voyager.json` must name it.
- `quitting-mid-output-lets-the-command-finish-in-the-same-shell` starts a loop that prints `BUSY-1` to `BUSY-100`
  over ten seconds and then `BUSY-DONE-42`, and quits after `BUSY-3`. While the
  app is closed, the shell must be the same live program, and one read of Core's
  screen must not yet hold `BUSY-DONE-42`. After the relaunch the loop must
  finish in the same shell, and Core's live terminals must be unchanged.
- `closing-the-window-leaves-shells-running-and-relaunch-restores-them` asks the window to close the way a window manager's
  close button does (`WM_DELETE_WINDOW`). The app must exit cleanly and leave
  Core, the shell and Core's live terminals unchanged. The relaunch must draw
  the same Voyage from the same document and version, and `REOPENED-42` must
  reach the same shell.
- `a-core-restart-keeps-the-layout-and-starts-new-shells` quits, stops Core with `Native::stop_core`, and
  launches again, so the app's `hc connect` starts a new Core. The document
  must match the saved one once each content's runtime fields (`backend`,
  `launch`, `startPending`, `shellIntent`) are removed. Each Vessel of the
  selected Fleet must be bound to a new terminal that runs the first shell's
  `argv`, and `COLD-42` must reach the restored shell.
- `stop-session-exits-the-app-and-ends-every-core-program` records each live program, right-clicks Home, chooses Stop
  session… and confirms. The app must exit cleanly, the session's Core must
  stop and remove its socket, and every recorded program must end.

The journey needs no sidebar state and no window size.

## Negative control

A run with `quit-and-restore.patch` fails with two live addresses observed.

A recorded mutant, not the journey's control, routes Ctrl+Q to stop-session.
A candidate built with it must fail `quitting-the-app-leaves-core-and-every-shell-running` on the expectation `Core
is the same process after Quit`, with no Core answering after Quit. Its patch
text is in the PR that introduced `quitting-the-app-leaves-core-and-every-shell-running`.

## Gotchas

No case reads the terminal's pixels after the relaunch, so a build that draws
no terminal text passes this journey. `terminal-scrolling-and-exit` compares the drawn
screen after its own relaunch and catches that build.

The verifier never starts Core. Stopping Core stands in for a reboot. It does
not test a real reboot, a lost socket or a Core that crashes. Bare Xvfb has no
window manager, so `closing-the-window-leaves-shells-running-and-relaunch-restores-them` sends the close request itself, and
minimise cannot be seen. Stop session ends the programs Core started. A
program that detached from its terminal, for example with `setsid`, may
survive, and no case starts one. Closing a Voyage is covered by the native
`close-and-reopen-voyages` journey. Linux evidence does not establish another platform.

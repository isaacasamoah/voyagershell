---
name: project-goals
description: The five goals that say which way to lean when a VoyagerShell choice is open. Use when planning, building or reviewing a change that someone will notice, or that adds a limit, a guard, a prompt, a confirmation or a setting.
---

# Project goals

The principles in `tests/native/declared-invariants.toml` say what must stay true, so read them first. These goals say which way to lean inside them. Where the two conflict, the principle wins.

1. **Talking to it is easy.** It feels like talking to a technical friend who answers naturally and in plain words. (The user, 22 Nov and 19 Dec 2026)
2. **Simple first.** Remove parts before adding them. Add only the nuance that makes it feel natural. (The user, 4 and 17 Dec 2026)
3. **Powerful, and yours to shape.** Anything can be a Vessel. People can change how the app works and looks, and it works with the tools they already use. (The user, 14, 21 and 22 Nov 2026)
4. **Information flows freely.** What one part knows reaches the person and the agents who need it. (The user, 4 Dec 2026)
5. **Free by default.** A limit or a control needs a problem someone has seen, or a risk a user could really reach. One that protects performance or safety without hurting the experience is welcome. (The user, 16 Nov, 2 Dec and 20 Dec 2026)

- When two goals pull apart, choose the better experience and record the choice in one line.
- Before adding a limit, a guard, a prompt or a confirmation, name the problem seen or the way a user reaches it. If you can't, leave it out.
- Code that falls short of a goal is a gap to report. Never reword a goal to match the code. Only the user changes them.

# Home and saved Fleet arrangements

A Fleet's layout menu saves its split tree under a name and loads it again.
[Shared panel arrangements](workspace.md#shared-panel-arrangements) describes
Home and saved arrangements.

Loading checks each saved leaf against the current Fleet and current content
records. It does not replace current backend identities with saved copies.
Ended, unbound and unconfirmed backends remain as they are.

Loading, Home and navigation do not start unbound content. The owner reports
whether it created an initially absent workspace, so only a new workspace gets
the default shell, and persisted unbound data is not treated as a fresh start.
A deliberate creation action can create its own content. A known refused start
may be retried by the explicit Refresh interaction. An uncertain start adopts
the one terminal Core lists for its label, and is otherwise never retried.
These rules implement no process restoration, Home content duplication or
floating-window lifecycle.

Voyager acts at whole Workspace scope and names its own targets, with the dock
as its default target. A Claude Voyager reads the dock through its prompt hook
when it starts on a request, and a Codex Voyager is told of a dock change before
its next turn. A request with a narrower scope can save or load a Fleet
arrangement only when that whole Fleet is in its scope. Only `voyager do peek`
sends a narrower scope today, and it only inspects.

When Voyager creates content, or any caller sends `create-vessel`,
`create-voyage-from-source` or `create-fleet-with-vessel`, the workspace owner
keeps an in-memory list of those exact new content IDs after the document save.
The native view uses that list only for automatic preparation of currently
visible content. Home retains the eligibility without starting anything. A
successful or unconfirmed start consumes it. A known refusal remains eligible
for explicit Refresh. This list is not an authority grant and is not persisted
as a process-recovery mechanism.

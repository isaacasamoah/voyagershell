# Home and saved Fleet arrangements

Home is one retained internal Voyage with one Fleet, kept outside the ordinary
Voyage list. It uses the same panel layout and content controls as any Fleet and
starts with an Agents Vessel. [Workspace](workspace.md) describes it. Opening it
does not start a program or change explicit avatar context.

A Fleet's layout menu saves its current split tree under a name and loads that
Fleet's saved trees. The workspace document retains the current placement and
content records, including placements omitted from the visible tree. Loading
checks each saved leaf against the current Fleet and current content records;
it does not replace current backend identities with saved copies. Missing or
repeated placements and missing content are refused before the owner saves a
change. Ended, unbound and unconfirmed backends remain as they are.

Loading, Home and navigation do not start unbound content. The owner reports
whether it created an initially absent workspace, allowing the default shell
for a new workspace without treating persisted unbound data as a fresh start.
A deliberate creation action can create its own content; a known refused start
may be retried by the existing explicit Refresh interaction. An uncertain
start adopts the one terminal Core lists for its label, and is otherwise never
retried. These boundaries do not implement process
restoration, arbitrary Home content duplication or the separate floating-window
lifecycle.

Voyager acts at whole Workspace scope and names its own targets, with the dock
as its default target. A Claude Voyager reads the dock through its prompt hook
when it starts on a request, and a Codex Voyager is told of a dock change before
its next turn. A request with a narrower scope, such as one from
another Vessel's socket, can save or load a Fleet arrangement only when that
whole Fleet is in its scope. Scoped snapshots expose saved arrangements only
for complete Fleets in the projection. Home changes the displayed view without
changing the dock, and the chat stays available while Home is displayed.

When Voyager successfully creates content, the workspace owner
keeps an in-memory list of those exact new content IDs after the document save.
The native view uses that list only for automatic preparation of currently visible
content. Home retains the eligibility without starting anything. A successful or
unconfirmed start consumes it; a known refusal remains eligible for explicit
Refresh. Inspecting, replaying a receipt, or reopening a workspace does not mint
eligibility for older unbound content. This list is not an authority grant and
is not persisted as a process-recovery mechanism.

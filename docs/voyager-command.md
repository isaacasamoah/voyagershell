# Arrange your VoyagerShell workspace with voyager

`voyager` is the agent command for VoyagerShell. Run it inside a terminal or
agent Vessel, which is a terminal that VoyagerShell shows on its canvas. Any
Vessel can inspect, create a Fleet, rename, set the state of a Fleet it is placed
in, move, remove a placement, select and add a Vessel beside a placement. Voyager, the app's own assistant, can use every
workspace operation except `focus-vessel` and the person's own confirmations,
`confirm-voyage-close` and `cancel-voyage-close`. It can also look at one part of the
workspace without moving the person, read and act on a Vessel's content, and
manage Git worktrees. Herdr Core owns programs and terminals, so start, read,
send to and stop programs with `hc` (`hc --skill`).
You can also add a Vessel type while the app runs ([Make a Vessel type](#make-a-vessel-type)).

A Voyage is a space. A Fleet is a tab in a Voyage. A Vessel is one piece of
content placed in a Fleet, or as a Portal across a Voyage.

## Find the command

`voyager --skill` begins with the full path of the command. VoyagerShell puts
that folder first on `PATH` for each terminal it starts. A program that you
start with `hc run` gets the environment of Core, not of your terminal, so
`voyager` may not be on its `PATH`. Run it by the full path there.

## Find where you are

```sh
voyager status
```

The reply names your Vessel, your Core terminal, the workspace `version` and
each of your placements with its Voyage and its Fleet or Portal owner. Use the
`version` as `expectedVersion` in your next change.

Its `picture` lists the whole workspace, one line per item with the name first
and the id after. It covers each Voyage, its Fleets and its Portals, and every
piece in them. A piece line gives its Vessel type, its Core terminal and the program's
latest `activity` (`working`, `blocked`, `idle`, `done`, `error` or `unknown`),
then `on screen` when it is drawn now and `you` for your own piece. A Voyage or
Fleet marked `open` is the one shown. `Portals visible` says the column is
shown, which says nothing about whether its Voyage is open, so check the
pieces' `on screen`. A piece that is not placed is listed without `on screen`.
Any Vessel gets the same picture, because `inspect` already shows every Vessel
the whole layout.

## Start a program as a Vessel

Start it with `hc run` and label it with the place it belongs:

```sh
hc run --bg --name fix --label voyager.place=fleet:<fleet id> claude "Fix the failing test in x.rs. Report with hc send $HC_TERMINAL_ID when done."
hc run --bg --name shell --label voyager.place=portal:<voyage id> bash
hc run --bg --name review --label voyager.place=fleet:<fleet id>:right:<placement id> claude "Review x.rs."
```

- `fleet:<fleet id>` places it in that Fleet. `portal:<voyage id>` places it
  as a Portal across that Voyage. Take the ids from `voyager status`.
- `fleet:<fleet id>:<side>:<placement id>` splits that placement of the Fleet
  and puts the program on the chosen side of it. `<side>` is `left`, `right`,
  `top` or `bottom`. The placement must belong to that Fleet. Ids hold only
  letters, digits, `.`, `_` and `-`, so a colon always separates the parts.
  Splitting does not resize anything. Only Voyager and the person resize.
- When the person has maximized a placement in that Fleet, your new Vessel
  does not change their view. It joins the split and shows when they restore
  the view. Every placement made through the label counts as a working
  agent's, even one that Voyager starts. If you are Voyager and want the view
  cleared, use `create-vessel` beside a placement instead.
- VoyagerShell adds the Vessel when Core reports the new terminal. A known
  agent program, such as `claude` or `codex`, shows as an agent Vessel. Any
  other program shows as a terminal Vessel.
- An invalid value, a side that is not one of the four, a placement that is
  not in the named Fleet, or a Fleet or Voyage that is not open, places nothing.
  VoyagerShell shows the reason in its status line. Start the program again
  with a corrected label.
- A terminal without the label stays hidden, as before.
- Every `hc run` rule still applies. A child ends with its parent unless you
  pass `--outlive-parent`.

## Read the dock

```sh
voyager focus
```

The reply is the generated `Focus` the app holds now. It has the dock's scope, its
path of names, its working directory and the workspace revision. It is open to every Vessel and changes nothing in the workspace.

```sh
voyager focus --hook claude
```

This form is for Claude Code's `UserPromptSubmit` hook. It prints the focus in
the hook output shape, so Claude sees the dock with every prompt and needs no
tool call. It always exits 0 and prints nothing when the app is not running,
the Vessel has no socket or the app does not answer within 200 ms, so it never
holds or blocks a prompt. It never writes the agent's configuration. Pass it at
launch with `--settings`, for example:

```sh
claude --settings '{"hooks":{"UserPromptSubmit":[{"hooks":[{"type":"command","command":"<full path>/voyager focus --hook claude"}]}]}}'
```

An app older than this request refuses it, and the hook then prints nothing.

## Carry a reply to the app

```sh
voyager reply --hook claude
```

This form is for Claude Code's `MessageDisplay`, `Stop` and `StopFailure`
hooks, which VoyagerShell passes to Voyager at launch with `--settings`. It
reads the hook's JSON from standard input, sends one `reply` request to the
Vessel socket, prints nothing and always exits 0. It gives up after 200 ms. The
app accepts the request only from Voyager's terminal and refuses it from any
other Vessel. An input from a subagent is ignored. [Voyager's
replies](workspace.md#voyagers-replies) describes how the app orders and closes
a turn.

## Load the plain-words skills

```sh
voyager skills --hook claude
```

This form is for Claude Code's `SessionStart` hook, which VoyagerShell passes
to Voyager at launch with `--settings`. It prints pstack's `unslop` and `bro`
skills as added context for spoken replies. It reads them from the installed
pstack when it can, and otherwise from the copy built into the command. It
always exits 0. [Voyager's entry](agent-launch.md#voyagers-entry) says where it
looks.

## If you are Voyager

Voyager is the assistant that the app starts as a hidden Vessel, with no
placement. Its launch gives it rules that no other Vessel has. [Voyager's
start](workspace.md#voyagers-start) describes the launch.

- A prompt that starts with the marker `[spoken]` came by voice. The marker
  stays in the prompt. Answer it to be heard, as the spoken guide in your launch
  prompt says. [How Voyager talks](voice.md#how-voyager-talks) describes that
  guide.
- A prompt that starts with the marker `[chat]` was typed in the chat window.
  Answer it in writing, in your usual written style. The app never speaks it.
- Start every reply with the reply marker `[vy]`. The app keeps only the text
  after the first `[vy]` and removes every later one, so nothing before the
  marker is shown or spoken. `[vy]` replaces any other reply marker that your
  instructions name.
- When the app knows the `voyager` command's path, the focus hook repeats
  the rules at every prompt, because Claude Code ignores
  `--append-system-prompt` when it resumes a conversation. A `[chat]` prompt
  gets the chat rule and the guide without its voice part. Any other prompt
  gets the spoken rules and the whole guide.

[How a turn is marked spoken](workspace.md#how-a-turn-is-marked-spoken) describes
how the app decides which replies to read aloud.

## Change the workspace

```sh
voyager do workspace '{"requestId":"crew-1","expectedVersion":"<version>","action":{"operation":"create-fleet","voyage":"<voyage id>","name":"Review"}}'
```

Every Vessel is offered `inspect`, `create-fleet`, `rename`, `set-fleet-state`, `move-voyage`,
`move-fleet`, `move-placement`, `remove-placement`, `select-voyage` and
`select-fleet`, and `create-vessel` beside a placement of a Fleet. Voyager, the
Vessel whose terminal `voyager.json` names in the profile, is offered every
operation except `focus-vessel`, `confirm-voyage-close` and
`cancel-voyage-close`. Any other request is refused and nothing is queued.

Every operation acts on the target its request names, so a request reaches
anywhere in the workspace. Where the avatar is docked is the default. The dock
note at each prompt says where the person is, so act there unless the request
names somewhere else. Confirming or cancelling a Voyage close stays the
person's. The command refuses both, from Voyager too, and queues nothing.

`dock` is offered only to Voyager. It takes `"context"` as the generated `Context` type and
works as a dock from the avatar does. It takes the user to the target, and a
Vessel target gets the keyboard unless a chat, a rename or a dialog is open.
`docs/workspace.md` describes how the canvas follows it.

```sh
voyager do workspace '{"requestId":"dock-1","expectedVersion":"<version>","action":{"operation":"dock","context":{"kind":"vessel","id":"<placement id>"}}}'
```

From any other Vessel it is refused with "dock is offered only to Voyager",
the exit code is 1 and nothing is queued.

`create-fleet-with-vessel` is offered only to Voyager too. It makes a Fleet
for the person with a first Vessel. That Vessel is a terminal running the named
`launch`, or the default terminal when none is named. Select the Voyage first, because the
request is refused unless its Voyage is the selected one on the Fleet view.
`cwd` is that Voyage's own `cwd` from the layout of an `inspect` reply, not any
directory. A Fleet for an agent stays `create-fleet`, which opens empty.

```sh
voyager do workspace '{"requestId":"fleet-1","expectedVersion":"<version>","action":{"operation":"create-fleet-with-vessel","voyage":"<voyage id>","name":"Review","source":{"kind":"voyage","voyageId":"<voyage id>","cwd":"<voyage cwd>"},"typeId":"terminal"}}'
```

`set-placement-maximized` and `resize-placement-split` are offered only to
Voyager too. `create-vessel` with a `beside` insertion in a Fleet is offered to
every Vessel, and without one only to Voyager. `create-vessel` adds a Vessel of the named `typeId` to a Fleet. Its
`destination` names the owner as `{"kind":"placement","owner":{"kind":"fleet","id":"<fleet id>"},"insertion":...}`.
`insertion` is `{"kind":"empty"}` for an empty Fleet, or
`{"kind":"beside","id":"<placement id>","side":"<side>"}` beside a placement.
The current Fleet is the one `voyager status` and the focus reply show. Only
Voyager may name the Portals as the owner. An agent `launch` from a Vessel other
than Voyager that names no `permissions` starts the agent in its plain mode,
with the arguments a plain `hc run` of it would carry and no bypass flag. Name
`permissions` to get the matching row of the agent table. `set-placement-maximized` takes
`"id":"<placement id>"` and `"maximized":true` to maximize it, or `false` to
restore it. `resize-placement-split` takes the Fleet as `"owner":{"kind":"fleet","id":"<fleet id>"}`,
a `"path"` of `"first"` and `"second"` steps from the Fleet's root split to the
split to resize (an empty path is the root split), and `"share"`, the first
child's part of the split in ten-thousandths, from 1 to 9999. The app still
decides whether the target and the Fleet are valid, as it does for the avatar.

```sh
voyager do workspace '{"requestId":"vessel-1","expectedVersion":"<version>","action":{"operation":"create-vessel","typeId":"terminal","destination":{"kind":"placement","owner":{"kind":"fleet","id":"<fleet id>"},"insertion":{"kind":"empty"}}}}'
voyager do workspace '{"requestId":"max-1","expectedVersion":"<version>","action":{"operation":"set-placement-maximized","id":"<placement id>","maximized":true}}'
voyager do workspace '{"requestId":"resize-1","expectedVersion":"<version>","action":{"operation":"resize-placement-split","owner":{"kind":"fleet","id":"<fleet id>"},"path":[],"share":6000}}'
```

From any other Vessel each is refused with "<operation> is offered only to
Voyager", the exit code is 1 and nothing is queued. `create-vessel` is offered
to any Vessel when its insertion is `beside` a placement of a Fleet, as shown
below.

`remove-placement` takes `"id":"<placement id>"` from `voyager status`. It
takes that placement off the canvas and nothing else. The Vessel's content,
name and data stay, and its program keeps running, so check it with `hc ls`
and stop it with `hc`. A placement that is already off the canvas stays
listed, and removing it again is refused with "Panel is not in this layout"
while its program is live. When Core reports that program ended, or that it
no longer knows the terminal, the removal deletes the placement and its
terminal Vessel instead. A Core that does not answer, or an answer that is
neither, deletes nothing. A Vessel that removes its last placement closes its own
socket.

- `create-fleet` makes an empty Fleet and opens it. Start your program there
  with `--label voyager.place=fleet:<new fleet id>`, and it becomes the
  Fleet's first Vessel. Take the id from the layout in the reply. The Fleet
  shows "Choose content" until a labelled program arrives.
- Give each change a new `requestId`. Repeating the same request returns its
  first result instead of acting twice.
- Each change prints one plain sentence on standard error, before the
  JSON, such as `Renamed the Fleet to Review.`. It names things as the person does and
  carries no id or revision. Say it to the person as it is. A refused or
  uncertain change says so and never claims the change happened. A refused
  change gives the app's reason after "because" when that reason is in plain
  words, as in "...but it was refused because the workspace changed first, so
  nothing changed.", and leaves it out when it holds an id, a number or an
  internal term. The JSON on
  standard output is unchanged. The sentence is on standard error, so pipe
  standard output alone into `jq`. Do not use `2>&1` there, because the
  sentence is not JSON.
- The exit code is 0 when the change applied, 1 when it was refused and 2 when
  its result is uncertain. After an uncertain result, run `voyager status`
  before you repeat anything.
- A refusal that says the layout changed means another change landed first.
  Run `voyager status` and use the new `version`.

## Set your Fleet's state

A Fleet shows one state word on its tab. The word names the phase of the
Fleet's main line of work, and the Fleet's owner sets it when that line hands
off to the next phase. The owner is the lead of the Fleet, or the one agent doing
the work when the Fleet has no lead. A part of the work that moves at its own
pace gets its own Fleet. Side tasks go in the line that sits beside the word,
and the line may change as often as the work does.

```sh
voyager do workspace '{"requestId":"state-1","expectedVersion":"<version>","action":{"operation":"set-fleet-state","fleet":"<fleet id>","word":"build","line":"writing the parser"}}'
```

`word` is 1 to 32 characters on one line, with no space at either end. `line` is
one line and may be empty.
Take the Fleet id from `voyager status`. An agent may set the state of a Fleet
that holds one of its placements. Voyager and the person may set any Fleet.
The app records who set the state from the socket the request arrived on, so a
request that names a setter is refused.

A word and its line are a claim, not a measurement. The `activity` in
`voyager status` comes from the program and is never copied into the word.
`voyager status` shows each Fleet's word, line and setter in its `picture`.

The person may list the words that a Fleet can show in an orchestration file,
in the order they work through them, each with its meaning and when to set it.
With a list, any other word is refused, and the refusal names the word and the
listed words with their meanings. Without one, any word works. `voyager --skill`
ends with the list as the running app holds it, or says that no list is set.
Printed outside a Vessel, it says that the list could not be read. Inside a Vessel, if the app refuses or does not answer, it prints that reason instead.

## Create and navigate Vessels

`voyager do workspace` offers a fixed set of operations. Any other is refused
with exit code 1 and nothing queued, and the message says who may use it.

| You want to | Use | Who may |
| --- | --- | --- |
| Add a terminal or agent Vessel to a Fleet | `hc run --label voyager.place=fleet:<fleet id>` | any Vessel |
| Split a placement with a terminal or agent Vessel | `hc run --label voyager.place=fleet:<fleet id>:<side>:<placement id>` | any Vessel |
| Split a placement with a Vessel of any ready type | `create-vessel` with a `beside` insertion | any Vessel |
| Open a Fleet or Voyage | `select-fleet`, `select-voyage` | any Vessel |
| Make a Fleet that holds one new Vessel of any ready type | `create-fleet-with-vessel` | Voyager only |
| Add a Vessel of any ready type to a Fleet without naming a placement | `create-vessel` with an `empty` insertion | Voyager only |
| Maximize or restore a placement | `set-placement-maximized` | Voyager only |
| Resize a split | `resize-placement-split` | Voyager only |
| Take the user to a Vessel | `dock` | Voyager only |
| Add a Vessel to a Portal column | `create-vessel` with a `portals` owner | Voyager only |
| Hide or reveal a placement | `set-placement-hidden`, `reveal-placement` | Voyager only |
| Create a Voyage, close or reopen a Voyage or Fleet, change the canvas, save or load an arrangement | `create-voyage`, `close-voyage`, `reopen-voyage`, `close-fleet`, `reopen-fleet`, `update-canvas`, `save-arrangement`, `load-arrangement` | Voyager only |
| Look at a part of the workspace without moving the person | `voyager do peek` | Voyager only |
| Read or act on a Vessel's content | `voyager do vessel` | Voyager only |
| List, create, open or remove a Git worktree | `voyager do worktree` | Voyager only |
| Confirm or cancel a Voyage close, or move the view to a placement | The person | the person |

Tell the person when a task needs the last row. Do not try to work round it.

Select a Fleet:

```sh
voyager do workspace '{"requestId":"select-1","expectedVersion":"<version>","action":{"operation":"select-fleet","id":"<fleet id>"}}'
```

Create a Vessel of the type `flag` in a new Fleet. The request is refused
unless its Voyage is the selected one. The layout in every reply lists
`voyages` with their ids, such as `voyage-1`, and names the `selectedVoyage`.
Send an `inspect` request, with a `requestId` and the `expectedVersion` like
any other, to read it. Select a Voyage that is not selected
with `{"operation":"select-voyage","id":"<voyage id>"}`. Do not take the id from
`voyager status`, because a Vessel that sits in Home reports an id such as
`home-voyage-5`, which cannot be selected. A name or a Home id is refused with
"Voyage not found". `typeId` is the type's `id`. The reply's layout holds the
new placement.

```sh
voyager do workspace '{"requestId":"flag-1","expectedVersion":"<version>","action":{"operation":"create-fleet-with-vessel","voyage":"<voyage id>","name":"Flags","source":{"kind":"voyage","voyageId":"<voyage id>","cwd":"<voyage cwd>"},"typeId":"flag"}}'
```

Dock on that Vessel with the `dock` request above and
`"context":{"kind":"vessel","id":"<placement id>"}`. Take the new placement's id from the
reply of the create request or from the `picture` of `voyager status`. The sentence says whether the dock happened.
Run `voyager focus` to read it back. Its `scope` names the placement you docked
on.

Add a Vessel of the type `flag` beside a placement of a Fleet. Any Vessel may
do this. From a working agent it keeps the person's maximized placement, and the
new Vessel shows when they restore the view. From Voyager it clears the
maximize, as the person's own split does. Take the Fleet
id and the placement id from the reply of the create request above, or from
`voyager status`. `side` is `left`, `right`, `top` or `bottom`.

```sh
voyager do workspace '{"requestId":"vessel-2","expectedVersion":"<version>","action":{"operation":"create-vessel","typeId":"flag","destination":{"kind":"placement","owner":{"kind":"fleet","id":"<fleet id>"},"insertion":{"kind":"beside","id":"<placement id>","side":"right"}}}}'
```

Maximize a placement, and restore it with `"maximized":false`:

```sh
voyager do workspace '{"requestId":"max-1","expectedVersion":"<version>","action":{"operation":"set-placement-maximized","id":"<placement id>","maximized":true}}'
```

A type that is unknown, still failing its first check or removed is refused,
and the message names the reason.

## Make a Vessel type

A Vessel type is one JSON file. No code, build or restart is needed.

1. Find the profile. It is the folder that was passed to `voyager-shell` as
   `--profile`. Read it from `ps -o args= -C voyager-shell`, or ask the person.
   Never edit a profile that you were not given.
2. Write `<profile>/vessels/<folder>/manifest.json` and an empty file with the
   name that `view.source` gives, in the same folder. Name the folder exactly
   like the type's `id`. Until a type first passes the check, the app finds it by its folder name, not its id, so a refused create shows the problem list only when the folder is named like the id. The `id` is what you pass as `typeId`.
3. Create a Vessel of the type, as above. The app checks the manifest then, and
   again whenever the file's modification time or length changes.

A manifest that works, with one boolean and one action:

```json
{
  "contract": 1,
  "id": "flag",
  "name": "Flag",
  "version": 1,
  "state": {
    "schema": {
      "type": "object",
      "additionalProperties": false,
      "required": ["raised"],
      "properties": { "raised": { "type": "boolean" } }
    },
    "initial": { "raised": false }
  },
  "actions": {
    "flip": {
      "rebase": "always",
      "effect": [{ "op": "set", "path": "raised", "value": "!raised" }]
    }
  },
  "view": { "source": "view.vx" }
}
```

The check enforces these rules.

- The required fields are `contract` (always 1), `id`, `name`, `version`,
  `state`, `actions` (may be `{}`) and `view`. Unknown fields are refused.
- `id` starts with a lowercase letter or digit, then letters, digits, `.`, `-`
  or `_`, at most 64 characters. It must not name a built-in type (`terminal`,
  `agent` or `agents`), and no other package may declare it.
- `state.schema` is JSON Schema for an object. `state.initial` must fit it.
- An action has `rebase` (`by-key`, `always` or `refuse`) and `effect`, a list
  of steps. A step is `set`, `push`, `remove` or `move` with a `path` that
  starts at a state field. Paths may use `.field`, `[0]`, `[*]` and
  `[id=$id]`. A `value` is an expression. Text in it is single-quoted.
- `params` maps each parameter name to `string`, `number`, `boolean`, `null`,
  `any` or a `|` union. An effect reads one as `$name`, and `$uuid` is a fresh id.
- `view.source` must name a file in the package folder.

Today the Vessel draws the type's name, its state and its revision, and a
button for each action that takes no parameters. The person presses the
button. Voyager runs an action with `voyager do vessel`, as [Use a Vessel's
content](#use-a-vessels-content) shows. An action with parameters has no button
yet. `view.source` is checked and not yet drawn. `docs/content.md`, section
"Vessel type manifests", has the full grammar, and
`contract/generated/contentManifest.schema.json` in the repository is the schema.

### See problems and keep the last good version

The check lists every problem, not the first. Each names its place and the
fix, for example `actions.flip.effect[0]: ...`. A refused request shows the
list in its message:

```text
Manifest has 2 problems: <path>: <message>; <path>: <message>
```

A broken edit does not remove a type that once passed. The previous manifest
stays in use and new Vessels use it, while the broken file's problems stay in
the type's catalogue entry. A type that never passed is unavailable with the
same list as its reason. A Vessel that is already open may keep drawing the
manifest it opened with. Create a new Vessel to see an edit.

Removing the folder's manifest or moving the package never deletes a Vessel's
data. Keep each edit to a whole-file rewrite, so the change in modification time or
length is seen.

## Look without moving the person

Voyager reads one part of the workspace with `peek`. It takes the same
`Context` as `dock`, which names a Voyage, Fleet, Vessel, Portal, or
`{"kind":"workspace"}` for everything.

```sh
voyager do peek '{"kind":"fleet","id":"<fleet id>"}'
```

The reply is the reply `inspect` gives, for that part only. Peek changes
nothing. The person's view, the dock, the keyboard and the layout stay as they
were. Use `dock` only when the person wants to go there.

## Use a Vessel's content

Voyager reads and acts on a Vessel's content with `voyager do vessel`. Take the
`expectedVersion` from `inspect` and the Vessel's id from its layout.

```sh
voyager do vessel '{"requestId":"vessel-1","expectedVersion":"<version>","action":{"operation":"describe","vesselId":"<vessel id>"}}'
voyager do vessel '{"requestId":"vessel-2","expectedVersion":"<version>","action":{"operation":"inspect","vesselId":"<vessel id>"}}'
voyager do vessel '{"requestId":"vessel-3","expectedVersion":"<version>","action":{"operation":"invoke","vesselId":"<vessel id>","action":"flip","args":{},"expectedRevision":"<revision>"}}'
```

- `describe` returns the state schema of the Vessel's type.
- `inspect` returns the Vessel's state and its revision, and writes nothing.
- `invoke` runs one action that the type declares, with that action's `args`
  and the revision from `inspect` as `expectedRevision`. If the state changed
  first, it is refused. Inspect again before you retry.

The reply's `status` is `described`, `state`, `invoked`, `rejected`, `limited`
or `uncertain`. The exit code is 0 for the first three, 1 for `rejected` and
`limited`, and 2 for `uncertain`. Never repeat an uncertain `invoke`. Inspect
first.

## Manage Git worktrees

Voyager works with the registered Git worktrees of a Voyage's repository with
`voyager do worktree`. Take the `expectedVersion` and the Voyage's id from
`inspect`.

```sh
voyager do worktree '{"requestId":"worktree-1","expectedVersion":"<version>","voyage":"<voyage id>","action":{"operation":"list"}}'
voyager do worktree '{"requestId":"worktree-2","expectedVersion":"<version>","voyage":"<voyage id>","action":{"operation":"create","name":"<name>","branch":"<branch>","base":"<base>"}}'
```

- `list` names each checkout.
- `create` makes a checkout in the main checkout's `.worktrees` folder, with `name`, `branch` and `base`.
  `create` and `open` (`path`) select the matching Voyage, or create it.
- `remove` (`path`) never forces, deletes a branch or stops a program. A
  checkout that a live program uses is refused.

The reply's `status` is `applied`, `rejected` or `uncertain`, with exit code 0,
1 or 2.

From any other Vessel, `peek`, `vessel` and `worktree` are refused with
"<name> is offered only to Voyager", exit code 1, and nothing is read or
queued. A request travels on one line of at most 1 MiB.

## Check an orchestration file

```sh
voyager config check orchestration.toml
```

This reads a file in the format of the app's orchestration file and needs no
running app or Vessel. It lists the state words when the file is valid. Otherwise it
prints one problem per line, with its line and column when it has one, and exits 1.
A syntax or structure error stops the parse and is printed alone, so check the
file again after fixing it to see any bad values. A
missing file, text that is not UTF-8 or a file over 64 KiB has no position. [Settings](workspace.md#settings)
describes the format.

## Authority

Your Vessel's socket tells VoyagerShell which Vessel is calling. That identity
is advisory. The app uses it to choose the operations the socket offers and to
record who set a Fleet's state, but it is not a security boundary. The command acts with the person's
authority, and any program of the same user can reach the socket. The socket
exists while the Vessel has a placement, shown or closed, and Voyager's socket
exists whether or not it is shown anywhere. Removing the Vessel closes it. It
is a Unix socket. Linux is the
verified platform, and Windows has no socket yet.

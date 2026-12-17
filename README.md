# Lemat

Lemat is a math board that works with a coding agent. You lead a proof or
a calculation one sentence at a time, and the agent writes each step in
LaTeX, checks it, and marks mistakes. The board shows the steps as they
change.

The agent is Claude Code, pi or Codex, through
[Lejce](https://github.com/KrzaQ/lejce). It can run on this machine or in
a folder on another machine over SSH, where your notes and course files
live. Lemat gives it MCP servers: its own (the board) and any you add.

Lemat works well with voice input, for example from
[Kuterlapa](https://github.com/KrzaQ/kuterlapa): dictate into Lemat's text
field like into any other window.

Status: early. `docs/design.md` describes the plan.

## Build

Needs Rust and Node.js.

```sh
make install  # build Lemat.app, put it in ~/Applications, link `lemat` in ~/.local/bin
make run      # development build with live reload
make build    # only build Lemat.app
```

`make help` lists all targets. `APP_DIR` and `BIN_DIR` change where
`make install` puts the app and the link. In Finder, Open With → Lemat
opens a board (`.md`) or a project file (`.toml`).

## Use

Lemat starts with a list of the recent conversations of all projects:
the name, the project and its host, when you last used it, and the first
sentence of the agent's last answer. A click or Enter opens one, and the
arrows choose. Lemat keeps this list on this machine, so it shows without
connecting to any server.

The ☰ button (or Okno → Panel rozmów, ⌘B) opens a panel on the left with
the same list, grouped by project. "+" starts a new conversation in a
project.

Okno → Większa czcionka (⌘=), Mniejsza czcionka (⌘−) and Zwykła czcionka
(⌘0) zoom the whole window, and Lemat keeps the zoom. Drag the edge of
the conversation panel or the side panel to change its width.
A double click on the edge brings back the normal width.

Under the conversation, three bars in one line show the use of the
Claude plan, as Claude last reported it, and the context of the open
conversation: "5h", "7d" and "ctx". The words sit on the bar, as in an
old progress bar. For the plan, the solid part is the use now. The pale
part runs to where the use lands at the reset if you go on as now, and a
red mark at the end says that this pace goes past the limit. The number
on it is "62→103%": the use now and at the reset.
The tooltip says it in words, with the time to the reset. A bar turns
amber above 100% (the context: from 70%) and red near the limit.

"Nowy projekt…" (New project) asks where: this Mac, or a host from
`~/.ssh/config`. Type a few letters to filter the hosts. Then walk the
folders with the arrows and Enter, and pick one. Lemat saves the project
file in its own settings folder, with Claude Code and Opus, and the
boards in `lemat/` in that folder.

You can still open a board file with `lemat path/to/board.md`, or with
Plik → Otwórz (File → Open, ⌘O). With `make run`, pass the file as
`make run BOARD=board.md`. Lemat redraws the board within a second when
the file changes, for example after an edit in another editor.

The panel on the right is the conversation with the agent. Type or
dictate one sentence into the text field and press Enter. The agent
writes the step on the board and checks it. Esc or ⌘. stops it. Its work
(thinking, tool calls) stays folded above each answer; click to open it.
When Claude starts a subagent, the subagent's own tool calls show
indented under its step.

When the agent wants to run a command, or an engine extension asks
something, a dialog shows the question. Return answers yes (or takes
the option), Escape answers no, the arrows move between options. A game
pad through Kuterlapa works the same way. Lemat's own board tools need
no question.

The agent gets all of its own tools (a shell, file edits and the rest),
as when you run it in a terminal in the project folder. Under the text
field you choose:

- the engine (Claude, pi or Codex) and the model, from a list ("Inny…"
  takes a name that is not on it);
- Pytaj (ask) or Auto. Pytaj asks you in the dialog: Claude Code before
  calls its own rules do not allow, pi before every tool call, Codex in
  its `untrusted` mode. Auto lets the engine's classifier decide: Claude
  Code's auto mode, pi's own extensions, Codex's reviewer;
- for Claude, "MCP z serwera": also the MCP servers in Claude Code's own
  settings on the agent's machine. pi and Codex always load theirs.

Lemat saves these choices in the conversation. The same keys in the
settings file (`engine`, `model`, `permissions`, `own_mcp`) are the
defaults for a new conversation. A new engine gets the conversation so
far in a new session. Each answer says who gave it.

Settings live in `lemat.toml` next to the board file. Without the file,
Lemat runs Claude Code (sonnet) on this machine, in the board's folder:

```toml
engine = "claude"          # claude, pi or codex
model = "sonnet"
effort = "medium"          # optional
permissions = "ask"        # ask or auto
own_mcp = false            # Claude Code's own MCP servers there too
host = "server"            # an ssh destination; leave out for this machine
folder = "~/notes/math"    # the agent's folder on that machine
```

### A project on another machine

To keep the boards on a server, next to your notes there, open a project
file instead of a board: any `.toml` file with the settings above and a
`board` key. Keep it anywhere on this machine, for example
`~/lemat/analysis.toml`:

```toml
engine = "claude"
model = "opus"
host = "server"            # an ssh destination
folder = "~/notes/math"    # the project folder there
board = "limit.md"         # the board, inside the folder
```

Lemat then runs the agent in that folder over SSH, keeps the board and
the history there, and forwards its MCP server to the agent with
`ssh -R`. It reads the board over one shared SSH connection
(ControlMaster) twice a second, so an edit there shows up within a
second. SSH must log in without a password prompt (a key or an agent).
When it cannot connect, or the folder is missing, a note at the top of
the board says so, and Lemat tries again every five seconds.

Lemat names the agent's session explicitly, so a Claude Code in a
terminal in the same folder never gets its conversation. Lemat also
turns off your own Claude Code hooks in its sessions, so that a hook
that binds every session in a folder (a chat bridge, say) catches only
your terminal session. Set `hooks = true` to keep them.

The project folder can be the same folder where you work in a terminal.
To keep Lemat's boards apart from your notes, put them in a subfolder:
`board = "lemat/limit.md"`.

The agent changes the board only through Lemat's own MCP tools:
`board_step` writes a step, `board_mark` marks it checked (✓) or wrong
(⚠, with one sentence about the mistake), `board_read` reads the board,
`board_open` opens another board or starts a new task. The board stays
plain Markdown; `docs/board-format.md` describes how it marks the steps.
Lemat serves the tools over HTTP on localhost, on a free port.

On another machine the agent outlives a dropped connection, for example
when the laptop moves to another network. Lejce runs it detached there,
and the work line says "Połączenie zerwane, łączę ponownie (próba 2)…"
while Lemat connects again. Then the answer comes as if nothing had
happened. When the agent cannot start at all, the conversation says
"Wiadomość nie dotarła do agenta", with a "Wyślij ponownie" button, and
Lemat also sends that message along with the next one.

A project has many conversations. Conversation → New conversation (⌘N)
starts one. Lemat keeps each conversation in its own file in `.lemat/` in
the project folder, on the machine where the boards are.
`.lemat/conversations.json` lists them, with the engine, the model and
the last board of each. A project opened from a file opens with the
conversation you used last. When the engine has lost its session, or you
change the engine, Lemat sends the history to a new session.

Rozmowa → Kompaktuj kontekst (⇧⌘K), or two clicks on the "ctx" bar, has
the engine compact its context now. The first click turns the bar into a
"Kompaktować?" button, and the second click confirms. Escape or five
seconds take the button back. The engine then replaces the older
messages with a summary, as it does by itself when the context is nearly
full. The conversation shows "Kontekst skompaktowany: 88,6k → 3,7k".
Lemat keeps the whole history anyway. Claude and pi can do it, Codex cannot.

A board opens where you left it, or at the bottom, at the latest steps,
the first time. While the agent adds steps, the board follows them if
you are at the bottom.

Each conversation has boards of its own. A new conversation starts with
an empty board, which the agent writes with its first step. The line
above the board names its file. When the conversation has more than one
board, the line shows them as tabs, in the order the agent opened them.
A click on a tab shows that board, and the agent's next steps go there. Ask the agent to open the board of
another conversation when you need it.

An older Lemat kept one `lemat.jsonl` next to the board. The first time
Lemat opens such a folder, it copies that file into `.lemat/` as the
first conversation. The old file stays where it is.

Clone with `--recurse-submodules`: Lejce, which runs the agents, is a git
submodule. `make` fetches it if the folder is empty.

## License

MIT or Apache 2.0, at your choice. KaTeX and marked (in `src/vendor/`)
keep their own MIT licenses.

## Credits

Written by krzaq together with Claude (Anthropic), through Claude Code.

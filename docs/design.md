# Design

## What Lemat is

A desktop program (Tauri: Rust and a web view) with two parts in one
window:

- **the board**: a Markdown document with LaTeX, drawn with KaTeX;
- **the conversation** with the agent: what you said, what the agent
  answered, and its work (thinking, tool calls) folded.

You give the agent one sentence at a time: "divide by n squared", "now go
to the limit". The agent turns each sentence into a numbered step on the
board and checks it. A wrong step gets a warning with one sentence about
the mistake. The agent does not fix your step unless you ask: you lead the
proof.

## The agent

Lemat runs the agent through Lejce:

- engine: Claude Code, pi or Codex, with all of its own tools, as in a
  terminal in the same folder;
- host: this machine, or a folder on another machine over SSH;
- one engine process per conversation, kept alive between messages;
- an explicit session id, so that another agent in the same folder (for
  example a Claude Code in a terminal) never gets mixed in.

Two agents in one folder share files, `CLAUDE.md`, memory and the
account's usage limits. That is the point: a terminal session and Lemat
work on the same notes. Claude Code's Edit refuses to change a file that
changed since it was read, so two agents do not overwrite each other's
edits silently.

## The board's MCP server

Lemat serves MCP over HTTP on localhost. For an agent on another machine,
`ssh -R` forwards a port there to it. Tools:

- `board_open`: open a task (a new one, or an existing file);
- `board_step`: add or replace a step;
- `board_mark`: mark a step as checked or wrong, with a note;
- `board_read`: the document as it is now.

The settings add other MCP servers: local ones (forwarded the same way)
and ones on the agent's machine.

## Questions from the agent

Permission prompts and choices (Claude Code's `--permission-prompt-tool`,
pi's extension dialogs) appear in Lemat's window as a dialog, instead of
failing silently in a non-interactive run.

## Projects and conversations

A project is a host and a folder. Claude Code has the same model, but its
host is always this machine. One project holds many conversations, and
they may overlap: one for administration, one general, one for a subject.
The folder gives them a shared context: `CLAUDE.md`, the memory and the
files. The engine reads them as it does in a terminal.

- Each conversation has boards of its own. A new conversation starts with
  an empty board, `<id>.md` next to the board it came from. The file
  appears with the agent's first step. Until then the board says that it
  is empty. The agent opens the board of another conversation only when
  the user refers to it. Each conversation remembers the last board it
  opened, and a line above the board names its file. With more than one
  board, the line shows the conversation's boards as tabs, in the order
  it opened them (`boards` in the index; older conversations find them in
  their history). A click shows that board.
- Each conversation remembers its engine and model. A new conversation
  starts with the project's default engine and model.
- Lemat names a conversation from its date and its first message. The user
  can rename it.
- Terminal sessions in the same folder stay separate. Lemat does not list
  them as conversations. Later, Lemat can search them.

## The start screen and the side panel

Lemat does not resume a conversation when it starts. It shows the recent
conversations of all projects, the newest first. The design follows the
Claude desktop app.

- Each row shows the conversation's name, the project and its host, when
  the user last used it ("2 godz. temu", "wczoraj, 16:29"), and a short
  description: the first sentence of the agent's last answer.
- A click or Return opens the conversation. The arrows choose a row.
  "New conversation" and "New project" are at the end of the list.
- Lemat keeps a copy of the recent conversations on this machine, so that
  the list shows at once. It does not connect to every host when it
  starts. It connects only to the project of the conversation the user
  opens.
- A side panel on the left shows the same list, grouped by project, with
  "New conversation" at the top. A ☰ button opens and closes it.
- "New project" asks for the host, from the hosts in `~/.ssh/config` or
  this machine. Then it asks for the folder, from a list of folders on that
  host. Lemat saves the project file itself, in its own settings folder.
  The user never picks a file in a file dialog.

Later: Kuterlapa gives the game pad to the active program, with a key map
for that program. Lemat then gets its own keys for the side panel, the
list and the engine. One key must always lead back to Kuterlapa's own
control.

## History

Lemat owns the conversation history and the board documents, in its own
format, in the project folder on the agent's machine. Each conversation is
one file in the folder `.lemat/` there. An index in the same folder lists
the conversations with their names, dates, engines, models and last boards.
The start screen reads only the index, so that it does not read every file
over SSH. Lemat copies an old `lemat.jsonl` into `.lemat/` as the first
conversation, and leaves the old file where it is.

A conversation file holds the messages and a `session` line for each engine
session. The engine's own session files only help to resume:

- a new model for the same engine keeps the session;
- a new engine gets the history in a new session;
- a return to an engine that had a session in this conversation resumes
  that session, and Lemat sends only the messages since then (today Lemat
  starts a new session and sends the whole history);
- when a session is gone, Lemat sends the whole history in a new session.

## Settings

One file per project. `engine`, `model`, `permissions` and `own_mcp` are
the defaults for a new conversation. Each conversation keeps its own:

```toml
engine = "claude"          # claude, pi, codex
model = "opus"
permissions = "ask"        # ask: the user approves; auto: the classifier
own_mcp = false            # Claude Code's own MCP servers on that machine too
host = "server"            # an ssh destination; leave out for this machine
folder = "~/notes/math"    # the project folder on that machine

[[mcp]]
name = "example"
url = "http://localhost:8123/mcp"
forward = true             # forward it to the agent's machine with ssh -R
```

With `own_mcp = false`, Lejce starts Claude Code with
`--strict-mcp-config`: the engine uses only the MCP servers that Lemat
gives it. With `true` it also uses the ones in its own settings on the
agent's machine, as in a terminal there. pi and Codex always load theirs:
pi carries Lemat's servers in its own MCP support, so it cannot drop them.

Pytaj (ask) for pi is an extension from Lejce that asks before every tool
call. pi's own extensions (a permission classifier) still judge each call.
Auto for pi leaves the decision to those extensions.

## Steps

1. Done: the board shows a Markdown file and redraws it on change.
2. Done: the conversation through Lejce, with a local engine.
3. Done: the board's MCP server and its tools (`docs/board-format.md`).
4. Done: SSH hosts with forwarded MCP servers, the board and history there.
5. Done: questions from the agent in a dialog.
6. Done: history, and switching engines in a conversation.
7. Done: projects with many conversations, the conversation files in
   `.lemat/`, and Conversation → New conversation.
8. Done: the start screen with the recent conversations, the side panel,
   and "New project".
9. Resume an engine's earlier session after a change of engine.
10. Done: all of the engine's own tools, Pytaj or Auto for each engine,
    the model from a list, and Claude Code's own MCP servers as an option.
11. Later: search in terminal sessions; the game pad through Kuterlapa.

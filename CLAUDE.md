# Lemat — notes for Claude

Lemat is a math board that works with a coding agent (Tauri: Rust in
`src-tauri/`, the web view in `src/`). `docs/design.md` holds the plan and
what is done; `docs/board-format.md` the board file's format.
Expect the author's messages to come from dictation, with words misheard.

## How it fits together

- **Lejce** runs the agents (Claude Code, pi, Codex): a git submodule in
  `lejce/`, shared with Kuterlapa. Engine processes, SSH, forwarded MCP
  servers, permission questions and session ids live there, not here.
  Change Lejce in its own repository, push it first, then move the
  submodule here.
- **What Lemat opens** (`project.rs`, `settings.rs`): a board file on this
  machine with `lemat.toml` beside it, or a project file (`*.toml`) that
  names an engine, a model, a host, a folder and a board.
- **Files** (`files.rs`): every read and write of boards and history goes
  through `Files`, locally or over SSH (one shared ControlMaster
  connection). Never touch the file system or `ssh` around it.
- **The board** (`board.rs`, `watch.rs`, `document.rs`): the open file,
  polled twice a second (polling also works over SSH), and the document
  model of steps and marks in HTML comments.
- **The agent's board tools** (`board_tools.rs`, `mcp.rs`): `board_open`,
  `board_step`, `board_mark`, `board_read`, served over HTTP on 127.0.0.1
  with a random token in the path, because over SSH the port reaches
  another machine. The agent changes the board only through them.
- **The conversation** (`chat.rs`, `history.rs`, `conversations.rs`): one
  worker thread owns the engine and handles one message at a time. A
  project has many conversations: one history file each in `.lemat/` in
  the project folder, listed in `.lemat/conversations.json` with the
  engine, model and last board of each. Lemat owns the history; the
  engine's session only saves sending it again. Switching the engine or a
  lost session sends the history to a new one. The `chat` and
  `chat-progress` events name their conversation.
- **Recent conversations** (`recent.rs`, `board.rs`): a copy of each
  project's index in `recent.json` in Lemat's settings folder, so that
  the start screen and the side panel show without SSH. Lemat refreshes
  it when it opens a project and after each message.
- **New project** (`hosts.rs`, `files::folders`, `project::create`): the
  hosts from `~/.ssh/config`, the folders on a host, and a project file
  in `projects/` in Lemat's settings folder.
- **Tauri wiring** (`lib.rs`): the menu, the commands the web view calls
  (`board_current`, `board_list`, `board_show`, `chat_send`, `chat_stop`,
  `chat_compact`, `chat_set_options`, `chat_models`, `chat_answer`,
  `chat_state`, `recent_list`, `conversation_open`, `conversation_new`,
  `project_hosts`, `project_folders`, `project_create`) and the events it
  gets (`board`, `chat`, `chat-progress`, `chat-running`, `recent`,
  `side-panel`).
- **The web view** (`src/`): `board.js` draws the board, `chat.js` the
  conversation panel (the agent's work folded above each answer, the
  question dialog for the game pad: Return yes, Escape no, arrows choose),
  `sessions.js` the start screen, the side panel (☰) and the "New
  project" dialog, `layout.js` the widths of the panels. The line of
  Claude's plan limits (`work.limits` from Lejce) is in `chat.js`. The
  window's zoom lives in `zoom.rs`. `render.js` and `words.js` are pure, so `node --test`
  checks them.

## Things that are easy to get wrong

- The user dictates into the text field with Kuterlapa, and the game pad
  sends Return and Escape to the window: keyboard handling must work with
  those alone.
- Lemat turns off the user's Claude Code hooks in its sessions by default
  (`hooks` in the settings), so that hooks bound to a folder (a chat
  bridge) catch only the user's terminal session in the same folder.
- Real host names and folders go only in the user's own project files,
  never in examples, tests or commits.

## The repository is public

- No private data in files, file names or commit messages: no host names,
  internal domains, IP addresses, home paths, people's names or personal
  settings. Use generic examples ("server", "~/notes").
- `make hooks` installs a pre-commit hook (`scripts/check-private.sh`). It
  checks staged changes against private patterns kept outside the
  repository. Do not bypass it with `--no-verify`.

## Build and run

- `make install`, `make run`, `make build`, `make test`. `make help` lists
  all targets.
- Third-party code for the web view lives in `src/vendor/`, so that the
  app works offline. No CDN.

## Conventions

- Code, comments and documentation in English. User-facing text may be
  Polish.
- Comments explain why, not what.
- Commits:
  - subject in imperative mood, under about 70 characters, with a module
    prefix: `app:` (Rust), `ui:` (web view), `build:`, `docs:`;
  - the body explains why;
  - one commit per module or concern;
  - no AI attribution in commits (no `Co-Authored-By`, no tool names).
    Credit lives in `README.md`.

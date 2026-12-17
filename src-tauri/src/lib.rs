mod board;
mod board_tools;
mod chat;
mod conversations;
mod document;
mod files;
mod history;
mod hosts;
mod mcp;
mod project;
mod recent;
mod settings;
mod watch;
mod zoom;

use std::ffi::OsString;
use std::path::PathBuf;

use tauri::menu::{Menu, MenuItemBuilder, SubmenuBuilder};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_dialog::DialogExt;

use board::{Board, Recents, Snapshot};
use chat::Chat;
use project::{Choice, Target};
use serde::Serialize;

const OPEN: &str = "open";
const NEW_CONVERSATION: &str = "new-conversation";
const SIDE_PANEL: &str = "side-panel";
const ZOOM_IN: &str = "zoom-in";
const ZOOM_OUT: &str = "zoom-out";
const ZOOM_RESET: &str = "zoom-reset";
const STOP: &str = "stop";
const COMPACT: &str = "compact";

/// The board tools reach the open board through the app.
struct Desk(AppHandle);

impl board_tools::Desk for Desk {
    fn current(&self) -> Option<project::Place> {
        self.0.state::<Board>().place()
    }

    fn open(&self, place: project::Place) {
        project::remember_board(&place);
        board::open_place(&self.0, place);
    }
}

/// The web view asks once on load, because it may miss events sent before
/// its listener was ready.
#[tauri::command]
fn board_current(board: tauri::State<'_, Board>) -> Snapshot {
    board.snapshot()
}

fn open_board(board: &Board) -> Result<project::Place, String> {
    board
        .place()
        .ok_or_else(|| "Najpierw otwórz tablicę albo projekt.".into())
}

#[tauri::command]
fn chat_state(board: tauri::State<'_, Board>, chat: tauri::State<'_, Chat>) -> Option<chat::State> {
    open_board(&board).ok().map(|place| chat.state(&place))
}

/// The conversation that is open now, so that a list can mark it.
#[derive(Serialize)]
struct OpenNow {
    target: PathBuf,
    conversation: String,
}

#[derive(Serialize)]
struct RecentView {
    projects: Vec<recent::Project>,
    open: Option<OpenNow>,
}

/// One board of the open conversation, as a tab above the board.
#[derive(Serialize)]
struct BoardTab {
    /// Relative to the project folder, for `board_show`.
    path: String,
    open: bool,
}

/// The boards of the open conversation, in the order it opened them. Over
/// SSH this reads the list and the history there.
#[tauri::command]
async fn board_list(board: tauri::State<'_, Board>) -> Result<Vec<BoardTab>, String> {
    let Some(place) = board.place() else {
        return Ok(Vec::new());
    };
    tauri::async_runtime::spawn_blocking(move || {
        let project = &place.project;
        let files = project.files.as_ref();
        let index = conversations::Index::load(files, &project.folder)?;
        let Some(conversation) = index.find(&place.conversation) else {
            return Ok(Vec::new());
        };
        let entries = history::load(files, &place.history());
        let open = conversations::relative(&project.folder, &place.board);
        let mut boards = conversations::boards_of(conversation, &entries);
        if let Some(open) = &open {
            if !boards.contains(open) {
                boards.push(open.clone());
            }
        }
        Ok(boards
            .into_iter()
            .map(|path| BoardTab {
                open: Some(&path) == open.as_ref(),
                path,
            })
            .collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Shows another board of the open conversation. The agent's next steps
/// go there too.
#[tauri::command]
fn board_show(app: AppHandle, path: String) -> Result<(), String> {
    let place = open_board(&app.state::<Board>())?;
    let board = place.project.folder.join(project::inside(&path)?);
    if board == place.board {
        return Ok(());
    }
    let place = place.with_board(board);
    std::thread::spawn(move || {
        project::remember_board(&place);
        board::open_place(&app, place);
    });
    Ok(())
}

/// The recent projects and conversations, from the copy on this machine.
#[tauri::command]
fn recent_list(board: tauri::State<'_, Board>, recents: tauri::State<'_, Recents>) -> RecentView {
    RecentView {
        projects: recents.sorted(),
        open: board.place().map(|place| OpenNow {
            target: place.project.source.path().to_path_buf(),
            conversation: place.conversation,
        }),
    }
}

/// Opens a conversation from a list. Without an id, the project opens on
/// its latest conversation.
#[tauri::command]
fn conversation_open(app: AppHandle, target: PathBuf, id: Option<String>) {
    let current = app.state::<Board>().place();
    let same = current.as_ref().is_some_and(|place| {
        place.project.source.path() == target && id.as_ref() == Some(&place.conversation)
    });
    if !same {
        let choice = id.map_or(Choice::Latest, Choice::Id);
        board::open(&app, Target::from_path(target), choice);
    }
}

/// Starts a new conversation in a project: the open one when `target` is
/// None or names it.
#[tauri::command]
fn conversation_new(app: AppHandle, target: Option<PathBuf>) {
    let current = app.state::<Board>().place();
    let open = current.as_ref().map(|place| place.project.source.path());
    match target {
        Some(target) if open != Some(target.as_path()) => {
            board::open(&app, Target::from_path(target), Choice::New)
        }
        _ => new_conversation(&app),
    }
}

/// The hosts for "New project", from ~/.ssh/config.
#[tauri::command]
fn project_hosts() -> Vec<String> {
    std::env::var_os("HOME")
        .map(|home| hosts::hosts(&PathBuf::from(home)))
        .unwrap_or_default()
}

#[derive(Serialize)]
struct FolderView {
    folder: PathBuf,
    folders: Vec<String>,
}

/// A folder on a host (None: this machine) and its subfolders. Over SSH
/// this may take a moment.
#[tauri::command]
async fn project_folders(host: Option<String>, folder: String) -> Result<FolderView, String> {
    tauri::async_runtime::spawn_blocking(move || {
        files::folders(host.as_deref(), &folder)
            .map(|(folder, folders)| FolderView { folder, folders })
            .map_err(|e| match &host {
                Some(host) if e.kind() == std::io::ErrorKind::NotFound => {
                    format!("Na {host} nie ma folderu {folder}.")
                }
                Some(host) => format!("Nie można połączyć się z {host}: {e}"),
                None => format!("{folder}: {e}"),
            })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Saves a new project in Lemat's settings folder and opens it.
#[tauri::command]
fn project_create(app: AppHandle, host: Option<String>, folder: PathBuf) -> Result<(), String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| e.to_string())?
        .join("projects");
    let file = project::create(&dir, host.as_deref(), &folder)?;
    board::open(&app, Target::Project(file), Choice::Latest);
    Ok(())
}

#[tauri::command]
fn chat_send(
    text: String,
    board: tauri::State<'_, Board>,
    chat: tauri::State<'_, Chat>,
) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(());
    }
    chat.send(open_board(&board)?, text.to_string());
    Ok(())
}

/// Saves the engine, the model, the permissions and the MCP choice in the
/// open conversation. Over SSH this is a round trip, so it runs off the
/// main thread.
#[tauri::command]
async fn chat_set_options(
    options: chat::Options,
    board: tauri::State<'_, Board>,
) -> Result<(), String> {
    let place = open_board(&board)?;
    tauri::async_runtime::spawn_blocking(move || chat::set_options(&place, options))
        .await
        .map_err(|e| e.to_string())?
}

/// Opens a new conversation, with a board of its own. An open conversation
/// without messages is new already, so it stays, on a board of its own.
fn new_conversation(app: &AppHandle) {
    let Some(place) = app.state::<Board>().place() else {
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || {
        let files = place.project.files.clone();
        let folder = &place.project.folder;
        let started = if history::load(files.as_ref(), &place.history()).is_empty() {
            conversations::Index::load(files.as_ref(), folder).and_then(|index| {
                let open = index
                    .find(&place.conversation)
                    .cloned()
                    .ok_or_else(|| "Tej rozmowy nie ma już w projekcie.".to_string())?;
                conversations::own_board(files.as_ref(), folder, open, &place.board)
            })
        } else {
            conversations::start_new(files.as_ref(), folder, &place.board)
        };
        match started {
            Ok(new) => {
                let folder = &place.project.folder;
                let board = new.board.as_deref().map(|b| folder.join(b));
                let place = place.with_conversation(new.id);
                board::open_place(&app, place.with_board(board.unwrap_or_default()));
            }
            Err(error) => {
                let entry = history::Entry::Error {
                    text: format!("Nie można zacząć nowej rozmowy: {error}"),
                    work: serde_json::json!({}),
                    time: history::now(),
                    undelivered: None,
                };
                let _ = app.emit(
                    "chat",
                    serde_json::json!({ "conversation": place.conversation, "entry": entry }),
                );
            }
        }
    });
}

/// Model names to offer for an engine. For pi this asks pi on the engine's
/// machine, which may take a moment over SSH.
#[tauri::command]
async fn chat_models(
    engine: String,
    board: tauri::State<'_, Board>,
) -> Result<Vec<String>, String> {
    let place = open_board(&board)?;
    tauri::async_runtime::spawn_blocking(move || {
        let settings = chat::settings_for(&place)?;
        let host = chat::engine_host(&place, &settings);
        Ok(chat::models(&engine, &host))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The user's answer to the agent's question: "yes", "no", or "chose"
/// with the indexes of the chosen options.
#[tauri::command]
fn chat_answer(kind: String, chosen: Vec<usize>, chat: tauri::State<'_, Chat>) {
    chat.answer(match kind.as_str() {
        "yes" => lejce::Answer::Yes,
        "chose" => lejce::Answer::Chose(chosen),
        _ => lejce::Answer::No,
    });
}

#[tauri::command]
fn chat_stop(chat: tauri::State<'_, Chat>) {
    chat.stop();
}

/// Has the engine compact the open conversation's context now.
#[tauri::command]
fn chat_compact(
    board: tauri::State<'_, Board>,
    chat: tauri::State<'_, Chat>,
) -> Result<(), String> {
    chat.compact(open_board(&board)?);
    Ok(())
}

fn menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let open = MenuItemBuilder::with_id(OPEN, "Otwórz…")
        .accelerator("CmdOrCtrl+O")
        .build(app)?;
    let file = SubmenuBuilder::new(app, "Plik")
        .item(&open)
        .separator()
        .close_window();
    #[cfg(not(target_os = "macos"))]
    let file = file.quit();
    let file = file.build()?;
    let edit = SubmenuBuilder::new(app, "Edycja")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    // Esc in the window stops too; the menu works wherever the focus is.
    let stop = MenuItemBuilder::with_id(STOP, "Zatrzymaj agenta")
        .accelerator("CmdOrCtrl+.")
        .build(app)?;
    let new = MenuItemBuilder::with_id(NEW_CONVERSATION, "Nowa rozmowa")
        .accelerator("CmdOrCtrl+N")
        .build(app)?;
    let compact = MenuItemBuilder::with_id(COMPACT, "Kompaktuj kontekst")
        .accelerator("CmdOrCtrl+Shift+K")
        .build(app)?;
    let conversation = SubmenuBuilder::new(app, "Rozmowa")
        .item(&new)
        .separator()
        .item(&compact)
        .item(&stop)
        .build()?;
    let side = MenuItemBuilder::with_id(SIDE_PANEL, "Panel rozmów")
        .accelerator("CmdOrCtrl+B")
        .build(app)?;
    // The zoom of the whole window, kept between runs (zoom.rs).
    let bigger = MenuItemBuilder::with_id(ZOOM_IN, "Większa czcionka")
        .accelerator("CmdOrCtrl+=")
        .build(app)?;
    let smaller = MenuItemBuilder::with_id(ZOOM_OUT, "Mniejsza czcionka")
        .accelerator("CmdOrCtrl+-")
        .build(app)?;
    let normal = MenuItemBuilder::with_id(ZOOM_RESET, "Zwykła czcionka")
        .accelerator("CmdOrCtrl+0")
        .build(app)?;
    let window = SubmenuBuilder::new(app, "Okno")
        .item(&side)
        .separator()
        .item(&bigger)
        .item(&smaller)
        .item(&normal)
        .separator()
        .minimize()
        .fullscreen()
        .build()?;

    // macOS puts the first submenu under the program's name.
    #[cfg(target_os = "macos")]
    {
        let lemat = SubmenuBuilder::new(app, "Lemat")
            .about(None)
            .separator()
            .hide()
            .hide_others()
            .show_all()
            .separator()
            .quit()
            .build()?;
        Menu::with_items(app, &[&lemat, &file, &edit, &conversation, &window])
    }
    #[cfg(not(target_os = "macos"))]
    Menu::with_items(app, &[&file, &edit, &conversation, &window])
}

fn pick_file(app: &AppHandle) {
    let app = app.clone();
    app.dialog()
        .file()
        .add_filter("Tablica albo projekt", &["md", "markdown", "txt", "toml"])
        .pick_file(move |picked| {
            if let Some(path) = picked.and_then(|p| p.into_path().ok()) {
                board::open(&app, Target::from_path(path), Choice::Latest);
            }
        });
}

/// A file on the command line opens at once: `lemat path/to/board.md`.
/// Without one, the web view shows the recent conversations.
fn first_board() -> Option<PathBuf> {
    board_argument(std::env::args_os().skip(1))
}

/// The first argument that is not an option. `tauri dev` may pass a `--`
/// before the program's own arguments.
fn board_argument(args: impl Iterator<Item = OsString>) -> Option<PathBuf> {
    args.map(PathBuf::from)
        .find(|arg| !arg.to_string_lossy().starts_with('-'))
}

/// An app started from Finder gets a short PATH, without the places where
/// the engines (claude, pi) and their tools (node) usually live.
fn extend_path() {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join(".local/bin"));
    }
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    if let Ok(joined) = std::env::join_paths(dirs) {
        std::env::set_var("PATH", joined);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    extend_path();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Board::default())
        .menu(menu)
        .on_menu_event(|app, event| {
            if event.id() == OPEN {
                pick_file(app);
            } else if event.id() == NEW_CONVERSATION {
                new_conversation(app);
            } else if event.id() == SIDE_PANEL {
                let _ = app.emit(SIDE_PANEL, ());
            } else if event.id() == ZOOM_IN {
                zoom::change(app, zoom::Change::In);
            } else if event.id() == ZOOM_OUT {
                zoom::change(app, zoom::Change::Out);
            } else if event.id() == ZOOM_RESET {
                zoom::change(app, zoom::Change::Reset);
            } else if event.id() == COMPACT {
                if let Some(place) = app.state::<Board>().place() {
                    app.state::<Chat>().compact(place);
                }
            } else if event.id() == STOP {
                app.state::<Chat>().stop();
            }
        })
        .invoke_handler(tauri::generate_handler![
            board_current,
            chat_state,
            chat_send,
            chat_stop,
            chat_compact,
            chat_set_options,
            chat_models,
            chat_answer,
            recent_list,
            conversation_open,
            conversation_new,
            project_hosts,
            project_folders,
            project_create,
            board_list,
            board_show
        ])
        .setup(|app| {
            let tools = board_tools::BoardTools::new(Desk(app.handle().clone()));
            let server = mcp::serve("lemat", tools)?;
            app.manage(Chat::start(app.handle(), server.url));
            app.manage(Recents::load(app.handle()));
            zoom::start(app.handle());
            if let Some(path) = first_board() {
                board::open(app.handle(), Target::from_path(path), Choice::Latest);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Lemat")
        .run(|app, event| match event {
            // Each engine runs in its own process group, so it outlives
            // Lemat unless Lemat stops it. Over SSH it would keep running on
            // the other machine.
            tauri::RunEvent::Exit => lejce::cancel_all(),
            // A board or project file opened from Finder ("Open With").
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Opened { urls } => {
                if let Some(path) = urls.iter().find_map(|url| url.to_file_path().ok()) {
                    board::open(app, Target::from_path(path), Choice::Latest);
                }
            }
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> impl Iterator<Item = OsString> {
        list.iter()
            .map(OsString::from)
            .collect::<Vec<_>>()
            .into_iter()
    }

    #[test]
    fn board_argument_skips_options() {
        assert_eq!(board_argument(args(&[])), None);
        assert_eq!(
            board_argument(args(&["--", "a.md"])),
            Some(PathBuf::from("a.md"))
        );
        assert_eq!(board_argument(args(&["b.md"])), Some(PathBuf::from("b.md")));
    }
}

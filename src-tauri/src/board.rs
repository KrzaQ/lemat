//! The open board: which file it shows, its last text, and the thread that
//! watches it and sends each change to the web view.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::conversations::Index;
use crate::history;
use crate::project::{self, Choice, Place, Target};
use crate::recent::{self, Recent};
use crate::watch::{self, Watch};

/// How long to wait before trying an unreachable project again.
const RETRY: Duration = Duration::from_secs(5);

/// The event the web view listens to.
pub const EVENT: &str = "board";

/// What the board shows. `text` stays at the last good text while `error`
/// says why the file cannot be read now.
#[derive(Clone, Default, Serialize, Debug)]
pub struct Snapshot {
    /// Grows with each change, so that the web view can drop an answer
    /// older than an event it already drew.
    pub version: u64,
    /// The board's place as the user reads it, "server:/notes/board.md"
    /// for a remote one.
    pub path: Option<String>,
    pub text: Option<String>,
    pub error: Option<String>,
    /// The project is open: the conversation can start.
    pub ready: bool,
    /// The open conversation's id, once the project is open.
    pub conversation: Option<String>,
    /// The board file does not exist yet.
    pub missing: bool,
}

#[derive(Default)]
struct State {
    /// Each open gets a new number. A watcher thread stops when the number
    /// is no longer its own. It lives under the same lock as the snapshot,
    /// so an old thread cannot write over the file opened after it.
    generation: u64,
    snapshot: Snapshot,
    /// None until the project is open (an SSH project connects first).
    place: Option<Place>,
}

#[derive(Default)]
pub struct Board(Mutex<State>);

impl Board {
    pub fn snapshot(&self) -> Snapshot {
        self.0.lock().unwrap().snapshot.clone()
    }

    pub fn place(&self) -> Option<Place> {
        self.0.lock().unwrap().place.clone()
    }
}

/// Opens a board file or a project file, on the conversation `choice`
/// names.
pub fn open(app: &AppHandle, target: Target, choice: Choice) {
    let label = target.path().display().to_string();
    start(app, label, true, move || {
        project::open(&target, choice.clone())
    });
}

/// Opens another board or conversation of the open project.
pub fn open_place(app: &AppHandle, place: Place) {
    start(app, place.label(), false, move || Ok(place.clone()));
}

/// Changes the snapshot if this thread's open is still the current one.
/// Returns false when a newer open took over.
fn update(app: &AppHandle, generation: u64, change: impl FnOnce(&mut State)) -> bool {
    let board = app.state::<Board>();
    let snapshot = {
        let mut state = board.0.lock().unwrap();
        if state.generation != generation {
            return false;
        }
        change(&mut state);
        state.snapshot.version += 1;
        state.snapshot.clone()
    };
    let _ = app.emit(EVENT, snapshot);
    true
}

fn start(
    app: &AppHandle,
    label: String,
    opened: bool,
    mut resolve: impl FnMut() -> Result<Place, String> + Send + 'static,
) {
    let generation = {
        let board = app.state::<Board>();
        let mut state = board.0.lock().unwrap();
        state.generation += 1;
        state.place = None;
        state.snapshot = Snapshot {
            version: state.snapshot.version + 1,
            path: Some(label),
            error: Some("Otwieram…".into()),
            ..Snapshot::default()
        };
        state.generation
    };
    let app = app.clone();
    std::thread::spawn(move || {
        // A project on another host may be unreachable for a while: say
        // why, and try again.
        let place = loop {
            match resolve() {
                Ok(place) => break place,
                Err(error) => {
                    if !update(&app, generation, |s| s.snapshot.error = Some(error)) {
                        return;
                    }
                    std::thread::sleep(RETRY);
                }
            }
        };
        let ready = update(&app, generation, |s| {
            s.snapshot.path = Some(place.label());
            s.snapshot.error = None;
            s.snapshot.ready = true;
            s.snapshot.conversation = Some(place.conversation.clone());
            s.place = Some(place.clone());
        });
        if !ready {
            return;
        }
        note_project(&app, &place, opened);
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.set_title(&place.title());
        }
        let files = place.project.files.clone();
        let mut watch = Watch::new(files.clone(), place.board.clone());
        loop {
            let current = match watch.poll() {
                Some(change) => update(&app, generation, |s| {
                    s.snapshot.missing = false;
                    match change {
                        Ok(text) => {
                            s.snapshot.text = Some(text);
                            s.snapshot.error = None;
                        }
                        // A new conversation's board: the agent writes it
                        // with the first step. Not an error.
                        Err(error) if error == watch::MISSING => {
                            s.snapshot.text = None;
                            s.snapshot.error = None;
                            s.snapshot.missing = true;
                        }
                        Err(error) => s.snapshot.error = Some(error),
                    }
                }),
                None => app.state::<Board>().0.lock().unwrap().generation == generation,
            };
            if !current {
                return;
            }
            std::thread::sleep(files.poll());
        }
    });
}

/// The copy of the recent projects and conversations on this machine.
pub struct Recents {
    file: Option<PathBuf>,
    recent: Mutex<Recent>,
}

/// The event that tells the web view the list changed.
pub const RECENT: &str = "recent";

impl Recents {
    pub fn load(app: &AppHandle) -> Self {
        let file = app
            .path()
            .app_config_dir()
            .ok()
            .map(|dir| dir.join("recent.json"));
        let recent = match &file {
            Some(file) => Recent::load(file, project::describe),
            None => Recent::default(),
        };
        Self {
            file,
            recent: Mutex::new(recent),
        }
    }

    pub fn sorted(&self) -> Vec<recent::Project> {
        self.recent.lock().unwrap().sorted()
    }
}

/// Reads the project's index and puts it in the copy. `opened` means the
/// user opened the project now. Over SSH this reads a file there, so call
/// it off the main thread.
pub fn note_project(app: &AppHandle, place: &Place, opened: bool) {
    let project = &place.project;
    let index = match Index::load(project.files.as_ref(), &project.folder) {
        Ok(index) => index,
        Err(e) => return eprintln!("lemat: {e}"),
    };
    let target = project.source.path();
    let about = project::describe(target);
    let used = opened.then(history::now);
    let recents = app.state::<Recents>();
    {
        let mut recent = recents.recent.lock().unwrap();
        recent.sync(target, about, index.conversations, used);
        if let Some(file) = &recents.file {
            if let Err(e) = recent.save(file) {
                eprintln!("lemat: cannot save {}: {e}", file.display());
            }
        }
    }
    let _ = app.emit(RECENT, ());
}

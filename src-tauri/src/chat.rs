//! The conversation with the agent, through Lejce.
//!
//! One worker thread owns the engine process and handles one message at a
//! time. The web view sends messages with `chat_send` and gets back events:
//! `chat` (a new history entry), `chat-progress` (the agent's work while it
//! runs) and `chat-running`. `chat` and `chat-progress` name their
//! conversation, because the user may open another one while the agent
//! works.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use lejce::{
    Answer, Canceller, Conversation, Engine, Error, Host, McpServer, Question, Session, Setup,
    Tools,
};
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::conversations::{self, Index};
use crate::history::{self, Entry};
use crate::project::{Place, Project, Target};
use crate::settings::Settings;

pub struct Chat {
    jobs: Mutex<Sender<Job>>,
    /// Set while a message runs, so that Stop can reach its engine.
    running: Mutex<Option<Canceller>>,
    /// Set while the agent waits for the user's answer to a question.
    pending: Mutex<Option<Sender<Answer>>>,
}

struct Job {
    place: Place,
    text: String,
    /// Compact the engine's context instead of sending `text`.
    compact: bool,
}

/// What the web view needs to draw the open conversation.
#[derive(Serialize)]
pub struct State {
    pub conversation: String,
    pub entries: Vec<Entry>,
    pub running: bool,
    /// The engine and model the next message goes to.
    pub engine: String,
    pub model: String,
    /// "ask" or "auto", and Claude Code's own MCP servers.
    pub permissions: String,
    pub own_mcp: bool,
}

impl Chat {
    /// `board_tools` is the URL of the board's MCP server.
    pub fn start(app: &AppHandle, board_tools: String) -> Self {
        let (jobs, inbox) = mpsc::channel();
        let app = app.clone();
        std::thread::spawn(move || work(app, inbox, board_tools));
        Self {
            jobs: Mutex::new(jobs),
            running: Mutex::new(None),
            pending: Mutex::new(None),
        }
    }

    pub fn state(&self, place: &Place) -> State {
        let settings = settings_for(place).unwrap_or_else(|_| place.project.settings.clone());
        State {
            conversation: place.conversation.clone(),
            entries: history::load(place.project.files.as_ref(), &place.history()),
            running: self.running.lock().unwrap().is_some(),
            engine: settings.engine,
            model: settings.model,
            permissions: settings.permissions,
            own_mcp: settings.own_mcp,
        }
    }

    pub fn send(&self, place: Place, text: String) {
        let job = Job {
            place,
            text,
            compact: false,
        };
        let _ = self.jobs.lock().unwrap().send(job);
    }

    /// Has the engine compact the conversation's context, after the
    /// messages before it.
    pub fn compact(&self, place: Place) {
        let job = Job {
            place,
            text: String::new(),
            compact: true,
        };
        let _ = self.jobs.lock().unwrap().send(job);
    }

    /// Stops the running message, with the tools the engine started. A
    /// question that waits for the user ends unanswered.
    pub fn stop(&self) {
        if let Some(canceller) = *self.running.lock().unwrap() {
            canceller.cancel();
        }
        self.answer(Answer::Unanswered);
    }

    /// The user's answer to the question the agent waits on.
    pub fn answer(&self, answer: Answer) {
        if let Some(waiting) = self.pending.lock().unwrap().take() {
            let _ = waiting.send(answer);
        }
    }
}

/// A question as the web view shows it.
#[derive(Serialize, Clone)]
struct QuestionView<'a> {
    tool: Option<&'a str>,
    text: &'a str,
    detail: &'a str,
    options: &'a [String],
    multiple: bool,
}

/// The answer in words, for the history.
fn said(answer: &Answer, question: &Question) -> String {
    match answer {
        Answer::Yes => "tak".into(),
        Answer::No => "nie".into(),
        Answer::Unanswered => "bez odpowiedzi".into(),
        Answer::Chose(chosen) => chosen
            .iter()
            .filter_map(|&i| question.options.get(i).cloned())
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// Asks the user in a dialog and waits. The window comes to the front, so
/// that the keys of a game pad (Return, Escape, arrows) reach the dialog.
fn ask_user(app: &AppHandle, question: &Question, record: &dyn Fn(Entry)) -> Answer {
    // The board's own tools only write steps and marks. A dialog for each
    // step would bury the proof in questions.
    if question
        .tool
        .as_deref()
        .is_some_and(|t| t.starts_with("mcp__lemat__"))
    {
        return Answer::Yes;
    }
    let (answer_to, answers) = mpsc::channel();
    *app.state::<Chat>().pending.lock().unwrap() = Some(answer_to);
    let view = QuestionView {
        tool: question.tool.as_deref(),
        text: &question.text,
        detail: &question.detail,
        options: &question.options,
        multiple: question.multiple,
    };
    let _ = app.emit("chat-question", view);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    let answer = answers.recv().unwrap_or(Answer::Unanswered);
    app.state::<Chat>().pending.lock().unwrap().take();
    let _ = app.emit("chat-question", Value::Null);
    let text = match &question.tool {
        Some(tool) => format!("{tool}: {}", question.text),
        None => question.text.clone(),
    };
    record(Entry::Question {
        text,
        detail: question.detail.clone(),
        answer: said(&answer, question),
        time: history::now(),
    });
    answer
}

/// The open engine and what it was opened for. Another project, a board
/// with another history, or different settings need a new engine process.
struct Open {
    project: Arc<Project>,
    history: PathBuf,
    settings: Settings,
    conversation: Conversation,
}

fn work(app: AppHandle, inbox: Receiver<Job>, board_tools: String) {
    let mut open: Option<Open> = None;
    for job in inbox {
        let _ = app.emit("chat-running", true);
        handle(&app, &mut open, job, &board_tools);
        let _ = app.emit("chat-running", false);
    }
}

/// The settings as they are now, so that a change of model or engine
/// applies to the next message. Where the files live stays as it was when
/// the project opened: that needs a new connection, so it waits for the
/// next open.
pub fn settings_now(project: &Project, board: &std::path::Path) -> Result<Settings, String> {
    match &project.source {
        Target::Board(_) => Settings::for_board(board),
        Target::Project(file) => {
            let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
            let mut settings = Settings::parse(&text)?;
            settings.host.clone_from(&project.settings.host);
            settings.folder.clone_from(&project.settings.folder);
            settings.board.clone_from(&project.settings.board);
            Ok(settings)
        }
    }
}

/// The settings for the next message in this place's conversation: the
/// project's settings as they are now, with the conversation's own
/// choices.
pub fn settings_for(place: &Place) -> Result<Settings, String> {
    let project = &place.project;
    let mut settings = settings_now(project, &place.board)?;
    let index = Index::load(project.files.as_ref(), &project.folder)?;
    if let Some(conversation) = index.find(&place.conversation) {
        if let Some(engine) = &conversation.engine {
            settings.engine.clone_from(engine);
        }
        if let Some(model) = &conversation.model {
            settings.model.clone_from(model);
        }
        if let Some(permissions) = &conversation.permissions {
            settings.permissions.clone_from(permissions);
        }
        if let Some(own_mcp) = conversation.own_mcp {
            settings.own_mcp = own_mcp;
        }
    }
    settings.engine()?;
    settings.permissions()?;
    Ok(settings)
}

/// What the user chooses for a conversation under the text field.
#[derive(serde::Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub engine: String,
    pub model: String,
    pub permissions: String,
    pub own_mcp: bool,
}

/// Saves the options in the conversation. The next message goes to them:
/// a new engine gets the history in a new session.
pub fn set_options(place: &Place, options: Options) -> Result<(), String> {
    if Engine::parse(&options.engine).is_none() {
        return Err(format!("nieznany silnik: {}", options.engine));
    }
    if !matches!(options.permissions.as_str(), "ask" | "auto") {
        return Err(format!("nieznany tryb: {}", options.permissions));
    }
    let project = &place.project;
    conversations::change(
        project.files.as_ref(),
        &project.folder,
        &place.conversation,
        |c| {
            c.engine = Some(options.engine);
            c.model = Some(options.model.trim().to_string());
            c.permissions = Some(options.permissions);
            c.own_mcp = Some(options.own_mcp);
        },
    )
}

/// Model names to offer for an engine. Claude Code takes its aliases; pi
/// lists what its providers have, on the machine where it runs. Codex
/// offers none here: an empty model is Codex's own default.
pub fn models(engine: &str, host: &Host) -> Vec<String> {
    match Engine::parse(engine) {
        Some(Engine::Codex) => Vec::new(),
        Some(Engine::Claude) => ["opus", "sonnet", "haiku"].map(String::from).to_vec(),
        Some(Engine::Pi) => host
            .command("pi", &["--list-models".to_string()])
            .output()
            .map(|out| pi_models(&String::from_utf8_lossy(&out.stdout)))
            .unwrap_or_default(),
        None => Vec::new(),
    }
}

/// `pi --list-models` prints a table: provider, model, and more columns.
fn pi_models(table: &str) -> Vec<String> {
    table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            Some(format!("{}/{}", words.next()?, words.next()?))
        })
        .collect()
}

/// Where the engine of this place runs, with the settings as they are now.
pub fn engine_host(place: &Place, settings: &Settings) -> Host {
    match &place.project.source {
        Target::Board(_) => settings.host(&place.board),
        Target::Project(_) => place.project.engine.clone(),
    }
}

/// Lejce's failures, said so that the user knows what to do.
fn explain(error: &Error, host: Option<&str>) -> String {
    let text = error.to_string();
    let server = host.unwrap_or("serwerem");
    if text.contains("port forwarding failed") {
        return format!(
            "Port tunelu do narzędzi tablicy na {server} jest zajęty. Wyślij jeszcze raz."
        );
    }
    const SSH: [&str; 10] = [
        "Could not resolve hostname",
        "Connection refused",
        "timed out",
        "Permission denied",
        "Host key verification failed",
        "Connection closed",
        "not responding",
        "Network is unreachable",
        "No route to host",
        "Connection reset",
    ];
    if let Some(line) = text.lines().find(|l| SSH.iter().any(|s| l.contains(s))) {
        return format!(
            "Nie można połączyć się z {server} przez SSH: {}",
            line.trim()
        );
    }
    if text.contains("No such file or directory") && text.contains("cd") {
        return format!("Na {server} nie ma folderu projektu.");
    }
    if text.contains("command not found") {
        return format!("Na {server} nie ma programu silnika: {}", text.trim());
    }
    match error {
        Error::Cancelled => "Zatrzymano.".into(),
        _ => text,
    }
}

fn handle(app: &AppHandle, open: &mut Option<Open>, job: Job, board_tools: &str) {
    let place = &job.place;
    let files = place.project.files.clone();
    let path = place.history();
    let earlier = history::load(files.as_ref(), &path);
    let conversation = place.conversation.as_str();
    let record = |entry: Entry| {
        if let Err(e) = history::append(files.as_ref(), &path, &entry) {
            eprintln!("lemat: cannot save {}: {e}", files.label(&path));
        }
        let _ = app.emit(
            "chat",
            json!({ "conversation": conversation, "entry": entry }),
        );
    };
    let now = history::now();
    if !job.compact {
        record(Entry::User {
            text: job.text.clone(),
            time: now,
        });
        let first = !earlier.iter().any(|e| matches!(e, Entry::User { .. }));
        note(app, place, |c| {
            c.updated = now;
            if first && c.name.is_empty() {
                c.name = conversations::name_from(&job.text);
            }
        });
    }

    let settings = match settings_for(place) {
        Ok(s) => s,
        Err(e) => return record(failure(format!("Ustawienia: {e}"), json!({}))),
    };
    // A compaction needs an engine session with the conversation in it. A
    // new session would only get the history again, at full size.
    if job.compact && open.is_none() && history::last_session(&earlier, &settings.engine).is_none()
    {
        let text = "Silnik nie ma jeszcze tej rozmowy, więc nie ma czego kompaktować.";
        return record(failure(text.into(), json!({})));
    }
    let same = |o: &Open| {
        Arc::ptr_eq(&o.project, &place.project) && o.history == path && o.settings == settings
    };
    if open.as_ref().is_some_and(|o| !same(o)) {
        if let Some(o) = open.take() {
            o.conversation.close();
        }
    }
    let engine_host = engine_host(place, &settings);
    let host = match &engine_host {
        Host::Ssh { destination, .. } => Some(destination.as_str()),
        Host::Local { .. } => None,
    };

    // A session the engine has lost gets the history in a new session,
    // once. A taken tunnel port gets one more try on another random port.
    let mut session_gone = false;
    let mut port_taken = false;
    loop {
        let mut replay = false;
        if open.is_none() {
            let resume = if session_gone {
                None
            } else {
                history::last_session(&earlier, &settings.engine)
            };
            replay = resume.is_none();
            match start(&engine_host, &settings, resume, board_tools) {
                Ok((conversation, new_session)) => {
                    if let Some(entry) = new_session {
                        record(entry);
                    }
                    *open = Some(Open {
                        project: place.project.clone(),
                        history: path.clone(),
                        settings: settings.clone(),
                        conversation,
                    });
                }
                Err(e) => {
                    // The engine did not start, so the message never reached
                    // it. Say so, and send it along with the next one.
                    let mut entry = failure(explain(&e, host), json!({}));
                    if let Entry::Error {
                        text, undelivered, ..
                    } = &mut entry
                    {
                        if !job.compact {
                            *text = format!(
                                "Wiadomość nie dotarła do agenta. {text} Lemat dośle ją razem z następną wiadomością."
                            );
                            *undelivered = Some(job.text.clone());
                        }
                    }
                    return record(entry);
                }
            }
        }
        let current = open.as_mut().expect("opened above");
        // A new session gets the whole history, the messages that did not
        // reach the engine among it. A resumed one gets those along with the
        // new message. A message the user sends again goes only once.
        let message = if replay {
            history::replay(&earlier, &job.text)
        } else {
            let missed: Vec<String> = history::undelivered(&earlier)
                .into_iter()
                .filter(|text| *text != job.text)
                .collect();
            history::with_missed(&missed, &job.text)
        };

        *app.state::<Chat>().running.lock().unwrap() = Some(current.conversation.canceller());
        let progress = |activity: &lejce::Activity| {
            let work = activity.to_json();
            let _ = app.emit(
                "chat-progress",
                json!({ "conversation": conversation, "work": work }),
            );
        };
        let outcome = if job.compact {
            current.conversation.compact(&progress)
        } else {
            current.conversation.send(&message, &progress, &|question| {
                ask_user(app, question, &record)
            })
        };
        *app.state::<Chat>().running.lock().unwrap() = None;

        let work = outcome.activity.to_json();
        let error = match outcome.answer {
            Ok(_) if job.compact => {
                let (before, after) = outcome.activity.compacted.unwrap_or_default();
                let time = history::now();
                record(Entry::Compact {
                    before,
                    after,
                    time,
                });
                return note(app, place, |c| c.updated = time);
            }
            Ok(text) => {
                let time = history::now();
                let summary = conversations::summary_from(&text);
                record(Entry::Agent {
                    text,
                    work,
                    time,
                    by: Some(format!("{} · {}", settings.engine, settings.model)),
                });
                return note(app, place, |c| {
                    c.updated = time;
                    c.summary = summary;
                });
            }
            Err(error) => error,
        };
        // After an error the engine may have quit. The next message resumes
        // the session in a new process.
        if let Some(o) = open.take() {
            o.conversation.close();
        }
        match error {
            Error::SessionGone if !session_gone && !job.compact => session_gone = true,
            ref e if !port_taken && e.to_string().contains("port forwarding failed") => {
                port_taken = true
            }
            other => return record(failure(explain(&other, host), work)),
        }
    }
}

/// Changes the conversation in the project's index, and then in the copy
/// that the start screen and the side panel show.
fn note(app: &AppHandle, place: &Place, edit: impl FnOnce(&mut conversations::Conversation)) {
    let project = &place.project;
    let changed = conversations::change(
        project.files.as_ref(),
        &project.folder,
        &place.conversation,
        edit,
    );
    match changed {
        Ok(()) => crate::board::note_project(app, place, false),
        Err(e) => eprintln!("lemat: cannot update the list of conversations: {e}"),
    }
}

fn failure(text: String, work: Value) -> Entry {
    Entry::Error {
        text,
        work,
        time: history::now(),
        undelivered: None,
    }
}

/// Starts the engine. With no session to resume, it starts a new one and
/// returns the history entry that names it.
fn start(
    host: &Host,
    settings: &Settings,
    resume: Option<String>,
    board_tools: &str,
) -> Result<(Conversation, Option<Entry>), Error> {
    let engine = settings.engine().map_err(Error::Setup)?;
    let permissions = settings.permissions().map_err(Error::Setup)?;
    let (session, entry) = match resume {
        Some(id) => (Session::Resume(id), None),
        None => {
            let id = lejce::new_session_id();
            let entry = Entry::Session {
                engine: settings.engine.clone(),
                id: id.clone(),
                time: history::now(),
            };
            (Session::New(id), Some(entry))
        }
    };
    let setup = Setup {
        engine,
        system: SYSTEM.into(),
        host: host.clone(),
        model: settings.model.clone(),
        effort: settings.effort.clone(),
        disable_hooks: !settings.hooks,
        project: true,
        // All of the engine's own tools, as when the user runs it in a
        // terminal in the same folder. The permissions guard them.
        tools: Some(Tools {
            builtin: None,
            // Forwarded, so that an engine on another machine reaches it too.
            servers: vec![McpServer::http("lemat", board_tools)],
            own_servers: settings.own_mcp,
            permissions,
        }),
        session,
        files: std::env::temp_dir().join("lemat-lejce"),
    };
    Ok((Conversation::open(&setup)?, entry))
}

const SYSTEM: &str = "\
You work with the user in Lemat, a math board. The board is a Markdown document \
with LaTeX that the user sees next to this conversation. Change it only through \
the board tools (board_read, board_step, board_mark, board_open), never by \
editing its file.

The user leads a proof or a calculation, one sentence at a time, often by voice. \
For each sentence:
1. Write it as the next step with board_step: a short note in words in the \
user's language, and the formula in LaTeX if the step has one. Write what the \
user said, even if it is wrong.
2. Check the step. Then mark it with board_mark: checked if it is right, wrong \
with one sentence that says what is wrong.
3. Do not fix a wrong step and do not take the next step yourself unless the \
user asks: the user leads the proof.

You may run a short computation in the shell to check a step, for example \
with python.

Read the board with board_read at the start of a conversation and whenever the \
user may have edited it. A new task goes on a new board with board_open. Each \
conversation has boards of its own, and a new conversation starts with an empty \
one. The boards of other conversations are .md files in the same folder: open \
one with board_open only when the user refers to it.

Answer in the chat in one or two sentences, in the language of the user's own \
messages, even when the text around them is in English. Questions \
about the material get an answer in the chat, not on the board.

Lemat renders LaTeX between $ and $$ everywhere: in steps, in the notes of \
marks and in the chat. Write every formula in LaTeX there, for example \
$X - \\bigcap_t F_t$, never as plain text with underscores (F_t) or Unicode \
subscripts (Fₜ).";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_read_as_words() {
        let question = Question {
            options: vec!["a".into(), "b".into(), "c".into()],
            ..Question::default()
        };
        assert_eq!(said(&Answer::Yes, &question), "tak");
        assert_eq!(said(&Answer::Chose(vec![0, 2]), &question), "a, c");
        assert_eq!(said(&Answer::Unanswered, &question), "bez odpowiedzi");
    }

    #[test]
    fn reads_pi_model_table() {
        let table = "provider  model  context\nlocal  qwen-96k  98K\nother  big  1M\n";
        assert_eq!(pi_models(table), ["local/qwen-96k", "other/big"]);
        assert_eq!(models("claude", &Host::Local { folder: None })[0], "opus");
    }

    #[test]
    fn explains_ssh_failures_in_polish() {
        let failed = |stderr: &str| Error::NoAnswer {
            engine: Engine::Claude,
            stderr: stderr.into(),
        };
        let port = failed("Error: remote port forwarding failed for listen port 31337");
        assert!(explain(&port, Some("server")).contains("Port tunelu"));
        let dns = failed("ssh: Could not resolve hostname server: nodename nor servname");
        assert!(explain(&dns, Some("server")).starts_with("Nie można połączyć się z server"));
        let gone = failed("Timeout, server server not responding.");
        assert!(explain(&gone, Some("server")).starts_with("Nie można połączyć się z server"));
        let folder = failed("sh: line 1: cd: /x: No such file or directory");
        assert_eq!(
            explain(&folder, Some("server")),
            "Na server nie ma folderu projektu."
        );
        assert_eq!(explain(&Error::Cancelled, None), "Zatrzymano.");
        assert_eq!(
            explain(&failed("boom"), None),
            "claude gave no answer: boom"
        );
    }

    #[test]
    fn prompt_names_every_board_tool() {
        for tool in ["board_read", "board_step", "board_mark", "board_open"] {
            assert!(SYSTEM.contains(tool), "{tool}");
        }
        // Without this the agent wrote notes and answers as plain text (F_t),
        // which Lemat cannot render.
        assert!(SYSTEM.contains("in the notes of"));
        assert!(SYSTEM.contains("$X - \\bigcap_t F_t$"));
    }

    #[test]
    fn a_conversation_keeps_its_own_options() {
        use crate::project::{open, Choice};
        let dir = tempfile::tempdir().unwrap();
        let place = open(&Target::Board(dir.path().join("b.md")), Choice::Latest).unwrap();
        let before = settings_for(&place).unwrap();
        assert_eq!(
            (before.permissions.as_str(), before.own_mcp),
            ("ask", false)
        );
        let options = |engine: &str, permissions: &str| Options {
            engine: engine.into(),
            model: " opus ".into(),
            permissions: permissions.into(),
            own_mcp: true,
        };
        set_options(&place, options("claude", "auto")).unwrap();
        let after = settings_for(&place).unwrap();
        assert_eq!(after.model, "opus");
        assert_eq!((after.permissions.as_str(), after.own_mcp), ("auto", true));
        assert!(set_options(&place, options("gpt", "auto")).is_err());
        assert!(set_options(&place, options("claude", "maybe")).is_err());
    }
}

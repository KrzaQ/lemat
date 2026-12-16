//! The conversations of a project. Each one is a history file in `.lemat/`
//! in the project folder. `.lemat/conversations.json` lists them, so that
//! the list needs one read over SSH, not one read for each file.
//!
//! Each conversation remembers its engine, its model and its last board.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::files::Files;
use crate::history::{self, Entry};

pub const FOLDER: &str = ".lemat";
const INDEX: &str = "conversations.json";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Conversation {
    pub id: String,
    /// The first words of the first message. Empty until the user writes
    /// one: a list shows the date then.
    #[serde(default)]
    pub name: String,
    /// The first sentence of the agent's last answer.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    pub created: i64,
    pub updated: i64,
    /// The engine and model of this conversation. None means the project's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// "ask" or "auto", and Claude Code's own MCP servers. None means the
    /// project's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_mcp: Option<bool>,
    /// The last board, relative to the project folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<String>,
    /// Every board the conversation opened, in order, relative to the
    /// project folder. The agent starts a new board for a new task, and
    /// the user may want to go back to an older one: the line above the
    /// board shows them as tabs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boards: Vec<String>,
}

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct Index {
    #[serde(default)]
    pub conversations: Vec<Conversation>,
}

pub fn index_path(folder: &Path) -> PathBuf {
    folder.join(FOLDER).join(INDEX)
}

pub fn history_path(folder: &Path, id: &str) -> PathBuf {
    folder.join(FOLDER).join(format!("{id}.jsonl"))
}

/// The board as the index keeps it: relative to the project folder.
pub fn relative(folder: &Path, board: &Path) -> Option<String> {
    board
        .strip_prefix(folder)
        .ok()
        .map(|path| path.to_string_lossy().into_owned())
}

impl Index {
    /// A missing index is an empty one. A broken index is an error, because
    /// a save over it would lose the list.
    pub fn load(files: &dyn Files, folder: &Path) -> Result<Index, String> {
        let path = index_path(folder);
        match files.read(&path) {
            Ok(text) => {
                serde_json::from_str(&text).map_err(|e| format!("{}: {e}", files.label(&path)))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Index::default()),
            Err(e) => Err(format!("{}: {e}", files.label(&path))),
        }
    }

    pub fn save(&self, files: &dyn Files, folder: &Path) -> Result<(), String> {
        let path = index_path(folder);
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        files
            .write(&path, &text)
            .map_err(|e| format!("{}: {e}", files.label(&path)))
    }

    pub fn latest(&self) -> Option<&Conversation> {
        self.conversations
            .iter()
            .max_by_key(|c| (c.updated, c.created))
    }

    pub fn find(&self, id: &str) -> Option<&Conversation> {
        self.conversations.iter().find(|c| c.id == id)
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut Conversation> {
        self.conversations.iter_mut().find(|c| c.id == id)
    }

    /// Adds a new conversation and returns its id. The id is the time, so
    /// that the files sort by age.
    pub fn add(&mut self, time: i64, board: Option<String>) -> String {
        let mut id = time.to_string();
        let mut n = 1;
        while self.find(&id).is_some() {
            n += 1;
            id = format!("{time}-{n}");
        }
        self.conversations.push(Conversation {
            id: id.clone(),
            created: time,
            updated: time,
            board,
            ..Conversation::default()
        });
        id
    }
}

/// Changes one conversation in the index. The index is small, and one
/// Lemat window writes it, so a read and a write are enough.
pub fn change(
    files: &dyn Files,
    folder: &Path,
    id: &str,
    edit: impl FnOnce(&mut Conversation),
) -> Result<(), String> {
    let mut index = Index::load(files, folder)?;
    let conversation = index
        .find_mut(id)
        .ok_or_else(|| format!("Nie ma rozmowy {id}."))?;
    edit(conversation);
    index.save(files, folder)
}

/// The conversation that a project opens with: the latest one. A project
/// without one gets a new one. If an older Lemat kept one `lemat.jsonl`
/// next to the board, the new conversation gets a copy of it. The old file
/// stays where it is.
pub fn open_latest(files: &dyn Files, folder: &Path, board: &Path) -> Result<Conversation, String> {
    let mut index = Index::load(files, folder)?;
    if let Some(latest) = index.latest() {
        return Ok(latest.clone());
    }
    let id = index.add(history::now(), relative(folder, board));
    let old = history::path_for(board);
    if let Ok(text) = files.read(&old) {
        let path = history_path(folder, &id);
        files
            .write(&path, &text)
            .map_err(|e| format!("{}: {e}", files.label(&path)))?;
        let first = history::load(files, &path)
            .into_iter()
            .find_map(|entry| match entry {
                Entry::User { text, .. } => Some(text),
                _ => None,
            });
        if let (Some(text), Some(new)) = (first, index.find_mut(&id)) {
            new.name = name_from(&text);
        }
    }
    index.save(files, folder)?;
    Ok(index.find(&id).cloned().expect("added above"))
}

/// Starts a new conversation with a board of its own, in the folder of
/// `board`. Boards of other conversations stay theirs: a new conversation
/// on an old board showed steps that did not belong to it. The new board
/// file does not exist until the agent writes the first step.
pub fn start_new(files: &dyn Files, folder: &Path, board: &Path) -> Result<Conversation, String> {
    let mut index = Index::load(files, folder)?;
    let id = index.add(history::now(), None);
    let own = board.parent().unwrap_or(folder).join(format!("{id}.md"));
    let conversation = index.find_mut(&id).expect("added above");
    conversation.board = relative(folder, &own);
    conversation.boards = conversation.board.iter().cloned().collect();
    let conversation = conversation.clone();
    index.save(files, folder)?;
    Ok(conversation)
}

/// Gives a conversation without messages a board of its own, next to
/// `board`, if it still has another one. "New conversation" takes such a
/// conversation instead of adding another empty one, and it must not show
/// an older conversation's board.
pub fn own_board(
    files: &dyn Files,
    folder: &Path,
    conversation: Conversation,
    board: &Path,
) -> Result<Conversation, String> {
    let own = format!("{}.md", conversation.id);
    let current = conversation.board.as_deref().map(Path::new);
    if current.and_then(Path::file_name) == Some(own.as_ref()) {
        return Ok(conversation);
    }
    let path = board.parent().unwrap_or(folder).join(own);
    let relative = relative(folder, &path);
    let boards: Vec<String> = relative.iter().cloned().collect();
    change(files, folder, &conversation.id, |c| {
        c.board.clone_from(&relative);
        c.boards.clone_from(&boards);
    })?;
    Ok(Conversation {
        board: relative,
        boards,
        ..conversation
    })
}

/// Makes `board` the conversation's board, and adds it to its boards. The
/// board it had before goes first, if the list is still empty.
pub fn use_board(conversation: &mut Conversation, board: String) {
    if conversation.boards.is_empty() {
        if let Some(old) = conversation.board.take() {
            conversation.boards.push(old);
        }
    }
    if !conversation.boards.contains(&board) {
        conversation.boards.push(board.clone());
    }
    conversation.board = Some(board);
}

/// The boards of a conversation, in order. A conversation from before the
/// list existed gets it from its history: the boards its agent opened
/// with board_open, in the folder of its last board.
pub fn boards_of(conversation: &Conversation, entries: &[Entry]) -> Vec<String> {
    let mut boards = conversation.boards.clone();
    if boards.is_empty() {
        let folder = conversation
            .board
            .as_deref()
            .and_then(|b| Path::new(b).parent())
            .unwrap_or(Path::new(""));
        for entry in entries {
            let work = match entry {
                Entry::Agent { work, .. } | Entry::Error { work, .. } => work,
                _ => continue,
            };
            for step in work["steps"].as_array().into_iter().flatten() {
                if step["name"] != "board_open" {
                    continue;
                }
                let detail = step["detail"].as_str().unwrap_or("");
                let Some(file) = detail.strip_prefix("file: ") else {
                    continue;
                };
                let file = file.split(", ").next().unwrap_or(file).trim();
                if file.ends_with(".md") {
                    let board = folder.join(file).to_string_lossy().into_owned();
                    if !boards.contains(&board) {
                        boards.push(board);
                    }
                }
            }
        }
    }
    if let Some(board) = &conversation.board {
        if !boards.contains(board) {
            boards.push(board.clone());
        }
    }
    boards
}

/// The name of a conversation: the first words of its first message.
pub fn name_from(text: &str) -> String {
    const WORDS: usize = 8;
    const CHARS: usize = 60;
    let mut name = String::new();
    for word in text.split_whitespace().take(WORDS) {
        let length = name.chars().count() + word.chars().count() + 1;
        if !name.is_empty() && length > CHARS {
            break;
        }
        if !name.is_empty() {
            name.push(' ');
        }
        name.extend(word.chars().take(CHARS));
    }
    name
}

/// A short description of a conversation: the first sentence of the
/// agent's answer, as plain words.
pub fn summary_from(answer: &str) -> String {
    const CHARS: usize = 120;
    let line = answer
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches(['#', '*', '-', '>', ' '])
                .trim()
        })
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let sentence = match line.find(". ") {
        Some(end) => &line[..=end],
        None => line,
    };
    let mut summary: String = sentence.chars().take(CHARS).collect();
    if sentence.chars().count() > CHARS {
        summary.push('…');
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::Local;
    use std::fs;

    #[test]
    fn summary_takes_the_first_sentence() {
        assert_eq!(
            summary_from("## Dobrze.\n\nKrok jest poprawny. Dalej?"),
            "Dobrze."
        );
        assert_eq!(
            summary_from("Krok jest poprawny. Teraz granica."),
            "Krok jest poprawny."
        );
        assert_eq!(summary_from("bez kropki"), "bez kropki");
        assert_eq!(summary_from("").len(), 0);
        let long = "słowo ".repeat(40);
        assert!(summary_from(&long).ends_with('…'));
    }

    #[test]
    fn missing_index_is_empty_and_broken_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Index::load(&Local, dir.path()).unwrap(), Index::default());
        fs::create_dir(dir.path().join(FOLDER)).unwrap();
        fs::write(index_path(dir.path()), "{ broken").unwrap();
        assert!(Index::load(&Local, dir.path()).is_err());
    }

    #[test]
    fn ids_stay_unique_in_one_second() {
        let mut index = Index::default();
        assert_eq!(index.add(100, None), "100");
        assert_eq!(index.add(100, None), "100-2");
        assert_eq!(index.add(100, None), "100-3");
    }

    #[test]
    fn latest_is_the_last_one_used() {
        let mut index = Index::default();
        let old = index.add(1, None);
        index.add(2, None);
        index.find_mut(&old).unwrap().updated = 5;
        assert_eq!(index.latest().unwrap().id, old);
    }

    #[test]
    fn a_new_project_gets_one_conversation_and_keeps_it() {
        let dir = tempfile::tempdir().unwrap();
        let board = dir.path().join("lemat/granica.md");
        let first = open_latest(&Local, dir.path(), &board).unwrap();
        assert_eq!(first.board.as_deref(), Some("lemat/granica.md"));
        assert_eq!(open_latest(&Local, dir.path(), &board).unwrap(), first);
    }

    #[test]
    fn an_old_history_becomes_the_first_conversation() {
        let dir = tempfile::tempdir().unwrap();
        let board = dir.path().join("b.md");
        let line = |entry: &Entry| serde_json::to_string(entry).unwrap() + "\n";
        let old = line(&Entry::User {
            text: "policz granicę ciągu".into(),
            time: 1,
        });
        fs::write(dir.path().join(history::FILE), &old).unwrap();
        let first = open_latest(&Local, dir.path(), &board).unwrap();
        assert_eq!(first.name, "policz granicę ciągu");
        let copied = history_path(dir.path(), &first.id);
        assert_eq!(fs::read_to_string(copied).unwrap(), old);
        assert!(dir.path().join(history::FILE).exists());
    }

    #[test]
    fn a_new_conversation_gets_its_own_board() {
        let dir = tempfile::tempdir().unwrap();
        let board = dir.path().join("lemat/granica.md");
        let first = open_latest(&Local, dir.path(), &board).unwrap();
        let new = start_new(&Local, dir.path(), &board).unwrap();
        assert_eq!(first.board.as_deref(), Some("lemat/granica.md"));
        assert_eq!(new.board, Some(format!("lemat/{}.md", new.id)));
        assert_eq!(new.boards, vec![format!("lemat/{}.md", new.id)]);
    }

    #[test]
    fn boards_keep_their_order_and_the_first_one() {
        let mut c = Conversation {
            board: Some("lemat/a.md".into()),
            ..Conversation::default()
        };
        use_board(&mut c, "lemat/b.md".into());
        use_board(&mut c, "lemat/a.md".into());
        assert_eq!(c.boards, ["lemat/a.md", "lemat/b.md"]);
        assert_eq!(c.board.as_deref(), Some("lemat/a.md"));
    }

    #[test]
    fn an_older_conversation_finds_its_boards_in_its_history() {
        let c = Conversation {
            board: Some("lemat/c.md".into()),
            ..Conversation::default()
        };
        let opened = |file: &str| Entry::Agent {
            text: String::new(),
            work: serde_json::json!({ "steps": [
                { "name": "board_step", "detail": "note: x" },
                { "name": "board_open", "detail": format!("file: {file}, title: T, task: …") },
            ] }),
            time: 0,
            by: None,
        };
        let entries = [opened("a.md"), opened("b.md"), opened("a.md")];
        assert_eq!(
            boards_of(&c, &entries),
            ["lemat/a.md", "lemat/b.md", "lemat/c.md"]
        );
        let listed = Conversation {
            boards: vec!["lemat/x.md".into()],
            ..c
        };
        assert_eq!(boards_of(&listed, &entries), ["lemat/x.md", "lemat/c.md"]);
    }

    #[test]
    fn an_empty_conversation_on_an_old_board_gets_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let board = dir.path().join("lemat/granica.md");
        let first = open_latest(&Local, dir.path(), &board).unwrap();
        let own = own_board(&Local, dir.path(), first.clone(), &board).unwrap();
        let expected = Some(format!("lemat/{}.md", first.id));
        assert_eq!(own.board, expected);
        let index = Index::load(&Local, dir.path()).unwrap();
        assert_eq!(index.find(&first.id).unwrap().board, expected);
        // A second time changes nothing.
        assert_eq!(
            own_board(&Local, dir.path(), own.clone(), &board).unwrap(),
            own
        );
    }

    #[test]
    fn change_edits_one_conversation() {
        let dir = tempfile::tempdir().unwrap();
        let board = dir.path().join("b.md");
        let first = open_latest(&Local, dir.path(), &board).unwrap();
        let second = start_new(&Local, dir.path(), &board).unwrap().id;
        change(&Local, dir.path(), &second, |c| {
            c.model = Some("opus".into())
        })
        .unwrap();
        let index = Index::load(&Local, dir.path()).unwrap();
        assert_eq!(index.find(&second).unwrap().model.as_deref(), Some("opus"));
        assert_eq!(index.find(&first.id).unwrap().model, None);
        assert!(change(&Local, dir.path(), "nope", |_| ()).is_err());
    }

    #[test]
    fn names_take_the_first_words() {
        assert_eq!(name_from("  podziel przez n  "), "podziel przez n");
        assert_eq!(
            name_from("jeden dwa trzy cztery pięć sześć siedem osiem dziewięć"),
            "jeden dwa trzy cztery pięć sześć siedem osiem"
        );
        let long = "x".repeat(100);
        assert_eq!(name_from(&long).chars().count(), 60);
        assert_eq!(name_from(""), "");
    }
}

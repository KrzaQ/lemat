//! What Lemat remembers on this machine between runs: the projects it
//! opened and their conversations, as each project's index listed them the
//! last time Lemat saw it. The start screen and the side panel read this
//! copy, so that they show at once, without a connection to every host.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::conversations::Conversation;

/// How a list names a project: its name, and where it is.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct About {
    pub name: String,
    /// The SSH host, or None for this machine.
    pub host: Option<String>,
    /// The project folder as the user wrote it, for example `~/notes`.
    pub folder: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Project {
    /// The board file or project file that Lemat opens.
    pub target: PathBuf,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// When the user last opened it, in seconds.
    pub used: i64,
    #[serde(default)]
    pub conversations: Vec<Conversation>,
}

#[derive(Default, Serialize, Deserialize, Debug, PartialEq)]
pub struct Recent {
    #[serde(default)]
    pub projects: Vec<Project>,
    /// An older Lemat remembered only its last file. Lemat reads it once,
    /// so that the file shows as a project.
    #[serde(default, skip_serializing)]
    last_board: Option<PathBuf>,
}

impl Recent {
    /// A missing or broken file means a first run: start with nothing.
    /// `describe` names an older last file.
    pub fn load(path: &Path, describe: impl Fn(&Path) -> About) -> Self {
        let mut recent: Recent = fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if let Some(target) = recent.last_board.take() {
            if recent.projects.is_empty() {
                let about = describe(&target);
                recent.projects.push(Project {
                    target,
                    name: about.name,
                    host: about.host,
                    folder: about.folder,
                    used: 0,
                    conversations: Vec::new(),
                });
            }
        }
        recent
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        fs::write(path, text)
    }

    /// Puts what Lemat saw of a project in the copy. `used` is set when the
    /// user opened the project, and None keeps the old time.
    pub fn sync(
        &mut self,
        target: &Path,
        about: About,
        conversations: Vec<Conversation>,
        used: Option<i64>,
    ) {
        let index = match self.projects.iter().position(|p| p.target == target) {
            Some(index) => index,
            None => {
                self.projects.push(Project {
                    target: target.to_path_buf(),
                    name: String::new(),
                    host: None,
                    folder: None,
                    used: 0,
                    conversations: Vec::new(),
                });
                self.projects.len() - 1
            }
        };
        let project = &mut self.projects[index];
        project.name = about.name;
        project.host = about.host;
        project.folder = about.folder;
        project.conversations = conversations;
        if let Some(used) = used {
            project.used = used;
        }
    }

    /// The projects, the last used first, each with its newest
    /// conversation first.
    pub fn sorted(&self) -> Vec<Project> {
        let mut projects = self.projects.clone();
        for project in &mut projects {
            project
                .conversations
                .sort_by_key(|c| std::cmp::Reverse((c.updated, c.created)));
        }
        let newest = |p: &Project| p.conversations.first().map_or(0, |c| c.updated);
        projects.sort_by_key(|p| std::cmp::Reverse(p.used.max(newest(p))));
        projects
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conversation(id: &str, updated: i64) -> Conversation {
        Conversation {
            id: id.into(),
            created: updated,
            updated,
            ..Conversation::default()
        }
    }

    fn about(name: &str, host: Option<&str>) -> About {
        About {
            name: name.into(),
            host: host.map(String::from),
            folder: Some("~/notes".into()),
        }
    }

    fn none(_: &Path) -> About {
        about("x", None)
    }

    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/recent.json");
        assert_eq!(Recent::load(&path, none), Recent::default());
        let mut recent = Recent::default();
        let target = PathBuf::from("/n/studia.toml");
        recent.sync(
            &target,
            about("studia", Some("server")),
            vec![conversation("1", 5)],
            Some(9),
        );
        recent.save(&path).unwrap();
        assert_eq!(Recent::load(&path, none), recent);
    }

    #[test]
    fn an_older_last_file_becomes_a_project() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("recent.json");
        fs::write(&path, r#"{ "last_board": "/n/studia.toml" }"#).unwrap();
        let recent = Recent::load(&path, |_| about("studia", Some("server")));
        assert_eq!(recent.projects.len(), 1);
        assert_eq!(recent.projects[0].name, "studia");
        assert_eq!(recent.projects[0].host.as_deref(), Some("server"));
        assert_eq!(recent.projects[0].folder.as_deref(), Some("~/notes"));
        recent.save(&path).unwrap();
        assert!(!fs::read_to_string(&path).unwrap().contains("last_board"));
    }

    #[test]
    fn sync_replaces_and_keeps_the_time() {
        let mut recent = Recent::default();
        let target = Path::new("/n/a.toml");
        recent.sync(
            target,
            about("a", None),
            vec![conversation("1", 1)],
            Some(7),
        );
        recent.sync(target, about("a", None), vec![conversation("2", 2)], None);
        assert_eq!(recent.projects.len(), 1);
        assert_eq!(recent.projects[0].used, 7);
        assert_eq!(recent.projects[0].conversations[0].id, "2");
    }

    #[test]
    fn sorted_puts_the_newest_first() {
        let mut recent = Recent::default();
        recent.sync(
            Path::new("/old"),
            about("old", None),
            vec![conversation("1", 1)],
            Some(1),
        );
        recent.sync(
            Path::new("/new"),
            about("new", None),
            vec![conversation("2", 3), conversation("3", 8)],
            Some(2),
        );
        let sorted = recent.sorted();
        assert_eq!(sorted[0].name, "new");
        assert_eq!(sorted[0].conversations[0].id, "3");
    }
}

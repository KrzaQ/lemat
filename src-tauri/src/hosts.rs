//! The SSH hosts that the user named in `~/.ssh/config`, for the list in
//! "New project". Lemat reads only the `Host` and `Include` lines. An
//! `Include` may have `*` and `?` in its file name, not in its folders.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The host names, sorted. Patterns (`*`, `?`, `!`) are not hosts.
pub fn hosts(home: &Path) -> Vec<String> {
    let folder = home.join(".ssh");
    let mut reader = Reader {
        folder: &folder,
        home,
        names: BTreeSet::new(),
        seen: HashSet::new(),
    };
    reader.read(&folder.join("config"));
    reader.names.into_iter().collect()
}

struct Reader<'a> {
    folder: &'a Path,
    home: &'a Path,
    names: BTreeSet<String>,
    /// Each file once, so that an include loop ends.
    seen: HashSet<PathBuf>,
}

impl Reader<'_> {
    fn read(&mut self, file: &Path) {
        if !self.seen.insert(file.to_path_buf()) {
            return;
        }
        let Ok(text) = fs::read_to_string(file) else {
            return;
        };
        for line in text.lines() {
            let mut words = line.split_whitespace().take_while(|w| !w.starts_with('#'));
            let Some(key) = words.next() else { continue };
            match key.to_ascii_lowercase().as_str() {
                "host" => {
                    for word in words.filter(|w| !w.contains(['*', '?', '!'])) {
                        self.names.insert(word.to_string());
                    }
                }
                "include" => {
                    for pattern in words {
                        for file in self.expand(pattern) {
                            self.read(&file);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// The files an `Include` names. ssh reads a relative path in ~/.ssh.
    fn expand(&self, pattern: &str) -> Vec<PathBuf> {
        let path = match pattern.strip_prefix("~/") {
            Some(rest) => self.home.join(rest),
            None if pattern.starts_with('/') => PathBuf::from(pattern),
            None => self.folder.join(pattern),
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if !name.contains(['*', '?']) {
            return vec![path];
        }
        let Some(dir) = path.parent() else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| matches(&name, &entry.file_name().to_string_lossy()))
            .map(|entry| entry.path())
            .collect();
        files.sort();
        files
    }
}

/// A file name against a pattern with `*` (any text) and `?` (one
/// character).
fn matches(pattern: &str, name: &str) -> bool {
    fn go(p: &[char], n: &[char]) -> bool {
        match (p.first(), n.first()) {
            (None, None) => true,
            (Some('*'), _) => go(&p[1..], n) || (!n.is_empty() && go(p, &n[1..])),
            (Some('?'), Some(_)) => go(&p[1..], &n[1..]),
            (Some(a), Some(b)) if a == b => go(&p[1..], &n[1..]),
            _ => false,
        }
    }
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    go(&p, &n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards() {
        assert!(matches("*", "server"));
        assert!(matches("*.conf", "a.conf"));
        assert!(!matches("*.conf", "a.txt"));
        assert!(matches("h?st", "host"));
    }

    #[test]
    fn reads_hosts_and_includes() {
        let home = tempfile::tempdir().unwrap();
        let ssh = home.path().join(".ssh");
        fs::create_dir_all(ssh.join("hosts")).unwrap();
        fs::write(
            ssh.join("config"),
            "Include hosts/*\nInclude ~/.ssh/config\nHost server backup # old\n  User me\nHost *.example *\n",
        )
        .unwrap();
        fs::write(ssh.join("hosts/a"), "host laptop\nHost !bad\n").unwrap();
        fs::write(ssh.join("hosts/b"), "Host desktop\n").unwrap();
        assert_eq!(
            hosts(home.path()),
            ["backup", "desktop", "laptop", "server"]
        );
    }

    #[test]
    fn no_config_means_no_hosts() {
        let home = tempfile::tempdir().unwrap();
        assert!(hosts(home.path()).is_empty());
    }
}

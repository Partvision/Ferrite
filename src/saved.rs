//! The tabs and bookmarks kept between sessions, as small text files.

use std::{
    fs::{self, File},
    io,
    path::Path,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub url: String,
    pub title: String,
    /// The bookmark folder it's in; empty for none.
    pub folder: String,
}

impl Entry {
    pub fn new(url: impl Into<String>, title: impl Into<String>) -> Self {
        Self { url: url.into(), title: title.into(), folder: String::new() }
    }
}

fn parse(text: &str) -> Vec<Entry> {
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut fields = line.splitn(3, '\t');
            let (url, title, folder) = (fields.next().unwrap_or(""), fields.next().unwrap_or(""), fields.next().unwrap_or(""));
            Entry { url: url.to_string(), title: title.to_string(), folder: folder.trim().to_string() }
        })
        .collect()
}

fn render(entries: &[Entry]) -> String {
    entries
        .iter()
        .filter(|e| !e.url.contains(['\t', '\r', '\n']))
        .map(|e| {
            let folder = clean(e.folder.trim());
            if folder.is_empty() { format!("{}\t{}\n", e.url, clean(&e.title)) } else { format!("{}\t{}\t{folder}\n", e.url, clean(&e.title)) }
        })
        .collect()
}

// Written beside the file and swapped in, so a crash mid-save can't lose what was there.
pub fn write_text(path: &Path, text: impl AsRef<[u8]>) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, text.as_ref())?;
    fs::rename(&temporary, path)
}

/// A missing file is an empty list; any other failure is an error, so callers never save over it.
pub fn read(path: &Path) -> io::Result<Vec<Entry>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(parse(&text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

pub fn write(path: &Path, entries: &[Entry]) -> io::Result<()> {
    write_text(path, &render(entries))
}

/// A named, coloured run of neighbouring tabs.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: u64,
    pub name: String,
    pub color: usize,
    pub collapsed: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Session {
    pub active: usize,
    pub tabs: Vec<(Entry, Option<u64>)>,
    pub groups: Vec<Group>,
}

fn clean(text: &str) -> String {
    text.replace(['\t', '\r', '\n'], " ")
}

// Group lines start with "#group", which older versions skip because it isn't a web address.
pub fn read_session(path: &Path) -> Session {
    let text = fs::read_to_string(path).unwrap_or_default();
    let (first, rest) = text.split_once('\n').unwrap_or(("", ""));
    let mut session = Session { active: first.trim().parse().unwrap_or(0), ..Session::default() };
    for line in rest.lines().filter(|line| !line.is_empty()) {
        let mut fields = line.split('\t');
        let url = fields.next().unwrap_or("");
        if url == "#group" {
            let (id, color, collapsed) = (fields.next().and_then(|v| v.parse().ok()), fields.next().and_then(|v| v.parse().ok()), fields.next());
            if let (Some(id), Some(color)) = (id, color) {
                let name = fields.next().unwrap_or("").to_string();
                session.groups.push(Group { id, name, color, collapsed: collapsed == Some("1") });
            }
        } else {
            let title = fields.next().unwrap_or("").to_string();
            let group = fields.next().and_then(|v| v.parse().ok());
            session.tabs.push((Entry::new(url, title), group));
        }
    }
    session
}

pub fn write_session(path: &Path, active: usize, tabs: &[(Entry, Option<u64>)], groups: &[Group]) -> io::Result<()> {
    let mut text = format!("{active}\n");
    for group in groups {
        text.push_str(&format!("#group\t{}\t{}\t{}\t{}\n", group.id, group.color, u8::from(group.collapsed), clean(&group.name)));
    }
    for (entry, group) in tabs.iter().filter(|(e, _)| !e.url.contains(['\t', '\r', '\n'])) {
        text.push_str(&format!("{}\t{}", entry.url, clean(&entry.title)));
        if let Some(group) = group {
            text.push_str(&format!("\t{group}"));
        }
        text.push('\n');
    }
    write_text(path, &text)
}

/// Held for as long as this window owns the saved tabs; a second window gets `None`.
pub fn lock(path: &Path) -> Option<File> {
    fs::create_dir_all(path.parent()?).ok()?;
    let file = File::options().write(true).create(true).truncate(false).open(path).ok()?;
    file.try_lock().ok()?;
    Some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(url: &str, title: &str) -> Entry {
        Entry::new(url, title)
    }

    #[test]
    fn bookmark_folders_survive_and_old_files_still_read() {
        let marks = [Entry { folder: "Work\tstuff".into(), ..entry("https://a.example/", "A") }, entry("https://b.example/", "B")];
        let read = parse(&render(&marks));
        assert_eq!(read[0].folder, "Work stuff");
        assert_eq!(read[1], entry("https://b.example/", "B"));
        assert_eq!(parse("https://old.example/\tOld\n"), [entry("https://old.example/", "Old")]);
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("ferrite-saved-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn session_survives_a_round_trip() {
        let dir = folder("session");
        let path = dir.join("Session.txt");
        let tabs = vec![(entry("https://a.example/", "A"), Some(7)), (entry("https://b.example/?q=1", ""), None)];
        let groups = vec![Group { id: 7, name: "Work\tstuff".into(), color: 2, collapsed: true }];
        write_session(&path, 1, &tabs, &groups).unwrap();
        let read = read_session(&path);
        assert_eq!((read.active, read.tabs), (1, tabs));
        assert_eq!(read.groups, [Group { id: 7, name: "Work stuff".into(), color: 2, collapsed: true }]);
        // A session saved before groups existed still opens.
        fs::write(&path, "0\nhttps://old.example/\tOld\n").unwrap();
        assert_eq!(read_session(&path).tabs, [(entry("https://old.example/", "Old"), None)]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn titles_cannot_break_the_file() {
        let text = render(&[entry("https://a.example/", "two\tparts\nand lines")]);
        assert_eq!(parse(&text), [entry("https://a.example/", "two parts and lines")]);
    }

    #[test]
    fn missing_is_empty_but_unreadable_is_an_error() {
        let dir = folder("read");
        assert!(read(&dir.join("none.txt")).unwrap().is_empty());
        fs::write(dir.join("bad.txt"), [0xff, 0xfe]).unwrap();
        assert!(read(&dir.join("bad.txt")).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_one_window_owns_the_session() {
        let dir = folder("lock");
        let path = dir.join("Session.lock");
        let first = lock(&path);
        assert!(first.is_some() && lock(&path).is_none());
        drop(first);
        assert!(lock(&path).is_some());
        fs::remove_dir_all(dir).unwrap();
    }
}

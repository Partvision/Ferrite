//! The tabs and bookmarks kept between sessions, as small text files.

use std::{
    fs::{self, File},
    io,
    path::Path,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub url: String,
    pub title: String,
}

fn parse(text: &str) -> Vec<Entry> {
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (url, title) = line.split_once('\t').unwrap_or((line, ""));
            Entry { url: url.to_string(), title: title.to_string() }
        })
        .collect()
}

fn render(entries: &[Entry]) -> String {
    entries
        .iter()
        .filter(|e| !e.url.contains(['\t', '\r', '\n']))
        .map(|e| format!("{}\t{}\n", e.url, e.title.replace(['\t', '\r', '\n'], " ")))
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

pub fn read_session(path: &Path) -> (usize, Vec<Entry>) {
    let text = fs::read_to_string(path).unwrap_or_default();
    let (first, rest) = text.split_once('\n').unwrap_or(("", ""));
    (first.trim().parse().unwrap_or(0), parse(rest))
}

pub fn write_session(path: &Path, active: usize, entries: &[Entry]) -> io::Result<()> {
    write_text(path, &format!("{active}\n{}", render(entries)))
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
        Entry { url: url.into(), title: title.into() }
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
        let tabs = [entry("https://a.example/", "A"), entry("https://b.example/?q=1", "")];
        write_session(&path, 1, &tabs).unwrap();
        assert_eq!(read_session(&path), (1, tabs.to_vec()));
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

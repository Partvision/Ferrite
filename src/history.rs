//! Browsing history kept by Ferrite itself, so it can be suggested, searched and cleaned.

use std::{collections::HashSet, fs, io, path::Path};

use crate::saved::Entry;

const MAX_VISITS: usize = 20_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Visit {
    pub url: String,
    pub title: String,
    pub last: u64,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub url: String,
    pub title: String,
    pub bookmarked: bool,
}

/// Visits, oldest first.
#[derive(Default)]
pub struct History {
    pub visits: Vec<Visit>,
}

pub fn worth_keeping(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://")) && !url.starts_with(crate::HOME)
}

fn bare(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.strip_prefix("www.").unwrap_or(rest)
}

pub fn host(url: &str) -> &str {
    bare(url).split(['/', '?', '#']).next().unwrap_or("")
}

pub fn ago(then: u64, now: u64) -> String {
    let seconds = now.saturating_sub(then);
    match seconds {
        0..60 => "just now".to_string(),
        60..3_600 => format!("{} min ago", seconds / 60),
        3_600..86_400 => format!("{} h ago", seconds / 3_600),
        _ => format!("{} d ago", seconds / 86_400),
    }
}

impl History {
    /// A missing file is empty history; any other failure is an error, so it's never saved over.
    pub fn load(path: &Path) -> io::Result<Self> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let text = String::from_utf8_lossy(&bytes);
        let visits = text
            .lines()
            .filter_map(|line| {
                let mut parts = line.splitn(4, '\t');
                let last = parts.next()?.parse().ok()?;
                let count = parts.next()?.parse().ok()?;
                let url = parts.next()?.to_string();
                let title = parts.next().unwrap_or("").to_string();
                worth_keeping(&url).then_some(Visit { url, title, last, count })
            })
            .collect();
        Ok(Self { visits })
    }

    pub fn render(&self) -> String {
        self.visits
            .iter()
            .filter(|v| !v.url.contains(['\t', '\r', '\n']))
            .map(|v| format!("{}\t{}\t{}\t{}\n", v.last, v.count, v.url, v.title.replace(['\t', '\r', '\n'], " ")))
            .collect()
    }

    pub fn record(&mut self, url: &str, title: &str, now: u64) {
        let mut visit = match self.visits.iter().rposition(|v| v.url == url) {
            Some(index) => self.visits.remove(index),
            None => Visit { url: url.to_string(), title: String::new(), last: now, count: 0 },
        };
        visit.last = now;
        visit.count = visit.count.saturating_add(1);
        if !title.is_empty() {
            visit.title = title.to_string();
        }
        self.visits.push(visit);
        self.trim();
    }

    pub fn rename(&mut self, url: &str, title: &str) -> bool {
        match self.visits.iter_mut().rev().find(|v| v.url == url) {
            Some(visit) if !title.is_empty() && visit.title != title => {
                visit.title = title.to_string();
                true
            }
            _ => false,
        }
    }

    pub fn remove(&mut self, url: &str) {
        self.visits.retain(|v| v.url != url);
    }

    pub fn prune(&mut self, before: u64) {
        self.visits.retain(|v| v.last >= before);
    }

    /// Adds imported visits, keeping the newer date and higher count of any already known.
    pub fn merge(&mut self, imported: Vec<Visit>) -> usize {
        let mut known: std::collections::HashMap<String, usize> =
            self.visits.iter().enumerate().map(|(i, v)| (v.url.clone(), i)).collect();
        let mut added = 0;
        for visit in imported.into_iter().filter(|v| worth_keeping(&v.url)) {
            match known.get(&visit.url) {
                Some(&index) => {
                    let mine = &mut self.visits[index];
                    mine.last = mine.last.max(visit.last);
                    mine.count = mine.count.max(visit.count);
                    if mine.title.is_empty() {
                        mine.title = visit.title;
                    }
                }
                None => {
                    known.insert(visit.url.clone(), self.visits.len());
                    self.visits.push(visit);
                    added += 1;
                }
            }
        }
        self.visits.sort_by_key(|v| v.last);
        self.trim();
        added
    }

    fn trim(&mut self) {
        if self.visits.len() > MAX_VISITS {
            let extra = self.visits.len() - MAX_VISITS;
            self.visits.drain(..extra);
        }
    }

    pub fn matches(visit: &Visit, words: &[String]) -> bool {
        let (url, title) = (visit.url.to_lowercase(), visit.title.to_lowercase());
        words.iter().all(|word| url.contains(word) || title.contains(word))
    }

    /// The best history and bookmark matches for what's typed in the address bar.
    pub fn suggest(&self, query: &str, bookmarks: &[Entry], now: u64, limit: usize) -> Vec<Suggestion> {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        let words: Vec<String> = query.split_whitespace().map(str::to_string).collect();
        let bare_query = bare(&query).to_string();
        let score = |url: &str, title: &str, count: u32, last: u64, bookmarked: bool| {
            let (address, name) = (bare(url).to_lowercase(), title.to_lowercase());
            if !words.iter().all(|word| address.contains(word.as_str()) || name.contains(word.as_str())) {
                return None;
            }
            let mut points = i64::from(count.min(50)) * 4;
            if address.starts_with(&bare_query) {
                points += 1_000;
            } else if address.split(['/', '?', '#']).next().is_some_and(|h| h.contains(&bare_query)) {
                points += 300;
            }
            if name.split_whitespace().any(|word| word.starts_with(&bare_query)) {
                points += 100;
            }
            if bookmarked {
                points += 200;
            }
            // A site's home page is usually what a few typed letters are after.
            if address.trim_end_matches('/') == host(url).to_lowercase() {
                points += 250;
            }
            let days = (now.saturating_sub(last) / 86_400) as i64;
            points += (30 - days).max(0);
            // Shorter addresses first, so a site's home page beats its deep links.
            points -= (address.len() as i64 / 8).min(40);
            Some(points)
        };

        // Sets keep each keystroke quick even with thousands of imported bookmarks.
        let marked: HashSet<&str> = bookmarks.iter().map(|b| b.url.as_str()).collect();
        let visited: HashSet<&str> = self.visits.iter().map(|v| v.url.as_str()).collect();
        let mut found: Vec<(i64, Suggestion)> = Vec::new();
        for visit in &self.visits {
            let bookmarked = marked.contains(visit.url.as_str());
            if let Some(points) = score(&visit.url, &visit.title, visit.count, visit.last, bookmarked) {
                found.push((points, Suggestion { url: visit.url.clone(), title: visit.title.clone(), bookmarked }));
            }
        }
        for bookmark in bookmarks.iter().filter(|b| worth_keeping(&b.url)) {
            if !visited.contains(bookmark.url.as_str())
                && let Some(points) = score(&bookmark.url, &bookmark.title, 0, 0, true)
            {
                found.push((points, Suggestion { url: bookmark.url.clone(), title: bookmark.title.clone(), bookmarked: true }));
            }
        }
        found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.url.cmp(&b.1.url)));
        found.into_iter().take(limit).map(|(_, suggestion)| suggestion).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visit(url: &str, title: &str, last: u64, count: u32) -> Visit {
        Visit { url: url.into(), title: title.into(), last, count }
    }

    #[test]
    fn revisits_count_and_move_to_newest() {
        let mut h = History::default();
        h.record("https://a.example/", "A", 10);
        h.record("https://b.example/", "B", 20);
        h.record("https://a.example/", "", 30);
        assert_eq!(h.visits.len(), 2);
        assert_eq!(h.visits[1], visit("https://a.example/", "A", 30, 2));
    }

    #[test]
    fn only_web_pages_are_kept() {
        assert!(worth_keeping("https://a.example/") && worth_keeping("HTTP://a.example/"));
        for url in [crate::HOME, "about:blank", "file:///C:/x", "chrome-extension://a/popup.html", "javascript:1"] {
            assert!(!worth_keeping(url), "{url}");
        }
    }

    #[test]
    fn suggestions_prefer_the_site_being_typed() {
        let mut h = History::default();
        h.record("https://example.com/news/deep/article", "Example story", 100, );
        h.record("https://www.github.com/", "GitHub", 100);
        h.record("https://blog.example/github-tips", "Tips", 100);
        let top = h.suggest("git", &[], 100, 5);
        assert_eq!(top[0].url, "https://www.github.com/");
        assert_eq!(top.len(), 2);
        let bookmarks = [Entry { url: "https://github.com/rust-lang/rust".into(), title: "Rust".into() }];
        assert_eq!(h.suggest("git", &bookmarks, 100, 5)[0].url, "https://www.github.com/");
        assert!(h.suggest("   ", &[], 100, 5).is_empty());
        assert!(h.suggest("nothing here", &[], 100, 5).is_empty());
    }

    #[test]
    fn every_typed_word_has_to_match_and_bookmarks_count() {
        let mut h = History::default();
        h.record("https://a.example/one", "Rust browser", 100);
        h.record("https://a.example/two", "Rust book", 100);
        let bookmarks = [Entry { url: "https://rust.example/".into(), title: "Saved".into() }];
        let found = h.suggest("rust browser", &bookmarks, 100, 5);
        assert_eq!(found.len(), 1);
        let found = h.suggest("rust", &bookmarks, 100, 5);
        assert_eq!((found[0].url.as_str(), found[0].bookmarked), ("https://rust.example/", true));
    }

    #[test]
    fn cleanup_and_removal() {
        let mut h = History::default();
        h.record("https://old.example/", "", 10);
        h.record("https://new.example/", "", 100);
        h.prune(50);
        assert_eq!(h.visits.len(), 1);
        h.remove("https://new.example/");
        assert!(h.visits.is_empty());
    }

    #[test]
    fn imports_merge_without_duplicates() {
        let mut h = History::default();
        h.record("https://a.example/", "Mine", 50);
        let added = h.merge(vec![
            visit("https://a.example/", "Theirs", 90, 7),
            visit("https://b.example/", "B", 20, 1),
            visit("file:///C:/secret", "No", 30, 1),
        ]);
        assert_eq!(added, 1);
        assert_eq!(h.visits[0].url, "https://b.example/");
        assert_eq!(h.visits[1], visit("https://a.example/", "Mine", 90, 7));
    }

    #[test]
    fn survives_a_save_and_bad_lines() {
        let dir = std::env::temp_dir().join(format!("ferrite-history-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("History.txt");
        let mut h = History::default();
        h.record("https://a.example/", "Tab\tin title", 5);
        fs::write(&path, h.render() + "junk\nx\ty\tz\n1\t1\tfile:///C:/x\tNo\n").unwrap();
        let loaded = History::load(&path).unwrap();
        assert_eq!(loaded.visits, vec![visit("https://a.example/", "Tab in title", 5, 1)]);
        assert!(History::load(&dir.join("missing.txt")).unwrap().visits.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn time_labels() {
        assert_eq!(ago(100, 110), "just now");
        assert_eq!(ago(0, 120), "2 min ago");
        assert_eq!(ago(0, 7_200), "2 h ago");
        assert_eq!(ago(0, 172_800), "2 d ago");
    }
}

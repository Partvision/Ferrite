//! Copies bookmarks and history out of other browsers, only when the person asks.
//! Passwords and cookies are deliberately left alone. Originals are never opened for writing.

use std::{
    collections::VecDeque,
    env,
    ffi::{CStr, CString, c_char, c_int, c_void},
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
        UI::Shell::{FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH},
    },
    core::w,
};

use crate::{
    history::{Visit, worth_keeping},
    saved::Entry,
};

const LIMIT: u32 = 20_000;
const MAX_FOLDERS: usize = 40_000;
const MAX_DEPTH: usize = 9;
// Places no browser keeps its profile, or apps whose embedded engine isn't a browser.
const SKIP: [&str; 21] = [
    "temp", "tmp", "node_modules", "cache", "caches", "code cache", "gpucache", "npm-cache", "pip", "pnpm", "yarn", "nuget",
    "cargo", "rustup", "windows", "crashdumps", "d3dscache", "ebwebview", "ferrite", "thunderbird", "site-packages",
];
// Checked in order, so a specific channel is named before its family.
const NAMES: [(&str, &str); 42] = [
    ("mullvad", "Mullvad Browser"),
    ("tor browser", "Tor Browser"),
    ("torbrowser", "Tor Browser"),
    ("epic privacy", "Epic Privacy Browser"),
    ("helium", "Helium"),
    ("switch", "Switch"),
    ("chrome sxs", "Chrome Canary"),
    ("chrome beta", "Chrome Beta"),
    ("chrome dev", "Chrome Dev"),
    ("edge sxs", "Edge Canary"),
    ("edge beta", "Edge Beta"),
    ("edge dev", "Edge Dev"),
    ("brave-browser-nightly", "Brave Nightly"),
    ("brave-browser-beta", "Brave Beta"),
    ("opera gx", "Opera GX"),
    ("opera air", "Opera Air"),
    ("opera next", "Opera Beta"),
    ("opera developer", "Opera Developer"),
    ("ungoogled", "Ungoogled Chromium"),
    ("cent browser", "Cent Browser"),
    ("pale moon", "Pale Moon"),
    ("edge", "Microsoft Edge"),
    ("chrome", "Google Chrome"),
    ("chromium", "Chromium"),
    ("brave", "Brave"),
    ("vivaldi", "Vivaldi"),
    ("opera", "Opera"),
    ("arc", "Arc"),
    ("thorium", "Thorium"),
    ("yandex", "Yandex Browser"),
    ("slimjet", "Slimjet"),
    ("maxthon", "Maxthon"),
    ("iridium", "Iridium"),
    ("comodo", "Comodo Dragon"),
    ("librewolf", "LibreWolf"),
    ("waterfox", "Waterfox"),
    ("floorp", "Floorp"),
    ("zen", "Zen Browser"),
    ("basilisk", "Basilisk"),
    ("seamonkey", "SeaMonkey"),
    ("icecat", "IceCat"),
    ("firefox", "Firefox"),
];
const GENERIC_FOLDERS: [&str; 10] = ["user data", "profiles", "default", "data", "browser", "release", "stable", "app", "application", "programs"];
const SQLITE_OPEN_READWRITE: c_int = 2;
const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;
// Microseconds in Chromium's clock start in 1601.
const CHROMIUM_EPOCH_SECONDS: u64 = 11_644_473_600;

// Windows ships SQLite, so reading these files adds nothing to the app.
#[link(name = "winsqlite3", kind = "raw-dylib")]
unsafe extern "system" {
    fn sqlite3_open_v2(file: *const c_char, db: *mut *mut c_void, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const c_char, bytes: c_int, statement: *mut *mut c_void, tail: *mut *const c_char) -> c_int;
    fn sqlite3_step(statement: *mut c_void) -> c_int;
    fn sqlite3_finalize(statement: *mut c_void) -> c_int;
    fn sqlite3_column_text(statement: *mut c_void, column: c_int) -> *const c_char;
    fn sqlite3_column_int64(statement: *mut c_void, column: c_int) -> i64;
}

struct Database(*mut c_void);

impl Database {
    fn open(path: &Path) -> Result<Self, String> {
        let file = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        let mut db = std::ptr::null_mut();
        let status = unsafe { sqlite3_open_v2(file.as_ptr(), &mut db, SQLITE_OPEN_READWRITE, std::ptr::null()) };
        let opened = Self(db);
        if status == SQLITE_OK { Ok(opened) } else { Err("the browser's data could not be read".into()) }
    }

    fn rows(&self, sql: &str, mut row: impl FnMut(Option<String>, Option<String>, i64, i64)) -> Result<(), String> {
        let sql = CString::new(sql).map_err(|e| e.to_string())?;
        let mut statement = std::ptr::null_mut();
        let status = unsafe { sqlite3_prepare_v2(self.0, sql.as_ptr(), -1, &mut statement, std::ptr::null_mut()) };
        if status != SQLITE_OK {
            return Err("this browser's data format isn't recognised".into());
        }
        let text = |column| unsafe {
            let value = sqlite3_column_text(statement, column);
            (!value.is_null()).then(|| CStr::from_ptr(value).to_string_lossy().into_owned())
        };
        let status = loop {
            let status = unsafe { sqlite3_step(statement) };
            if status != SQLITE_ROW {
                break status;
            }
            let numbers = unsafe { (sqlite3_column_int64(statement, 2), sqlite3_column_int64(statement, 3)) };
            row(text(0), text(1), numbers.0, numbers.1);
        };
        unsafe { sqlite3_finalize(statement) };
        // A damaged or locked file stops partway, which must not count as a finished import.
        if status == SQLITE_DONE { Ok(()) } else { Err("the browser's data is damaged or in use, so it could not be read".into()) }
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        unsafe { sqlite3_close(self.0) };
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub name: String,
    profile: PathBuf,
    pub firefox: bool,
    /// Picked by hand, so a rescan keeps it.
    pub manual: bool,
}

#[derive(Debug, Default)]
pub struct Imported {
    pub bookmarks: Vec<Entry>,
    pub visits: Vec<Visit>,
    /// Set when history couldn't be copied, usually because that browser is open.
    pub history_skipped: bool,
}

fn modified(path: &Path) -> SystemTime {
    fs::metadata(path).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH)
}

// shortcut: takes the most recently used profile, a picker would help people with several.
fn newest_profile(folder: &Path, file: &str) -> Option<PathBuf> {
    let children = fs::read_dir(folder).ok()?.flatten().map(|e| e.path());
    std::iter::once(folder.to_path_buf())
        .chain(children)
        .filter(|path| path.join(file).is_file())
        .max_by_key(|path| modified(&path.join(file)))
}

fn friendly_name(root: &Path, folder: &Path) -> String {
    let relative = folder.strip_prefix(root).unwrap_or(folder);
    let segments: Vec<String> = relative.iter().map(|part| part.to_string_lossy().to_lowercase()).collect();
    for (needle, name) in NAMES {
        let hit = segments.iter().any(|segment| {
            if needle.contains([' ', '-']) {
                segment.contains(needle)
            } else {
                segment.split([' ', '-', '_', '.']).any(|word| word == needle)
            }
        });
        if hit {
            return name.to_string();
        }
    }
    let useful = relative.iter().rev().map(|part| part.to_string_lossy().into_owned());
    useful.into_iter().find(|part| !GENERIC_FOLDERS.contains(&part.to_lowercase().as_str())).unwrap_or_else(|| "Browser".to_string())
}

/// Any Chromium or Firefox family browser is recognised by its files, so forks need no entry here.
fn walk(start: &Path, root: &Path, found: &mut Vec<Source>) {
    let mut queue = VecDeque::from([(start.to_path_buf(), 0)]);
    let mut visited = 0;
    while let Some((folder, depth)) = queue.pop_front() {
        visited += 1;
        if visited > MAX_FOLDERS {
            return;
        }
        if folder.join("Local State").is_file() {
            // Apps built on Electron have this file too, but no browsing history.
            if let Some(profile) = newest_profile(&folder, "History") {
                found.push(Source { name: friendly_name(root, &folder), profile, firefox: false, manual: false });
            }
            continue;
        }
        if folder.join("places.sqlite").is_file() {
            found.push(Source { name: friendly_name(root, &folder), profile: folder, firefox: true, manual: false });
            continue;
        }
        if depth >= MAX_DEPTH {
            continue;
        }
        let Ok(children) = fs::read_dir(&folder) else { continue };
        for child in children.flatten() {
            if !child.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let name = child.file_name().to_string_lossy().to_lowercase();
            if name == "packages" {
                // Store apps keep their real data in one place per app.
                for package in fs::read_dir(child.path()).into_iter().flatten().flatten() {
                    for inner in ["Local", "Roaming"] {
                        queue.push_back((package.path().join("LocalCache").join(inner), depth + 2));
                    }
                }
            } else if !SKIP.contains(&name.as_str()) {
                queue.push_back((child.path(), depth + 1));
            }
        }
    }
}

fn data_file(source: &Source) -> PathBuf {
    source.profile.join(if source.firefox { "places.sqlite" } else { "History" })
}

/// One entry per browser, its most recently used profile, sorted by name.
fn tidy(mut found: Vec<Source>) -> Vec<Source> {
    found.sort_by_key(|source| std::cmp::Reverse(modified(&data_file(source))));
    let mut seen = std::collections::HashSet::new();
    found.retain(|source| seen.insert(source.name.clone()));
    found.sort_by_key(|source| source.name.to_lowercase());
    found
}

fn scan(roots: &[PathBuf]) -> Vec<Source> {
    let mut found = Vec::new();
    for root in roots {
        walk(root, root, &mut found);
    }
    tidy(found)
}

/// Lists the browsers on this PC. It only checks which files exist and reads none of them.
pub fn detect() -> Vec<Source> {
    let roots: Vec<PathBuf> = ["LOCALAPPDATA", "APPDATA"].iter().filter_map(|name| env::var_os(name)).map(PathBuf::from).collect();
    scan(&roots)
}

/// Finds a portable browser's data inside a folder the person picked.
pub fn source_in_folder(folder: &Path) -> Option<Source> {
    let root = folder.parent().unwrap_or(folder);
    let mut found = Vec::new();
    if let Some(profile) = newest_profile(folder, "History") {
        found.push(Source { name: friendly_name(root, folder), profile, firefox: false, manual: true });
    } else {
        walk(folder, root, &mut found);
        found.iter_mut().for_each(|source| source.manual = true);
    }
    tidy(found).into_iter().next()
}

/// Adds sources not listed yet.
pub fn merge_sources(current: &mut Vec<Source>, found: Vec<Source>) {
    for source in found {
        if !current.iter().any(|known| known.profile == source.profile) {
            current.push(source);
        }
    }
    current.sort_by_key(|source| source.name.to_lowercase());
}

pub fn pick_folder(owner: Option<HWND>) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetOptions(dialog.GetOptions().ok()? | FOS_PICKFOLDERS).ok()?;
        dialog.SetTitle(w!("Choose the browser's folder")).ok()?;
        dialog.Show(owner).ok()?;
        let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0.cast()));
        path
    }
}

fn chromium_bookmarks(text: &str) -> Vec<Entry> {
    // Folders keep their own name; the browser's top-level roots (bar, other) don't become folders.
    fn walk(node: &serde_json::Value, folder: &str, out: &mut Vec<Entry>) {
        if node["type"] == "url" {
            if let Some(url) = node["url"].as_str().filter(|url| worth_keeping(url)) {
                out.push(Entry { folder: folder.to_string(), ..Entry::new(url, node["name"].as_str().unwrap_or("")) });
            }
        }
        for child in node["children"].as_array().into_iter().flatten() {
            let inner = if child["type"] == "folder" { child["name"].as_str().unwrap_or(folder) } else { folder };
            walk(child, inner, out);
        }
    }
    let mut out = Vec::new();
    if let Ok(document) = serde_json::from_str::<serde_json::Value>(text)
        && let Some(roots) = document["roots"].as_object()
    {
        for root in roots.values() {
            walk(root, "", &mut out);
        }
    }
    out
}

fn to_visit(url: Option<String>, title: Option<String>, count: i64, seconds: u64) -> Option<Visit> {
    let url = url.filter(|url| worth_keeping(url))?;
    Some(Visit { url, title: title.unwrap_or_default(), last: seconds, count: count.clamp(1, i64::from(u32::MAX)) as u32 })
}

fn read_chromium(source: &Source, scratch: &Path) -> Result<Imported, String> {
    let mut imported = Imported {
        bookmarks: fs::read_to_string(source.profile.join("Bookmarks")).map_or_else(|_| Vec::new(), |text| chromium_bookmarks(&text)),
        ..Imported::default()
    };
    let copy = scratch.join("History");
    if fs::copy(source.profile.join("History"), &copy).is_err() {
        imported.history_skipped = true;
        return Ok(imported);
    }
    let sql = format!("SELECT url, title, visit_count, last_visit_time FROM urls WHERE hidden = 0 ORDER BY last_visit_time DESC LIMIT {LIMIT}");
    Database::open(&copy)?.rows(&sql, |url, title, count, time| {
        let seconds = (time.max(0) as u64 / 1_000_000).saturating_sub(CHROMIUM_EPOCH_SECONDS);
        imported.visits.extend(to_visit(url, title, count, seconds));
    })?;
    Ok(imported)
}

fn read_firefox(source: &Source, scratch: &Path) -> Result<Imported, String> {
    let mut imported = Imported::default();
    let copy = scratch.join("places.sqlite");
    if fs::copy(source.profile.join("places.sqlite"), &copy).is_err() {
        imported.history_skipped = true;
        return Ok(imported);
    }
    // Recent changes live in the write-ahead log beside it.
    let _ = fs::copy(source.profile.join("places.sqlite-wal"), scratch.join("places.sqlite-wal"));
    let database = Database::open(&copy)?;
    let sql = format!("SELECT url, title, visit_count, last_visit_date FROM moz_places WHERE hidden = 0 AND last_visit_date IS NOT NULL ORDER BY last_visit_date DESC LIMIT {LIMIT}");
    database.rows(&sql, |url, title, count, time| {
        imported.visits.extend(to_visit(url, title, count, time.max(0) as u64 / 1_000_000));
    })?;
    let sql = "SELECT p.url, b.title, 0, 0 FROM moz_bookmarks b JOIN moz_places p ON b.fk = p.id WHERE b.type = 1";
    database.rows(sql, |url, title, _, _| {
        if let Some(url) = url.filter(|url| worth_keeping(url)) {
            imported.bookmarks.push(Entry::new(url, title.unwrap_or_default()));
        }
    })?;
    Ok(imported)
}

/// Reads from private copies in `scratch`, which is removed afterwards.
pub fn read(source: &Source, scratch: &Path) -> Result<Imported, String> {
    let _ = fs::remove_dir_all(scratch);
    fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
    let result = if source.firefox { read_firefox(source, scratch) } else { read_chromium(source, scratch) };
    let _ = fs::remove_dir_all(scratch);
    result
}

/// Adds new bookmarks to `current` and returns how many were added.
pub fn merge_bookmarks(current: &mut Vec<Entry>, imported: Vec<Entry>) -> usize {
    let before = current.len();
    for entry in imported {
        if !current.iter().any(|known| known.url == entry.url) {
            current.push(entry);
        }
    }
    current.len() - before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[link(name = "winsqlite3", kind = "raw-dylib")]
    unsafe extern "system" {
        fn sqlite3_exec(db: *mut c_void, sql: *const c_char, callback: *const c_void, argument: *mut c_void, error: *mut *mut c_char) -> c_int;
        fn sqlite3_open(file: *const c_char, db: *mut *mut c_void) -> c_int;
    }

    fn database(path: &Path, sql: &str) {
        let (file, sql) = (CString::new(path.to_str().unwrap()).unwrap(), CString::new(sql).unwrap());
        let mut db = std::ptr::null_mut();
        unsafe {
            assert_eq!(sqlite3_open(file.as_ptr(), &mut db), SQLITE_OK);
            assert_eq!(sqlite3_exec(db, sql.as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut()), SQLITE_OK);
            sqlite3_close(db);
        }
    }

    fn folder(name: &str) -> PathBuf {
        let path = env::temp_dir().join(format!("ferrite-import-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn reads_a_chromium_profile() {
        let profile = folder("chromium");
        fs::write(profile.join("Bookmarks"), r#"{"roots":{"bookmark_bar":{"children":[
            {"type":"url","name":"Site","url":"https://site.example/"},
            {"type":"folder","name":"F","children":[{"type":"url","name":"Deep","url":"https://deep.example/"}]},
            {"type":"url","name":"Bad","url":"javascript:alert(1)"}]},"other":{"children":[]}}}"#).unwrap();
        let time = (1_700_000_000u64 + CHROMIUM_EPOCH_SECONDS) * 1_000_000;
        database(&profile.join("History"), &format!(
            "CREATE TABLE urls(url TEXT, title TEXT, visit_count INT, last_visit_time INT, hidden INT);
             INSERT INTO urls VALUES('https://site.example/','Site',4,{time},0),('https://hidden.example/','H',1,{time},1),('file:///C:/x','F',1,{time},0);"));
        let source = Source { name: "Test".into(), profile: profile.clone(), firefox: false, manual: false };
        let scratch = profile.join("scratch");
        let imported = read(&source, &scratch).unwrap();
        assert_eq!(imported.bookmarks.iter().map(|b| b.title.as_str()).collect::<Vec<_>>(), ["Site", "Deep"]);
        assert_eq!(imported.bookmarks.iter().map(|b| b.folder.as_str()).collect::<Vec<_>>(), ["", "F"], "folders come along");
        assert_eq!(imported.visits, [Visit { url: "https://site.example/".into(), title: "Site".into(), last: 1_700_000_000, count: 4 }]);
        assert!(!scratch.exists());
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_damaged_history_file_is_an_error_not_an_empty_import() {
        let profile = folder("damaged");
        let history = profile.join("History");
        database(&history,
            "CREATE TABLE urls(url TEXT, title TEXT, visit_count INT, last_visit_time INT, hidden INT);
             WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 400)
             INSERT INTO urls SELECT 'https://a.example/' || x, replace(hex(zeroblob(300)), '0', 't'), 1, 0, 0 FROM n;");
        let mut bytes = fs::read(&history).unwrap();
        assert!(bytes.len() > 40_000);
        bytes[8192..].fill(0xA5);
        fs::write(&history, bytes).unwrap();
        let source = Source { name: "Test".into(), profile: profile.clone(), firefox: false, manual: false };
        assert!(read(&source, &profile.join("scratch")).unwrap_err().contains("damaged"));
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn reads_a_firefox_profile() {
        let profile = folder("firefox");
        database(&profile.join("places.sqlite"),
            "CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INT, last_visit_date INT, hidden INT);
             CREATE TABLE moz_bookmarks(type INT, fk INT, title TEXT);
             INSERT INTO moz_places VALUES(1,'https://fox.example/','Fox',3,1700000000000000,0),(2,'https://never.example/','N',0,NULL,0);
             INSERT INTO moz_bookmarks VALUES(1,1,'Fox mark'),(2,NULL,'Folder');");
        let source = Source { name: "Test".into(), profile: profile.clone(), firefox: true, manual: false };
        let imported = read(&source, &profile.join("scratch")).unwrap();
        assert_eq!(imported.visits.len(), 1);
        assert_eq!((imported.visits[0].last, imported.visits[0].count), (1_700_000_000, 3));
        assert_eq!(imported.bookmarks, [Entry::new("https://fox.example/", "Fox mark")]);
        fs::remove_dir_all(profile).unwrap();
    }

    fn chromium_at(root: &Path, relative: &str) {
        let folder = root.join(relative);
        fs::create_dir_all(folder.join("Default")).unwrap();
        fs::write(folder.join("Local State"), "{}").unwrap();
        fs::write(folder.join("Default").join("History"), "x").unwrap();
    }

    fn firefox_at(root: &Path, relative: &str) {
        let folder = root.join(relative);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("places.sqlite"), "x").unwrap();
    }

    #[test]
    fn finds_a_wide_library_of_browsers_by_their_files() {
        let root = folder("library");
        for path in [
            r"Epic Privacy Browser\User Data", r"imput\Helium\User Data", r"Microsoft\Edge\User Data", r"Microsoft\Edge SxS\User Data",
            r"Switch\User Data", r"Google\Chrome\User Data", r"BraveSoftware\Brave-Browser\User Data", r"Opera Software\Opera GX Stable",
            r"Packages\TheBrowserCompany.Arc_x\LocalCache\Local\Arc\User Data", r"NovaBrowser\User Data",
        ] {
            chromium_at(&root, path);
        }
        for path in [r"Mullvad\MullvadBrowser\Release\Data\Browser\profile.default", r"Mozilla\Firefox\Profiles\ab.default", r"Waterfox\Profiles\cd.default", r"zen\Profiles\ef.default"] {
            firefox_at(&root, path);
        }
        // None of these are browsers a person would import from.
        chromium_at(&root, r"SomeApp\EBWebView");
        firefox_at(&root, r"Thunderbird\Profiles\mail.default");
        fs::create_dir_all(root.join("ElectronApp")).unwrap();
        fs::write(root.join("ElectronApp").join("Local State"), "{}").unwrap();

        let names: Vec<String> = scan(std::slice::from_ref(&root)).into_iter().map(|s| s.name).collect();
        for expected in ["Arc", "Brave", "Edge Canary", "Epic Privacy Browser", "Firefox", "Google Chrome", "Helium", "Microsoft Edge", "Mullvad Browser", "NovaBrowser", "Opera GX", "Switch", "Waterfox", "Zen Browser"] {
            assert!(names.iter().any(|name| name == expected), "{expected} missing from {names:?}");
        }
        assert_eq!(names.len(), 14, "{names:?}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_picked_portable_folder_is_recognised() {
        let root = folder("portable");
        firefox_at(&root, r"Tools\Mullvad Browser\Browser\TorBrowser\Data\Browser\profile.default");
        chromium_at(&root, r"Tools\HeliumPortable\Data");
        let fox = source_in_folder(&root.join(r"Tools\Mullvad Browser")).unwrap();
        assert!(fox.firefox && fox.manual);
        assert_eq!(fox.name, "Mullvad Browser");
        assert!(source_in_folder(&root.join(r"Tools\HeliumPortable\Data")).is_some());
        fs::create_dir_all(root.join("Empty")).unwrap();
        assert!(source_in_folder(&root.join("Empty")).is_none());

        let mut listed = vec![fox.clone()];
        merge_sources(&mut listed, vec![fox]);
        assert_eq!(listed.len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn newest_profile_wins_and_bookmarks_do_not_repeat() {
        let root = folder("profiles");
        for name in ["Default", "Profile 1"] {
            fs::create_dir_all(root.join(name)).unwrap();
            fs::write(root.join(name).join("History"), "x").unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
        fs::write(root.join("Profile 1").join("History"), "newer").unwrap();
        assert_eq!(newest_profile(&root, "History"), Some(root.join("Profile 1")));
        fs::remove_dir_all(root).unwrap();

        let mut mine = vec![Entry::new("https://a.example/", "A")];
        let incoming = vec![mine[0].clone(), Entry::new("https://b.example/", "B")];
        assert_eq!(merge_bookmarks(&mut mine, incoming), 1);
        assert_eq!(mine.len(), 2);
    }
}

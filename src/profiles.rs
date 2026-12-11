//! Profiles: separate people or uses of Ferrite, each with its own tabs, bookmarks, history,
//! logins and extensions. Each profile runs in its own window and process.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

pub const PROFILE_ARG: &str = "--profile";
pub const RESTARTED_ARG: &str = "--restarted";
pub const DEFAULT_NAME: &str = "Default";
const FOLDER: &str = "Profiles";

/// A name that is safe as a folder name and short enough to show in the title bar.
pub fn valid_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed == name
        && name.chars().count() <= 32
        && !name.eq_ignore_ascii_case(DEFAULT_NAME)
        && name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        // Names Windows reserves for devices can't be folders.
        && !["con", "prn", "aux", "nul", "com1", "lpt1"].contains(&name.to_ascii_lowercase().as_str())
}

/// Where a profile keeps its data; the default profile uses Ferrite's own folder, as before profiles existed.
pub fn folder(base: &Path, name: &str) -> PathBuf {
    if name.is_empty() { base.to_path_buf() } else { base.join(FOLDER).join(name) }
}

/// The extra profiles, sorted by name. The default profile is not listed.
pub fn list(base: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(base.join(FOLDER))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| valid_name(name))
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

pub fn create(base: &Path, name: &str) -> Result<(), String> {
    if !valid_name(name) {
        return Err("use up to 32 letters, numbers, spaces, - or _".into());
    }
    let path = folder(base, name);
    if path.exists() {
        return Err("a profile with that name already exists".into());
    }
    fs::create_dir_all(path).map_err(|e| e.to_string())
}

/// Deletes a profile's data for good, but only while no window is using it.
pub fn delete(base: &Path, name: &str) -> Result<(), String> {
    if !valid_name(name) {
        return Err("that profile can't be deleted".into());
    }
    let path = folder(base, name);
    match crate::saved::lock(&path.join("Session.lock")) {
        Some(lock) => drop(lock),
        None => return Err("close that profile's window first".into()),
    }
    fs::remove_dir_all(path).map_err(|e| e.to_string())
}

/// Opens a profile in a window of its own; an already open one just comes to the front.
pub fn launch(name: &str, extra: &[&str]) -> Result<(), String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut command = Command::new(program);
    if !name.is_empty() {
        command.args([PROFILE_ARG, name]);
    }
    command.args(extra).spawn().map(drop).map_err(|e| format!("could not open the profile: {e}"))
}

/// A restart starts the new window before the old one is gone: wait until it lets go of the session.
pub fn wait_for_exit(data: &Path) {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(15) {
        if crate::saved::lock(&data.join("Session.lock")).is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_names_are_safe_folder_names() {
        for good in ["Work", "School 2", "my-profile_1", "Café"] {
            assert!(valid_name(good), "{good}");
        }
        for bad in ["", " ", " Work", "Work ", "../x", "a/b", "a\\b", "Default", "default", "con", "x".repeat(33).as_str(), "a:b"] {
            assert!(!valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn profiles_live_beside_the_default_one() {
        let base = std::env::temp_dir().join(format!("ferrite-profiles-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        assert_eq!(folder(&base, ""), base);
        create(&base, "Work").unwrap();
        create(&base, "art").unwrap();
        assert!(create(&base, "Work").is_err());
        fs::create_dir_all(base.join(FOLDER).join("bad.name")).unwrap();
        assert_eq!(list(&base), ["art", "Work"]);
        delete(&base, "Work").unwrap();
        assert_eq!(list(&base), ["art"]);
        let _ = fs::remove_dir_all(&base);
    }
}

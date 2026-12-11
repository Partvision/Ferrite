//! Keeps the installed copy current from signed releases on GitHub.

use std::{
    env, fs,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use crate::{install, passwords, saved};

const RELEASES: &str = "https://github.com/Partvision/ferrite-releases/releases";
// Only the holder of the matching private key can publish an update.
const PUBLIC_KEY: &[u8] = include_bytes!("update_key.der");
const CURRENT: &str = env!("CARGO_PKG_VERSION");
// Must not contain "setup", which would make the program open as the installer.
const PROGRAM: &str = "ferrite-update.exe";
const MANIFEST: &str = "update.txt";
const SIGNATURE: &str = "update.sig";
pub const APPLY_ARG: &str = "--apply-update";
pub const RELAUNCH_ARG: &str = "--relaunch";

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    Current,
    Ready(String),
    Failed(String),
}

#[derive(Debug)]
struct Release {
    version: String,
    size: u64,
    sha256: [u8; 32],
}

fn numbers(version: &str) -> Option<Vec<u32>> {
    version.split('.').map(|part| part.parse().ok()).collect()
}

fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((numbers(candidate), numbers(current)), (Some(a), Some(b)) if a > b)
}

fn parse_hash(value: &str) -> Option<[u8; 32]> {
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0; 32];
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn parse(text: &str) -> Option<Release> {
    let mut lines = text.lines();
    if lines.next()? != "ferrite-update-1" {
        return None;
    }
    let (mut version, mut size, mut sha256) = (None, None, None);
    for (key, value) in lines.filter_map(|line| line.split_once('=')) {
        match key {
            "version" if value.bytes().all(|b| b.is_ascii_digit() || b == b'.') && numbers(value).is_some() => {
                version = Some(value.to_string());
            }
            "size" => size = value.parse().ok(),
            "sha256" => sha256 = parse_hash(value),
            _ => {}
        }
    }
    Some(Release { version: version?, size: size?, sha256: sha256? })
}

fn verified(text: &[u8], signature: &[u8], key: &[u8]) -> Option<Release> {
    let digest = passwords::sha256(text)?;
    if !passwords::rsa_verifies(key, signature, &digest) {
        return None;
    }
    parse(std::str::from_utf8(text).ok()?)
}

fn matches_release(program: &[u8], release: &Release) -> bool {
    program.len() as u64 == release.size && passwords::sha256(program).is_some_and(|hash| hash == release.sha256)
}

/// The downloaded update, only if its signature and contents still check out.
fn ready(folder: &Path, key: &[u8]) -> Option<Release> {
    let release = verified(&fs::read(folder.join(MANIFEST)).ok()?, &fs::read(folder.join(SIGNATURE)).ok()?, key)?;
    matches_release(&fs::read(folder.join(PROGRAM)).ok()?, &release).then_some(release)
}

/// Looks for a newer release, at most daily unless asked, and downloads it ready to install.
pub fn check(folder: &Path, forced: bool) -> Status {
    find(folder, forced).unwrap_or_else(Status::Failed)
}

fn find(folder: &Path, forced: bool) -> Result<Status, String> {
    if let Some(release) = ready(folder, PUBLIC_KEY).filter(|r| is_newer(&r.version, CURRENT)) {
        return Ok(Status::Ready(release.version));
    }
    // Whatever is left has been installed already, or is damaged.
    for name in [PROGRAM, MANIFEST, SIGNATURE] {
        let _ = fs::remove_file(folder.join(name));
    }
    let stamp = folder.join("checked");
    let age = fs::metadata(&stamp).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    if !forced && age.is_some_and(|age| age < Duration::from_secs(24 * 60 * 60)) {
        return Ok(Status::Idle);
    }
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let text = fetch_bytes(&format!("{RELEASES}/latest/download/latest.txt"), &folder.join("latest.partial"))?;
    let signature = fetch_bytes(&format!("{RELEASES}/latest/download/latest.txt.sig"), &folder.join("signature.partial"))?;
    let release = verified(&text, &signature, PUBLIC_KEY).ok_or("the update's signature is not valid")?;
    let status = if is_newer(&release.version, CURRENT) {
        let partial = folder.join("program.partial");
        let program = fetch_bytes(&format!("{RELEASES}/download/v{}/Ferrite-Setup.exe", release.version), &partial)?;
        if !matches_release(&program, &release) {
            return Err("the downloaded update was damaged".into());
        }
        fs::write(&partial, &program).map_err(|e| e.to_string())?;
        fs::rename(&partial, folder.join(PROGRAM)).map_err(|e| e.to_string())?;
        saved::write_text(&folder.join(MANIFEST), &text).map_err(|e| e.to_string())?;
        saved::write_text(&folder.join(SIGNATURE), &signature).map_err(|e| e.to_string())?;
        Status::Ready(release.version)
    } else {
        Status::Current
    };
    saved::write_text(&stamp, "").map_err(|e| e.to_string())?;
    Ok(status)
}

fn fetch_bytes(url: &str, path: &Path) -> Result<Vec<u8>, String> {
    passwords::fetch(url, path)?;
    let bytes = fs::read(path).map_err(|e| e.to_string());
    let _ = fs::remove_file(path);
    bytes
}

/// Called as the browser closes: the verified update installs itself once this process is gone.
/// Starts installing a downloaded update, and says whether one was started.
pub fn start_install(folder: &Path, relaunch: bool) -> bool {
    if !ready(folder, PUBLIC_KEY).is_some_and(|r| is_newer(&r.version, CURRENT)) {
        return false;
    }
    let mut command = Command::new(folder.join(PROGRAM));
    command.arg(APPLY_ARG).current_dir(folder);
    if relaunch {
        command.arg(RELAUNCH_ARG);
    }
    command.spawn().is_ok()
}

/// Runs in the downloaded copy. On any failure the old version stays and the next close tries again.
pub fn finish(data: &Path, relaunch: bool) {
    if let Err(e) = install_staged(data) {
        eprintln!("could not install the update: {e}");
    }
    if relaunch && let Some(exe) = install::installed_exe() {
        // The engine needs a moment to let go of the profile the closed window used.
        thread::sleep(Duration::from_secs(2));
        let _ = Command::new(exe).spawn();
    }
}

fn install_staged(data: &Path) -> Result<(), String> {
    let folder = data.join("Updates");
    let running = env::current_exe().map_err(|e| e.to_string())?;
    let expected = fs::canonicalize(folder.join(PROGRAM)).map_err(|e| e.to_string())?;
    if fs::canonicalize(&running).map_err(|e| e.to_string())? != expected {
        return Err("only the downloaded update can install itself".into());
    }
    ready(&folder, PUBLIC_KEY).filter(|r| r.version == CURRENT).ok_or("the update did not verify")?;
    let deadline = Instant::now() + Duration::from_secs(60);
    let _session = loop {
        if let Some(lock) = saved::lock(&data.join("Session.lock")) {
            break lock;
        }
        if Instant::now() > deadline {
            return Err("Ferrite is still open".into());
        }
        thread::sleep(Duration::from_millis(250));
    };
    install::update_program(&running)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &[u8] = include_bytes!("update_fixture.der");
    const SIGNED: &[u8] = include_bytes!("update_fixture.sig");
    const TEXT: &str = "ferrite-update-1\nversion=9.9.9\nsize=11\nsha256=SHA\n";

    fn manifest() -> String {
        let hash: String = passwords::sha256(b"new version").unwrap().iter().map(|b| format!("{b:02x}")).collect();
        TEXT.replace("SHA", &hash)
    }

    #[test]
    fn accepts_only_a_correctly_signed_manifest() {
        let text = manifest();
        assert_eq!(verified(text.as_bytes(), SIGNED, KEY).unwrap().version, "9.9.9");
        assert!(verified(text.replace("9.9.9", "9.9.8").as_bytes(), SIGNED, KEY).is_none());
        assert!(verified(text.as_bytes(), SIGNED, PUBLIC_KEY).is_none());
        assert!(verified(text.as_bytes(), b"junk", KEY).is_none());
    }

    #[test]
    fn a_staged_update_must_match_its_signed_contents() {
        let folder = env::temp_dir().join(format!("ferrite-self-update-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(MANIFEST), manifest()).unwrap();
        fs::write(folder.join(SIGNATURE), SIGNED).unwrap();
        fs::write(folder.join(PROGRAM), "new version").unwrap();
        assert!(ready(&folder, KEY).is_some());
        fs::write(folder.join(PROGRAM), "bad version").unwrap();
        assert!(ready(&folder, KEY).is_none());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_a_higher_version_is_an_update() {
        assert!(is_newer("0.2.1", "0.2.0") && is_newer("0.10.0", "0.9.0") && is_newer("1.0", "0.9.9"));
        assert!(!is_newer("0.2.0", "0.2.0") && !is_newer("0.1.9", "0.2.0") && !is_newer("junk", "0.2.0"));
    }

    #[test]
    fn odd_manifests_are_refused() {
        assert!(parse("").is_none() && parse("other\nversion=1.0\n").is_none());
        assert!(parse(&manifest().replace("9.9.9", "1.0/../x")).is_none());
        assert!(parse(&manifest().replace("9.9.9", "+1.0")).is_none());
        assert!(parse(&manifest().replace("size=11", "size=x")).is_none());
        assert!(parse_hash(&"+a".repeat(32)).is_none());
    }
}

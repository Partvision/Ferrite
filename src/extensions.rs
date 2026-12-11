//! Installing any extension: from the Chrome Web Store or Edge Add-ons page it's listed on, from a
//! downloaded .crx package, or from an unpacked folder. Packages are only used after their
//! publisher's signature checks out.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde_json::Value;

use crate::passwords;

const FOLDERS: &str = "folders.txt";

/// Ids of installed extensions, whose own pages (popups, options, welcome pages) may open.
static INSTALLED: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn set_installed(ids: Vec<String>) {
    if let Ok(mut list) = INSTALLED.lock() {
        *list = ids;
    }
}

/// Whether the address is a page of an installed extension.
pub fn is_extension_page(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let Some(id) = lower.strip_prefix("chrome-extension://").and_then(|rest| rest.split('/').next()) else { return false };
    INSTALLED.lock().is_ok_and(|list| list.iter().any(|known| known == id))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    Chrome,
    Edge,
}

impl Store {
    pub fn name(self) -> &'static str {
        match self {
            Store::Chrome => "Chrome Web Store",
            Store::Edge => "Edge Add-ons",
        }
    }

    fn package_url(self, id: &str) -> String {
        match self {
            Store::Chrome => format!(
                "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=157.0&acceptformat=crx3&x=id%3D{id}%26installsource%3Dondemand%26uc"
            ),
            Store::Edge => format!("https://edge.microsoft.com/extensionwebstorebase/v1/crx?response=redirect&x=id%3D{id}%26installsource%3Dondemand%26uc"),
        }
    }
}

fn is_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

/// The store and extension id when the address is an extension's page in a store.
pub fn store_listing(url: &str) -> Option<(Store, String)> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_once('/')?;
    let path = path.split(['?', '#']).next()?;
    let store = match host.to_ascii_lowercase().as_str() {
        "chromewebstore.google.com" if path.starts_with("detail/") => Store::Chrome,
        "chrome.google.com" if path.starts_with("webstore/detail/") => Store::Chrome,
        "microsoftedge.microsoft.com" if path.starts_with("addons/detail/") => Store::Edge,
        _ => return None,
    };
    let id = path.split('/').filter(|part| !part.is_empty()).find(|part| is_id(part))?;
    Some((store, id.to_string()))
}

/// Downloads a store's package, checks it, and unpacks it, returning the folder to load.
pub fn install_from_store(store: Store, id: &str, root: &Path) -> Result<PathBuf, String> {
    let bytes = passwords::download_from(&store.package_url(id), id, root)?;
    unpack_package(&bytes, id, root)
}

/// Checks and unpacks a .crx file the person chose.
pub fn install_from_file(path: &Path, root: &Path) -> Result<PathBuf, String> {
    if fs::metadata(path).map_or(true, |m| m.len() > 128 * 1024 * 1024) {
        return Err("that file is missing or too large".into());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let id = passwords::package_id(&bytes).ok_or("that file isn't a Chromium extension package (.crx)")?;
    unpack_package(&bytes, &id, root)
}

fn unpack_package(bytes: &[u8], id: &str, root: &Path) -> Result<PathBuf, String> {
    let (zip, key) = passwords::verify_with_key(bytes, id)?;
    let folder = root.join(id);
    let partial = root.join(format!("{id}.partial"));
    let _ = fs::remove_dir_all(&partial);
    passwords::unpack(zip, &partial)?;
    keep_store_id(&partial, key)?;
    // Replaces an older copy only once the new one is complete.
    let _ = fs::remove_dir_all(&folder);
    fs::rename(&partial, &folder).map_err(|e| e.to_string())?;
    Ok(folder)
}

/// Writes the publisher's key into the manifest, so the extension keeps its store id and saved data.
fn keep_store_id(folder: &Path, key: &[u8]) -> Result<(), String> {
    let path = folder.join("manifest.json");
    let text = fs::read_to_string(&path).map_err(|_| "the package has no manifest.json".to_string())?;
    let mut manifest: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| "the package's manifest.json can't be read".to_string())?;
    let object = manifest.as_object_mut().ok_or("the package's manifest.json can't be read")?;
    object.insert("key".into(), Value::from(base64(key)));
    fs::write(&path, manifest.to_string()).map_err(|e| e.to_string())
}

/// Checks a folder the person chose holds an extension.
pub fn check_folder(folder: &Path) -> Result<(), String> {
    let text = fs::read_to_string(folder.join("manifest.json")).map_err(|_| "that folder has no manifest.json".to_string())?;
    let manifest: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| "that folder's manifest.json can't be read".to_string())?;
    match manifest.get("manifest_version").and_then(Value::as_u64) {
        Some(2 | 3) => Ok(()),
        _ => Err("that folder's manifest.json isn't an extension manifest".into()),
    }
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// Remembers where an extension loaded from, so its popup and options pages can be found.
pub fn remember_folder(root: &Path, id: &str, folder: &Path) {
    let mut lines: Vec<String> = fs::read_to_string(root.join(FOLDERS)).unwrap_or_default().lines().filter(|l| !l.starts_with(&format!("{id}\t"))).map(str::to_string).collect();
    lines.push(format!("{id}\t{}", folder.display()));
    let _ = crate::saved::write_text(&root.join(FOLDERS), lines.join("\n"));
}

fn folder_of(root: &Path, id: &str) -> PathBuf {
    let listed = fs::read_to_string(root.join(FOLDERS)).unwrap_or_default().lines().find_map(|l| l.strip_prefix(&format!("{id}\t")).map(PathBuf::from));
    listed.unwrap_or_else(|| root.join(id))
}

/// The extension's toolbar popup and options page, as addresses, read from its manifest.
pub fn pages(root: &Path, id: &str) -> (Option<String>, Option<String>) {
    let manifest = fs::read_to_string(folder_of(root, id).join("manifest.json")).ok().and_then(|t| serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok());
    let Some(manifest) = manifest else { return (None, None) };
    let page = |value: Option<&Value>| value.and_then(Value::as_str).filter(|p| !p.is_empty() && !p.contains("..")).map(|p| format!("chrome-extension://{id}/{}", p.trim_start_matches('/')));
    let popup = page(manifest.pointer("/action/default_popup")).or_else(|| page(manifest.pointer("/browser_action/default_popup")));
    let options = page(manifest.pointer("/options_ui/page")).or_else(|| page(manifest.get("options_page")));
    (popup, options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_pages_give_their_extension_id() {
        let id = "ddkjiahejlhfcafbddmgiahcphecmpfh";
        assert_eq!(store_listing(&format!("https://chromewebstore.google.com/detail/ublock-origin-lite/{id}")), Some((Store::Chrome, id.into())));
        assert_eq!(store_listing(&format!("https://chromewebstore.google.com/detail/{id}?hl=en")), Some((Store::Chrome, id.into())));
        assert_eq!(store_listing(&format!("https://chrome.google.com/webstore/detail/x/{id}")), Some((Store::Chrome, id.into())));
        assert_eq!(store_listing(&format!("https://microsoftedge.microsoft.com/addons/detail/x/{id}")), Some((Store::Edge, id.into())));
        assert_eq!(store_listing(&format!("http://chromewebstore.google.com/detail/x/{id}")), None);
        assert_eq!(store_listing(&format!("https://evil.example/detail/x/{id}")), None);
        assert_eq!(store_listing("https://chromewebstore.google.com/category/extensions"), None);
    }

    #[test]
    fn only_installed_extensions_may_open_their_pages() {
        set_installed(vec!["abcdefghijklmnopabcdefghijklmnop".into()]);
        assert!(is_extension_page("chrome-extension://abcdefghijklmnopabcdefghijklmnop/popup.html"));
        assert!(!is_extension_page("chrome-extension://pppppppppppppppppppppppppppppppp/popup.html"));
        assert!(!is_extension_page("https://abcdefghijklmnopabcdefghijklmnop/"));
        set_installed(Vec::new());
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn popup_and_options_come_from_the_manifest() {
        let root = std::env::temp_dir().join(format!("ferrite-ext-{}", std::process::id()));
        let id = "abcdefghijklmnopabcdefghijklmnop";
        fs::create_dir_all(root.join(id)).unwrap();
        fs::write(root.join(id).join("manifest.json"), r#"{"manifest_version":3,"action":{"default_popup":"ui/popup.html"},"options_ui":{"page":"../../x.html"}}"#).unwrap();
        assert_eq!(pages(&root, id), (Some(format!("chrome-extension://{id}/ui/popup.html")), None));
        assert!(check_folder(&root.join(id)).is_ok());
        assert!(check_folder(&root).is_err());
        let _ = fs::remove_dir_all(&root);
    }
}

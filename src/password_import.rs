//! Reads a passwords JSON file and hands it to Proton Pass's own importer.
//! Ferrite keeps no password store: the logins stay in memory until Proton Pass has them.

use std::{fs, path::{Path, PathBuf}};

use serde_json::{Map, Value, json};
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
        UI::Shell::{Common::COMDLG_FILTERSPEC, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH},
    },
    core::w,
};

const MAX_FILE: u64 = 32 * 1024 * 1024;
const LIST_KEYS: [&str; 7] = ["items", "passwords", "logins", "credentials", "entries", "accounts", "data"];
const URL_KEYS: [&str; 11] = ["url", "uri", "loginuri", "originurl", "origin", "website", "site", "hostname", "host", "signonrealm", "domain"];
const USER_KEYS: [&str; 7] = ["username", "usernamevalue", "loginusername", "user", "login", "email", "account"];
const PASSWORD_KEYS: [&str; 5] = ["password", "passwordvalue", "loginpassword", "pass", "pwd"];

/// Opens Proton Pass on its import screen.
pub const IMPORT_PAGE: &str = "chrome-extension://ghmbeldphafepmbegfdlkpapadhbakde/settings.html#/import";

/// Picks Bitwarden in Proton's importer, whose format the converted logins use.
pub const PROBE: &str = r#"(()=>{if(document.querySelector('input[type=file]'))return 'ready';const tile=[...document.querySelectorAll('.pass-import-providers--item')].find(e=>/^\s*Bitwarden/i.test(e.innerText||''));if(tile){tile.click();return 'picked'}return 'waiting'})()"#;

#[derive(Debug, PartialEq)]
pub struct Login {
    pub name: String,
    pub url: Option<String>,
    pub username: Option<String>,
    pub password: String,
    pub note: Option<String>,
    pub totp: Option<String>,
}

#[derive(Debug)]
pub struct Parsed {
    pub logins: Vec<Login>,
    pub skipped: usize,
}

fn plain_key(key: &str) -> String {
    key.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}

fn raw_field<'a>(object: &'a Map<String, Value>, names: &[&str]) -> Option<&'a str> {
    names.iter().find_map(|name| {
        object
            .iter()
            .find(|(key, _)| plain_key(key) == *name)
            .and_then(|(_, value)| value.as_str())
            .filter(|text| !text.trim().is_empty())
    })
}

fn field(object: &Map<String, Value>, names: &[&str]) -> Option<String> {
    raw_field(object, names).map(|text| text.trim().to_string())
}

/// Only web addresses are kept, so an import can't plant a script or local-file link.
fn web_url(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        Some(raw.to_string())
    } else if !raw.contains(':') && !raw.contains(char::is_whitespace) && raw.contains('.') {
        Some(format!("https://{raw}"))
    } else {
        None
    }
}

fn login_from(item: &Value) -> Option<Login> {
    let object = item.as_object()?;
    let (inner, urls, name, note, totp): (&Map<String, Value>, Vec<String>, _, _, _);
    if let Some(login) = object.get("login").and_then(Value::as_object) {
        inner = login;
        urls = login.get("uris").and_then(Value::as_array).into_iter().flatten().filter_map(|u| u["uri"].as_str().map(str::to_string)).collect();
        name = field(object, &["name", "title"]);
        note = field(object, &["notes", "note"]);
        totp = field(login, &["totp"]);
    } else if let Some(content) = item.pointer("/data/content").and_then(Value::as_object) {
        inner = content;
        urls = content.get("urls").and_then(Value::as_array).into_iter().flatten().filter_map(|u| u.as_str().map(str::to_string)).collect();
        let metadata = item.pointer("/data/metadata").and_then(Value::as_object);
        name = metadata.and_then(|m| field(m, &["name"]));
        note = metadata.and_then(|m| field(m, &["note"]));
        totp = field(content, &["totpuri"]);
    } else {
        inner = object;
        urls = field(object, &URL_KEYS).into_iter().collect();
        name = field(object, &["name", "title", "label"]);
        note = field(object, &["note", "notes", "comment", "comments"]);
        totp = field(object, &["totp", "otp", "otpauth", "totpuri"]);
    }
    // Spaces can be part of a password, so it is kept exactly as written.
    let password = raw_field(inner, &PASSWORD_KEYS)?.to_string();
    let username = field(inner, &["itemusername", "itememail"]).or_else(|| field(inner, &USER_KEYS));
    let url = urls.iter().find_map(|url| web_url(url));
    let name = name.or_else(|| url.as_deref().map(|u| crate::history::host(u).to_string())).unwrap_or_else(|| "Imported login".to_string());
    Some(Login { name, url, username, password, note, totp })
}

fn items_of(document: &Value) -> Result<Vec<&Value>, String> {
    match document {
        Value::Array(items) => Ok(items.iter().collect()),
        Value::Object(object) => {
            if object.get("encrypted").and_then(Value::as_bool) == Some(true) {
                return Err("this file is encrypted, so export it again without encryption".into());
            }
            if let Some(vaults) = object.get("vaults").and_then(Value::as_object) {
                return Ok(vaults.values().filter_map(|v| v["items"].as_array()).flatten().collect());
            }
            match LIST_KEYS.iter().find_map(|key| object.get(*key).and_then(Value::as_array)) {
                Some(items) => Ok(items.iter().collect()),
                None => Ok(vec![document]),
            }
        }
        _ => Err("this file doesn't contain a list of logins".into()),
    }
}

pub fn parse(text: &str) -> Result<Parsed, String> {
    let document: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| "this isn't a valid JSON file".to_string())?;
    let items = items_of(&document)?;
    let logins: Vec<Login> = items.iter().filter_map(|item| login_from(item)).collect();
    if logins.is_empty() && items.iter().any(|item| item.as_object().is_some_and(|o| o.keys().any(|k| plain_key(k) == "encryptedpassword"))) {
        return Err("this file's passwords are encrypted, so export them from that browser first".into());
    }
    let skipped = items.len() - logins.len();
    Ok(Parsed { logins, skipped })
}

pub fn read_file(path: &Path) -> Result<Parsed, String> {
    let size = fs::metadata(path).map_err(|_| "the file could not be opened".to_string())?.len();
    if size > MAX_FILE {
        return Err("that file is too large to be a password export".into());
    }
    let bytes = fs::read(path).map_err(|_| "the file could not be read".to_string())?;
    parse(std::str::from_utf8(&bytes).map_err(|_| "this isn't a text JSON file".to_string())?)
}

/// The logins in the unencrypted Bitwarden layout, which Proton Pass reads directly.
pub fn to_bitwarden(logins: &[Login]) -> String {
    let items: Vec<Value> = logins
        .iter()
        .enumerate()
        .map(|(index, login)| {
            let uris: Vec<Value> = login.url.iter().map(|url| json!({ "uri": url, "match": null })).collect();
            json!({
                "id": index.to_string(),
                "type": 1,
                "name": login.name,
                "notes": login.note,
                "fields": [],
                "login": { "username": login.username, "password": login.password, "totp": login.totp, "uris": uris },
            })
        })
        .collect();
    json!({ "encrypted": false, "folders": [], "items": items }).to_string()
}

/// Puts the converted file into the importer's file box without it ever touching the disk.
pub fn inject_script(payload: &str) -> String {
    let text = serde_json::to_string(payload).expect("a string always converts");
    format!(
        "(()=>{{const input=document.querySelector('input[type=file]');if(!input)return 'waiting';const box=new DataTransfer();box.items.add(new File([{text}],'passwords.json',{{type:'application/json'}}));input.files=box.files;input.dispatchEvent(new Event('change',{{bubbles:true}}));return 'sent'}})()"
    )
}

pub fn pick_file(owner: Option<HWND>) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Password files (*.json)"), pszSpec: w!("*.json") }]).ok()?;
        dialog.SetTitle(w!("Choose a passwords JSON file")).ok()?;
        dialog.Show(owner).ok()?;
        let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0.cast()));
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_plain_browser_style_list() {
        let parsed = parse(r#"[
            {"name":"Site","url":"https://site.example/login","username":"me","password":"s3cret","note":"hi"},
            {"origin_url":"bare.example","username_value":"you","password_value":"two"},
            {"url":"https://empty.example/","username":"nobody"}
        ]"#).unwrap();
        assert_eq!((parsed.logins.len(), parsed.skipped), (2, 1));
        assert_eq!(parsed.logins[0].note.as_deref(), Some("hi"));
        assert_eq!(parsed.logins[1].url.as_deref(), Some("https://bare.example"));
        assert_eq!((parsed.logins[1].name.as_str(), parsed.logins[1].password.as_str()), ("bare.example", "two"));
    }

    #[test]
    fn reads_wrapped_bitwarden_and_proton_exports() {
        let wrapped = parse(r#"{"passwords":[{"site":"a.example","user":"u","pass":"p"}]}"#).unwrap();
        assert_eq!(wrapped.logins[0].username.as_deref(), Some("u"));
        let bitwarden = parse(r#"{"encrypted":false,"items":[
            {"type":1,"name":"Mail","notes":null,"login":{"username":"m","password":"pw","totp":"otpauth://x","uris":[{"uri":"https://mail.example/"}]}},
            {"type":2,"name":"A note"}]}"#).unwrap();
        assert_eq!((bitwarden.logins.len(), bitwarden.skipped), (1, 1));
        assert_eq!(bitwarden.logins[0].totp.as_deref(), Some("otpauth://x"));
        let proton = parse(r#"{"encrypted":false,"vaults":{"v1":{"items":[{"data":{"metadata":{"name":"P","note":"n"},
            "type":"login","content":{"itemEmail":"e@x.example","itemUsername":"","password":"pp","urls":["https://p.example/"],"totpUri":""}}}]}}}"#).unwrap();
        assert_eq!(proton.logins[0].username.as_deref(), Some("e@x.example"));
        assert_eq!(proton.logins[0].url.as_deref(), Some("https://p.example/"));
    }

    #[test]
    fn refuses_encrypted_and_broken_files() {
        assert!(parse(r#"{"encrypted":true,"items":[]}"#).unwrap_err().contains("encrypted"));
        assert!(parse(r#"{"logins":[{"hostname":"https://a.example","encryptedPassword":"xx"}]}"#).unwrap_err().contains("encrypted"));
        assert!(parse("not json").is_err());
        assert!(parse("42").is_err());
    }

    #[test]
    fn dangerous_addresses_are_dropped_but_the_login_is_kept() {
        for url in ["javascript:alert(1)", "file:///C:/x", "android://app"] {
            let text = json!([{ "url": url, "username": "u", "password": "p" }]).to_string();
            let parsed = parse(&text).unwrap();
            assert_eq!(parsed.logins[0].url, None, "{url}");
            assert_eq!(parsed.logins[0].name, "Imported login");
        }
    }

    #[test]
    fn output_matches_what_proton_pass_reads() {
        let parsed = parse(r#"[{"url":"https://a.example/","username":"u","password":"p\"w\\d"}]"#).unwrap();
        let out: Value = serde_json::from_str(&to_bitwarden(&parsed.logins)).unwrap();
        assert_eq!(out["encrypted"], false);
        assert!(out["folders"].is_array());
        assert_eq!(out["items"][0]["type"], 1);
        assert_eq!(out["items"][0]["login"]["password"], "p\"w\\d");
        assert_eq!(out["items"][0]["login"]["uris"][0]["uri"], "https://a.example/");
    }

    #[test]
    fn passwords_keep_their_spaces() {
        let parsed = parse(r#"[{"url":"https://a.example/","username":" u ","password":"  two spaces  "},{"url":"b.example","password":"   "}]"#).unwrap();
        assert_eq!(parsed.logins[0].password, "  two spaces  ");
        assert_eq!(parsed.logins[0].username.as_deref(), Some("u"));
        assert_eq!((parsed.logins.len(), parsed.skipped), (1, 1));
    }

    #[test]
    fn quotes_in_a_password_cannot_break_out_of_the_script() {
        let script = inject_script(r#"{"password":"');alert(1);//"}"#);
        assert!(script.contains(r#"new File(["{\"password\":\"');alert(1);//\"}"]"#));
    }
}

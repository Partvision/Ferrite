//! Installs a password manager from the Chrome Web Store, only after checking its publisher's signature.

use std::{
    ffi::c_void,
    fs,
    io::{Cursor, Read},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use windows::Win32::{
    Foundation::{HLOCAL, LocalFree},
    Security::Cryptography::{
        BCRYPT_KEY_HANDLE, BCRYPT_PAD_PKCS1, BCRYPT_PKCS1_PADDING_INFO, BCRYPT_SHA256_ALG_HANDLE,
        BCRYPT_SHA256_ALGORITHM, BCryptDestroyKey, BCryptHash, BCryptVerifySignature,
        CERT_PUBLIC_KEY_INFO, CRYPT_DECODE_ALLOC_FLAG, CRYPT_IMPORT_PUBLIC_KEY_FLAGS,
        CryptDecodeObjectEx, CryptImportPublicKeyInfoEx2, X509_ASN_ENCODING, X509_PUBLIC_KEY_INFO,
    },
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Adding another password manager (Bitwarden, ...) is one more of these.
pub struct Manager {
    pub id: &'static str,
    pub popup: &'static str,
}

pub const PROTON_PASS: Manager = Manager { id: "ghmbeldphafepmbegfdlkpapadhbakde", popup: "popup.html" };
/// Handles the ads a site serves itself, which request blocking alone cannot see.
pub const UBLOCK_LITE: Manager = Manager { id: "ddkjiahejlhfcafbddmgiahcphecmpfh", popup: "popup.html" };

impl Manager {
    pub fn panel_url(&self) -> String {
        format!("chrome-extension://{}/{}", self.id, self.popup)
    }

    pub fn owns(&self, url: &str) -> bool {
        url.to_ascii_lowercase().starts_with(&format!("chrome-extension://{}/", self.id))
    }
}

/// Downloads, verifies and unpacks the manager, returning the folder the engine should load.
pub fn install(manager: &Manager, root: &Path) -> Result<PathBuf, String> {
    let bytes = download(manager.id, root)?;
    let zip = verify(&bytes, manager.id)?;
    let folder = root.join(manager.id);
    unpack(zip, &folder)?;
    Ok(folder)
}

/// Fetches a newer verified version beside the installed one, at most daily; the next start swaps it in.
pub fn stage_update(manager: &Manager, root: &Path) -> Result<(), String> {
    let stamp = root.join(format!("{}.checked", manager.id));
    let age = fs::metadata(&stamp).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    if age.is_some_and(|age| age < Duration::from_secs(24 * 60 * 60)) {
        return Ok(());
    }
    let installed = fs::read_to_string(root.join(manager.id).join("manifest.json")).map_err(|e| e.to_string())?;
    let bytes = download(manager.id, root)?;
    let zip = verify(&bytes, manager.id)?;
    let mut archive = zip::ZipArchive::new(Cursor::new(zip)).map_err(|e| e.to_string())?;
    let mut manifest = String::new();
    archive
        .by_name("manifest.json")
        .map_err(|e| e.to_string())?
        .read_to_string(&mut manifest)
        .map_err(|e| e.to_string())?;
    if is_newer(&manifest, &installed) {
        let partial = root.join(format!("{}.partial", manager.id));
        let next = root.join(format!("{}.next", manager.id));
        let _ = fs::remove_dir_all(&partial);
        unpack(zip, &partial)?;
        let _ = fs::remove_dir_all(&next);
        fs::rename(&partial, &next).map_err(|e| e.to_string())?;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    fs::write(&stamp, now.to_string()).map_err(|e| e.to_string())
}

/// Swaps in a staged update before the engine starts; the folder stays put, so saved data is kept.
pub fn apply_update(manager: &Manager, root: &Path) {
    let folder = root.join(manager.id);
    let next = root.join(format!("{}.next", manager.id));
    let old = root.join(format!("{}.old", manager.id));
    if !next.join("manifest.json").is_file() {
        return;
    }
    let _ = fs::remove_dir_all(&old);
    if fs::rename(&folder, &old).is_err() {
        return;
    }
    if fs::rename(&next, &folder).is_err() {
        let _ = fs::rename(&old, &folder);
        return;
    }
    let _ = fs::remove_dir_all(&old);
}

fn manifest_version(manifest: &str) -> Option<Vec<u32>> {
    let after = manifest.split_once("\"version\"")?.1;
    let value = after.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    value.split('"').next()?.split('.').map(|part| part.parse().ok()).collect()
}

fn is_newer(candidate: &str, installed: &str) -> bool {
    matches!((manifest_version(candidate), manifest_version(installed)), (Some(a), Some(b)) if a > b)
}

fn download(id: &str, root: &Path) -> Result<Vec<u8>, String> {
    let url = format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=157.0&acceptformat=crx3&x=id%3D{id}%26installsource%3Dondemand%26uc"
    );
    download_from(&url, id, root)
}

/// Fetches a package to a scratch file beside the extensions and returns its bytes.
pub fn download_from(url: &str, id: &str, root: &Path) -> Result<Vec<u8>, String> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let package = root.join(format!("{id}.crx"));
    fetch(url, &package)?;
    let bytes = fs::read(&package).map_err(|e| e.to_string());
    let _ = fs::remove_file(&package);
    bytes
}

/// Downloads over HTTPS to `destination`, leaving nothing behind on failure.
pub fn fetch(url: &str, destination: &Path) -> Result<(), String> {
    let system = std::env::var_os("SystemRoot").ok_or("Windows folder not found")?;
    // The system's own curl, by full path, so nothing on PATH can stand in for it.
    let status = Command::new(Path::new(&system).join("System32").join("curl.exe"))
        .args(["-fsSL", "--proto", "=https", "--max-time", "300", "--max-filesize", "134217728", "-o"])
        .arg(destination)
        .arg(url)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("could not start the download: {e}"))?;
    if !status.success() {
        let _ = fs::remove_file(destination);
        return Err("the download failed, check your connection".into());
    }
    Ok(())
}

pub fn unpack(zip: &[u8], folder: &Path) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(zip)).map_err(|e| e.to_string())?;
    archive.extract(folder).map_err(|e| e.to_string())?;
    // The store's own bookkeeping folder, which the engine refuses in an unpacked extension.
    let _ = fs::remove_dir_all(folder.join("_metadata"));
    Ok(())
}

/// Checks a CRX3 package was signed by the key its extension id comes from, and returns its zip.
pub fn verify<'a>(crx: &'a [u8], id: &str) -> Result<&'a [u8], String> {
    verify_with_key(crx, id).map(|(zip, _)| zip)
}

/// The id a package says it is for, read from its signed header; `verify` then checks it.
pub fn package_id(crx: &[u8]) -> Option<String> {
    let size = u32::from_le_bytes(crx.get(8..12)?.try_into().ok()?) as usize;
    let header = crx.get(12..12usize.checked_add(size)?)?;
    let signed = proto_fields(header)?.into_iter().find(|f| f.0 == 10000)?.1;
    let id = proto_fields(signed)?.into_iter().find(|f| f.0 == 1)?.1;
    (crx.get(..8) == Some(b"Cr24\x03\0\0\0")).then(|| id_letters(id))
}

/// Like `verify`, also returning the publisher's public key, which keeps the store's id when unpacked.
pub fn verify_with_key<'a>(crx: &'a [u8], id: &str) -> Result<(&'a [u8], &'a [u8]), String> {
    const BAD: &str = "the download is not a valid extension package";
    if crx.get(..8) != Some(b"Cr24\x03\0\0\0") {
        return Err(BAD.into());
    }
    let size = u32::from_le_bytes(crx.get(8..12).ok_or(BAD)?.try_into().map_err(|_| BAD)?) as usize;
    let end = 12usize.checked_add(size).ok_or(BAD)?;
    let (header, zip) = (crx.get(12..end).ok_or(BAD)?, crx.get(end..).ok_or(BAD)?);

    let fields = proto_fields(header).ok_or(BAD)?;
    let signed = fields.iter().find(|f| f.0 == 10000).ok_or(BAD)?.1;
    let signed_id = proto_fields(signed).ok_or(BAD)?.into_iter().find(|f| f.0 == 1).ok_or(BAD)?.1;
    if id_letters(signed_id) != id {
        return Err("the package is for a different extension".into());
    }

    let mut message = Vec::with_capacity(zip.len() + signed.len() + 20);
    message.extend_from_slice(b"CRX3 SignedData\0");
    message.extend_from_slice(&(signed.len() as u32).to_le_bytes());
    message.extend_from_slice(signed);
    message.extend_from_slice(zip);
    let digest = sha256(&message).ok_or(BAD)?;

    for proof in fields.iter().filter(|f| f.0 == 2) {
        let parts = proto_fields(proof.1).ok_or(BAD)?;
        let key = parts.iter().find(|f| f.0 == 1).ok_or(BAD)?.1;
        let signature = parts.iter().find(|f| f.0 == 2).ok_or(BAD)?.1;
        let hash = sha256(key).ok_or(BAD)?;
        if id_letters(&hash[..16]) == id && rsa_verifies(key, signature, &digest) {
            return Ok((zip, key));
        }
    }
    Err("the package's signature does not match its publisher".into())
}

fn id_letters(bytes: &[u8]) -> String {
    bytes.iter().flat_map(|b| [(b'a' + (b >> 4)) as char, (b'a' + (b & 15)) as char]).collect()
}

/// Reads the length-delimited fields of a protobuf message, the only kind a CRX header has.
fn proto_fields(mut data: &[u8]) -> Option<Vec<(u64, &[u8])>> {
    fn varint(data: &mut &[u8]) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = data.split_first()?;
            *data = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }
    let mut fields = Vec::new();
    while !data.is_empty() {
        let tag = varint(&mut data)?;
        if tag & 7 != 2 {
            return None;
        }
        let length = usize::try_from(varint(&mut data)?).ok()?;
        if length > data.len() {
            return None;
        }
        let (value, rest) = data.split_at(length);
        fields.push((tag >> 3, value));
        data = rest;
    }
    Some(fields)
}

pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    let mut out = [0; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.is_ok().then_some(out)
}

pub fn rsa_verifies(public_key: &[u8], signature: &[u8], digest: &[u8; 32]) -> bool {
    unsafe {
        let mut info: *mut CERT_PUBLIC_KEY_INFO = std::ptr::null_mut();
        let mut length = 0;
        if CryptDecodeObjectEx(
            X509_ASN_ENCODING,
            X509_PUBLIC_KEY_INFO,
            public_key,
            CRYPT_DECODE_ALLOC_FLAG,
            None,
            Some(&mut info as *mut _ as *mut c_void),
            &mut length,
        )
        .is_err()
        {
            return false;
        }
        let mut key = BCRYPT_KEY_HANDLE::default();
        let imported = CryptImportPublicKeyInfoEx2(
            X509_ASN_ENCODING,
            info,
            CRYPT_IMPORT_PUBLIC_KEY_FLAGS(0),
            None,
            &mut key,
        );
        let _ = LocalFree(Some(HLOCAL(info.cast())));
        if imported.is_err() {
            return false;
        }
        let padding = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: BCRYPT_SHA256_ALGORITHM };
        let status = BCryptVerifySignature(
            key,
            Some(&padding as *const _ as *const c_void),
            digest,
            signature,
            BCRYPT_PAD_PKCS1,
        );
        let _ = BCryptDestroyKey(key);
        status.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("fixture.crx");
    const FIXTURE_ID: &str = "boieahdolobeeomeofoofaicboilginp";

    #[test]
    fn accepts_a_correctly_signed_package() {
        let zip = verify(FIXTURE, FIXTURE_ID).unwrap();
        assert!(zip.starts_with(b"PK"));
    }

    #[test]
    fn refuses_a_changed_package() {
        let mut changed = FIXTURE.to_vec();
        *changed.last_mut().unwrap() ^= 1;
        assert!(verify(&changed, FIXTURE_ID).is_err());
    }

    #[test]
    fn refuses_another_extension_and_junk() {
        assert!(verify(FIXTURE, PROTON_PASS.id).is_err());
        assert!(verify(b"not a package", FIXTURE_ID).is_err());
        assert!(verify(&FIXTURE[..40], FIXTURE_ID).is_err());
    }

    #[test]
    fn only_a_higher_version_counts_as_an_update() {
        let v = |version: &str| format!("{{\"name\":\"x\",\"version\": \"{version}\"}}");
        assert!(is_newer(&v("1.44.1"), &v("1.44.0")));
        assert!(is_newer(&v("1.100.0"), &v("1.44.0")));
        assert!(!is_newer(&v("1.44.0"), &v("1.44.0")));
        assert!(!is_newer(&v("1.9.0"), &v("1.44.0")));
        assert!(!is_newer("not a manifest", &v("1.44.0")));
    }

    #[test]
    fn a_staged_update_replaces_the_files_in_the_same_folder() {
        let root = std::env::temp_dir().join(format!("ferrite-update-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (folder, next) = (root.join(PROTON_PASS.id), root.join(format!("{}.next", PROTON_PASS.id)));
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(&next).unwrap();
        fs::write(folder.join("manifest.json"), "old").unwrap();
        fs::write(next.join("manifest.json"), "new").unwrap();
        apply_update(&PROTON_PASS, &root);
        assert_eq!(fs::read_to_string(folder.join("manifest.json")).unwrap(), "new");
        assert!(!next.exists());
        apply_update(&PROTON_PASS, &root);
        assert_eq!(fs::read_to_string(folder.join("manifest.json")).unwrap(), "new");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_the_manager_itself_counts_as_its_pages() {
        assert!(PROTON_PASS.owns(&PROTON_PASS.panel_url()));
        assert!(!PROTON_PASS.owns("chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/popup.html"));
        assert!(!PROTON_PASS.owns("https://example.com/chrome-extension://"));
    }
}

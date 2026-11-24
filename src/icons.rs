//! Website icons for tabs and bookmarks, taken from the engine's own copy of each page's icon.
//! Only sites in open tabs or bookmarks stay on disk, and those files already name them.

use std::{collections::HashSet, fs, io::Cursor, path::Path};

use eframe::egui;
use image::{DynamicImage, ImageFormat};

use crate::{Bus, Msg};

const SIZE: u32 = 32;

/// The site an icon belongs to, which is also its file name. None for anything but plain web hosts.
pub fn key(url: &str) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) || url.starts_with(crate::HOME) {
        return None;
    }
    let host = crate::history::host(&lower);
    let host = host.rsplit('@').next()?.split(':').next()?;
    let plain = !host.is_empty() && !host.starts_with('.') && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    plain.then(|| host.to_string())
}

fn shrink(png: &[u8]) -> Option<DynamicImage> {
    let image = image::load_from_memory_with_format(png, ImageFormat::Png).ok()?;
    Some(if image.width() > SIZE || image.height() > SIZE { image.thumbnail(SIZE, SIZE) } else { image })
}

fn show(bus: &Bus, key: String, image: &DynamicImage) {
    let rgba = image.to_rgba8();
    let pixels = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
    let texture = bus.ctx.load_texture(format!("icon:{key}"), pixels, egui::TextureOptions::LINEAR);
    bus.send(Msg::Icon(key, texture));
}

/// Shows a page's new icon and, when `save` is set, keeps a small copy for the next start.
pub fn receive(png: &[u8], key: String, folder: &Path, save: bool, bus: &Bus) {
    let Some(image) = shrink(png) else { return };
    let mut bytes = Vec::new();
    if save && image.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png).is_ok() {
        let path = folder.join(format!("{key}.png"));
        if fs::read(&path).ok().as_deref() != Some(&bytes[..]) {
            let _ = crate::saved::write_text(&path, &bytes);
        }
    }
    show(bus, key, &image);
}

/// Loads the saved icons still needed and deletes the rest.
pub fn load_saved(folder: &Path, keep: &HashSet<String>, bus: &Bus) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let is_png = path.extension().is_some_and(|e| e == "png");
        let wanted = path.file_stem().map(|s| s.to_string_lossy().into_owned()).filter(|key| is_png && keep.contains(key));
        match wanted {
            Some(key) => {
                if let Some(image) = fs::read(&path).ok().and_then(|bytes| shrink(&bytes)) {
                    show(bus, key, &image);
                }
            }
            None => {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_web_hosts_get_an_icon_file() {
        assert_eq!(key("https://www.Example.com/page?x=1").as_deref(), Some("example.com"));
        assert_eq!(key("http://a.example:8080/").as_deref(), Some("a.example"));
        assert_eq!(key("https://someone@b.example/").as_deref(), Some("b.example"));
        for url in [crate::HOME, "file:///C:/x", "chrome-extension://abc/x", "https://[::1]/", "https://a%2fb/", "https://..\\x/"] {
            assert_eq!(key(url), None, "{url}");
        }
    }

    #[test]
    fn big_icons_are_shrunk_without_stretching() {
        let mut png = Vec::new();
        DynamicImage::new_rgba8(128, 64).write_to(&mut Cursor::new(&mut png), ImageFormat::Png).unwrap();
        let small = shrink(&png).unwrap();
        assert_eq!((small.width(), small.height()), (32, 16));
        assert!(shrink(b"not a picture").is_none());
    }
}

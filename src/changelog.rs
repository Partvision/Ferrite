//! The What's new page. Each release lists only what it really shipped.

use std::{fs, path::Path};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const PAGE: &str = include_str!("whats_new.html");

struct Release {
    version: &'static str,
    date: &'static str,
    new: &'static [&'static str],
    fixed: &'static [&'static str],
}

// Newest first. The top entry must be the version being built.
const RELEASES: [Release; 7] = [
    Release {
        version: "0.6.5",
        date: "2026-12-11",
        new: &[
            "Ads are blocked once instead of twice. While uBlock Origin Lite is running, pages no longer send every image, script and font to Ferrite to be checked as well, so a busy Ferrite window can't hold a page up. Ferrite's own filter only steps in when uBlock is missing or turned off.",
            "The engine's strict tracking prevention is on while the ad blocker is, blocking known trackers at no cost to page speed.",
            "Ferrite uses less memory: its own filter rules load only when they are needed and are read once. The opening logo is shorter too.",
            "Loading animations slow down while Ferrite is in the background or minimised, saving CPU and battery.",
        ],
        fixed: &[],
    },
    Release {
        version: "0.6.0",
        date: "2026-12-11",
        new: &[
            "Customize the start page from the page itself: the Customize button at the bottom right turns each widget on or off and sets the weather's city and unit.",
            "Choose every toolbar button. Forward, Reload, Start page and the bookmark star can be hidden, and new Split view and Copy link buttons can be added. Right-click the toolbar to change them quickly.",
            "Ferrite says when it has been updated, and when a new version is ready to install, in a note under the toolbar.",
            "Sharper text in Windows' own font, Segoe UI, with flatter buttons, smoother hover effects and a gentle rise as the start page opens.",
        ],
        fixed: &[
            "Tabs can be dragged again: drag one along the tab strip to move it, onto a group's tab to join that group, or onto a group's label to add it to the group.",
            "Address bar suggestions drop down over the page instead of pushing the whole page down.",
            "Right-click menus follow the dark theme instead of always being white.",
            "Split view marks the page you're working in with a small handle above it, instead of an orange outline.",
        ],
    },
    Release {
        version: "0.5.0",
        date: "2026-12-11",
        new: &[
            "Profiles. Keep separate tabs, bookmarks, history, logins and extensions for each person or use, each in its own window. Create and open them in Settings, Profiles.",
            "Split view. Right-click another tab and choose Split view with current tab, then add up to four tabs side by side. Click a page to work in it.",
            "Install any extension. Open its page in the Chrome Web Store or Edge Add-ons and choose Add to Ferrite, or install a .crx file or an unpacked folder from the Extensions tool. Extensions with a popup or options page open from there too.",
            "Rename bookmarks from their right-click menu or the Bookmarks page, and name tab groups the same way.",
            "Weather on the new tab page. Choose your city in Settings, Appearance.",
            "Sound and sites settings: choose your microphone and speakers, turn echo cancellation, noise suppression and automatic volume on or off, and set whether sites may use your microphone, camera, location and notifications.",
            "Hardware acceleration and smooth scrolling can be turned off, autoplaying sound can be blocked, pages can be zoomed, and Ferrite can ask where to save each download.",
        ],
        fixed: &[
            "Floating panels such as Downloads now drop down in a fixed place under the toolbar and close when you go back to the page, instead of being dragged around.",
            "Right-click menus on tabs, tab groups and bookmarks are no longer hidden behind the page.",
        ],
    },
    Release {
        version: "0.4.5",
        date: "2026-11-24",
        new: &[
            "Downloads, Bookmarks, History, Tab groups, quick Settings and Extensions open as a floating panel, a docked sidebar or a full page. Switch with the three buttons in each tool's title bar.",
            "Floating panels can be dragged by their title, resized from their edges, made see-through and blur what's behind them.",
            "An Extensions tool to turn installed extensions on or off and remove them.",
            "Bookmark folders, including folders brought in when importing from Chromium browsers.",
            "Gradient accent colors, toolbar density, corner roundness, and toolbar buttons you can reorder or hide.",
            "New tab widgets (clock and greeting, most visited sites, bookmarks) and your own wallpaper.",
            "Export your look as a theme file, or import one someone shared.",
        ],
        fixed: &[],
    },
    Release {
        version: "0.4.0",
        date: "2026-11-24",
        new: &[
            "Tab groups. Right-click a tab to group it, click a group's label to collapse or expand it, and right-click the label to name, colour, ungroup or close it.",
            "A Bookmarks page, opened with Ctrl+Shift+O or the list button on the bookmarks bar, where you can tick several bookmarks and delete them at once, with an Undo.",
            "Right-click a bookmark on the bookmarks bar to delete it or open it in a new tab.",
            "Sites without a saved icon show a globe until their own icon loads.",
        ],
        fixed: &[],
    },
    Release {
        version: "0.3.0",
        date: "2026-11-24",
        new: &[
            "Website icons in tabs and bookmarks, kept on this PC so they show straight away.",
            "Bookmarks show their titles instead of web addresses. Point at one to see its full address.",
            "This What's new page, opened from the start page.",
        ],
        fixed: &[
            "Password imports keep every character, including spaces at the start or end.",
            "Imports now report a failure when another browser's data can't be read, instead of claiming success.",
            "Ad blocking starts with your saved rules straight away and updates them in the background.",
            "History set to \"This session\" is no longer kept after you close Ferrite.",
        ],
    },
    Release {
        version: "0.2.0",
        date: "2026-11-23",
        new: &[
            "Automatic updates. Ferrite checks once a day and installs signed updates when you close it.",
            "Update controls in Settings, under General.",
        ],
        fixed: &[],
    },
];

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn readable_date(date: &str) -> String {
    let mut parts = date.split('-');
    let (year, month, day) = (parts.next().unwrap_or(""), parts.next().and_then(|m| m.parse::<usize>().ok()), parts.next().and_then(|d| d.parse::<u32>().ok()));
    match (month.and_then(|m| MONTHS.get(m.wrapping_sub(1))), day) {
        (Some(month), Some(day)) => format!("{month} {day}, {year}"),
        _ => date.to_string(),
    }
}

fn list(title: &str, items: &[&str]) -> String {
    let body = if items.is_empty() {
        "<p class=\"none\">Nothing in this release.</p>".to_string()
    } else {
        format!("<ul>{}</ul>", items.iter().map(|item| format!("<li>{item}</li>")).collect::<String>())
    };
    format!("<h3>{title}</h3>{body}")
}

/// The page, in the given theme colours.
pub fn page(theme: &str) -> String {
    let releases: String = RELEASES
        .iter()
        .map(|r| {
            let current = if r.version == CURRENT { "<span class=\"current\">Installed</span>" } else { "" };
            format!(
                "<article><header><h2>Version {}</h2><time datetime=\"{}\">{}</time>{current}</header>{}{}</article>",
                r.version,
                r.date,
                readable_date(r.date),
                list("New", r.new),
                list("Fixed", r.fixed),
            )
        })
        .collect();
    PAGE.replace("/*theme*/", theme).replace("<!--releases-->", &releases)
}

fn seen_file(data: &Path) -> std::path::PathBuf {
    data.join("WhatsNew.txt")
}

/// True until this version's changes have been opened once.
pub fn unseen(data: &Path) -> bool {
    fs::read_to_string(seen_file(data)).map_or(true, |seen| seen.trim() != CURRENT)
}

/// The version Ferrite was updated from, when this version's changes have not been opened yet.
/// A new install has no earlier version, so it gets none.
pub fn updated_from(data: &Path) -> Option<String> {
    let seen = fs::read_to_string(seen_file(data)).ok()?;
    let seen = seen.trim();
    (!seen.is_empty() && seen != CURRENT).then(|| seen.to_string())
}

pub fn mark_seen(data: &Path) {
    let _ = crate::saved::write_text(&seen_file(data), CURRENT);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_entry_is_this_version_and_entries_are_complete() {
        assert_eq!(RELEASES[0].version, CURRENT);
        let numbers = |v: &str| v.split('.').map(|p| p.parse::<u32>().unwrap()).collect::<Vec<_>>();
        for pair in RELEASES.windows(2) {
            assert!(numbers(pair[0].version) > numbers(pair[1].version), "{} is not newer than {}", pair[0].version, pair[1].version);
            assert!(pair[0].date >= pair[1].date, "{} is dated before {}", pair[0].version, pair[1].version);
        }
        for release in &RELEASES {
            assert!(!release.new.is_empty() || !release.fixed.is_empty(), "{}", release.version);
            assert!(release.new.iter().chain(release.fixed).all(|item| !item.contains(['<', '>', '&'])));
        }
        assert_eq!(readable_date("2026-11-24"), "November 24, 2026");
    }

    #[test]
    fn the_page_lists_every_release_and_the_dot_clears_once_seen() {
        let page = page(":root{--bg:#000}");
        assert!(page.contains(":root{--bg:#000}") && page.contains("Version 0.4.0") && page.contains("Version 0.3.0") && page.contains("Version 0.2.0"));
        assert!(page.contains("<h3>New</h3>") && page.contains("<h3>Fixed</h3>") && !page.contains("<!--releases-->"));
        let data = std::env::temp_dir().join(format!("ferrite-whats-new-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        assert!(unseen(&data));
        mark_seen(&data);
        assert!(!unseen(&data));
        fs::write(seen_file(&data), "0.1.0").unwrap();
        assert!(unseen(&data));
        fs::remove_dir_all(data).unwrap();
    }
}

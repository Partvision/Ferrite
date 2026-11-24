//! The person's choices and the colors they lead to.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use eframe::egui::Color32;

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub bar: Color32,
    pub field: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub disabled: Color32,
    pub accent: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

const fn base(bg: Color32, bar: Color32, field: Color32, hover: Color32, text: Color32, muted: Color32, disabled: Color32) -> Palette {
    Palette { bg, bar, field, hover, text, muted, disabled, accent: rgb(232, 112, 58) }
}

pub const BASES: [(&str, Palette); 4] = [
    ("Charcoal", base(rgb(24, 24, 27), rgb(38, 38, 43), rgb(28, 28, 32), rgb(52, 52, 59), rgb(236, 236, 241), rgb(154, 154, 165), rgb(82, 82, 92))),
    ("Black", base(rgb(0, 0, 0), rgb(18, 18, 20), rgb(10, 10, 12), rgb(38, 38, 42), rgb(236, 236, 241), rgb(150, 150, 160), rgb(76, 76, 84))),
    ("Midnight", base(rgb(15, 20, 34), rgb(25, 32, 51), rgb(18, 24, 40), rgb(40, 50, 76), rgb(230, 235, 245), rgb(148, 160, 184), rgb(78, 88, 110))),
    ("Light", base(rgb(232, 233, 237), rgb(248, 248, 250), rgb(255, 255, 255), rgb(216, 218, 224), rgb(28, 28, 32), rgb(88, 88, 98), rgb(170, 170, 178))),
];

pub const ACCENTS: [(&str, [u8; 3]); 6] = [
    ("Ember", [232, 112, 58]),
    ("Ocean", [59, 130, 246]),
    ("Forest", [34, 170, 110]),
    ("Violet", [139, 92, 246]),
    ("Rose", [236, 72, 153]),
    ("Amber", [234, 179, 8]),
];

pub const HISTORY_CHOICES: [(Option<u32>, &str); 5] =
    [(None, "Forever"), (Some(0), "This session"), (Some(1), "1 day"), (Some(7), "7 days"), (Some(30), "30 days")];

pub struct SearchEngine {
    pub name: &'static str,
    pub action: &'static str,
    pub field: &'static str,
}

const fn engine(name: &'static str, action: &'static str, field: &'static str) -> SearchEngine {
    SearchEngine { name, action, field }
}

pub const SEARCH_ENGINES: [SearchEngine; 7] = [
    engine("DuckDuckGo", "https://duckduckgo.com/", "q"),
    engine("Brave Search", "https://search.brave.com/search", "q"),
    engine("Startpage", "https://www.startpage.com/sp/search", "query"),
    engine("Ecosia", "https://www.ecosia.org/search", "q"),
    engine("Kagi", "https://kagi.com/search", "q"),
    engine("Google", "https://www.google.com/search", "q"),
    engine("Bing", "https://www.bing.com/search", "q"),
];

static CURRENT_SEARCH: AtomicUsize = AtomicUsize::new(0);

pub fn search_engine() -> &'static SearchEngine {
    &SEARCH_ENGINES[CURRENT_SEARCH.load(Ordering::Relaxed).min(SEARCH_ENGINES.len() - 1)]
}

impl SearchEngine {
    pub fn prefix(&self) -> String {
        format!("{}?{}=", self.action, self.field)
    }
}

static CURRENT_BASE: AtomicUsize = AtomicUsize::new(0);
static CURRENT_ACCENT: AtomicU32 = AtomicU32::new(0xE8703A);

pub fn palette() -> Palette {
    let index = CURRENT_BASE.load(Ordering::Relaxed).min(BASES.len() - 1);
    let [_, r, g, b] = CURRENT_ACCENT.load(Ordering::Relaxed).to_be_bytes();
    Palette { accent: rgb(r, g, b), ..BASES[index].1 }
}

impl Palette {
    pub fn is_light(&self) -> bool {
        self.bg.r() > 128
    }

    /// Black or white, whichever reads better on the accent color.
    pub fn on_accent(&self) -> Color32 {
        let [r, g, b, _] = self.accent.to_array();
        let luma = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
        if luma > 150.0 { Color32::BLACK } else { Color32::WHITE }
    }

    /// The start page's colors.
    pub fn css(&self) -> String {
        let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        format!(
            ":root{{color-scheme:{};--bg:{};--field:{};--line:{};--text:{};--muted:{};--accent:{}}}",
            if self.is_light() { "light" } else { "dark" },
            hex(self.bg),
            hex(self.field),
            hex(self.hover),
            hex(self.text),
            hex(self.muted),
            hex(self.accent),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub base: usize,
    pub accent: [u8; 3],
    pub side_tabs: bool,
    pub ad_blocker: bool,
    /// How many days of history to keep: `None` never cleans, `Some(0)` cleans at every start.
    pub history_days: Option<u32>,
    pub search: usize,
    pub sleep_tabs: bool,
    pub preload: bool,
    pub auto_update: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { base: 0, accent: ACCENTS[0].1, side_tabs: false, ad_blocker: true, history_days: Some(30), search: 0, sleep_tabs: true, preload: false, auto_update: true }
    }
}

impl Settings {
    /// Reads the settings file; anything missing or invalid keeps its default.
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let value = value.trim();
            match key.trim() {
                "base" => {
                    if let Some(index) = value.parse().ok().filter(|i| *i < BASES.len()) {
                        settings.base = index;
                    }
                }
                "accent" => {
                    if let Some(color) = parse_hex(value) {
                        settings.accent = color;
                    }
                }
                "tabs" => settings.side_tabs = value == "side",
                "ad_blocker" => settings.ad_blocker = value != "off",
                "search" => {
                    if let Some(index) = value.parse().ok().filter(|i| *i < SEARCH_ENGINES.len()) {
                        settings.search = index;
                    }
                }
                "sleep_tabs" => settings.sleep_tabs = value != "off",
                "preload" => settings.preload = value == "on",
                "auto_update" => settings.auto_update = value != "off",
                "history" => {
                    let days = if value == "off" { Some(None) } else { value.parse().ok().map(Some) };
                    if let Some(days) = days.filter(|d| HISTORY_CHOICES.iter().any(|(choice, _)| choice == d)) {
                        settings.history_days = days;
                    }
                }
                _ => {}
            }
        }
        settings
    }

    pub fn render(&self) -> String {
        let [r, g, b] = self.accent;
        format!(
            "base={}\naccent=#{r:02x}{g:02x}{b:02x}\ntabs={}\nad_blocker={}\nhistory={}\nsearch={}\nsleep_tabs={}\npreload={}\nauto_update={}\n",
            self.base,
            if self.side_tabs { "side" } else { "top" },
            if self.ad_blocker { "on" } else { "off" },
            self.history_days.map_or("off".to_string(), |days| days.to_string()),
            self.search,
            if self.sleep_tabs { "on" } else { "off" },
            if self.preload { "on" } else { "off" },
            if self.auto_update { "on" } else { "off" },
        )
    }

    pub fn apply(&self) {
        let [r, g, b] = self.accent;
        CURRENT_SEARCH.store(self.search, Ordering::Relaxed);
        CURRENT_BASE.store(self.base, Ordering::Relaxed);
        CURRENT_ACCENT.store(u32::from_be_bytes([0, r, g, b]), Ordering::Relaxed);
    }
}

fn parse_hex(value: &str) -> Option<[u8; 3]> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let part = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip() {
        for history_days in [None, Some(0), Some(1), Some(7), Some(30)] {
            let settings = Settings { base: 3, accent: [1, 171, 255], side_tabs: true, ad_blocker: false, history_days, search: 5, sleep_tabs: false, preload: true, auto_update: false };
            assert_eq!(Settings::parse(&settings.render()), settings);
        }
    }

    #[test]
    fn bad_values_keep_the_defaults() {
        let text = "base=99\naccent=#zzzzzz\nhistory=12345\nsearch=99\nnonsense\nother=1\naccent=#é1234\n";
        assert_eq!(Settings::parse(text), Settings::default());
        assert_eq!(Settings::parse(""), Settings::default());
    }

    #[test]
    fn pre_loading_stays_off_until_asked_and_search_engines_are_secure() {
        assert!(!Settings::default().preload && !Settings::parse("preload=maybe").preload);
        assert!(Settings::default().sleep_tabs);
        assert_eq!(SEARCH_ENGINES[0].prefix(), "https://duckduckgo.com/?q=");
        assert!(SEARCH_ENGINES.iter().all(|e| e.action.starts_with("https://") && e.prefix().ends_with('=')));
    }

    #[test]
    fn accent_text_stays_readable() {
        let on = |accent| Palette { accent, ..BASES[0].1 }.on_accent();
        assert_eq!(on(rgb(250, 230, 120)), Color32::BLACK);
        assert_eq!(on(rgb(30, 40, 120)), Color32::WHITE);
    }
}

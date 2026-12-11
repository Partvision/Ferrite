//! The person's choices and the colors they lead to.

use std::sync::atomic::{AtomicU8, AtomicU32, AtomicUsize, Ordering};

use eframe::egui::Color32;
use serde_json::{Map, Value};

use crate::modules::{Layout, MODULES};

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
    /// Where gradients end; the accent itself when no gradient is chosen.
    pub accent2: Color32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Bookmarks,
    History,
    Downloads,
    Groups,
    Extensions,
    Settings,
    Passwords,
    Forward,
    Reload,
    Home,
    Star,
    Split,
    CopyLink,
}

pub const TOOL_COUNT: usize = 13;

/// Every toolbar button: its key in the settings file, its name, and whether it shows at first.
pub const TOOLS: [(Tool, &str, &str, bool); TOOL_COUNT] = [
    (Tool::Bookmarks, "bookmarks", "Bookmarks", true),
    (Tool::History, "history", "History", true),
    (Tool::Downloads, "downloads", "Downloads", true),
    (Tool::Groups, "groups", "Tab groups", true),
    (Tool::Extensions, "extensions", "Extensions", true),
    (Tool::Settings, "settings", "Settings", true),
    (Tool::Passwords, "passwords", "Passwords", true),
    (Tool::Forward, "forward", "Forward", true),
    (Tool::Reload, "reload", "Reload", true),
    (Tool::Home, "home", "Start page", true),
    (Tool::Star, "star", "Bookmark star in the address bar", true),
    (Tool::Split, "split", "Split view", false),
    (Tool::CopyLink, "copylink", "Copy link", false),
];

impl Tool {
    /// Buttons that keep their place beside Back or in the address bar; only the others can be reordered.
    pub fn fixed(self) -> bool {
        matches!(self, Tool::Forward | Tool::Reload | Tool::Home | Tool::Star)
    }
}

pub fn tool_name(tool: Tool) -> &'static str {
    TOOLS.iter().find(|t| t.0 == tool).map_or("", |t| t.2)
}

pub const WIDGETS: [(&str, &str); 7] = [
    ("clock", "Clock and greeting"),
    ("search", "Search box"),
    ("whatsnew", "What's new button"),
    ("topsites", "Most visited sites"),
    ("bookmarks", "Bookmarks"),
    ("shortcuts", "Keyboard shortcuts"),
    ("weather", "Weather"),
];

/// What a site gets when it asks for a device or feature: ask each time, always allow, or always block.
pub const PERMISSION_CHOICES: [&str; 3] = ["Ask", "Allow", "Block"];
pub const PERMISSIONS: [(&str, &str); 4] = [("microphone", "Microphone"), ("camera", "Camera"), ("location", "Location"), ("notifications", "Notifications")];
pub const ZOOMS: [u16; 9] = [67, 75, 80, 90, 100, 110, 125, 150, 175];

pub const DENSITIES: [(&str, f32); 3] = [("Compact", 0.84), ("Standard", 1.0), ("Roomy", 1.16)];

/// Only how Ferrite looks travels in a theme file, never privacy or search choices.
const THEME_KEYS: [&str; 11] = ["base", "accent", "gradient", "tabs", "density", "radius", "panel_opacity", "panel_blur", "toolbar", "widgets", "layouts"];

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

const fn base(bg: Color32, bar: Color32, field: Color32, hover: Color32, text: Color32, muted: Color32, disabled: Color32) -> Palette {
    Palette { bg, bar, field, hover, text, muted, disabled, accent: rgb(232, 112, 58), accent2: rgb(232, 112, 58) }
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
static CURRENT_GRADIENT: AtomicU32 = AtomicU32::new(0xE8703A);
static CURRENT_RADIUS: AtomicU8 = AtomicU8::new(8);
static CURRENT_DENSITY: AtomicU8 = AtomicU8::new(1);
static CURRENT_WIDGETS: AtomicU8 = AtomicU8::new(DEFAULT_WIDGETS);
static CURRENT_WALLPAPER: AtomicU8 = AtomicU8::new(0);
static CURRENT_FAHRENHEIT: AtomicU8 = AtomicU8::new(0);

const DEFAULT_WIDGETS: u8 = 0b110_0110;

pub fn palette() -> Palette {
    let index = CURRENT_BASE.load(Ordering::Relaxed).min(BASES.len() - 1);
    let [_, r, g, b] = CURRENT_ACCENT.load(Ordering::Relaxed).to_be_bytes();
    let [_, r2, g2, b2] = CURRENT_GRADIENT.load(Ordering::Relaxed).to_be_bytes();
    Palette { accent: rgb(r, g, b), accent2: rgb(r2, g2, b2), ..BASES[index].1 }
}

/// The chosen corner roundness, 0 (square) to 16.
pub fn radius() -> u8 {
    CURRENT_RADIUS.load(Ordering::Relaxed)
}

/// How much bars grow or shrink with the chosen density.
pub fn density() -> f32 {
    DENSITIES[usize::from(CURRENT_DENSITY.load(Ordering::Relaxed)).min(DENSITIES.len() - 1)].1
}

/// Whether temperatures show in Fahrenheit.
pub fn fahrenheit() -> bool {
    CURRENT_FAHRENHEIT.load(Ordering::Relaxed) == 1
}

pub fn widget_on(key: &str) -> bool {
    WIDGETS.iter().position(|w| w.0 == key).is_some_and(|bit| CURRENT_WIDGETS.load(Ordering::Relaxed) & (1 << bit) != 0)
}

pub fn wallpaper_on() -> bool {
    CURRENT_WALLPAPER.load(Ordering::Relaxed) == 1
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
            ":root{{color-scheme:{};--bg:{};--field:{};--line:{};--text:{};--muted:{};--accent:{};--accent2:{};--radius:{}px}}",
            if self.is_light() { "light" } else { "dark" },
            hex(self.bg),
            hex(self.field),
            hex(self.hover),
            hex(self.text),
            hex(self.muted),
            hex(self.accent),
            hex(self.accent2),
            radius(),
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
    /// A second colour that gradients blend the accent into.
    pub gradient: Option<[u8; 3]>,
    pub density: u8,
    pub radius: u8,
    /// How solid floating panels are, 50 to 100 percent.
    pub panel_opacity: u8,
    pub panel_blur: bool,
    pub layouts: [Layout; 6],
    pub toolbar: [(Tool, bool); TOOL_COUNT],
    pub widgets: u8,
    pub wallpaper: bool,
    /// Lets the engine draw with the graphics card; turning it off needs a restart.
    pub hardware_accel: bool,
    pub smooth_scroll: bool,
    pub block_autoplay: bool,
    /// Page zoom for new pages, in percent, one of `ZOOMS`.
    pub zoom: u16,
    pub ask_download: bool,
    pub echo_cancel: bool,
    pub noise_suppress: bool,
    pub auto_gain: bool,
    /// One `PERMISSION_CHOICES` index per entry of `PERMISSIONS`.
    pub permissions: [u8; 4],
    pub fahrenheit: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            base: 0,
            accent: ACCENTS[0].1,
            side_tabs: false,
            ad_blocker: true,
            history_days: Some(30),
            search: 0,
            sleep_tabs: true,
            preload: false,
            auto_update: true,
            gradient: None,
            density: 1,
            radius: 8,
            panel_opacity: 96,
            panel_blur: true,
            layouts: [Layout::Floating; 6],
            toolbar: TOOLS.map(|t| (t.0, t.3)),
            widgets: DEFAULT_WIDGETS,
            wallpaper: false,
            hardware_accel: true,
            smooth_scroll: true,
            block_autoplay: false,
            zoom: 100,
            ask_download: false,
            echo_cancel: true,
            noise_suppress: true,
            auto_gain: true,
            permissions: [0; 4],
            fahrenheit: false,
        }
    }
}

/// Reads the toolbar's order and choice. Buttons added in later versions, missing from an older
/// file, join at the end with their first setting.
fn parse_toolbar(value: &str) -> Option<[(Tool, bool); TOOL_COUNT]> {
    let mut out = Vec::new();
    for item in value.split(',') {
        let (shown, key) = item.strip_prefix('-').map_or((true, item), |rest| (false, rest));
        let tool = TOOLS.iter().find(|t| t.1 == key)?.0;
        if out.iter().any(|(known, _)| *known == tool) {
            return None;
        }
        out.push((tool, shown));
    }
    for (tool, _, _, shown) in TOOLS {
        if !out.iter().any(|(known, _)| *known == tool) {
            out.push((tool, shown));
        }
    }
    out.try_into().ok()
}

impl Settings {
    pub fn shows(&self, tool: Tool) -> bool {
        self.toolbar.iter().any(|&(t, on)| t == tool && on)
    }
}

/// What the start page's Customize panel sends: the widgets ticked, the weather city and unit.
#[derive(Debug, PartialEq)]
pub struct StartChoice {
    pub widgets: u8,
    pub city: String,
    pub fahrenheit: bool,
}

/// Reads the Customize panel's form, as the query of `/customize?w=clock&w=weather&city=Oslo&unit=c`.
pub fn parse_start_choice(query: &str) -> StartChoice {
    let mut choice = StartChoice { widgets: 0, city: String::new(), fahrenheit: false };
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let value = form_decode(value);
        match key {
            "w" => choice.widgets |= WIDGETS.iter().position(|w| w.0 == value).map_or(0, |i| 1 << i),
            "city" => choice.city = value.chars().filter(|c| !c.is_control()).take(80).collect::<String>().trim().to_string(),
            "unit" => choice.fahrenheit = value == "f",
            _ => {}
        }
    }
    choice
}

/// Undoes a form's encoding: `+` for spaces and `%xx` for other bytes.
fn form_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = |b: u8| (b as char).to_digit(16);
                match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    (Some(high), Some(low)) => {
                        out.push((high * 16 + low) as u8);
                        i += 2;
                    }
                    _ => out.push(b'%'),
                }
            }
            byte => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_widgets(value: &str) -> Option<u8> {
    value.split(',').filter(|key| !key.is_empty()).try_fold(0u8, |bits, key| Some(bits | 1 << WIDGETS.iter().position(|w| w.0 == key)?))
}

impl Settings {
    /// Reads the settings file; anything missing or invalid keeps its default.
    pub fn parse(text: &str) -> Self {
        Self::default().parse_onto(text)
    }

    /// Changes only what the text names and validates, keeping everything else as it is.
    fn parse_onto(mut self, text: &str) -> Self {
        let settings = &mut self;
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
                "gradient" => {
                    if value == "off" {
                        settings.gradient = None;
                    } else if let Some(color) = parse_hex(value) {
                        settings.gradient = Some(color);
                    }
                }
                "density" => {
                    if let Some(density) = value.parse().ok().filter(|d| usize::from(*d) < DENSITIES.len()) {
                        settings.density = density;
                    }
                }
                "radius" => {
                    if let Some(radius) = value.parse().ok().filter(|r| *r <= 16) {
                        settings.radius = radius;
                    }
                }
                "panel_opacity" => {
                    if let Some(opacity) = value.parse().ok().filter(|o| (50..=100).contains(o)) {
                        settings.panel_opacity = opacity;
                    }
                }
                "panel_blur" => settings.panel_blur = value != "off",
                "layouts" => {
                    for (module, layout) in value.split(',').filter_map(|pair| pair.split_once(':')) {
                        if let (Some(m), Some(layout)) = (MODULES.iter().find(|m| m.key() == module), Layout::from_key(layout)) {
                            settings.layouts[m.index()] = layout;
                        }
                    }
                }
                "hardware_accel" => settings.hardware_accel = value != "off",
                "smooth_scroll" => settings.smooth_scroll = value != "off",
                "block_autoplay" => settings.block_autoplay = value == "on",
                "zoom" => {
                    if let Some(zoom) = value.parse().ok().filter(|z| ZOOMS.contains(z)) {
                        settings.zoom = zoom;
                    }
                }
                "ask_download" => settings.ask_download = value == "on",
                "echo_cancel" => settings.echo_cancel = value != "off",
                "noise_suppress" => settings.noise_suppress = value != "off",
                "auto_gain" => settings.auto_gain = value != "off",
                "permissions" => {
                    for (name, choice) in value.split(',').filter_map(|pair| pair.split_once(':')) {
                        let choice = PERMISSION_CHOICES.iter().position(|c| c.eq_ignore_ascii_case(choice));
                        if let (Some(index), Some(choice)) = (PERMISSIONS.iter().position(|p| p.0 == name), choice) {
                            settings.permissions[index] = choice as u8;
                        }
                    }
                }
                "temperature" => settings.fahrenheit = value == "f",
                "toolbar" => {
                    if let Some(toolbar) = parse_toolbar(value) {
                        settings.toolbar = toolbar;
                    }
                }
                "widgets" => {
                    if let Some(widgets) = parse_widgets(value) {
                        settings.widgets = widgets;
                    }
                }
                "wallpaper" => settings.wallpaper = value == "on",
                _ => {}
            }
        }
        self
    }

    pub fn render(&self) -> String {
        let hex = |[r, g, b]: [u8; 3]| format!("#{r:02x}{g:02x}{b:02x}");
        let on = |value: bool| if value { "on" } else { "off" };
        let toolbar: Vec<String> = self.toolbar.iter().map(|(tool, shown)| format!("{}{}", if *shown { "" } else { "-" }, TOOLS.iter().find(|t| t.0 == *tool).map_or("", |t| t.1))).collect();
        let widgets: Vec<&str> = WIDGETS.iter().enumerate().filter(|(bit, _)| self.widgets & (1 << bit) != 0).map(|(_, w)| w.0).collect();
        let layouts: Vec<String> = MODULES.iter().map(|m| format!("{}:{}", m.key(), self.layouts[m.index()].key())).collect();
        let mut text = format!(
            "base={}\naccent={}\ntabs={}\nad_blocker={}\nhistory={}\nsearch={}\nsleep_tabs={}\npreload={}\nauto_update={}\n",
            self.base,
            hex(self.accent),
            if self.side_tabs { "side" } else { "top" },
            on(self.ad_blocker),
            self.history_days.map_or("off".to_string(), |days| days.to_string()),
            self.search,
            on(self.sleep_tabs),
            on(self.preload),
            on(self.auto_update),
        );
        text.push_str(&format!(
            "gradient={}\ndensity={}\nradius={}\npanel_opacity={}\npanel_blur={}\nlayouts={}\ntoolbar={}\nwidgets={}\nwallpaper={}\n",
            self.gradient.map_or("off".to_string(), hex),
            self.density,
            self.radius,
            self.panel_opacity,
            on(self.panel_blur),
            layouts.join(","),
            toolbar.join(","),
            widgets.join(","),
            on(self.wallpaper),
        ));
        let permissions: Vec<String> = PERMISSIONS.iter().zip(self.permissions).map(|(p, c)| format!("{}:{}", p.0, PERMISSION_CHOICES[usize::from(c).min(2)].to_lowercase())).collect();
        text.push_str(&format!(
            "hardware_accel={}\nsmooth_scroll={}\nblock_autoplay={}\nzoom={}\nask_download={}\necho_cancel={}\nnoise_suppress={}\nauto_gain={}\npermissions={}\ntemperature={}\n",
            on(self.hardware_accel),
            on(self.smooth_scroll),
            on(self.block_autoplay),
            self.zoom,
            on(self.ask_download),
            on(self.echo_cancel),
            on(self.noise_suppress),
            on(self.auto_gain),
            permissions.join(","),
            if self.fahrenheit { "f" } else { "c" },
        ));
        text
    }

    pub fn apply(&self) {
        let [r, g, b] = self.accent;
        let [r2, g2, b2] = self.gradient.unwrap_or(self.accent);
        CURRENT_SEARCH.store(self.search, Ordering::Relaxed);
        CURRENT_BASE.store(self.base, Ordering::Relaxed);
        CURRENT_ACCENT.store(u32::from_be_bytes([0, r, g, b]), Ordering::Relaxed);
        CURRENT_GRADIENT.store(u32::from_be_bytes([0, r2, g2, b2]), Ordering::Relaxed);
        CURRENT_RADIUS.store(self.radius, Ordering::Relaxed);
        CURRENT_DENSITY.store(self.density, Ordering::Relaxed);
        CURRENT_WIDGETS.store(self.widgets, Ordering::Relaxed);
        CURRENT_FAHRENHEIT.store(u8::from(self.fahrenheit), Ordering::Relaxed);
        CURRENT_WALLPAPER.store(u8::from(self.wallpaper), Ordering::Relaxed);
    }

    pub fn layout(&self, module: crate::modules::Module) -> Layout {
        self.layouts[module.index()]
    }

    /// The engine's start flags; they only change when Ferrite restarts.
    pub fn engine_args(&self) -> String {
        // Replaces wry's default flags, which would turn the engine's SmartScreen protection off.
        let mut args = String::from("--disable-features=msWebOOUI,msPdfOOUI");
        if !self.hardware_accel {
            args.push_str(" --disable-gpu --disable-gpu-compositing");
        }
        if !self.smooth_scroll {
            args.push_str(" --disable-smooth-scrolling");
        }
        if self.block_autoplay {
            args.push_str(" --autoplay-policy=user-gesture-required");
        }
        args
    }

    /// The look-and-feel part of the settings as a theme file anyone can share.
    pub fn export_theme(&self) -> String {
        let mut theme = Map::new();
        theme.insert("ferrite_theme".into(), Value::from(1));
        for (key, value) in self.render().lines().filter_map(|line| line.split_once('=')) {
            if THEME_KEYS.contains(&key) {
                theme.insert(key.into(), Value::from(value));
            }
        }
        serde_json::to_string_pretty(&Value::Object(theme)).unwrap_or_default()
    }

    /// Applies a theme file over these settings. Only look-and-feel keys are read, and each is validated.
    pub fn import_theme(&self, text: &str) -> Result<Self, String> {
        let document: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| "this isn't a theme file".to_string())?;
        let theme = document.as_object().filter(|t| t.get("ferrite_theme").and_then(Value::as_u64) == Some(1)).ok_or("this isn't a Ferrite theme file")?;
        let mut lines = String::new();
        for key in THEME_KEYS {
            // A line break inside a value could smuggle in other settings, so such values are refused.
            if let Some(value) = theme.get(key).and_then(Value::as_str).filter(|v| !v.contains(['\n', '\r'])) {
                lines.push_str(&format!("{key}={value}\n"));
            }
        }
        if lines.is_empty() {
            return Err("this theme file has no settings in it".into());
        }
        Ok(self.parse_onto(&lines))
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
            let mut toolbar = TOOLS.map(|t| (t.0, true));
            toolbar[11].1 = false;
            toolbar.swap(0, 6);
            toolbar[2].1 = false;
            let mut layouts = [Layout::Floating; 6];
            layouts[2] = Layout::Docked;
            layouts[4] = Layout::Page;
            let settings = Settings {
                base: 3,
                accent: [1, 171, 255],
                side_tabs: true,
                ad_blocker: false,
                history_days,
                search: 5,
                sleep_tabs: false,
                preload: true,
                auto_update: false,
                gradient: Some([200, 10, 90]),
                density: 2,
                radius: 0,
                panel_opacity: 70,
                panel_blur: false,
                layouts,
                toolbar,
                widgets: 0b111_0001,
                wallpaper: true,
                hardware_accel: false,
                smooth_scroll: false,
                block_autoplay: true,
                zoom: 125,
                ask_download: true,
                echo_cancel: false,
                noise_suppress: false,
                auto_gain: false,
                permissions: [1, 2, 0, 2],
                fahrenheit: true,
            };
            assert_eq!(Settings::parse(&settings.render()), settings);
        }
    }

    #[test]
    fn the_start_page_choice_is_read_safely() {
        let choice = parse_start_choice("w=clock&w=weather&w=rocket&city=S%C3%A3o+Paulo&unit=f");
        assert_eq!(choice, StartChoice { widgets: 0b100_0001, city: "S\u{e3}o Paulo".into(), fahrenheit: true });
        assert_eq!(parse_start_choice("city=%0Aevil%&unit=c"), StartChoice { widgets: 0, city: "evil%".into(), fahrenheit: false });
        assert_eq!(parse_start_choice(""), StartChoice { widgets: 0, city: String::new(), fahrenheit: false });
    }

    #[test]
    fn a_toolbar_lists_every_button_once() {
        let order = "passwords,settings,-extensions,groups,downloads,history,bookmarks";
        assert_eq!(parse_toolbar(order).unwrap()[0], (Tool::Passwords, true));
        assert_eq!(parse_toolbar(order).unwrap()[2], (Tool::Extensions, false));
        assert!(parse_toolbar("history,history,downloads,groups,extensions,settings,passwords").is_none());
        // A file from before a button existed gets it at the end, as it first shows.
        let older = parse_toolbar("history,downloads").unwrap();
        assert_eq!(older[0], (Tool::History, true));
        assert_eq!(older[TOOL_COUNT - 1], (Tool::CopyLink, false));
        assert!(older.iter().any(|&t| t == (Tool::Bookmarks, true)));
        assert!(parse_toolbar("history,downloads,groups,extensions,settings,passwords,bookmarks,rocket").is_none());
        assert_eq!(parse_widgets(""), Some(0));
        assert_eq!(parse_widgets("clock,shortcuts"), Some(0b10_0001));
        assert_eq!(parse_widgets("clock,weather"), Some(0b100_0001));
        assert_eq!(parse_widgets("clock,horoscope"), None);
    }

    #[test]
    fn themes_carry_only_the_look_and_refuse_smuggled_settings() {
        let mine = Settings { ad_blocker: false, search: 4, accent: [10, 20, 30], ..Settings::default() };
        let shared = Settings { base: 2, accent: [200, 100, 0], gradient: Some([0, 90, 200]), radius: 14, density: 0, ..Settings::default() };
        let imported = mine.import_theme(&shared.export_theme()).unwrap();
        assert_eq!((imported.base, imported.accent, imported.gradient, imported.radius, imported.density), (2, [200, 100, 0], Some([0, 90, 200]), 14, 0));
        assert_eq!((imported.ad_blocker, imported.search), (false, 4), "privacy and search choices stay mine");
        let sneaky = r#"{"ferrite_theme":1,"base":"1\nad_blocker=on","search":"2","radius":"99"}"#;
        let result = mine.import_theme(sneaky);
        assert!(result.is_err() || result.as_ref().is_ok_and(|s| !s.ad_blocker && s.search == 4 && s.radius == 8 && s.base == 0));
        assert!(mine.import_theme("not json").is_err());
        assert!(mine.import_theme(r#"{"base":"1"}"#).is_err());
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

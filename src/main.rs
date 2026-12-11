#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adblock;
mod bookmarks_page;
mod changelog;
mod dialogs;
mod downloads;
mod extensions;
mod groups;
mod history;
mod icons;
mod importer;
mod install;
mod instance;
mod logo;
mod media;
mod menu;
mod modules;
mod password_import;
mod passwords;
mod profiles;
mod saved;
mod settings;
mod settings_ui;
mod update;
mod weather;

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    fs::{self, File},
    path::PathBuf,
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Key, Modifiers, Pos2, Rect, Role, Sense, Stroke, Vec2, ViewportCommand,
    WidgetInfo, pos2, vec2, viewport::ResizeDirection,
};
use downloads::{Download, State as DownloadState};
use history::{History, Suggestion};
use modules::Module;
use passwords::{PROTON_PASS, UBLOCK_LITE};
use saved::Entry;
use settings::{Settings, palette, search_engine};
use settings_ui::SettingsTab;
use webview2_com::{
    AcceleratorKeyPressedEventHandler, BrowserExtensionEnableCompletedHandler, CapturePreviewCompletedHandler,
    ClearBrowsingDataCompletedHandler,
    FocusChangedEventHandler,
    ContainsFullScreenElementChangedEventHandler, DownloadStartingEventHandler, FaviconChangedEventHandler,
    GetFaviconCompletedHandler, HistoryChangedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY, COREWEBVIEW2_BROWSING_DATA_KINDS_DOWNLOAD_HISTORY,
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        COREWEBVIEW2_PERMISSION_KIND_CAMERA, COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION, COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS, COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
        COREWEBVIEW2_PERMISSION_STATE_DENY,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED, COREWEBVIEW2_WEB_RESOURCE_CONTEXT,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
        COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL, ICoreWebView2_3, ICoreWebView2_4, ICoreWebView2_8, ICoreWebView2_13, ICoreWebView2_15, ICoreWebView2_19,
        ICoreWebView2_22, ICoreWebView2BrowserExtension, ICoreWebView2Profile2, ICoreWebView2Profile3, ICoreWebView2Profile7,
        COREWEBVIEW2_TRACKING_PREVENTION_LEVEL, COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED, COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT,
    },
    PermissionRequestedEventHandler, ProcessFailedEventHandler, ProfileAddBrowserExtensionCompletedHandler, TrySuspendCompletedHandler,
    ProfileGetBrowserExtensionsCompletedHandler,
    SourceChangedEventHandler, WebResourceRequestedEventHandler, WindowCloseRequestedEventHandler,
    take_pwstr,
};
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::Dwm::{
            DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmExtendFrameIntoClientArea,
            DwmSetWindowAttribute,
        },
        System::Com::{IStream, STREAM_SEEK_SET},
        UI::{
            Controls::MARGINS,
            Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT, VK_TAB},
            Shell::SHCreateMemStream,
            WindowsAndMessaging::{
                GetForegroundWindow, SPI_GETCLIENTAREAANIMATION, SPI_GETSCREENREADER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
                SystemParametersInfoW,
            },
        },
    },
    core::{BOOL, HSTRING, Interface, PWSTR, w},
};
use wry::{
    NewWindowResponse, PageLoadEvent, Rect as WebRect, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, WebViewExtWindows,
    dpi::{PhysicalPosition, PhysicalSize},
    http::{Response, header::CONTENT_TYPE},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
};

const APP_NAME: &str = "Ferrite";
const HOME_SCHEME: &str = "ferrite-home";
const HOME: &str = "https://ferrite-home.localhost/";
/// Where the start page's Customize form goes; Ferrite reads it instead of loading it.
const START_CHOICE: &str = "https://ferrite-home.localhost/customize?";
const START_PAGE: &str = include_str!("start.html");
const WHATS_NEW: &str = "https://ferrite-home.localhost/whats-new";
// Any secure form target, because search engines may redirect to a regional or consent page.
// Only Ferrite's own clock script and its own pictures (site icons, the wallpaper) may load.
const HOME_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; script-src 'self'; form-action https:";
const CLOCK_SCRIPT: &str = "const t=document.getElementById('time'),g=document.getElementById('greeting');function tick(){const d=new Date(),h=d.getHours();t.textContent=d.toLocaleTimeString([],{hour:'numeric',minute:'2-digit'});g.textContent=h<5?'Good night':h<12?'Good morning':h<18?'Good afternoon':'Good evening'}tick();setInterval(tick,10000);";
const MAX_WALLPAPER: u64 = 15 * 1024 * 1024;
const PRELOAD_SCRIPT: &str = include_str!("preload.js");
const SLEEP_AFTER: Duration = Duration::from_secs(60);
const SHOT_ENGINE_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,CalculateNativeWinOcclusion";

const CLOSE_RED: Color32 = Color32::from_rgb(196, 43, 28);
const CAPTION_WIDTH: f32 = 46.0;
const RESIZE_EDGE: f32 = 5.0;
const PANEL_SIZE: Vec2 = vec2(380.0, 600.0);
const MIN_DRAG_GAP: f32 = 44.0;
const INTRO_SECONDS: f32 = 0.6;
const SIDE_TABS_WIDTH: f32 = 224.0;
const VK_COMMA: u32 = 0xBC;
const SUGGESTIONS: usize = 6;
const SUGGESTION_ROW: f32 = 36.0;

fn main() -> eframe::Result {
    let (mut shot_path, mut start_url, mut uninstall) = (None, None, false);
    let (mut apply_update, mut relaunch, mut restarted) = (false, false, false);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--screenshot" {
            let Some(path) = args.next() else {
                eprintln!("--screenshot needs a file path");
                std::process::exit(2);
            };
            shot_path = Some(PathBuf::from(path));
        } else if arg == "--uninstall" {
            uninstall = true;
        } else if arg == update::APPLY_ARG {
            apply_update = true;
        } else if arg == update::RELAUNCH_ARG {
            relaunch = true;
        } else if arg == profiles::PROFILE_ARG {
            match args.next().filter(|name| profiles::valid_name(name)) {
                Some(name) => drop(PROFILE.set(name)),
                None => {
                    eprintln!("{} needs a profile name", profiles::PROFILE_ARG);
                    std::process::exit(2);
                }
            }
        } else if arg == profiles::RESTARTED_ARG {
            restarted = true;
        } else {
            start_url = Some(to_url(&arg));
        }
    }
    if apply_update {
        update::finish(&base_folder(), relaunch);
        return Ok(());
    }
    if restarted {
        profiles::wait_for_exit(&data_folder());
    }
    if uninstall || (shot_path.is_none() && install::is_setup_program()) {
        return install::run_setup(uninstall);
    }
    if shot_path.is_none() && instance::send(&instance::pipe_name(&data_folder()), start_url.as_deref().unwrap_or("")) {
        return Ok(());
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_decorations(false)
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([640.0, 360.0])
        // Picks a graphics setup that also suits the see-through floating panel; every pixel here is still painted solid.
        .with_transparent(true)
        .with_icon(std::sync::Arc::new(egui::IconData { rgba: logo::logo_rgba(64), width: 64, height: 64 }));
    if shot_path.is_some() {
        viewport = viewport
            .with_active(false)
            .with_window_level(egui::WindowLevel::AlwaysOnBottom);
        // A page that never answers must not leave a check hanging.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(90));
            std::process::exit(1);
        });
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(Browser::new(&cc.egui_ctx, start_url, shot_path)))),
    )
}

/// The profile this window runs as; empty for the default one, whose data stays where it always was.
static PROFILE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn profile_name() -> &'static str {
    PROFILE.get().map_or("", String::as_str)
}

fn base_folder() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join(APP_NAME)
}

fn data_folder() -> PathBuf {
    profiles::folder(&base_folder(), profile_name())
}

/// Turns what was typed into the address bar into a web address or a search.
fn to_url(input: &str) -> String {
    let text = input.trim();
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return text.to_string();
    }
    let host = text.split(['/', '?', '#']).next().unwrap_or("");
    let (name, port) = host.rsplit_once(':').unwrap_or((host, ""));
    let port_ok = port.is_empty() || port.parse::<u16>().is_ok();
    let local = name.eq_ignore_ascii_case("localhost") || name.parse::<std::net::Ipv4Addr>().is_ok();
    // shortcut: any dotted name with a letters-only ending counts as a site, a public suffix list would be stricter.
    let domain = name.rsplit_once('.').is_some_and(|(rest, tld)| {
        !rest.is_empty()
            && tld.chars().count() >= 2
            && tld.chars().all(char::is_alphabetic)
            && name.split('.').all(|part| !part.is_empty())
            && name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '.')
    });
    if !text.contains(char::is_whitespace) && port_ok && (local || domain) {
        return format!("{}{text}", if local { "http://" } else { "https://" });
    }
    let query: String = text
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("{}{query}", search_engine().prefix())
}

/// Web pages may only lead to web pages, never to local files or other apps.
fn allowed(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    ["http://", "https://", "about:", "blob:"].iter().any(|p| lower.starts_with(p)) || PROTON_PASS.owns(url) || extensions::is_extension_page(url)
}

fn shown_url(url: &str) -> &str {
    if url.starts_with(HOME) { "" } else { url }
}

fn accelerator(key: u32, ctrl: bool, shift: bool, alt: bool) -> Option<Command> {
    if !ctrl || alt {
        return None;
    }
    match (key, shift) {
        (k, false) if k == 'T' as u32 => Some(Command::NewTab),
        (k, false) if k == 'W' as u32 => Some(Command::CloseTab),
        (k, false) if k == 'L' as u32 => Some(Command::FocusAddress),
        (k, false) if k == VK_TAB.0 as u32 => Some(Command::NextTab),
        (k, true) if k == VK_TAB.0 as u32 => Some(Command::PrevTab),
        (k, true) if k == 'X' as u32 => Some(Command::Passwords),
        (k, true) if k == 'T' as u32 => Some(Command::ReopenTab),
        (k, false) if k == 'D' as u32 => Some(Command::Bookmark),
        (VK_COMMA, false) => Some(Command::Settings),
        (k, false) if k == 'H' as u32 => Some(Command::History),
        (k, false) if k == 'J' as u32 => Some(Command::Downloads),
        (k, true) if k == 'O' as u32 => Some(Command::Bookmarks),
        (k, true) if k == 'G' as u32 => Some(Command::Groups),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum Command {
    NewTab,
    CloseTab,
    NextTab,
    PrevTab,
    FocusAddress,
    Reload,
    Back,
    Forward,
    Passwords,
    ReopenTab,
    Bookmark,
    Settings,
    History,
    Downloads,
    Bookmarks,
    Groups,
}

#[derive(Clone, Copy)]
enum DownloadAction {
    Pause,
    Resume,
    Cancel,
    Open,
    Show,
    Remove,
}

enum Msg {
    Title(u64, String),
    Loading(u64, bool),
    History(u64),
    OpenTab(String),
    Command(Command),
    Preview(Option<Vec<u8>>),
    WindowPicture(std::sync::Arc<egui::ColorImage>),
    PassFound(bool),
    PassUnpacked(Result<PathBuf, String>),
    PassAdded(Result<(), String>),
    ClosePanel { refocus_page: bool },
    Fullscreen(u64, bool),
    Crashed(u64),
    HistoryCleaned(bool),
    FiltersReady(Result<Vec<u8>, String>),
    BlockerFound(bool),
    BlockerUnpacked(Result<PathBuf, String>),
    BlockerAdded(Result<(), String>),
    Incoming(String),
    Imported(Result<(String, importer::Imported), String>),
    PasswordProbe(String),
    SourcesFound(Vec<importer::Source>),
    Update(update::Status),
    Icon(String, egui::TextureHandle),
    ExtensionsChanged,
    /// A page in split view took keyboard focus.
    Focused(u64),
    ExtensionUnpacked(Result<PathBuf, String>),
    ExtensionAdded(Result<String, String>),
    WeatherPlace(Result<weather::Place, String>),
    WeatherReady,
    /// The start page's Customize form, as its query.
    StartChoice(String),
    /// Shows an extension's popup in the panel beside the toolbar.
    OpenPopup(String),
}

/// What the rename bar is renaming.
#[derive(Clone, PartialEq)]
enum Rename {
    Bookmark(String),
    Group(u64),
}

/// Converted logins waiting for Proton Pass's import screen to be ready.
struct PendingPasswords {
    tab: u64,
    payload: String,
    count: usize,
    skipped: usize,
    started: Instant,
    probed: Instant,
}

enum PassState {
    Checking,
    Missing,
    Installing,
    Ready,
    Failed(String),
}

#[derive(Clone)]
struct Bus {
    tx: mpsc::Sender<Msg>,
    ctx: egui::Context,
}

impl Bus {
    fn send(&self, msg: Msg) {
        let _ = self.tx.send(msg);
        self.ctx.request_repaint();
    }
}

#[derive(Clone, PartialEq)]
enum UpdateBanner {
    /// This version is new since Ferrite last ran.
    Updated,
    /// A newer version is downloaded and checked, waiting to install.
    Ready(String),
}

/// What happened in the whole tab strip this frame, applied once it is drawn.
#[derive(Default)]
struct StripClicks {
    select: Option<usize>,
    close: Option<usize>,
    tab_action: Option<(usize, groups::TabAction)>,
    group_action: Option<(u64, groups::GroupAction)>,
    drag_started: Option<usize>,
    slots: Vec<(Rect, groups::DropTarget)>,
}

impl StripClicks {
    fn note(&mut self, index: usize, tab: TabClicks) {
        if tab.selected || tab.drag_started {
            self.select = Some(index);
        }
        if tab.close {
            self.close = Some(index);
        }
        if tab.drag_started {
            self.drag_started = Some(index);
        }
        self.tab_action = tab.action.map(|action| (index, action)).or(self.tab_action);
    }
}

/// What happened to one tab in the tab strip this frame.
struct TabClicks {
    selected: bool,
    close: bool,
    action: Option<groups::TabAction>,
    drag_started: bool,
}

struct Tab {
    id: u64,
    // Restored tabs stay empty until first opened, so a big session costs no memory at start.
    view: Option<WebView>,
    title: String,
    url: String,
    loading: bool,
    can_back: bool,
    can_forward: bool,
    crashed_at: Option<Instant>,
    // The address last written to history, so a reload or title change isn't a new visit.
    recorded: String,
    hidden_since: Option<Instant>,
    asleep: bool,
    preload_added: bool,
    group: Option<u64>,
    /// Whether its page is on screen right now; kept in step by `sync_views`.
    shown: bool,
    /// Whether its page sends each request to Ferrite's own ad filter; kept in step by `sync_request_filter`.
    filtered: bool,
}

impl Tab {
    fn refresh_history(&mut self) {
        let Some(view) = &self.view else { return };
        if let Ok(url) = view.url() {
            self.url = url;
        }
        let (mut back, mut forward) = (BOOL(0), BOOL(0));
        let engine = view.webview();
        unsafe {
            let _ = engine.CanGoBack(&mut back);
            let _ = engine.CanGoForward(&mut forward);
        }
        self.can_back = back.as_bool();
        self.can_forward = forward.as_bool();
    }
}

struct Shot {
    path: PathBuf,
    frames: u32,
    asked: bool,
    preview: Option<Vec<u8>>,
}

struct Browser {
    bus: Bus,
    rx: mpsc::Receiver<Msg>,
    context: WebContext,
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    address: String,
    focus_address: bool,
    editing: bool,
    page_px: WebRect,
    page_key: Vec<(u64, [i32; 4])>,
    page_rect: Rect,
    start_url: Option<String>,
    shot: Option<Shot>,
    error: Option<String>,
    title: String,
    extensions: PathBuf,
    pass: PassState,
    panel: Option<WebView>,
    panel_closed_at: f64,
    show_banner: bool,
    ppp: f32,
    hwnd: Option<HWND>,
    was_foreground: bool,
    data: PathBuf,
    session_lock: Option<File>,
    session_dirty: bool,
    session_saved_at: f64,
    bookmarks: Vec<Entry>,
    closed: Vec<Entry>,
    fullscreen: bool,
    intro: Option<Instant>,
    calm_intro: bool,
    settings: Settings,
    settings_dirty: bool,
    page: Option<Module>,
    history: History,
    history_can_save: bool,
    history_dirty: bool,
    history_saved_at: f64,
    history_query: String,
    history_matches: Vec<usize>,
    history_view_stale: bool,
    confirm_clear: bool,
    suggestions: Vec<Suggestion>,
    suggest_index: Option<usize>,
    /// The address field, where the suggestions drop down from.
    address_rect: Rect,
    /// Whether the pointer is over the suggestions, so a click there doesn't close them first.
    suggest_hover: bool,
    suggest_styled: bool,
    suggest_frames: u8,
    downloads: downloads::List,
    downloads_dirty: Rc<Cell<bool>>,
    import_sources: Vec<importer::Source>,
    sources_scanned: bool,
    scanning: bool,
    settings_tab: SettingsTab,
    import_status: Option<String>,
    importing: bool,
    is_default: bool,
    default_error: Option<String>,
    password_import: Option<PendingPasswords>,
    password_status: Option<String>,
    notice: Option<String>,
    ad_blocker: Rc<Cell<bool>>,
    ads_blocked: Rc<Cell<u64>>,
    filters: Rc<RefCell<Option<adblock::Engine>>>,
    filters_started: bool,
    filter_status: Option<Result<(), String>>,
    ublock: Rc<RefCell<Option<ICoreWebView2BrowserExtension>>>,
    ublock_installing: bool,
    ublock_status: Option<Result<(), String>>,
    /// Whether uBlock Origin Lite is installed and on, so Ferrite's own filter can step aside.
    ublock_on: bool,
    /// Set once the profile's extensions have been looked through, so Ferrite's filter doesn't load
    /// at startup only to step aside a moment later for uBlock.
    ublock_checked: bool,
    tracking_level: Option<COREWEBVIEW2_TRACKING_PREVENTION_LEVEL>,
    restore_maximized: bool,
    history_cleaned: Option<bool>,
    cleaned_at: Option<Instant>,
    update_status: update::Status,
    update_allowed: bool,
    update_restart: bool,
    /// The startup note about updates, at the top of the window until dismissed.
    update_banner: Option<UpdateBanner>,
    last_banner: Option<UpdateBanner>,
    icons: HashMap<String, egui::TextureHandle>,
    placeholder: egui::TextureHandle,
    groups: Vec<saved::Group>,
    next_group: u64,
    bookmark_query: String,
    bookmark_selected: HashSet<String>,
    bookmark_undo: Vec<(usize, Entry)>,
    new_folder: String,
    /// The tool shown as a floating panel or sidebar; full pages use `page`.
    open_module: Option<Module>,
    module_query: String,
    /// Whether the floating panel window has been styled, and with blur or not.
    panel_styled: Option<bool>,
    panel_anchor: Option<Pos2>,
    extension_rows: Rc<RefCell<Vec<modules::ExtensionRow>>>,
    look_status: Option<String>,
    panel_frames: u8,
    screen_reader: bool,
    /// The engine's start flags, fixed for the whole run because every tab must share them.
    engine_flags: String,
    media_devices: media::Devices,
    permissions: Rc<Cell<[u8; 4]>>,
    ask_download: Rc<Cell<bool>>,
    owner: Rc<Cell<isize>>,
    relaunch: bool,
    renaming: Option<(Rename, String)>,
    /// The tab being dragged in the tab strip and where on it the pointer took hold.
    tab_drag: Option<(u64, Vec2)>,
    /// When the Copy link button last copied, so it can show a tick for a moment.
    copied_at: Option<Instant>,
    /// Tabs shown side by side, by id; two to four, or none.
    split: Vec<u64>,
    profile_names: Vec<String>,
    new_profile: String,
    profile_status: Option<String>,
    confirm_delete: Option<String>,
    weather_city: String,
    weather_status: Option<String>,
    weather_busy: bool,
    weather_at: Option<Instant>,
    microphones: Vec<String>,
    speakers: Vec<String>,
    devices_listed: bool,
    extension_status: Option<String>,
    extension_busy: bool,
}

impl Browser {
    fn new(ctx: &egui::Context, start_url: Option<String>, shot: Option<PathBuf>) -> Self {
        let (tx, rx) = mpsc::channel();
        // A check runs with other engine flags, and the engine refuses to share a profile across flags.
        let profile = if shot.is_some() { "ScreenshotProfile" } else { "Profile" };
        let data = data_folder();
        let bus = Bus { tx, ctx: ctx.clone() };
        let extensions = data.join("Extensions");
        // A check must never see or change the person's own tabs and bookmarks.
        let session_lock = if shot.is_none() { saved::lock(&data.join("Session.lock")) } else { None };
        if session_lock.is_some() {
            passwords::apply_update(&PROTON_PASS, &extensions);
            passwords::apply_update(&UBLOCK_LITE, &extensions);
            let incoming = bus.clone();
            instance::serve(&instance::pipe_name(&data), move |text| incoming.send(Msg::Incoming(text)));
        }
        // Only the window that owns the session reads and writes these.
        let (history, history_can_save) = match session_lock.as_ref().map(|_| History::load(&data.join("History.txt"))) {
            Some(Ok(history)) => (history, true),
            _ => (History::default(), false),
        };
        let saved_downloads = if session_lock.is_some() {
            downloads::parse(&fs::read_to_string(data.join("Downloads.txt")).unwrap_or_default())
        } else {
            Vec::new()
        };
        let bookmarks = if shot.is_none() { saved::read(&data.join("Bookmarks.txt")).unwrap_or_default() } else { Vec::new() };
        let intro = shot.is_none().then(Instant::now);
        let updated = shot.is_none() && changelog::updated_from(&data).is_some();
        let settings = if shot.is_none() {
            Settings::parse(&fs::read_to_string(data.join("Settings.txt")).unwrap_or_default())
        } else {
            Settings::default()
        };
        settings.apply();
        load_fonts(ctx);
        apply_theme(ctx);
        if !animations_enabled() {
            ctx.all_styles_mut(|style| style.animation_time = 0.0);
        }
        // Updates are fetched and installed by the default profile only; every profile runs the same program.
        let update_allowed = session_lock.is_some() && shot.is_none() && install::is_installed() && profile_name().is_empty();
        let engine_flags = if shot.is_some() { SHOT_ENGINE_ARGS.to_string() } else { settings.engine_args() };
        let media_devices = media::Devices::load(&data);
        let weather_city = weather::load_place(&data).map(|p| p.name).unwrap_or_default();
        Self {
            bus,
            rx,
            context: WebContext::new(Some(data.join(profile))),
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            address: String::new(),
            focus_address: false,
            editing: false,
            page_px: web_rect(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0)), 1.0),
            page_key: Vec::new(),
            page_rect: Rect::NOTHING,
            start_url,
            shot: shot.map(|path| Shot { path, frames: 0, asked: false, preview: None }),
            error: None,
            title: String::new(),
            extensions,
            pass: PassState::Checking,
            panel: None,
            panel_closed_at: f64::NEG_INFINITY,
            show_banner: false,
            ppp: 1.0,
            hwnd: None,
            was_foreground: true,
            data,
            session_lock,
            session_dirty: false,
            session_saved_at: 0.0,
            bookmarks,
            closed: Vec::new(),
            fullscreen: false,
            intro,
            calm_intro: !animations_enabled(),
            settings,
            settings_dirty: false,
            page: None,
            history,
            history_can_save,
            history_dirty: false,
            history_saved_at: 0.0,
            history_query: String::new(),
            history_matches: Vec::new(),
            history_view_stale: true,
            confirm_clear: false,
            suggestions: Vec::new(),
            suggest_index: None,
            address_rect: Rect::NOTHING,
            suggest_hover: false,
            suggest_styled: false,
            suggest_frames: 0,
            downloads: Rc::new(RefCell::new(saved_downloads)),
            downloads_dirty: Rc::new(Cell::new(false)),
            import_sources: Vec::new(),
            sources_scanned: false,
            scanning: false,
            settings_tab: SettingsTab::Appearance,
            import_status: None,
            importing: false,
            is_default: false,
            default_error: None,
            password_import: None,
            password_status: None,
            notice: None,
            ad_blocker: Rc::new(Cell::new(settings.ad_blocker)),
            ads_blocked: Rc::new(Cell::new(0)),
            filters: Rc::new(RefCell::new(None)),
            filters_started: false,
            filter_status: None,
            ublock: Rc::new(RefCell::new(None)),
            ublock_installing: false,
            ublock_status: None,
            ublock_on: false,
            ublock_checked: false,
            tracking_level: None,
            restore_maximized: false,
            history_cleaned: None,
            cleaned_at: None,
            update_status: update::Status::Idle,
            update_allowed,
            update_restart: false,
            last_banner: None,
            update_banner: updated.then_some(UpdateBanner::Updated),
            icons: HashMap::new(),
            placeholder: ctx.load_texture("placeholder-icon", icons::placeholder(), egui::TextureOptions::LINEAR),
            groups: Vec::new(),
            next_group: 1,
            bookmark_query: String::new(),
            bookmark_selected: HashSet::new(),
            bookmark_undo: Vec::new(),
            new_folder: String::new(),
            open_module: None,
            module_query: String::new(),
            panel_styled: None,
            panel_anchor: None,
            extension_rows: Rc::new(RefCell::new(Vec::new())),
            look_status: None,
            panel_frames: 0,
            screen_reader: screen_reader_running(),
            engine_flags,
            media_devices,
            permissions: Rc::new(Cell::new(settings.permissions)),
            ask_download: Rc::new(Cell::new(settings.ask_download)),
            owner: Rc::new(Cell::new(0)),
            relaunch: false,
            renaming: None,
            tab_drag: None,
            copied_at: None,
            split: Vec::new(),
            profile_names: Vec::new(),
            new_profile: String::new(),
            profile_status: None,
            confirm_delete: None,
            weather_city,
            weather_status: None,
            weather_busy: false,
            weather_at: None,
            microphones: Vec::new(),
            speakers: Vec::new(),
            devices_listed: false,
            extension_status: None,
            extension_busy: false,
        }
    }

    /// Reloads open start and What's new pages, so a new look or widget shows at once.
    fn reload_start_pages(&self) {
        for view in self.tabs.iter().filter(|t| t.url.starts_with(HOME)).filter_map(|t| t.view.as_ref()) {
            let _ = view.reload();
        }
    }

    /// Shows saved icons for restored tabs and bookmarks at once; the pages refresh them as they load.
    fn load_icons(&self) {
        if self.session_lock.is_none() || self.shot.is_some() {
            return;
        }
        let urls = self.tabs.iter().map(|t| &t.url).chain(self.bookmarks.iter().map(|b| &b.url));
        let keep: HashSet<String> = urls.filter_map(|url| icons::key(url)).collect();
        let (bus, folder) = (self.bus.clone(), self.data.join("Icons"));
        std::thread::spawn(move || icons::load_saved(&folder, &keep, &bus));
    }

    fn icon(&self, url: &str) -> Option<&egui::TextureHandle> {
        self.icons.get(&icons::key(url)?)
    }

    /// Clears the dot on start pages that are already open.
    fn changelog_opened(&self) {
        if self.shot.is_some() {
            return;
        }
        changelog::mark_seen(&self.data);
        self.reload_start_pages();
    }

    /// Copies a picture the person chose as the new tab background, after checking it is one.
    fn choose_wallpaper(&mut self) -> Result<(), String> {
        let Some(path) = dialogs::open(self.hwnd, "Choose a new tab wallpaper", ("Pictures", "*.png;*.jpg;*.jpeg;*.webp;*.gif")) else { return Ok(()) };
        let size = fs::metadata(&path).map_err(|_| "the picture could not be opened".to_string())?.len();
        if size > MAX_WALLPAPER {
            return Err("that picture is larger than 15 MB".into());
        }
        let bytes = fs::read(&path).map_err(|_| "the picture could not be read".to_string())?;
        picture_type(&bytes).ok_or("that file isn't a PNG, JPEG, WebP or GIF picture")?;
        saved::write_text(&self.data.join("Wallpaper.img"), &bytes).map_err(|e| e.to_string())?;
        let mut chosen = self.settings;
        chosen.wallpaper = true;
        let ctx = self.bus.ctx.clone();
        self.commit_settings(chosen, &ctx);
        self.reload_start_pages();
        Ok(())
    }

    fn remove_wallpaper(&mut self) {
        let _ = fs::remove_file(self.data.join("Wallpaper.img"));
        let mut chosen = self.settings;
        chosen.wallpaper = false;
        let ctx = self.bus.ctx.clone();
        self.commit_settings(chosen, &ctx);
    }

    fn export_theme(&self) -> Result<bool, String> {
        let Some(path) = dialogs::save(self.hwnd, "Export theme", ("Ferrite theme", "*.json"), "Ferrite theme.json", "json") else { return Ok(false) };
        fs::write(path, self.settings.export_theme()).map(|()| true).map_err(|_| "the theme file could not be saved".into())
    }

    fn import_theme(&mut self) -> Result<bool, String> {
        let Some(path) = dialogs::open(self.hwnd, "Import theme", ("Ferrite theme", "*.json")) else { return Ok(false) };
        if fs::metadata(&path).map_or(true, |m| m.len() > 64 * 1024) {
            return Err("that file is too large to be a theme".into());
        }
        let text = fs::read_to_string(&path).map_err(|_| "the theme file could not be read".to_string())?;
        let chosen = self.settings.import_theme(&text)?;
        let ctx = self.bus.ctx.clone();
        self.commit_settings(chosen, &ctx);
        Ok(true)
    }

    fn view(&self) -> Option<&WebView> {
        self.tabs.get(self.active)?.view.as_ref()
    }

    fn open_tab(&mut self, window: &impl HasWindowHandle, url: &str) {
        self.close_page();
        let id = self.next_id;
        self.next_id += 1;
        match self.build_view(window, id, url) {
            Ok(view) => {
                self.close_panel();
                self.leave_fullscreen();
                self.tabs.push(Tab {
                    id,
                    view: Some(view),
                    title: "New Tab".into(),
                    url: url.into(),
                    loading: true,
                    can_back: false,
                    can_forward: false,
                    crashed_at: None,
                    recorded: String::new(),
                    hidden_since: None,
                    asleep: false,
                    preload_added: false,
                    group: None,
                    shown: true,
                    filtered: false,
                });
                self.active = self.tabs.len() - 1;
                self.error = None;
                self.session_dirty = true;
            }
            Err(e) => self.error = Some(engine_error(&e)),
        }
    }

    fn restore_tabs(&mut self, frame: &eframe::Frame) {
        let session = if self.session_lock.is_some() { saved::read_session(&self.data.join("Session.txt")) } else { saved::Session::default() };
        let (active, groups) = (session.active, session.groups);
        for (entry, group) in session.tabs.into_iter().filter(|(e, _)| allowed(&e.url)) {
            let id = self.next_id;
            self.next_id += 1;
            self.tabs.push(Tab {
                group: group.filter(|g| groups.iter().any(|known| known.id == *g)),
                id,
                view: None,
                title: entry.title,
                recorded: entry.url.clone(),
                hidden_since: None,
                asleep: false,
                preload_added: false,
                url: entry.url,
                loading: false,
                can_back: false,
                can_forward: false,
                crashed_at: None,
                shown: false,
                filtered: false,
            });
        }
        self.next_group = groups.iter().map(|g| g.id + 1).max().unwrap_or(1);
        self.groups = groups;
        self.prune_groups();
        self.active = active.min(self.tabs.len().saturating_sub(1));
        match self.start_url.take() {
            Some(url) => self.open_tab(frame, &url),
            None if self.tabs.is_empty() => self.open_tab(frame, HOME),
            None => self.wake(frame, self.active),
        }
    }

    fn wake(&mut self, window: &impl HasWindowHandle, index: usize) {
        if self.tabs[index].view.is_some() {
            return;
        }
        let (id, url) = (self.tabs[index].id, self.tabs[index].url.clone());
        match self.build_view(window, id, &url) {
            Ok(view) => {
                self.tabs[index].view = Some(view);
                self.tabs[index].filtered = false;
                self.tabs[index].loading = true;
                self.tabs[index].shown = self.intro.is_none();
            }
            Err(e) => self.error = Some(engine_error(&e)),
        }
    }

    fn save_session(&mut self) {
        self.session_dirty = false;
        if self.session_lock.is_none() {
            return;
        }
        let tabs: Vec<(Entry, Option<u64>)> =
            self.tabs.iter().map(|t| (Entry::new(t.url.clone(), t.title.clone()), t.group)).collect();
        if let Err(e) = saved::write_session(&self.data.join("Session.txt"), self.active, &tabs, &self.groups) {
            eprintln!("could not save the open tabs: {e}");
        }
        if self.downloads_dirty.replace(false)
            && let Err(e) = saved::write_text(&self.data.join("Downloads.txt"), downloads::render(&self.downloads.borrow()))
        {
            eprintln!("could not save the downloads list: {e}");
        }
    }

    fn save_history(&mut self) {
        self.history_dirty = false;
        // "This session" keeps history in memory only, so nothing is left after closing or a crash.
        let text = if self.settings.history_days == Some(0) { String::new() } else { self.history.render() };
        if self.history_can_save
            && let Err(e) = saved::write_text(&self.data.join("History.txt"), text)
        {
            eprintln!("could not save the history: {e}");
        }
    }

    /// Notes the tab's page in history once per address.
    fn note_visit(&mut self, id: u64) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else { return };
        if tab.url == tab.recorded {
            return;
        }
        tab.recorded = tab.url.clone();
        let (url, title) = (tab.url.clone(), tab.title.clone());
        if self.session_lock.is_some() && history::worth_keeping(&url) {
            self.history.record(&url, &title, downloads::now());
            self.history_dirty = true;
            self.history_view_stale = true;
        }
    }

    fn update_suggestions(&mut self) {
        self.suggestions = self.history.suggest(&self.address, &self.bookmarks, downloads::now(), SUGGESTIONS);
        self.suggest_index = None;
    }

    fn go_to(&mut self, url: String) {
        self.close_page();
        self.suggestions.clear();
        self.suggest_index = None;
        if let Some(view) = self.view() {
            let _ = view.load_url(&url);
            let _ = view.focus();
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.url = url;
        }
    }

    fn start_import(&mut self, index: usize) {
        let Some(source) = self.import_sources.get(index).cloned() else { return };
        self.importing = true;
        self.import_status = Some(format!("Importing from {}...", source.name));
        let (bus, scratch) = (self.bus.clone(), self.data.join("ImportTemp"));
        std::thread::spawn(move || {
            let result = importer::read(&source, &scratch).map(|data| (source.name.clone(), data));
            bus.send(Msg::Imported(result));
        });
    }

    fn finish_import(&mut self, name: &str, data: importer::Imported) -> String {
        let path = self.data.join("Bookmarks.txt");
        // Read fresh, and leave the file alone if it can't be read.
        let marks = saved::read(&path).ok().map_or(0, |mut list| {
            let added = importer::merge_bookmarks(&mut list, data.bookmarks);
            if saved::write(&path, &list).is_ok() {
                self.bookmarks = list;
                added
            } else {
                0
            }
        });
        let before = self.history.visits.len();
        self.history.merge(data.visits);
        if let Some(days) = self.settings.history_days.filter(|days| *days > 0) {
            self.history.prune(downloads::now().saturating_sub(u64::from(days) * 86_400));
        }
        let visits = self.history.visits.len().saturating_sub(before);
        self.history_dirty = true;
        self.history_view_stale = true;
        let mut status = format!("Imported {marks} bookmarks and {visits} history entries from {name}.");
        if data.history_skipped {
            status.push_str(&format!(" Close {name} and import again to include its history."));
        }
        status
    }

    fn import_passwords(&mut self, frame: &eframe::Frame) {
        if !matches!(self.pass, PassState::Ready) {
            self.password_status = Some("Install Proton Pass first, using the key button.".into());
            return;
        }
        let Some(path) = password_import::pick_file(self.hwnd) else { return };
        let parsed = match password_import::read_file(&path) {
            Ok(parsed) if parsed.logins.is_empty() => {
                self.password_status = Some("No logins with a password were found in that file.".into());
                return;
            }
            Ok(parsed) => parsed,
            Err(e) => {
                self.password_status = Some(format!("That didn't work: {e}."));
                return;
            }
        };
        self.password_status = None;
        let before = self.tabs.len();
        self.open_tab(frame, password_import::IMPORT_PAGE);
        if self.tabs.len() > before {
            let now = Instant::now();
            self.password_import = Some(PendingPasswords {
                tab: self.tabs[self.active].id,
                payload: password_import::to_bitwarden(&parsed.logins),
                count: parsed.logins.len(),
                skipped: parsed.skipped,
                started: now,
                probed: now,
            });
        }
    }

    /// The import tab, but only while it is still Proton Pass's own page.
    fn password_tab(&self, id: u64) -> Option<&WebView> {
        let view = self.tabs.iter().find(|t| t.id == id)?.view.as_ref()?;
        view.url().is_ok_and(|url| PROTON_PASS.owns(&url)).then_some(view)
    }

    fn step_password_import(&mut self, ctx: &egui::Context) {
        let Some(pending) = &mut self.password_import else { return };
        ctx.request_repaint_after(Duration::from_millis(400));
        if pending.started.elapsed() > Duration::from_secs(30) {
            self.password_import = None;
            self.notice = Some("Proton Pass's import screen didn't open. Sign in to Proton Pass, then import the file again.".into());
            return;
        }
        if pending.probed.elapsed() < Duration::from_millis(400) {
            return;
        }
        pending.probed = Instant::now();
        let id = pending.tab;
        let bus = self.bus.clone();
        match self.password_tab(id) {
            Some(view) => drop(view.evaluate_script_with_callback(password_import::PROBE, move |result| bus.send(Msg::PasswordProbe(result)))),
            None if self.tabs.iter().all(|t| t.id != id) => self.password_import = None,
            None => {}
        }
    }

    fn finish_password_import(&mut self, result: &str) {
        if result.trim_matches('"') != "ready" {
            return;
        }
        let Some(pending) = self.password_import.take() else { return };
        let Some(view) = self.password_tab(pending.tab) else { return };
        let sent = view.evaluate_script(&password_import::inject_script(&pending.payload)).is_ok();
        self.notice = Some(if sent {
            let skipped = if pending.skipped > 0 { format!(" {} entries without a password were skipped.", pending.skipped) } else { String::new() };
            format!("{} logins are ready in Proton Pass. Review and confirm there, then delete your original file because it isn't encrypted.{skipped}", pending.count)
        } else {
            "The logins couldn't be passed to Proton Pass. Try the import again.".to_string()
        });
    }

    // Sleeping keeps the page's state, unlike closing it, and it wakes the moment it's shown.
    fn sleep_background_tabs(&mut self, ctx: &egui::Context) {
        let (shown, enabled) = (self.shown_tabs(), self.settings.sleep_tabs);
        let mut waiting = false;
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            let Some(view) = tab.view.as_ref().filter(|_| !shown.contains(&index)) else {
                tab.hidden_since = None;
                tab.asleep = false;
                continue;
            };
            let since = *tab.hidden_since.get_or_insert_with(Instant::now);
            if !enabled || tab.asleep {
                continue;
            }
            let engine = view.webview();
            let mut playing = BOOL(0);
            if let Ok(audio) = engine.cast::<ICoreWebView2_8>() {
                let _ = unsafe { audio.IsDocumentPlayingAudio(&mut playing) };
            }
            if tab.loading || playing.as_bool() || since.elapsed() < SLEEP_AFTER {
                waiting = true;
            } else if let Ok(sleeper) = engine.cast::<ICoreWebView2_3>() {
                let done = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
                let _ = unsafe { sleeper.TrySuspend(&done) };
                tab.asleep = true;
            }
        }
        if waiting {
            ctx.request_repaint_after(Duration::from_secs(15));
        }
    }

    fn toggle_bookmark(&mut self) {
        let Some(tab) = self.tabs.get(self.active).filter(|t| self.shot.is_none() && !t.url.starts_with(HOME)) else {
            return;
        };
        let path = self.data.join("Bookmarks.txt");
        // Read fresh, so a second window's bookmarks are never saved over.
        let Ok(mut list) = saved::read(&path) else { return };
        match list.iter().position(|e| e.url == tab.url) {
            Some(index) => drop(list.remove(index)),
            None => list.push(Entry::new(tab.url.clone(), tab.title.clone())),
        }
        if saved::write(&path, &list).is_ok() {
            self.bookmarks = list;
        }
    }

    fn set_fullscreen(&mut self, on: bool) {
        if self.fullscreen == on {
            return;
        }
        self.fullscreen = on;
        let ctx = self.bus.ctx.clone();
        // A window that stays maximized keeps its content above the taskbar, even in full screen.
        if on {
            self.restore_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            if self.restore_maximized {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
            }
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            if self.restore_maximized {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
            }
        }
    }

    fn leave_fullscreen(&mut self) {
        if self.fullscreen {
            if let Some(view) = self.view() {
                let _ = view.evaluate_script("document.exitFullscreen?.()");
            }
            self.set_fullscreen(false);
        }
    }

    fn build_view(&mut self, window: &impl HasWindowHandle, id: u64, url: &str) -> Result<WebView, String> {
        let (popup_bus, title_bus, load_bus, choice_bus) = (self.bus.clone(), self.bus.clone(), self.bus.clone(), self.bus.clone());
        let engine_args = self.engine_args();
        let main_url = Rc::new(RefCell::new(String::new()));
        let navigating = main_url.clone();
        let media_script = media::page_script(&self.settings, &self.media_devices).unwrap_or_default();
        let view = WebViewBuilder::new_with_web_context(&mut self.context)
            .with_url(url)
            .with_initialization_script(media_script)
            .with_bounds(self.page_px)
            .with_visible(self.intro.is_none())
            .with_focused(false)
            .with_https_scheme(true)
            .with_background_color(page_background())
            .with_additional_browser_args(engine_args)
            .with_browser_extensions_enabled(true)
            .with_custom_protocol(HOME_SCHEME.into(), |_, request| home_response(request.uri().path()))
            .with_navigation_handler(move |url| {
                // The start page's Customize form. Only the start page itself may send it.
                if let Some(query) = url.strip_prefix(START_CHOICE) {
                    if navigating.borrow().starts_with(HOME) {
                        choice_bus.send(Msg::StartChoice(query.to_string()));
                    }
                    return false;
                }
                let permitted = allowed(&url);
                *navigating.borrow_mut() = url;
                permitted
            })
            .with_new_window_req_handler(move |url, features| {
                if !allowed(&url) {
                    return NewWindowResponse::Deny;
                }
                // Sized popups are usually sign-in flows, which need a real window with its opener.
                if features.size.is_some() || features.position.is_some() {
                    return NewWindowResponse::Allow;
                }
                popup_bus.send(Msg::OpenTab(url));
                NewWindowResponse::Deny
            })
            .with_document_title_changed_handler(move |title| title_bus.send(Msg::Title(id, title)))
            .with_on_page_load_handler(move |event, _| {
                load_bus.send(Msg::Loading(id, matches!(event, PageLoadEvent::Started)));
            })
            .build_as_child(window)
            .map_err(|e| e.to_string())?;

        let (key_bus, history_bus, source_bus) = (self.bus.clone(), self.bus.clone(), self.bus.clone());
        let (full_bus, crash_bus, focus_bus) = (self.bus.clone(), self.bus.clone(), self.bus.clone());
        let mut token = Default::default();
        unsafe {
            let _ = view.controller().SetZoomFactor(f64::from(self.settings.zoom) / 100.0);
            view.controller()
                .add_GotFocus(
                    &FocusChangedEventHandler::create(Box::new(move |_, _| {
                        focus_bus.send(Msg::Focused(id));
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|e| e.to_string())?;
            // Keys pressed inside a page never reach the window, so the shortcuts are caught here.
            view.controller()
                .add_AcceleratorKeyPressed(
                    &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                        args.KeyEventKind(&mut kind)?;
                        if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                            && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                        {
                            return Ok(());
                        }
                        let mut key = 0;
                        args.VirtualKey(&mut key)?;
                        let held = |k: i32| GetKeyState(k) < 0;
                        let keys = (held(VK_CONTROL.0 as i32), held(VK_SHIFT.0 as i32), held(VK_MENU.0 as i32));
                        if let Some(command) = accelerator(key, keys.0, keys.1, keys.2) {
                            args.SetHandled(true)?;
                            key_bus.send(Msg::Command(command));
                        }
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|e| e.to_string())?;
            let engine = view.webview();
            engine
                .add_HistoryChanged(
                    &HistoryChangedEventHandler::create(Box::new(move |_, _| {
                        history_bus.send(Msg::History(id));
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|e| e.to_string())?;
            engine
                .add_SourceChanged(
                    &SourceChangedEventHandler::create(Box::new(move |_, _| {
                        source_bus.send(Msg::History(id));
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|e| e.to_string())?;
            engine
                .add_ContainsFullScreenElementChanged(
                    &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |engine, _| {
                        let mut full = BOOL(0);
                        if let Some(engine) = engine {
                            engine.ContainsFullScreenElement(&mut full)?;
                        }
                        full_bus.send(Msg::Fullscreen(id, full.as_bool()));
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|e| e.to_string())?;
            engine
                .add_ProcessFailed(
                    &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED;
                        if let Some(args) = args {
                            args.ProcessFailedKind(&mut kind)?;
                            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                                crash_bus.send(Msg::Crashed(id));
                            }
                        }
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|e| e.to_string())?;

            let choices = self.permissions.clone();
            engine
                .add_PermissionRequested(
                    &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
                        args.PermissionKind(&mut kind)?;
                        let slot = match kind {
                            COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => 0,
                            COREWEBVIEW2_PERMISSION_KIND_CAMERA => 1,
                            COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => 2,
                            COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => 3,
                            _ => return Ok(()),
                        };
                        // "Ask" leaves the engine's own prompt in place.
                        match choices.get()[slot] {
                            1 => args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?,
                            2 => args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?,
                            _ => {}
                        }
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|e| e.to_string())?;
            if let Ok(engine) = engine.cast::<ICoreWebView2_4>() {
                let (list, dirty, ctx) = (self.downloads.clone(), self.downloads_dirty.clone(), self.bus.ctx.clone());
                let (ask, owner) = (self.ask_download.clone(), self.owner.clone());
                engine
                    .add_DownloadStarting(
                        &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                            let Some(args) = args else { return Ok(()) };
                            args.SetHandled(true)?;
                            let mut path = PWSTR::null();
                            args.ResultFilePath(&mut path)?;
                            let mut path = take_pwstr(path);
                            if ask.get() {
                                let suggested = std::path::Path::new(&path);
                                let name = suggested.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                                let extension = suggested.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
                                let window = (owner.get() != 0).then(|| HWND(owner.get() as _));
                                match dialogs::save(window, "Save download as", ("All files", "*.*"), &name, &extension) {
                                    Some(chosen) => {
                                        path = chosen.to_string_lossy().into_owned();
                                        args.SetResultFilePath(&HSTRING::from(path.as_str()))?;
                                    }
                                    None => {
                                        args.SetCancel(true)?;
                                        return Ok(());
                                    }
                                }
                            }
                            downloads::track(&list, &dirty, &ctx, args.DownloadOperation()?, path);
                            Ok(())
                        })),
                        &mut token,
                    )
                    .map_err(|e| e.to_string())?;
            }
            // The engine already fetched the icon with the page, so showing it costs no extra request.
            if let Ok(engine) = engine.cast::<ICoreWebView2_15>() {
                let (icon_bus, folder) = (self.bus.clone(), self.data.join("Icons"));
                let save = self.session_lock.is_some() && self.shot.is_none();
                engine
                    .add_FaviconChanged(
                        &FaviconChangedEventHandler::create(Box::new(move |sender, _| {
                            let Some(sender) = sender.and_then(|s| s.cast::<ICoreWebView2_15>().ok()) else { return Ok(()) };
                            let mut source = PWSTR::null();
                            sender.Source(&mut source)?;
                            let Some(key) = icons::key(&take_pwstr(source)) else { return Ok(()) };
                            let (bus, folder) = (icon_bus.clone(), folder.clone());
                            let handler = GetFaviconCompletedHandler::create(Box::new(move |result, stream| {
                                if let (Ok(()), Some(png)) = (result, stream.as_ref().and_then(read_stream)) {
                                    std::thread::spawn(move || icons::receive(&png, key, &folder, save, &bus));
                                }
                                Ok(())
                            }));
                            sender.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &handler)
                        })),
                        &mut token,
                    )
                    .map_err(|e| e.to_string())?;
            }
            // Requests only reach the handler below once `sync_request_filter` turns the filter on.
            let (enabled, blocked, environment) = (self.ad_blocker.clone(), self.ads_blocked.clone(), view.environment());
            let filters = self.filters.clone();
            engine
                .add_WebResourceRequested(
                    &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args.filter(|_| enabled.get()) else { return Ok(()) };
                        let request = args.Request()?;
                        let (mut uri, mut method) = (PWSTR::null(), PWSTR::null());
                        request.Uri(&mut uri)?;
                        request.Method(&mut method)?;
                        let (uri, method) = (take_pwstr(uri), take_pwstr(method));
                        let page = main_url.borrow();
                        // A page the person chose to open still opens, even on an ad domain.
                        if same_page(&uri, &page) {
                            return Ok(());
                        }
                        let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER;
                        args.ResourceContext(&mut context)?;
                        if adblock::should_block(filters.borrow().as_ref(), &uri, &page, request_kind(context), &method) {
                            let refused = environment.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?;
                            args.SetResponse(&refused)?;
                            blocked.set(blocked.get() + 1);
                        }
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(view)
    }

    fn select(&mut self, index: usize, frame: &eframe::Frame) {
        if index == self.active || index >= self.tabs.len() {
            return;
        }
        self.close_page();
        self.close_panel();
        self.leave_fullscreen();
        self.active = index;
        self.wake(frame, index);
        self.editing = false;
        self.session_dirty = true;
    }

    /// Whether the tab is on screen in split view next to the one being looked at.
    fn split_shown(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|t| self.split.contains(&t.id))
    }

    /// The tabs whose pages belong on screen: the split view's, in its order, or the active one.
    fn shown_tabs(&self) -> Vec<usize> {
        if self.split_shown() {
            self.split.iter().filter_map(|id| self.tabs.iter().position(|t| t.id == *id)).collect()
        } else if self.active < self.tabs.len() {
            vec![self.active]
        } else {
            Vec::new()
        }
    }

    /// Shows the pages that belong on screen and puts the others to rest, once per frame.
    fn sync_views(&mut self, frame: &eframe::Frame) {
        let shown = self.shown_tabs();
        for &index in &shown {
            self.wake(frame, index);
        }
        let hidden = self.page.is_some() || self.intro.is_some();
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            let Some(view) = &tab.view else { continue };
            let wanted = !hidden && shown.contains(&index);
            if wanted == tab.shown {
                continue;
            }
            tab.shown = wanted;
            if wanted {
                rest(view, false);
            } else if shown.contains(&index) {
                // Only covered by a full page or the intro: keep it fully awake.
                let _ = view.set_visible(false);
            } else {
                rest(view, true);
            }
        }
    }

    pub(crate) fn run_split_action(&mut self, index: usize, action: groups::SplitAction) {
        let Some(id) = self.tabs.get(index).map(|t| t.id) else { return };
        let active = self.tabs[self.active].id;
        match action {
            groups::SplitAction::With => self.split = vec![active, id],
            groups::SplitAction::Add if self.split.len() < 4 && !self.split.contains(&id) => self.split.push(id),
            groups::SplitAction::Remove => self.split.retain(|t| *t != id),
            groups::SplitAction::Exit => self.split.clear(),
            groups::SplitAction::Add => {}
        }
        if self.split.len() < 2 {
            self.split.clear();
        }
        self.close_page();
        self.close_panel();
    }

    fn close(&mut self, index: usize, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.tabs.len() == 1 {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        let was_active = index == self.active;
        if was_active {
            self.close_page();
        }
        let closed = self.tabs.remove(index);
        let closed_id = closed.id;
        self.prune_groups();
        if !closed.url.starts_with(HOME) {
            self.closed.push(Entry::new(closed.url, closed.title));
            if self.closed.len() > 25 {
                self.closed.remove(0);
            }
        }
        if index < self.active || self.active >= self.tabs.len() {
            self.active -= 1;
        }
        self.split.retain(|id| *id != closed_id);
        if self.split.len() < 2 {
            self.split.clear();
        }
        if was_active {
            self.close_panel();
            self.set_fullscreen(false);
            self.wake(frame, self.active);
            self.editing = false;
        }
        self.session_dirty = true;
    }

    /// Removes only browsing and download history; logins, passwords and open tabs are untouched.
    fn clean_history(&mut self) {
        let Some(days) = self.settings.history_days else { return };
        self.cleaned_at = Some(Instant::now());
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let until = now - f64::from(days) * 86_400.0;
        let before = self.history.visits.len();
        self.history.prune(until as u64);
        if self.history.visits.len() != before {
            self.history_dirty = true;
            self.history_view_stale = true;
        }
        let kept = self.downloads.borrow().len();
        self.downloads.borrow_mut().retain(|d| d.active() || d.finished as f64 >= until);
        if self.downloads.borrow().len() != kept {
            self.downloads_dirty.set(true);
            self.session_dirty = true;
        }
        self.clear_engine_history(until);
    }

    fn clear_engine_history(&mut self, until: f64) {
        let Some(view) = self.view() else { return };
        let bus = self.bus.clone();
        let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
            bus.send(Msg::HistoryCleaned(result.is_ok()));
            Ok(())
        }));
        let kinds = COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY | COREWEBVIEW2_BROWSING_DATA_KINDS_DOWNLOAD_HISTORY;
        let asked = profile(view).and_then(|p| p.cast::<ICoreWebView2Profile2>()).and_then(|p| unsafe {
            p.ClearBrowsingDataInTimeRange(kinds, 0.0, until, &handler)
        });
        if asked.is_err() {
            self.history_cleaned = Some(false);
        }
    }

    fn load_filters(&mut self) {
        if self.filters_started || self.ublock_on || !self.settings.ad_blocker || self.shot.is_some() {
            return;
        }
        self.filters_started = true;
        self.filter_status = None;
        let (bus, folder, may_download) = (self.bus.clone(), self.data.join("Filters"), self.session_lock.is_some());
        std::thread::spawn(move || {
            let saved = adblock::cached(&folder);
            let have_rules = saved.is_some();
            if let Some(bytes) = saved {
                bus.send(Msg::FiltersReady(Ok(bytes)));
            }
            if may_download && adblock::needs_refresh(&folder) {
                match adblock::refresh(&folder, have_rules) {
                    Ok(bytes) => bus.send(Msg::FiltersReady(Ok(bytes))),
                    // The saved rules keep working; the next start tries the download again.
                    Err(_) if have_rules => {}
                    Err(e) => bus.send(Msg::FiltersReady(Err(e))),
                }
            } else if !have_rules {
                bus.send(Msg::FiltersReady(Err("the filter lists are not downloaded yet".into())));
            }
        });
    }

    fn install_ublock(&mut self) {
        if self.ublock_installing || !self.settings.ad_blocker || self.session_lock.is_none() || self.shot.is_some() {
            return;
        }
        self.ublock_installing = true;
        self.ublock_status = None;
        let (bus, root) = (self.bus.clone(), self.extensions.clone());
        std::thread::spawn(move || bus.send(Msg::BlockerUnpacked(passwords::install(&UBLOCK_LITE, &root))));
    }

    fn add_ublock_to_engine(&mut self, folder: &std::path::Path) {
        let Some(view) = self.view() else { return };
        let (bus, slot) = (self.bus.clone(), self.ublock.clone());
        let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |result, extension| {
            *slot.borrow_mut() = extension;
            bus.send(Msg::BlockerAdded(result.map(|_| ()).map_err(|e| e.message())));
            Ok(())
        }));
        let path = HSTRING::from(folder);
        if let Err(e) = profile(view).and_then(|p| unsafe { p.AddBrowserExtension(&path, &handler) }) {
            self.ublock_installing = false;
            self.ublock_status = Some(Err(e.message()));
        }
    }

    /// Makes uBlock Origin Lite follow the ad blocker switch, installing it the first time.
    fn sync_ublock(&mut self) {
        let on = self.settings.ad_blocker;
        let installed = self.ublock.borrow().is_some();
        if let Some(extension) = self.ublock.borrow().as_ref() {
            let handler = BrowserExtensionEnableCompletedHandler::create(Box::new(|_| Ok(())));
            let _ = unsafe { extension.Enable(on, &handler) };
        }
        self.set_ublock_on(on && installed);
        if installed {
            self.ublock_status = Some(Ok(()));
        } else {
            self.install_ublock();
        }
    }

    /// uBlock Origin Lite blocks inside the engine, without slowing requests down. While it runs,
    /// Ferrite's own filter steps aside and its rules leave memory; it comes back if uBlock is
    /// missing, turned off or couldn't be set up.
    pub(crate) fn set_ublock_on(&mut self, on: bool) {
        self.ublock_on = on;
        if on {
            *self.filters.borrow_mut() = None;
            self.filters_started = false;
        }
        self.sync_request_filter();
    }

    /// Sends each page's requests through Ferrite's own filter only when it is needed. A page with
    /// the filter on waits for Ferrite's window to check every image, script and font it loads.
    fn sync_request_filter(&mut self) {
        let wanted = self.settings.ad_blocker && self.ublock_checked && !self.ublock_on && self.shot.is_none();
        if wanted {
            self.load_filters();
        }
        for tab in self.tabs.iter_mut().filter(|t| t.filtered != wanted) {
            let Some(view) = &tab.view else { continue };
            let engine = view.webview();
            let done = unsafe {
                match (engine.cast::<ICoreWebView2_22>(), wanted) {
                    (Ok(engine), true) => engine.AddWebResourceRequestedFilterWithRequestSourceKinds(w!("http*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL),
                    (Ok(engine), false) => engine.RemoveWebResourceRequestedFilterWithRequestSourceKinds(w!("http*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL),
                    (Err(_), true) => engine.AddWebResourceRequestedFilter(w!("http*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL),
                    (Err(_), false) => engine.RemoveWebResourceRequestedFilter(w!("http*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL),
                }
            };
            // A failed change is tried again next frame.
            if done.is_ok() {
                tab.filtered = wanted;
            }
        }
    }

    /// The engine's own tracker blocking, strict while the ad blocker is on. It works inside the
    /// engine, so it costs nothing per request.
    fn sync_tracking_prevention(&mut self) {
        let level = if self.settings.ad_blocker { COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT } else { COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED };
        if self.tracking_level == Some(level) {
            return;
        }
        let Some(view) = self.view() else { return };
        let set = unsafe { view.webview().cast::<ICoreWebView2_13>().and_then(|v| v.Profile()).and_then(|p| p.cast::<ICoreWebView2Profile3>()).and_then(|p| p.SetPreferredTrackingPreventionLevel(level)) };
        if set.is_ok() {
            self.tracking_level = Some(level);
        }
    }

    fn open_page(&mut self, page: Module) {
        self.close_panel();
        self.leave_fullscreen();
        self.save_settings();
        self.suggestions.clear();
        self.confirm_clear = false;
        match page {
            Module::Settings => {
                self.profile_names = profiles::list(&base_folder());
                self.confirm_delete = None;
                self.sources_scanned = false;
                self.is_default = install::is_default();
            }
            Module::History => self.history_view_stale = true,
            Module::Downloads | Module::Groups => {}
            Module::Bookmarks => {
                self.bookmark_selected.clear();
                self.bookmark_undo.clear();
            }
            Module::Extensions => self.refresh_extensions(),
        }
        if self.open_module == Some(page) {
            self.open_module = None;
        }
        self.page = Some(page);
    }

    fn toggle_page(&mut self, page: Module) {
        if self.page == Some(page) {
            self.close_page();
        } else {
            self.open_page(page);
        }
    }

    fn close_page(&mut self) {
        if self.page.take().is_none() {
            return;
        }
        self.save_settings();
    }

    fn save_settings(&mut self) {
        if !self.settings_dirty {
            return;
        }
        self.settings_dirty = false;
        if self.shot.is_some() {
            return;
        }
        if let Err(e) = saved::write_text(&self.data.join("Settings.txt"), &self.settings.render()) {
            eprintln!("could not save the settings: {e}");
        }
        for view in self.tabs.iter().filter(|t| t.url.starts_with(HOME)).filter_map(|t| t.view.as_ref()) {
            let _ = view.reload();
        }
    }

    fn engine_args(&self) -> String {
        self.engine_flags.clone()
    }

    fn check_for_pass(&self) {
        let Some(view) = self.view() else { return };
        let (bus, ublock) = (self.bus.clone(), self.ublock.clone());
        let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |result, list| {
            let mut found = false;
            if let (true, Some(list)) = (result.is_ok(), list) {
                let mut count = 0;
                unsafe {
                    let _ = list.Count(&mut count);
                    for extension in (0..count).filter_map(|i| list.GetValueAtIndex(i).ok()) {
                        let (mut id, mut name) = (PWSTR::null(), PWSTR::null());
                        found |= extension.Id(&mut id).is_ok() && take_pwstr(id) == PROTON_PASS.id;
                        // Unpacked without its store key, so the engine gives it a different id.
                        if extension.Name(&mut name).is_ok() && take_pwstr(name).contains("uBlock Origin Lite") {
                            *ublock.borrow_mut() = Some(extension);
                        }
                    }
                }
            }
            bus.send(Msg::PassFound(found));
            bus.send(Msg::BlockerFound(ublock.borrow().is_some()));
            Ok(())
        }));
        let asked = profile(view).and_then(|p| unsafe { p.GetBrowserExtensions(&handler) });
        if asked.is_err() {
            self.bus.send(Msg::PassFound(false));
            self.bus.send(Msg::BlockerFound(false));
        }
    }

    fn install_pass(&mut self) {
        self.pass = PassState::Installing;
        let (bus, root) = (self.bus.clone(), self.extensions.clone());
        std::thread::spawn(move || bus.send(Msg::PassUnpacked(passwords::install(&PROTON_PASS, &root))));
    }

    fn add_pass_to_engine(&mut self, folder: &std::path::Path) {
        let Some(view) = self.view() else { return };
        let bus = self.bus.clone();
        let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |result, _| {
            bus.send(Msg::PassAdded(result.map(|_| ()).map_err(|e| e.message())));
            Ok(())
        }));
        let path = HSTRING::from(folder);
        if let Err(e) = profile(view).and_then(|p| unsafe { p.AddBrowserExtension(&path, &handler) }) {
            self.pass = PassState::Failed(e.message());
        }
    }

    /// Downloads and adds the extension whose store page is open.
    fn install_store_extension(&mut self, store: extensions::Store, id: String) {
        if self.extension_busy || self.session_lock.is_none() || self.shot.is_some() {
            return;
        }
        self.extension_busy = true;
        self.extension_status = None;
        let (bus, root) = (self.bus.clone(), self.extensions.clone());
        std::thread::spawn(move || bus.send(Msg::ExtensionUnpacked(extensions::install_from_store(store, &id, &root))));
    }

    pub(crate) fn install_extension_file(&mut self) {
        let Some(path) = dialogs::open(self.hwnd, "Choose an extension package", ("Extension packages", "*.crx")) else { return };
        self.extension_busy = true;
        self.extension_status = None;
        let (bus, root) = (self.bus.clone(), self.extensions.clone());
        std::thread::spawn(move || bus.send(Msg::ExtensionUnpacked(extensions::install_from_file(&path, &root))));
    }

    pub(crate) fn load_unpacked_extension(&mut self) {
        let Some(folder) = importer::pick_folder(self.hwnd) else { return };
        match extensions::check_folder(&folder) {
            Ok(()) => {
                self.extension_busy = true;
                self.extension_status = None;
                self.add_extension_to_engine(&folder);
            }
            Err(e) => self.extension_status = Some(format!("That didn't work: {e}.")),
        }
    }

    fn add_extension_to_engine(&mut self, folder: &std::path::Path) {
        let Some(view) = self.view() else {
            self.extension_busy = false;
            return;
        };
        let (bus, root, place) = (self.bus.clone(), self.extensions.clone(), folder.to_path_buf());
        let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |result, extension| {
            let added = result.map_err(|e| e.message()).and_then(|()| extension.ok_or_else(|| "the engine didn't load it".to_string())).map(|extension| unsafe {
                let (mut id, mut name) = (PWSTR::null(), PWSTR::null());
                let _ = extension.Id(&mut id);
                let _ = extension.Name(&mut name);
                let id = take_pwstr(id);
                extensions::remember_folder(&root, &id, &place);
                take_pwstr(name)
            });
            bus.send(Msg::ExtensionAdded(added));
            Ok(())
        }));
        let path = HSTRING::from(folder);
        if let Err(e) = profile(view).and_then(|p| unsafe { p.AddBrowserExtension(&path, &handler) }) {
            self.extension_busy = false;
            self.extension_status = Some(format!("The extension couldn't be added: {}.", e.message()));
        }
    }

    /// The store and id when the page being looked at lists an extension that isn't installed yet.
    fn store_offer(&self) -> Option<(extensions::Store, String)> {
        let (store, id) = extensions::store_listing(&self.tabs.get(self.active)?.url)?;
        let installed = id == PROTON_PASS.id || self.extension_rows.borrow().iter().any(|row| row.id() == id);
        (!installed || self.extension_busy).then_some((store, id))
    }

    fn store_bar(&mut self, ui: &mut egui::Ui, store: extensions::Store, id: String) {
        let p = palette();
        let title = self.tabs.get(self.active).map(|t| t.title.clone()).unwrap_or_default();
        let name = title.split(" - ").next().map(str::trim).filter(|n| !n.is_empty() && *n != store.name()).unwrap_or("this extension").to_string();
        let mut install = false;
        ui.horizontal_centered(|ui| {
            if self.extension_busy {
                ui.add(egui::Spinner::new().size(14.0).color(p.accent));
                ui.colored_label(p.text, format!("Adding {name} and checking its publisher's signature..."));
            } else {
                install = ui.add(egui::Button::new(egui::RichText::new("Add to Ferrite").color(p.on_accent())).fill(p.accent)).clicked();
                let text = self.extension_status.clone().unwrap_or_else(|| format!("Ferrite can install {name} from the {}.", store.name()));
                ui.add(egui::Label::new(egui::RichText::new(text).color(p.text)).truncate());
            }
        });
        if install {
            self.install_store_extension(store, id);
        }
    }

    fn rename_bar(&mut self, ui: &mut egui::Ui) {
        let p = palette();
        let Some((target, text)) = &mut self.renaming else { return };
        let label = match target {
            Rename::Bookmark(_) => "Rename bookmark",
            Rename::Group(_) => "Name this tab group",
        };
        let (mut save, mut cancel) = (false, false);
        ui.horizontal_centered(|ui| {
            ui.colored_label(p.text, label);
            let edit = ui.add(egui::TextEdit::singleline(text).id_salt("rename").char_limit(120).desired_width(320.0));
            if !edit.has_focus() && ui.memory(|m| m.focused().is_none()) {
                edit.request_focus();
            }
            save = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            cancel = ui.input(|i| i.key_pressed(Key::Escape));
            save |= ui.add(egui::Button::new(egui::RichText::new("Save").color(p.on_accent())).fill(p.accent)).clicked();
            cancel |= ui.button("Cancel").clicked();
        });
        if save && let Some((target, text)) = self.renaming.clone() {
            match target {
                Rename::Bookmark(url) => self.rename_bookmark(&url, &text),
                Rename::Group(id) => {
                    if let Some(group) = self.groups.iter_mut().find(|g| g.id == id) {
                        group.name = text.trim().chars().take(40).collect();
                        self.session_dirty = true;
                    }
                }
            }
        }
        if save || cancel {
            self.renaming = None;
        }
    }

    /// Fetches the start page's weather now and then while the widget is on.
    fn refresh_weather(&mut self) {
        if self.weather_busy || self.session_lock.is_none() || self.shot.is_some() || !settings::widget_on("weather") {
            return;
        }
        if self.weather_at.is_some_and(|at| at.elapsed() < weather::REFRESH_EVERY) {
            return;
        }
        self.weather_at = Some(Instant::now());
        self.bus.ctx.request_repaint_after(weather::REFRESH_EVERY);
        let Some(place) = weather::load_place(&self.data) else { return };
        let fahrenheit = self.settings.fahrenheit;
        if !weather::stale(&self.data, fahrenheit) {
            return;
        }
        self.weather_busy = true;
        let (bus, data) = (self.bus.clone(), self.data.clone());
        std::thread::spawn(move || {
            if let Err(e) = weather::refresh(&data, &place, fahrenheit) {
                eprintln!("could not get the weather: {e}");
            }
            bus.send(Msg::WeatherReady);
        });
    }

    pub(crate) fn find_weather_place(&mut self) {
        let city = self.weather_city.trim().to_string();
        if city.is_empty() {
            let _ = weather::save_place(&self.data, None);
            self.weather_status = Some("Weather place removed.".into());
            self.reload_start_pages();
            return;
        }
        self.weather_busy = true;
        self.weather_status = Some(format!("Looking up {city}..."));
        let (bus, scratch) = (self.bus.clone(), self.data.join("ImportTemp"));
        std::thread::spawn(move || bus.send(Msg::WeatherPlace(weather::find(&city, &scratch))));
    }

    fn panel_bounds(&self) -> WebRect {
        let size = PANEL_SIZE.min(self.page_rect.size());
        let min = pos2(self.page_rect.right() - size.x, self.page_rect.top());
        web_rect(Rect::from_min_size(min, size), self.ppp)
    }

    // The panel only exists while open, so it holds no memory the rest of the time.
    fn open_panel(&mut self, frame: &eframe::Frame, url: &str) {
        self.close_panel();
        let (bounds, engine_args) = (self.panel_bounds(), self.engine_args());
        let (tab_bus, lost_bus, close_bus) = (self.bus.clone(), self.bus.clone(), self.bus.clone());
        let built = WebViewBuilder::new_with_web_context(&mut self.context)
            .with_url(url)
            .with_bounds(bounds)
            .with_focused(true)
            .with_background_color(page_background())
            .with_additional_browser_args(engine_args)
            .with_browser_extensions_enabled(true)
            .with_navigation_handler(|url| allowed(&url))
            .with_new_window_req_handler(move |url, _| {
                if allowed(&url) {
                    tab_bus.send(Msg::OpenTab(url));
                }
                NewWindowResponse::Deny
            })
            .build_as_child(frame);
        let view = match built {
            Ok(view) => view,
            Err(e) => {
                self.pass = PassState::Failed(e.to_string());
                self.show_banner = true;
                return;
            }
        };
        let mut token = Default::default();
        // Focus flickers while the panel starts, so only a later loss means the person clicked away.
        let opened = std::time::Instant::now();
        unsafe {
            let _ = view.controller().add_LostFocus(
                &FocusChangedEventHandler::create(Box::new(move |_, _| {
                    if opened.elapsed() > Duration::from_millis(800) {
                        lost_bus.send(Msg::ClosePanel { refocus_page: false });
                    }
                    Ok(())
                })),
                &mut token,
            );
            let _ = view.webview().add_WindowCloseRequested(
                &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                    close_bus.send(Msg::ClosePanel { refocus_page: true });
                    Ok(())
                })),
                &mut token,
            );
        }
        self.panel = Some(view);
    }

    fn close_panel(&mut self) {
        if self.panel.take().is_some() {
            self.panel_closed_at = self.bus.ctx.input(|i| i.time);
        }
    }

    fn toggle_passwords(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.panel.is_some() {
            self.close_panel();
        } else if matches!(self.pass, PassState::Ready) {
            // Pressing the button first takes focus from the panel, which closes it; don't reopen it.
            if ctx.input(|i| i.time) - self.panel_closed_at > 0.4 {
                self.open_panel(frame, &PROTON_PASS.panel_url());
            }
        } else {
            self.show_banner = !self.show_banner;
        }
    }

    fn run(&mut self, command: Command, ctx: &egui::Context, frame: &eframe::Frame) {
        let count = self.tabs.len();
        if count == 0 {
            return;
        }
        let engine = self.view().map(|view| view.webview());
        if matches!(command, Command::Back | Command::Forward | Command::Reload) {
            self.close_page();
        }
        match command {
            Command::NewTab => {
                self.open_tab(frame, HOME);
                self.request_address_focus();
            }
            Command::CloseTab => self.close(self.active, ctx, frame),
            Command::NextTab => self.select((self.active + 1) % count, frame),
            Command::PrevTab => self.select((self.active + count - 1) % count, frame),
            Command::FocusAddress => self.request_address_focus(),
            Command::Reload => {
                if let Some(view) = self.view() {
                    let _ = view.reload();
                }
            }
            Command::Back => {
                if let Some(engine) = engine {
                    let _ = unsafe { engine.GoBack() };
                }
            }
            Command::Forward => {
                if let Some(engine) = engine {
                    let _ = unsafe { engine.GoForward() };
                }
            }
            Command::Passwords => self.toggle_passwords(ctx, frame),
            Command::ReopenTab => {
                if let Some(entry) = self.closed.pop() {
                    self.open_tab(frame, &entry.url);
                }
            }
            Command::Bookmark => self.toggle_bookmark(),
            Command::Settings => self.toggle_module(Module::Settings),
            Command::History => self.toggle_module(Module::History),
            Command::Downloads => self.toggle_module(Module::Downloads),
            Command::Bookmarks => self.toggle_module(Module::Bookmarks),
            Command::Groups => self.toggle_module(Module::Groups),
        }
    }

    fn request_address_focus(&mut self) {
        if let Some(view) = self.view() {
            let _ = view.focus_parent();
            self.focus_address = true;
        }
    }

    fn pump(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let messages: Vec<Msg> = self.rx.try_iter().collect();
        for message in messages {
            match message {
                Msg::Title(id, title) => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                        let url = tab.url.clone();
                        tab.title = title.clone();
                        self.session_dirty = true;
                        if self.history.rename(&url, &title) {
                            self.history_dirty = true;
                            self.history_view_stale = true;
                        }
                    }
                }
                Msg::Loading(id, loading) => {
                    let preload = self.settings.preload;
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                        tab.loading = loading;
                        tab.refresh_history();
                        if loading {
                            tab.preload_added = false;
                        } else {
                            if preload && !tab.preload_added && history::worth_keeping(&tab.url)
                                && let Some(view) = &tab.view
                            {
                                tab.preload_added = view.evaluate_script(PRELOAD_SCRIPT).is_ok();
                            }
                            self.note_visit(id);
                        }
                    }
                }
                Msg::History(id) => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                        tab.refresh_history();
                        self.session_dirty = true;
                        self.note_visit(id);
                    }
                }
                Msg::OpenTab(url) => {
                    if url == WHATS_NEW {
                        self.changelog_opened();
                    }
                    self.open_tab(frame, &url);
                }
                Msg::Icon(key, texture) => {
                    self.icons.insert(key, texture);
                }
                Msg::Command(command) => self.run(command, ctx, frame),
                Msg::Preview(png) => {
                    if let Some(shot) = &mut self.shot {
                        if png.is_none() {
                            eprintln!("the page picture could not be captured");
                        }
                        shot.preview = png;
                        self.request_window_picture(ctx);
                    }
                }
                Msg::WindowPicture(image) => self.finish_shot(&image, ctx),
                Msg::PassFound(found) => {
                    self.pass = if found { PassState::Ready } else { PassState::Missing };
                    if found && self.session_lock.is_some() {
                        let root = self.extensions.clone();
                        std::thread::spawn(move || {
                            if let Err(e) = passwords::stage_update(&PROTON_PASS, &root) {
                                eprintln!("could not check for a Proton Pass update: {e}");
                            }
                        });
                    }
                }
                Msg::PassUnpacked(Ok(folder)) => self.add_pass_to_engine(&folder),
                Msg::PassUnpacked(Err(e)) | Msg::PassAdded(Err(e)) => self.pass = PassState::Failed(e),
                Msg::PassAdded(Ok(())) => {
                    self.pass = PassState::Ready;
                    self.show_banner = false;
                    self.open_panel(frame, &PROTON_PASS.panel_url());
                }
                Msg::ClosePanel { refocus_page } => {
                    let was_open = self.panel.is_some();
                    self.close_panel();
                    if was_open && refocus_page && let Some(view) = self.view() {
                        let _ = view.focus();
                    }
                }
                Msg::Fullscreen(id, on) => {
                    if self.tabs.get(self.active).is_some_and(|t| t.id == id) {
                        self.close_panel();
                        self.set_fullscreen(on);
                    }
                }
                Msg::HistoryCleaned(ok) => self.history_cleaned = Some(ok),
                Msg::FiltersReady(result) => {
                    let loaded = result.and_then(|bytes| {
                        let mut engine = adblock::Engine::default();
                        if engine.deserialize(&bytes).is_err() {
                            let _ = fs::remove_file(self.data.join("Filters").join("filters.dat"));
                            return Err("the saved rules could not be read".to_string());
                        }
                        Ok(engine)
                    });
                    // Turned off while loading: don't keep the rules in memory.
                    self.filter_status = Some(loaded.map(|engine| {
                        if self.settings.ad_blocker && !self.ublock_on {
                            *self.filters.borrow_mut() = Some(engine);
                        }
                    }));
                }
                Msg::BlockerFound(found) => {
                    self.ublock_checked = true;
                    self.sync_ublock();
                    if found && self.session_lock.is_some() && self.shot.is_none() {
                        let root = self.extensions.clone();
                        std::thread::spawn(move || {
                            if let Err(e) = passwords::stage_update(&UBLOCK_LITE, &root) {
                                eprintln!("could not check for a uBlock Origin Lite update: {e}");
                            }
                        });
                    }
                }
                Msg::BlockerUnpacked(Ok(folder)) => self.add_ublock_to_engine(&folder),
                Msg::BlockerUnpacked(Err(e)) => {
                    self.ublock_installing = false;
                    self.ublock_status = Some(Err(e));
                }
                Msg::BlockerAdded(result) => {
                    self.ublock_installing = false;
                    let added = result.is_ok();
                    self.ublock_status = Some(result);
                    if added {
                        self.sync_ublock();
                        // The page already open loaded before the blocker existed.
                        if let Some(view) = self.view() {
                            let _ = view.reload();
                        }
                    }
                }
                Msg::Incoming(text) => {
                    let text = text.trim();
                    if !text.is_empty() {
                        self.open_tab(frame, &to_url(text));
                    }
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                Msg::PasswordProbe(result) => self.finish_password_import(&result),
                Msg::SourcesFound(found) => {
                    self.scanning = false;
                    self.import_sources.retain(|source| source.manual);
                    importer::merge_sources(&mut self.import_sources, found);
                }
                Msg::Imported(result) => {
                    self.importing = false;
                    let status = match result {
                        Ok((name, data)) => self.finish_import(&name, data),
                        Err(e) => format!("The import failed: {e}."),
                    };
                    self.import_status = Some(status);
                }
                Msg::Update(status) => {
                    if let update::Status::Ready(version) = &status {
                        self.update_banner = Some(UpdateBanner::Ready(version.clone()));
                    }
                    self.update_status = status;
                }
                Msg::ExtensionsChanged => {
                    self.refresh_extensions();
                    self.check_for_pass();
                }
                Msg::Focused(id) => {
                    let in_split = self.split_shown() && self.split.contains(&id);
                    if let Some(index) = self.tabs.iter().position(|t| t.id == id).filter(|&i| in_split && i != self.active) {
                        self.active = index;
                        self.editing = false;
                        self.session_dirty = true;
                    }
                    // Like a menu, a floating panel goes away once the page is used.
                    if self.open_module.is_some_and(|m| self.layout_of(m) == modules::Layout::Floating) {
                        self.open_module = None;
                    }
                }
                Msg::ExtensionUnpacked(Ok(folder)) => self.add_extension_to_engine(&folder),
                Msg::ExtensionUnpacked(Err(e)) | Msg::ExtensionAdded(Err(e)) => {
                    self.extension_busy = false;
                    self.extension_status = Some(format!("The extension couldn't be added: {e}."));
                }
                Msg::ExtensionAdded(Ok(name)) => {
                    self.extension_busy = false;
                    self.extension_status = Some(format!("{name} was added. Find it with the Extensions button."));
                    self.refresh_extensions();
                    self.check_for_pass();
                }
                Msg::OpenPopup(url) => {
                    if self.open_module.is_some_and(|m| self.layout_of(m) == modules::Layout::Floating) {
                        self.open_module = None;
                    }
                    self.close_page();
                    self.open_panel(frame, &url);
                }
                Msg::WeatherPlace(result) => {
                    self.weather_busy = false;
                    match result {
                        Ok(place) => {
                            self.weather_status = match weather::save_place(&self.data, Some(&place)) {
                                Ok(()) => Some(format!("Showing the weather for {}.", place.name)),
                                Err(e) => Some(format!("The place couldn't be saved: {e}.")),
                            };
                            self.weather_city = place.name;
                            let mut chosen = self.settings;
                            if let Some(bit) = settings::WIDGETS.iter().position(|w| w.0 == "weather") {
                                chosen.widgets |= 1 << bit;
                            }
                            self.commit_settings(chosen, ctx);
                            self.weather_at = None;
                            self.refresh_weather();
                        }
                        Err(e) => self.weather_status = Some(format!("That didn't work: {e}.")),
                    }
                }
                Msg::WeatherReady => {
                    self.weather_busy = false;
                    self.reload_start_pages();
                }
                Msg::StartChoice(query) => {
                    let choice = settings::parse_start_choice(&query);
                    let mut chosen = self.settings;
                    chosen.widgets = choice.widgets;
                    chosen.fahrenheit = choice.fahrenheit;
                    self.commit_settings(chosen, ctx);
                    if choice.city != self.weather_city.trim() {
                        self.weather_city = choice.city;
                        self.find_weather_place();
                    }
                    self.reload_start_pages();
                }
                Msg::Crashed(id) => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                        // A page that keeps crashing stays on the engine's error page instead of looping.
                        let again = tab.crashed_at.is_some_and(|t| t.elapsed() < Duration::from_secs(15));
                        tab.crashed_at = Some(Instant::now());
                        if let (false, Some(view)) = (again, &tab.view) {
                            let _ = view.reload();
                        }
                    }
                }
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let bindings = [
            (Modifiers::COMMAND, Key::T, Command::NewTab),
            (Modifiers::COMMAND, Key::W, Command::CloseTab),
            (Modifiers::COMMAND, Key::L, Command::FocusAddress),
            (Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab, Command::PrevTab),
            (Modifiers::COMMAND, Key::Tab, Command::NextTab),
            (Modifiers::COMMAND | Modifiers::SHIFT, Key::X, Command::Passwords),
            (Modifiers::COMMAND | Modifiers::SHIFT, Key::T, Command::ReopenTab),
            (Modifiers::COMMAND, Key::D, Command::Bookmark),
            (Modifiers::COMMAND, Key::Comma, Command::Settings),
            (Modifiers::COMMAND, Key::H, Command::History),
            (Modifiers::COMMAND, Key::J, Command::Downloads),
            (Modifiers::COMMAND | Modifiers::SHIFT, Key::O, Command::Bookmarks),
            (Modifiers::COMMAND | Modifiers::SHIFT, Key::G, Command::Groups),
            (Modifiers::COMMAND, Key::R, Command::Reload),
            (Modifiers::NONE, Key::F5, Command::Reload),
            (Modifiers::ALT, Key::ArrowLeft, Command::Back),
            (Modifiers::ALT, Key::ArrowRight, Command::Forward),
        ];
        for (modifiers, key, command) in bindings {
            if ctx.input_mut(|i| i.consume_key(modifiers, key)) {
                self.run(command, ctx, frame);
            }
        }
        if self.page.is_some() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.close_page();
        }
    }

    fn title_bar(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let full = ui.max_rect();
        let ctx = ui.ctx().clone();
        let (maximized, focused) =
            ui.input(|i| (i.viewport().maximized.unwrap_or(false), i.viewport().focused.unwrap_or(true)));
        let controls = full.right() - CAPTION_WIDTH * 3.0;

        let painter = ui.painter();
        let y = full.center().y + if self.settings.side_tabs { 0.0 } else { 3.0 };
        let mark = pos2(full.left() + 18.0, y);
        let (top, bottom) = if focused { (palette().accent, palette().accent2) } else { (palette().disabled, palette().disabled) };
        let mut diamond = egui::Mesh::default();
        for (offset, color) in [(vec2(0.0, -7.0), top), (vec2(7.0, 0.0), top.lerp_to_gamma(bottom, 0.5)), (vec2(0.0, 7.0), bottom), (vec2(-7.0, 0.0), top.lerp_to_gamma(bottom, 0.5))] {
            diamond.colored_vertex(mark + offset, color);
        }
        diamond.add_triangle(0, 1, 2);
        diamond.add_triangle(0, 2, 3);
        painter.add(diamond);
        let shown_name = match profile_name() {
            "" => APP_NAME.to_string(),
            profile => format!("{APP_NAME}  \u{b7}  {profile}"),
        };
        let name = painter.text(
            pos2(full.left() + 32.0, y),
            egui::Align2::LEFT_CENTER,
            shown_name,
            egui::FontId::proportional(13.0),
            if focused { palette().text } else { palette().muted },
        );
        let tabs_left = name.right() + 12.0;
        let tabs_end = if self.settings.side_tabs {
            let right = controls - 8.0;
            let rect = Rect::from_min_max(pos2(tabs_left, full.top()), pos2(right, full.bottom()));
            self.toolbar(&mut ui.new_child(egui::UiBuilder::new().max_rect(rect)), frame);
            right
        } else {
            self.tab_strip(ui, frame, tabs_left, controls - MIN_DRAG_GAP).min(controls)
        };

        // Only the name, the strip above the tabs and the space after them move the window.
        let handles = [
            Rect::from_min_max(full.min, pos2(tabs_left, full.bottom())),
            Rect::from_min_max(pos2(tabs_left, full.top()), pos2(tabs_end, full.top() + 6.0)),
            Rect::from_min_max(pos2(tabs_end, full.top()), pos2(controls, full.bottom())),
        ];
        for (index, rect) in handles.into_iter().enumerate() {
            let drag = ui.interact(rect, ui.scope_id().with(("drag", index)), Sense::click_and_drag());
            if drag.double_clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            } else if drag.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
        }

        let caption = |i: f32| {
            Rect::from_min_size(pos2(controls + i * CAPTION_WIDTH, full.top()), vec2(CAPTION_WIDTH, full.height()))
        };
        if caption_button(ui, caption(0.0), Icon::Minimize, "Minimize", false).clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        let (icon, label) = if maximized { (Icon::Restore, "Restore") } else { (Icon::Maximize, "Maximize") };
        if caption_button(ui, caption(1.0), icon, label, false).clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }
        if caption_button(ui, caption(2.0), Icon::CloseWindow, "Close", true).clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }


    fn update_bar(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        // The text stays while the bar slides away, so the slide isn't empty.
        if self.update_banner.is_some() {
            self.last_banner = self.update_banner.clone();
        }
        let Some(banner) = self.last_banner.clone() else { return };
        let p = palette();
        ui.horizontal_centered(|ui| {
            let (mark, text, action) = match &banner {
                UpdateBanner::Updated => ("\u{2728}", format!("Ferrite was updated to {}.", env!("CARGO_PKG_VERSION")), "See what's new"),
                UpdateBanner::Ready(version) => ("\u{2b07}", format!("Ferrite {version} is ready. It installs when you close Ferrite."), "Restart to update"),
            };
            ui.label(egui::RichText::new(mark).size(15.0));
            ui.colored_label(p.text, text);
            let main = egui::Button::new(egui::RichText::new(action).color(p.on_accent())).fill(p.accent);
            if ui.add(main).clicked() {
                match banner {
                    UpdateBanner::Updated => {
                        self.open_tab(frame, WHATS_NEW);
                        self.changelog_opened();
                    }
                    UpdateBanner::Ready(_) => {
                        self.update_restart = true;
                        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                    }
                }
                self.update_banner = None;
            }
            if ui.button(if matches!(banner, UpdateBanner::Ready(_)) { "Later" } else { "Dismiss" }).clicked() {
                if banner == UpdateBanner::Updated {
                    self.changelog_opened();
                }
                self.update_banner = None;
            }
        });
    }

    fn password_banner(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            let (text, action) = match &self.pass {
                PassState::Checking => ("Checking for Proton Pass...".to_string(), None),
                PassState::Missing => ("Save and fill your passwords with Proton Pass.".to_string(), Some("Install Proton Pass")),
                PassState::Installing => ("Downloading Proton Pass and checking its signature...".to_string(), None),
                PassState::Failed(e) => (format!("Proton Pass could not be set up: {e}"), Some("Try again")),
                PassState::Ready => (String::new(), None),
            };
            if matches!(self.pass, PassState::Installing | PassState::Checking) {
                ui.add(egui::Spinner::new().size(14.0).color(palette().accent));
            }
            ui.colored_label(palette().text, text);
            if let Some(action) = action
                && ui.add(egui::Button::new(egui::RichText::new(action).color(palette().on_accent())).fill(palette().accent)).clicked()
            {
                self.install_pass();
            }
            if ui.button("Not now").clicked() {
                self.show_banner = false;
            }
        });
    }

    fn bookmark_bar(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let full = ui.max_rect();
        let manage = Rect::from_center_size(pos2(full.right() - 14.0, full.center().y), Vec2::splat(24.0));
        let mut show_all = icon_button(ui, manage, Icon::List, "All bookmarks (Ctrl+Shift+O)", true).clicked();
        let area = Rect::from_min_max(full.min, pos2(manage.left() - 6.0, full.bottom()));
        let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let (mut open, mut new_tab, mut delete, mut rename) = (None, None, None, None);
        egui::ScrollArea::horizontal()
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut bar, |ui| {
                ui.horizontal_centered(|ui| {
                    for bookmark in &self.bookmarks {
                        let name = bookmarks_page::name(bookmark);
                        let mut label: String = name.chars().take(24).collect();
                        if name.chars().count() > 24 {
                            label.push_str("...");
                        }
                        let text = egui::RichText::new(label).size(12.5).color(palette().text);
                        let (texture, tint) = match self.icon(&bookmark.url) {
                            Some(icon) => (icon, Color32::WHITE),
                            None => (&self.placeholder, palette().muted),
                        };
                        let image = egui::Image::new(texture).tint(tint).fit_to_exact_size(Vec2::splat(14.0));
                        let response = ui.add(egui::Button::image_and_text(image, text).frame(false)).on_hover_text(&bookmark.url);
                        if response.clicked() {
                            open = Some(bookmark.url.clone());
                        }
                        if response.secondary_clicked() {
                            let items = [menu::action("Open in new tab"), menu::action("Rename..."), menu::action("Delete bookmark"), menu::Item::Separator, menu::action("All bookmarks")];
                            match menu::show(self.hwnd, &items) {
                                Some(0) => new_tab = Some(bookmark.url.clone()),
                                Some(1) => rename = Some((bookmark.url.clone(), bookmark.title.clone())),
                                Some(2) => delete = Some(bookmark.url.clone()),
                                Some(3) => show_all = true,
                                _ => {}
                            }
                        }
                    }
                });
            });
        if let Some(url) = delete {
            self.delete_bookmarks(&HashSet::from([url]));
        }
        if let Some((url, title)) = rename {
            self.renaming = Some((Rename::Bookmark(url), title));
        }
        if show_all {
            self.toggle_module(Module::Bookmarks);
        }
        if let Some(url) = new_tab.filter(|url| allowed(url)) {
            self.open_tab(frame, &url);
        }
        if let Some(url) = open.filter(|url| allowed(url)) {
            self.close_page();
            if let Some(view) = self.view() {
                let _ = view.load_url(&url);
                let _ = view.focus();
            }
        }
    }

    /// Draws one tab and says whether it was picked, asked to close, or moved between groups.
    fn paint_tab(&self, ui: &mut egui::Ui, index: usize, rect: Rect, radius: CornerRadius, show_close: bool) -> TabClicks {
        let tab = &self.tabs[index];
        let id = ui.scope_id().with(("tab", tab.id));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        let title = if tab.title.is_empty() { tab.url.as_str() } else { tab.title.as_str() };
        let active = index == self.active;
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, active, title));
        let (selected, mut close) = (response.clicked(), response.middle_clicked());
        let p = palette();
        let in_split = self.split.contains(&tab.id) && self.split_shown();
        let fill = if active {
            p.bar
        } else if response.hovered() {
            p.hover
        } else if in_split {
            // Pages showing beside the active one share its colour, a little fainter.
            p.bg.lerp_to_gamma(p.bar, 0.55)
        } else {
            p.bg
        };
        ui.painter().rect_filled(rect, radius, fill);
        if let Some(group) = tab.group.and_then(|id| self.group(id)) {
            let y = rect.bottom() - 1.5;
            ui.painter().line_segment([pos2(rect.left() + 6.0, y), pos2(rect.right() - 6.0, y)], Stroke::new(2.5, groups::color(group)));
        }
        let action = if response.secondary_clicked() { self.tab_menu(index) } else { None };
        if in_split {
            // A small split mark at the tab's top, accent on the page the keys act on.
            let mark = Rect::from_center_size(pos2(rect.center().x, rect.top() + 2.5), vec2(18.0, 3.0));
            ui.painter().rect_filled(mark, 1.5, if active { p.accent } else { p.muted.gamma_multiply(0.6) });
        }

        let close_rect = Rect::from_center_size(pos2(rect.right() - 15.0, rect.center().y), Vec2::splat(18.0));
        let dot = pos2(rect.left() + 13.0, rect.center().y);
        if tab.loading {
            let t = ui.input(|i| i.time) as f32 * 6.0;
            ui.painter().circle_filled(dot + 3.5 * vec2(t.cos(), t.sin()), 2.0, p.accent);
            // Background spinners don't need a smooth redraw.
            ui.ctx().request_repaint_after(Duration::from_millis(if active && window_in_front(ui.ctx()) { 33 } else { 250 }));
        } else if let Some(icon) = self.icon(&tab.url) {
            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            ui.painter().image(icon.id(), Rect::from_center_size(dot, Vec2::splat(16.0)), uv, Color32::WHITE);
        } else if icons::key(&tab.url).is_some() {
            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            ui.painter().image(self.placeholder.id(), Rect::from_center_size(dot, Vec2::splat(16.0)), uv, p.muted);
        } else {
            ui.painter().circle_filled(dot, 3.0, if active { p.accent } else { p.disabled });
        }
        let right = if show_close { close_rect.left() - 2.0 } else { rect.right() - 6.0 };
        let text_rect = Rect::from_min_max(pos2(rect.left() + 25.0, rect.top()), pos2(right, rect.bottom()));
        ui.painter().with_clip_rect(text_rect.intersect(ui.clip_rect())).text(
            text_rect.left_center(),
            egui::Align2::LEFT_CENTER,
            title,
            egui::FontId::proportional(13.0),
            if active { p.text } else { p.muted },
        );
        if show_close {
            let response = ui.interact(close_rect, id.with("close"), Sense::click());
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Close tab"));
            if response.hovered() {
                ui.painter().rect_filled(close_rect, 4, p.hover);
            }
            let c = close_rect.center();
            let stroke = Stroke::new(1.4, if response.hovered() { p.text } else { p.muted });
            ui.painter().line_segment([c + vec2(-3.5, -3.5), c + vec2(3.5, 3.5)], stroke);
            ui.painter().line_segment([c + vec2(3.5, -3.5), c + vec2(-3.5, 3.5)], stroke);
            close |= response.clicked();
        }
        TabClicks { selected, close, action, drag_started: response.drag_started() }
    }

    /// Starts, carries on and ends a tab drag. `slots` are where each tab and group label is drawn,
    /// `along_x` says whether the tabs run across (the strip) or down (the side list).
    fn drag_tabs(&mut self, ui: &egui::Ui, slots: &[(Rect, groups::DropTarget)], started: Option<usize>, along_x: bool) {
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if let (Some(index), Some(at)) = (started, pointer)
            && let Some((rect, _)) = slots.iter().find(|(_, t)| matches!(t, groups::DropTarget::Tab(i) if *i == index))
        {
            self.tab_drag = Some((self.tabs[index].id, at - rect.min));
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.tab_drag = None;
        }
        let (Some((id, _)), Some(at)) = (self.tab_drag, pointer) else { return };
        let Some(from) = self.tabs.iter().position(|t| t.id == id) else { return };
        // Only the pointer's position along the row counts, so a slightly wobbly drag still lands.
        let over = slots.iter().find(|(rect, _)| if along_x { rect.x_range().contains(at.x) } else { rect.y_range().contains(at.y) });
        if let Some((_, target)) = over {
            self.drag_tab_over(from, *target);
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }

    fn tab_list(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let width = ui.available_width();
        let new_tab = egui::Button::new(egui::RichText::new("+  New tab").color(palette().muted)).frame(false);
        if ui.add_sized([width, 30.0], new_tab).clicked() {
            self.open_tab(frame, HOME);
            self.request_address_focus();
        }
        let mut clicks = StripClicks::default();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let width = ui.available_width();
            let mut previous = None;
            let mut lifted = None;
            let radius = CornerRadius::same(settings::radius().min(12));
            for index in 0..self.tabs.len() {
                let group = self.tabs[index].group;
                if let Some(id) = group.filter(|_| group != previous) {
                    let (rect, _) = ui.allocate_exact_size(vec2(width, 28.0 * settings::density()), Sense::hover());
                    clicks.slots.push((rect, groups::DropTarget::Group(id)));
                    clicks.group_action = self.group_chip(ui, rect, id, true).map(|action| (id, action)).or(clicks.group_action);
                }
                previous = group;
                if !self.tab_shown(index) {
                    continue;
                }
                let (rect, _) = ui.allocate_exact_size(vec2(width, 34.0 * settings::density()), Sense::hover());
                let rect = if group.is_some() { rect.with_min_x(rect.left() + 10.0) } else { rect };
                clicks.slots.push((rect, groups::DropTarget::Tab(index)));
                if self.tab_drag.is_some_and(|(id, _)| id == self.tabs[index].id) {
                    lifted = Some((index, rect));
                    continue;
                }
                clicks.note(index, self.paint_tab(ui, index, rect, radius, true));
            }
            // The dragged tab is drawn last, above the others, where the pointer holds it.
            if let Some((index, rect)) = lifted {
                let moved = self.lifted_rect(ui, rect, ui.clip_rect(), false);
                clicks.note(index, self.paint_tab(ui, index, moved, radius, true));
            }
        });
        self.finish_strip(ui, frame, clicks, false);
    }

    /// Where the dragged tab is drawn: following the pointer along the row, kept inside the row.
    fn lifted_rect(&self, ui: &egui::Ui, slot: Rect, bounds: Rect, along_x: bool) -> Rect {
        let (Some((_, grab)), Some(at)) = (self.tab_drag, ui.input(|i| i.pointer.interact_pos())) else { return slot };
        let moved = if along_x {
            let left = (at.x - grab.x).clamp(bounds.left(), (bounds.right() - slot.width()).max(bounds.left()));
            slot.translate(vec2(left - slot.left(), 0.0))
        } else {
            let top = (at.y - grab.y).clamp(bounds.top(), (bounds.bottom() - slot.height()).max(bounds.top()));
            slot.translate(vec2(0.0, top - slot.top()))
        };
        let shadow = egui::Shadow { offset: [0, 2], blur: 10, spread: 0, color: Color32::from_black_alpha(70) };
        ui.painter().add(shadow.as_shape(moved, CornerRadius::same(settings::radius())));
        moved
    }

    fn finish_strip(&mut self, ui: &egui::Ui, frame: &eframe::Frame, clicks: StripClicks, along_x: bool) {
        let started = clicks.drag_started.filter(|_| clicks.close.is_none());
        self.finish_tab_clicks(ui.ctx(), frame, clicks.select, clicks.close, clicks.tab_action, clicks.group_action);
        self.drag_tabs(ui, &clicks.slots, started, along_x);
    }

    /// Applies what was clicked in the tabs once they are drawn, so no index changes mid-drawing.
    fn finish_tab_clicks(
        &mut self,
        ctx: &egui::Context,
        frame: &eframe::Frame,
        select: Option<usize>,
        close: Option<usize>,
        tab_action: Option<(usize, groups::TabAction)>,
        group_action: Option<(u64, groups::GroupAction)>,
    ) {
        if let Some((id, action)) = group_action {
            self.run_group_action(id, action, ctx, frame);
        } else if let Some((index, action)) = tab_action {
            self.run_tab_action(index, action);
        } else if let Some(index) = close {
            self.close(index, ctx, frame);
        } else if let Some(index) = select {
            self.select(index, frame);
        }
    }

    fn history_page(&mut self, ui: &mut egui::Ui) {
        let p = palette();
        let mut column = page_column(ui, 760.0);
        let ui = &mut column;
        let (mut done, mut clear, mut open, mut remove, mut layout) = (false, false, None, None, None);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("History").size(24.0).strong().color(p.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                done = ui.button("Done").clicked();
                layout = modules::layout_switch(ui, Module::History, modules::Layout::Page);
                let label = if self.confirm_clear { "Click again to clear everything" } else { "Clear all history" };
                clear = ui.add_enabled(!self.history.visits.is_empty(), egui::Button::new(label)).clicked();
            });
        });
        ui.add_space(10.0);
        let search = egui::TextEdit::singleline(&mut self.history_query)
            .hint_text("Search history")
            .desired_width(f32::INFINITY)
            .show(ui)
            .response
            .response;
        if search.changed() {
            self.history_view_stale = true;
        }
        if self.history_view_stale {
            self.history_view_stale = false;
            let words: Vec<String> = self.history_query.to_lowercase().split_whitespace().map(str::to_string).collect();
            self.history_matches = (0..self.history.visits.len())
                .rev()
                .filter(|&index| History::matches(&self.history.visits[index], &words))
                .collect();
        }
        ui.add_space(8.0);
        if self.history_matches.is_empty() {
            let text = if self.history.visits.is_empty() { "Pages you visit will show up here." } else { "Nothing matches that search." };
            ui.label(egui::RichText::new(text).color(p.muted));
        }
        let now = downloads::now();
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 42.0, self.history_matches.len(), |ui, rows| {
            let width = ui.available_width();
            for slot in rows {
                let visit = &self.history.visits[self.history_matches[slot]];
                let (rect, response) = ui.allocate_exact_size(vec2(width, 42.0), Sense::click());
                let name = if visit.title.is_empty() { visit.url.as_str() } else { visit.title.as_str() };
                response.widget_info(|| WidgetInfo::labeled(Role::Link, true, format!("{name}, {}", visit.url)));
                if response.hovered() {
                    ui.painter().rect_filled(rect, 6, p.hover);
                }
                if response.clicked() {
                    open = Some(visit.url.clone());
                }
                let when = ui.painter().text(
                    pos2(rect.right() - 40.0, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    history::ago(visit.last, now),
                    egui::FontId::proportional(12.0),
                    p.muted,
                );
                let text_rect = Rect::from_min_max(rect.min + vec2(10.0, 0.0), pos2(when.left() - 12.0, rect.bottom()));
                let painter = ui.painter().with_clip_rect(text_rect.intersect(ui.clip_rect()));
                painter.text(text_rect.left_top() + vec2(0.0, 5.0), egui::Align2::LEFT_TOP, name, egui::FontId::proportional(14.0), p.text);
                painter.text(text_rect.left_bottom() - vec2(0.0, 5.0), egui::Align2::LEFT_BOTTOM, history::host(&visit.url), egui::FontId::proportional(11.5), p.muted);
                let delete = Rect::from_center_size(pos2(rect.right() - 18.0, rect.center().y), Vec2::splat(24.0));
                let label = format!("Remove {name} from history");
                if icon_button(ui, delete, Icon::CloseWindow, &format!("{label} {slot}"), true).clicked() {
                    remove = Some(visit.url.clone());
                }
            }
        });
        if let Some(url) = remove {
            self.history.remove(&url);
            self.history_dirty = true;
            self.history_view_stale = true;
        } else if let Some(url) = open.filter(|url| allowed(url)) {
            self.go_to(url);
        }
        if clear {
            if self.confirm_clear {
                self.confirm_clear = false;
                self.history.visits.clear();
                self.history_dirty = true;
                self.history_view_stale = true;
                self.clear_engine_history(downloads::now() as f64);
            } else {
                self.confirm_clear = true;
            }
        }
        if let Some(layout) = layout {
            self.set_layout(Module::History, layout);
        } else if done {
            self.close_page();
        }
    }

    fn downloads_page(&mut self, ui: &mut egui::Ui) {
        let p = palette();
        let mut column = page_column(ui, 760.0);
        let ui = &mut column;
        let (mut done, mut clear, mut action, mut layout) = (false, false, None, None);
        let any_finished = self.downloads.borrow().iter().any(|d| !d.active());
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Downloads").size(24.0).strong().color(p.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                done = ui.button("Done").clicked();
                layout = modules::layout_switch(ui, Module::Downloads, modules::Layout::Page);
                clear = ui.add_enabled(any_finished, egui::Button::new("Clear finished")).clicked();
            });
        });
        ui.add_space(12.0);
        if self.downloads.borrow().is_empty() {
            ui.label(egui::RichText::new("Files you download will show up here.").color(p.muted));
        }
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for item in self.downloads.borrow().iter() {
                action = download_row(ui, item).map(|chosen| (item.id, chosen)).or(action);
            }
        });
        if let Some((id, chosen)) = action {
            self.run_download_action(id, chosen);
        }
        if clear {
            self.downloads.borrow_mut().retain(Download::active);
            self.downloads_dirty.set(true);
            self.session_dirty = true;
        }
        if let Some(layout) = layout {
            self.set_layout(Module::Downloads, layout);
        } else if done {
            self.close_page();
        }
    }

    fn run_download_action(&mut self, id: u64, action: DownloadAction) {
        let (operation, file) = match self.downloads.borrow().iter().find(|d| d.id == id) {
            Some(item) => (item.operation.clone(), item.path.clone()),
            None => return,
        };
        // The list stays unborrowed here: these calls can report back straight away.
        unsafe {
            match (action, operation) {
                (DownloadAction::Pause, Some(operation)) => drop(operation.Pause()),
                (DownloadAction::Resume, Some(operation)) => drop(operation.Resume()),
                (DownloadAction::Cancel, Some(operation)) => drop(operation.Cancel()),
                (DownloadAction::Open, _) => downloads::open_file(&file),
                (DownloadAction::Show, _) => downloads::show_in_folder(&file),
                (DownloadAction::Remove, _) => {
                    self.downloads.borrow_mut().retain(|d| d.id != id);
                    self.downloads_dirty.set(true);
                    self.session_dirty = true;
                }
                _ => {}
            }
        }
    }

    fn suggestions_list(&mut self, ui: &mut egui::Ui) {
        let p = palette();
        let width = ui.available_width();
        let mut open = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        for (index, item) in self.suggestions.iter().enumerate() {
            let (rect, response) = ui.allocate_exact_size(vec2(width, SUGGESTION_ROW), Sense::click());
            let name = if item.title.is_empty() { item.url.as_str() } else { item.title.as_str() };
            response.widget_info(|| WidgetInfo::labeled(Role::Link, true, format!("{name}, {}", item.url)));
            if response.hovered() || self.suggest_index == Some(index) {
                ui.painter().rect_filled(rect.shrink2(vec2(6.0, 1.0)), settings::radius().min(8), p.hover);
            }
            if response.clicked() {
                open = Some(item.url.clone());
            }
            let icon = if item.bookmarked { Icon::StarOn } else { Icon::Clock };
            let color = if item.bookmarked { p.accent } else { p.muted };
            paint_icon(ui.painter(), pos2(rect.left() + 26.0, rect.center().y), icon, Stroke::new(1.5, color));
            let painter = ui.painter().with_clip_rect(rect.shrink2(vec2(12.0, 0.0)));
            let title = painter.text(pos2(rect.left() + 50.0, rect.center().y), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(14.0), p.text);
            painter.text(pos2(title.right() + 14.0, rect.center().y), egui::Align2::LEFT_CENTER, history::host(&item.url), egui::FontId::proportional(12.0), p.muted);
        }
        if let Some(url) = open.filter(|url| allowed(url)) {
            self.go_to(url);
        }
    }

    /// Draws the tabs between `left` and `right` and returns where they end.
    fn tab_strip(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame, left: f32, right: f32) -> f32 {
        let full = ui.max_rect();
        // A group's label comes before its first tab; a collapsed group hides its other tabs.
        let mut items: Vec<Result<usize, (u64, f32)>> = Vec::new();
        let mut previous = None;
        for index in 0..self.tabs.len() {
            let group = self.tabs[index].group;
            if let Some(group) = group.filter(|_| group != previous).and_then(|id| self.group(id)) {
                let text = self.chip_text(group);
                let measured = ui.painter().layout_no_wrap(text, egui::FontId::proportional(12.0), Color32::WHITE).size().x;
                items.push(Err((group.id, (measured + 22.0).clamp(26.0, 150.0))));
            }
            previous = group;
            if self.tab_shown(index) {
                items.push(Ok(index));
            }
        }
        let labels: f32 = items.iter().filter_map(|item| item.err().map(|(_, w)| w)).sum();
        let count = items.iter().filter(|item| item.is_ok()).count().max(1) as f32;
        let width = ((right - left - 34.0 - labels) / count).clamp(16.0, 230.0);
        let mut clicks = StripClicks::default();
        let mut lifted = None;
        let corner = settings::radius();
        let radius = CornerRadius { nw: corner, ne: corner, sw: 0, se: 0 };
        let mut x = left;
        for item in items {
            match item {
                Err((id, chip)) => {
                    let rect = Rect::from_min_max(pos2(x, full.top() + 6.0), pos2(x + chip - 3.0, full.bottom()));
                    x += chip;
                    clicks.slots.push((rect, groups::DropTarget::Group(id)));
                    clicks.group_action = self.group_chip(ui, rect, id, false).map(|action| (id, action)).or(clicks.group_action);
                }
                Ok(index) => {
                    let rect = Rect::from_min_max(pos2(x, full.top() + 6.0), pos2(x + width - 2.0, full.bottom()));
                    x += width;
                    let show_close = width > 70.0 || (index == self.active && width > 40.0);
                    clicks.slots.push((rect, groups::DropTarget::Tab(index)));
                    if self.tab_drag.is_some_and(|(id, _)| id == self.tabs[index].id) {
                        lifted = Some((index, rect, show_close));
                        continue;
                    }
                    clicks.note(index, self.paint_tab(ui, index, rect, radius, show_close));
                }
            }
        }
        let plus = Rect::from_center_size(pos2(x + 16.0, full.center().y + 3.0), Vec2::splat(26.0));
        if icon_button(ui, plus, Icon::Plus, "New tab (Ctrl+T)", true).clicked() {
            self.open_tab(frame, HOME);
            self.request_address_focus();
        }
        if let Some((index, rect, show_close)) = lifted {
            let moved = self.lifted_rect(ui, rect, Rect::from_x_y_ranges(left..=x, full.y_range()), true);
            clicks.note(index, self.paint_tab(ui, index, moved, CornerRadius::same(corner), show_close));
        }
        self.finish_strip(ui, frame, clicks, true);
        plus.right() + 2.0
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let full = ui.max_rect();
        let Some(tab) = self.tabs.get(self.active) else { return };
        let (can_back, can_forward, loading) = (tab.can_back, tab.can_forward, tab.loading);
        let is_http = tab.url.to_ascii_lowercase().starts_with("http://");
        // Right-clicking an empty part of the toolbar picks which buttons show.
        let bare = ui.interact(full, ui.scope_id().with("toolbar-bare"), Sense::click());
        if bare.secondary_clicked() {
            self.toolbar_menu();
        }
        let mut slot = 0.0;
        let mut button = || {
            let rect = Rect::from_center_size(pos2(full.left() + 24.0 + slot * 34.0, full.center().y), Vec2::splat(30.0));
            slot += 1.0;
            rect
        };
        if icon_button(ui, button(), Icon::Back, "Back (Alt+Left)", can_back).clicked() {
            self.run(Command::Back, ui.ctx(), frame);
        }
        if self.settings.shows(settings::Tool::Forward) && icon_button(ui, button(), Icon::Forward, "Forward (Alt+Right)", can_forward).clicked() {
            self.run(Command::Forward, ui.ctx(), frame);
        }
        let (icon, label) = if loading { (Icon::Stop, "Stop") } else { (Icon::Reload, "Reload (Ctrl+R)") };
        if self.settings.shows(settings::Tool::Reload) && icon_button(ui, button(), icon, label, true).clicked() {
            if loading {
                if let Some(view) = self.view() {
                    let _ = unsafe { view.webview().Stop() };
                }
            } else {
                self.run(Command::Reload, ui.ctx(), frame);
            }
        }
        if self.settings.shows(settings::Tool::Home) && icon_button(ui, button(), Icon::Home, "Start page", true).clicked() {
            self.close_page();
            if let Some(view) = self.view() {
                let _ = view.load_url(HOME);
            }
        }
        let field_left = button().left() + 4.0;

        // The person's own order and choice of buttons, from Settings.
        let shown: Vec<settings::Tool> = self.settings.toolbar.iter().filter(|(tool, on)| *on && !tool.fixed()).map(|(tool, _)| *tool).collect();
        let first = full.right() - 10.0 - 34.0 * shown.len() as f32;
        let mut clicked = None;
        for (index, tool) in shown.iter().enumerate() {
            let rect = Rect::from_center_size(pos2(first + 17.0 + 34.0 * index as f32, full.center().y), Vec2::splat(30.0));
            let (icon, label, module) = match tool {
                settings::Tool::Bookmarks => (Icon::List, "Bookmarks (Ctrl+Shift+O)", Some(Module::Bookmarks)),
                settings::Tool::History => (Icon::Clock, "History (Ctrl+H)", Some(Module::History)),
                settings::Tool::Downloads => (Icon::Download, "Downloads (Ctrl+J)", Some(Module::Downloads)),
                settings::Tool::Groups => (Icon::Groups, "Tab groups (Ctrl+Shift+G)", Some(Module::Groups)),
                settings::Tool::Extensions => (Icon::Puzzle, "Extensions", Some(Module::Extensions)),
                settings::Tool::Settings => (Icon::Gear, "Settings (Ctrl+,)", Some(Module::Settings)),
                settings::Tool::Passwords => (Icon::Key, "Passwords, Proton Pass (Ctrl+Shift+X)", None),
                settings::Tool::Split => (Icon::Split, if self.split_shown() { "Leave split view" } else { "Split view with the next tab" }, None),
                settings::Tool::CopyLink if self.copied_at.is_some_and(|at| at.elapsed() < Duration::from_millis(1500)) => (Icon::Check, "Link copied", None),
                settings::Tool::CopyLink => (Icon::Copy, "Copy link", None),
                settings::Tool::Forward | settings::Tool::Reload | settings::Tool::Home | settings::Tool::Star => continue,
            };
            if icon_button(ui, rect, icon, label, true).clicked() {
                clicked = Some(*tool);
            }
            if module.is_some_and(|m| self.open_module == Some(m) || self.page == Some(m)) {
                let y = rect.bottom() - 1.0;
                gradient_line(ui.painter(), pos2(rect.left() + 8.0, y), pos2(rect.right() - 8.0, y), 2.0);
            }
            match tool {
                settings::Tool::Downloads => {
                    let running: Vec<f32> = self.downloads.borrow().iter().filter(|d| d.state == DownloadState::Running).map(|d| d.progress().unwrap_or(0.1)).collect();
                    if !running.is_empty() {
                        let share = running.iter().sum::<f32>() / running.len() as f32;
                        let (left, y) = (rect.left() + 6.0, rect.bottom() - 3.0);
                        ui.painter().line_segment([pos2(left, y), pos2(left + 18.0, y)], Stroke::new(2.0, palette().hover));
                        ui.painter().line_segment([pos2(left, y), pos2(left + 18.0 * share.max(0.08), y)], Stroke::new(2.0, palette().accent));
                    }
                }
                settings::Tool::Passwords if matches!(self.pass, PassState::Ready) => {
                    ui.painter().circle_filled(rect.right_top() + vec2(-7.0, 7.0), 3.0, palette().accent);
                }
                _ => {}
            }
        }
        match clicked {
            Some(settings::Tool::Passwords) => self.toggle_passwords(ui.ctx(), frame),
            Some(settings::Tool::Bookmarks) => self.toggle_module(Module::Bookmarks),
            Some(settings::Tool::History) => self.toggle_module(Module::History),
            Some(settings::Tool::Downloads) => self.toggle_module(Module::Downloads),
            Some(settings::Tool::Groups) => self.toggle_module(Module::Groups),
            Some(settings::Tool::Extensions) => self.toggle_module(Module::Extensions),
            Some(settings::Tool::Settings) => self.toggle_module(Module::Settings),
            Some(settings::Tool::Split) => self.toggle_split_button(frame),
            Some(settings::Tool::CopyLink) => {
                if let Some(tab) = self.tabs.get(self.active).filter(|t| !t.url.starts_with(HOME)) {
                    ui.ctx().copy_text(tab.url.clone());
                    self.copied_at = Some(Instant::now());
                    ui.ctx().request_repaint_after(Duration::from_millis(1600));
                }
            }
            Some(settings::Tool::Forward | settings::Tool::Reload | settings::Tool::Home | settings::Tool::Star) | None => {}
        }
        let field = Rect::from_min_max(
            pos2(field_left, full.top() + 6.0),
            pos2((first - 6.0).max(full.left() + 260.0), full.bottom() - 6.0),
        );
        self.address_rect = field;
        let window_focused = ui.input(|i| i.viewport().focused.unwrap_or(false));
        let border = if self.editing && window_focused { palette().accent } else { palette().hover };
        let field_radius = (f32::from(settings::radius()) * 1.9).min(field.height() / 2.0) as u8;
        ui.painter().rect(field, field_radius, palette().field, Stroke::new(1.0, border), egui::StrokeKind::Inside);

        let mut text_left = field.left() + 14.0;
        if is_http && !self.editing {
            let badge = ui.painter().text(
                pos2(text_left, field.center().y),
                egui::Align2::LEFT_CENTER,
                "Not secure",
                egui::FontId::proportional(12.0),
                palette().accent,
            );
            text_left = badge.right() + 10.0;
        }
        let star = if self.settings.shows(settings::Tool::Star) {
            let star = Rect::from_center_size(pos2(field.right() - 17.0, field.center().y), Vec2::splat(24.0));
            let (bookmarkable, bookmarked) = self.tabs.get(self.active).map_or((false, false), |t| {
                (self.shot.is_none() && !t.url.starts_with(HOME), self.bookmarks.iter().any(|b| b.url == t.url))
            });
            let star_icon = if bookmarked { Icon::StarOn } else { Icon::Star };
            if icon_button(ui, star, star_icon, "Bookmark this page (Ctrl+D)", bookmarkable).clicked() {
                self.toggle_bookmark();
            }
            star
        } else {
            Rect::from_min_max(pos2(field.right() - 8.0, field.top()), field.right_bottom())
        };
        let text_rect = Rect::from_min_max(pos2(text_left, field.top() + 1.0), pos2(star.left() - 4.0, field.bottom() - 1.0));
        if self.editing && !self.suggestions.is_empty() {
            let count = self.suggestions.len();
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
                self.suggest_index = Some(self.suggest_index.map_or(0, |index| (index + 1) % count));
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                self.suggest_index = self.suggest_index.and_then(|index| index.checked_sub(1));
            }
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(text_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let output = egui::TextEdit::singleline(&mut self.address)
            .id_salt("address")
            .hint_text("Search or enter address")
            .frame(egui::Frame::NONE)
            .desired_width(text_rect.width())
            .font(egui::FontId::proportional(14.0))
            .text_color(palette().text)
            .show(&mut child);
        let response = output.response.response.clone();
        if response.changed() {
            self.update_suggestions();
        }
        if response.clicked()
            && let Some(view) = self.view()
        {
            let _ = view.focus_parent();
        }
        if self.focus_address {
            response.request_focus();
        }
        if self.focus_address || response.gained_focus() {
            self.focus_address = false;
            let mut state = output.state;
            let all = egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(self.address.chars().count()),
            );
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), response.id);
        }
        let submitted = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        self.editing = response.has_focus() && window_focused;
        if submitted && !self.address.trim().is_empty() {
            let chosen = self.suggest_index.and_then(|index| self.suggestions.get(index)).map(|s| s.url.clone());
            self.go_to(chosen.unwrap_or_else(|| to_url(&self.address)));
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) && response.has_focus() {
            self.address = shown_url(&self.tabs[self.active].url).to_string();
            self.suggestions.clear();
            response.surrender_focus();
        }
        // A click on a suggestion takes focus first, so the list stays while the pointer is on it.
        if !self.editing && !self.suggest_hover {
            self.suggestions.clear();
            self.suggest_index = None;
        }
        if !self.editing && !response.has_focus() {
            let shown = shown_url(&self.tabs[self.active].url);
            if self.address != shown {
                self.address = shown.to_string();
            }
        }

        if loading {
            let t = (ui.input(|i| i.time) as f32 * 0.9).fract();
            let y = full.bottom() - 1.0;
            let w = full.width();
            ui.painter().line_segment(
                [pos2(full.left() + (t - 0.25).max(0.0) * w, y), pos2(full.left() + t * w, y)],
                Stroke::new(2.0, palette().accent),
            );
            // The loading line only needs to be smooth while someone is looking at the window.
            ui.ctx().request_repaint_after(Duration::from_millis(if window_in_front(ui.ctx()) { 33 } else { 250 }));
        }
    }

    /// The quick way to tidy the toolbar: a menu of every button with a tick on the ones showing.
    fn toolbar_menu(&mut self) {
        let mut items: Vec<menu::Item> = settings::TOOLS.iter().map(|t| menu::checked(t.2, self.settings.shows(t.0))).collect();
        items.push(menu::Item::Separator);
        items.push(menu::action("Customize toolbar..."));
        match menu::show(self.hwnd, &items) {
            Some(index) if index < settings::TOOL_COUNT => {
                let tool = settings::TOOLS[index].0;
                if let Some(entry) = self.settings.toolbar.iter_mut().find(|(t, _)| *t == tool) {
                    entry.1 = !entry.1;
                }
                self.settings_dirty = true;
            }
            Some(_) => {
                self.settings_tab = SettingsTab::Appearance;
                self.open_page(Module::Settings);
            }
            None => {}
        }
    }

    /// The Split view button: leaves split view, or splits the page with the tab after it.
    fn toggle_split_button(&mut self, frame: &eframe::Frame) {
        if self.split_shown() {
            self.run_tab_action(self.active, groups::TabAction::Split(groups::SplitAction::Exit));
        } else if self.tabs.len() > 1 {
            let other = if self.active + 1 < self.tabs.len() { self.active + 1 } else { self.active - 1 };
            self.run_tab_action(other, groups::TabAction::Split(groups::SplitAction::With));
            self.sync_views(frame);
        }
    }

    /// In split view each page has a small handle above it: filled in the accent for the page the
    /// toolbar and keys act on, faint for the others. Clicking a handle makes that page the active one.
    fn split_handles(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame, page: Rect) {
        let shown = self.shown_tabs();
        if shown.len() < 2 || self.page.is_some() {
            return;
        }
        let p = palette();
        let mut chosen = None;
        for (&index, pane) in shown.iter().zip(split_panes(page, shown.len())) {
            let strip = Rect::from_min_size(pane.min, vec2(pane.width(), SPLIT_HANDLE));
            let id = ui.scope_id().with(("split-handle", self.tabs[index].id));
            let response = ui.interact(strip, id, Sense::click());
            let active = index == self.active;
            // The handle widens when its page becomes the active one.
            let grow = ui.ctx().animate_bool_with_time(id, active, 0.18);
            let width = egui::lerp(28.0..=64.0, grow) + if response.hovered() { 8.0 } else { 0.0 };
            let pill = Rect::from_center_size(strip.center(), vec2(width, 4.0));
            let color = if active { p.accent } else if response.hovered() { p.muted } else { p.hover };
            ui.painter().rect_filled(pill, 2, color);
            let title = self.tabs[index].title.clone();
            response.widget_info(|| WidgetInfo::selected(Role::Tab, true, active, format!("Split page: {title}")));
            if response.clicked() {
                chosen = Some(index);
            }
        }
        if let Some(index) = chosen {
            self.select(index, frame);
        }
    }

    fn place_page(&mut self, rect: Rect, ppp: f32) {
        self.page_rect = rect;
        self.ppp = ppp;
        let shown = self.shown_tabs();
        let panes: Vec<Rect> = split_panes(rect, shown.len()).into_iter().map(|pane| if shown.len() > 1 { split_view(pane) } else { pane }).collect();
        let px = |r: Rect| [(r.min.x * ppp).round() as i32, (r.min.y * ppp).round() as i32, (r.width() * ppp).round() as i32, (r.height() * ppp).round() as i32];
        let key: Vec<(u64, [i32; 4])> = shown.iter().zip(&panes).map(|(&index, pane)| (self.tabs[index].id, px(*pane))).collect();
        if key != self.page_key && rect.width() > 0.0 && rect.height() > 0.0 {
            self.page_key = key;
            // New and woken pages start at the active pane's place.
            let active = shown.iter().position(|&i| i == self.active).and_then(|i| panes.get(i)).copied().unwrap_or(rect);
            self.page_px = web_rect(active, ppp);
            for (&index, pane) in shown.iter().zip(&panes) {
                if let Some(view) = &self.tabs[index].view {
                    let _ = view.set_bounds(web_rect(*pane, ppp));
                }
            }
            if let Some(panel) = &self.panel {
                let _ = panel.set_bounds(self.panel_bounds());
            }
        }
    }

    fn capture_page(&self) {
        let Some(view) = self.view() else { return };
        let bus = self.bus.clone();
        let result = unsafe {
            match SHCreateMemStream(None) {
                Some(stream) => {
                    let reader = stream.clone();
                    view.webview().CapturePreview(
                        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                        &stream,
                        &CapturePreviewCompletedHandler::create(Box::new(move |result| {
                            bus.send(Msg::Preview(result.ok().and_then(|_| read_stream(&reader))));
                            Ok(())
                        })),
                    )
                }
                None => Err(windows::core::Error::from_thread()),
            }
        };
        if result.is_err() {
            self.bus.send(Msg::Preview(None));
        }
    }

    fn screenshot_step(&mut self, ctx: &egui::Context) {
        let loading = self.tabs.get(self.active).is_none_or(|t| t.loading);
        let failed = self.error.is_some();
        let Some(shot) = &mut self.shot else { return };
        shot.frames += 1;
        ctx.request_repaint();
        if shot.frames >= 120 && (!loading || shot.frames >= 1800) && !shot.asked {
            shot.asked = true;
            if failed {
                self.request_window_picture(ctx);
            } else {
                self.capture_page();
            }
        }
    }

    fn bars(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let side_tabs = self.settings.side_tabs;
        let density = settings::density();
        egui::Panel::top("title_bar")
            .exact_size((if side_tabs { 44.0 } else { 40.0 }) * density)
            .show_separator_line(side_tabs)
            .frame(egui::Frame::new().fill(palette().bg))
            .show(ui, |ui| self.title_bar(ui, frame));
        if side_tabs {
            egui::Panel::left("side_tabs")
                .exact_size(SIDE_TABS_WIDTH)
                .frame(egui::Frame::new().fill(palette().bg).inner_margin(egui::Margin::same(6)))
                .show(ui, |ui| self.tab_list(ui, frame));
        } else {
            egui::Panel::top("toolbar")
                .exact_size(44.0 * density)
                .frame(egui::Frame::new().fill(palette().bar))
                .show(ui, |ui| self.toolbar(ui, frame));
        }
        if !self.bookmarks.is_empty() {
            egui::Panel::top("bookmarks")
                .exact_size(30.0 * density)
                .frame(egui::Frame::new().fill(palette().bar).inner_margin(egui::Margin::symmetric(10, 0)))
                .show(ui, |ui| self.bookmark_bar(ui, frame));
        }
        if self.notice.is_some() {
            egui::Panel::top("notice")
                .exact_size(40.0)
                .frame(egui::Frame::new().fill(palette().field).inner_margin(egui::Margin::symmetric(14, 0)))
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        if ui.button("Dismiss").clicked() {
                            self.notice = None;
                        }
                        if let Some(text) = &self.notice {
                            ui.add(egui::Label::new(egui::RichText::new(text).color(palette().text)).truncate());
                        }
                    });
                });
        }
        if self.renaming.is_some() {
            egui::Panel::top("rename")
                .exact_size(42.0)
                .frame(egui::Frame::new().fill(palette().field).inner_margin(egui::Margin::symmetric(14, 0)))
                .show(ui, |ui| self.rename_bar(ui));
        }
        if let Some((store, id)) = self.store_offer() {
            egui::Panel::top("store")
                .exact_size(42.0)
                .frame(egui::Frame::new().fill(palette().field).inner_margin(egui::Margin::symmetric(14, 0)))
                .show(ui, |ui| self.store_bar(ui, store, id));
        }
        // The update note slides down from under the toolbar rather than appearing at once.
        let opened = ui.ctx().animate_bool_with_time(egui::Id::unique("update-banner"), self.update_banner.is_some(), 0.25);
        if opened > 0.0 {
            egui::Panel::top("update")
                .exact_size(44.0 * opened)
                .frame(egui::Frame::new().fill(palette().field.lerp_to_gamma(palette().accent, 0.1)).inner_margin(egui::Margin::symmetric(14, 0)))
                .show(ui, |ui| self.update_bar(ui, frame));
        }
        if self.show_banner {
            egui::Panel::top("passwords")
                .exact_size(40.0)
                .frame(egui::Frame::new().fill(palette().field).inner_margin(egui::Margin::symmetric(14, 0)))
                .show(ui, |ui| self.password_banner(ui));
        }
        self.docked_panel(ui, frame);
    }

    fn play_intro(&mut self, ctx: &egui::Context) {
        let Some(started) = self.intro else { return };
        let t = started.elapsed().as_secs_f32() / INTRO_SECONDS;
        let skipped = ctx.input(|i| {
            i.pointer.any_pressed() || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        });
        if t >= 1.0 || skipped {
            self.intro = None;
        } else {
            paint_intro(ctx, t, self.calm_intro);
            ctx.request_repaint();
        }
    }

    fn request_window_picture(&self, ctx: &egui::Context) {
        let bus = self.bus.clone();
        ctx.request_screenshot(move |image| bus.send(Msg::WindowPicture(image)));
    }

    fn finish_shot(&self, image: &egui::ColorImage, ctx: &egui::Context) {
        let Some(shot) = &self.shot else { return };
        let ppp = ctx.pixels_per_point();
        let origin = ((self.page_rect.min.x * ppp).round() as i64, (self.page_rect.min.y * ppp).round() as i64);
        match save_shot(image, shot.preview.as_deref(), origin, &shot.path) {
            Ok(()) => ctx.send_viewport_cmd(ViewportCommand::Close),
            Err(e) => {
                eprintln!("could not save the picture: {e}");
                std::process::exit(1);
            }
        }
    }
}

impl eframe::App for Browser {
    // Clear, so the floating panel's window can be see-through; the main window's panels cover all of it.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.settings.history_days == Some(0) {
            self.downloads.borrow_mut().retain(|d| d.active());
            self.downloads_dirty.set(true);
            self.session_dirty = true;
            self.history_dirty = true;
        }
        if self.session_dirty {
            self.save_session();
        }
        self.save_settings();
        if self.history_dirty {
            self.save_history();
        }
        let updating = self.update_allowed
            && (self.settings.auto_update || self.update_restart)
            && update::start_install(&self.data.join("Updates"), self.update_restart || self.relaunch);
        if self.relaunch
            && !updating
            && let Err(e) = profiles::launch(profile_name(), &[profiles::RESTARTED_ARG])
        {
            eprintln!("could not restart: {e}");
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.tabs.is_empty() && self.error.is_none() {
            // Show the logo first, because starting the engine holds the window for a moment.
            if self.intro.is_some() && ctx.cumulative_pass_nr() < 2 {
                paint_intro(&ctx, 0.0, self.calm_intro);
                ctx.request_repaint();
                return;
            }
            self.restore_tabs(frame);
            self.load_icons();
            self.check_for_pass();
            self.refresh_extensions();
            self.intro = self.intro.map(|_| Instant::now());
            if self.shot.is_none() {
                self.clean_history();
            }
            if self.settings.auto_update {
                self.check_for_updates(false);
            }
        }
        if self.hwnd.is_none() {
            self.hwnd = style_window(frame);
            self.owner.set(self.hwnd.map_or(0, |h| h.0 as isize));
        }
        self.refresh_weather();
        self.pump(&ctx, frame);
        self.sync_request_filter();
        self.sync_tracking_prevention();
        self.shortcuts(&ctx, frame);
        if self.session_dirty || self.downloads_dirty.get() {
            let now = ctx.input(|i| i.time);
            if now - self.session_saved_at >= 2.0 {
                self.session_saved_at = now;
                self.save_session();
            } else {
                ctx.request_repaint_after(Duration::from_secs(2));
            }
        }
        if self.history_dirty {
            let now = ctx.input(|i| i.time);
            if now - self.history_saved_at >= 60.0 {
                self.history_saved_at = now;
                self.save_history();
            } else {
                ctx.request_repaint_after(Duration::from_secs(60));
            }
        }
        if self.settings.history_days.is_some_and(|days| days > 0)
            && self.cleaned_at.is_some_and(|at| at.elapsed() > Duration::from_secs(24 * 60 * 60))
        {
            self.clean_history();
        }
        self.sleep_background_tabs(&ctx);
        self.step_password_import(&ctx);
        // Windows hands focus to the frame on Alt+Tab, so give it back to the page.
        let foreground = self.hwnd.is_some_and(|hwnd| unsafe { GetForegroundWindow() } == hwnd);
        if foreground && !self.was_foreground && !self.editing && self.panel.is_none() && self.shot.is_none()
            && let Some(view) = self.view()
        {
            let _ = view.focus();
        }
        self.was_foreground = foreground;
        // A click on the bars has to pull keyboard focus back out of the page.
        if self.shot.is_none() && ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(view) = self.view() {
                let _ = view.focus_parent();
            }
        }

        if !self.fullscreen {
            self.bars(ui, frame);
        }
        let edge = if self.fullscreen || ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            0
        } else {
            RESIZE_EDGE as i8 - 1
        };
        let page = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(palette().bg).inner_margin(egui::Margin { left: edge, right: edge, top: 0, bottom: edge }))
            .show(ui, |ui| {
                let rect = ui.max_rect();
                match self.page {
                    Some(Module::Settings) => self.settings_page(ui, frame),
                    Some(Module::History) => self.history_page(ui),
                    Some(Module::Downloads) => self.downloads_page(ui),
                    Some(Module::Bookmarks) => self.bookmarks_page(ui),
                    Some(module @ (Module::Groups | Module::Extensions)) => self.module_page(ui, module, frame),
                    None => {
                        if let Some(error) = &self.error {
                            ui.centered_and_justified(|ui| ui.colored_label(palette().text, error.as_str()));
                        }
                    }
                }
                rect
            })
            .inner;
        self.place_page(page, ctx.pixels_per_point());
        self.sync_views(frame);
        self.split_handles(ui, frame, page);
        self.floating_panel(&ctx, frame);
        self.suggestion_popup(&ctx);
        if !self.fullscreen {
            resize_edges(&ctx);
        }

        if let Some(tab) = self.tabs.get(self.active) {
            let title = match profile_name() {
                "" => format!("{} - {APP_NAME}", tab.title),
                name => format!("{} - {APP_NAME} ({name})", tab.title),
            };
            if title != self.title {
                ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
                self.title = title;
            }
        }
        self.play_intro(&ctx);
        self.screenshot_step(&ctx);
    }
}

/// Whether the window is focused and not minimised: only then do animations need every frame.
fn window_in_front(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().focused.unwrap_or(true) && !i.viewport().minimized.unwrap_or(false))
}

/// Whether Windows reports a screen reader (Narrator, NVDA and the like) running.
fn screen_reader_running() -> bool {
    let mut running = BOOL(0);
    let asked = unsafe { SystemParametersInfoW(SPI_GETSCREENREADER, 0, Some((&raw mut running).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    asked.is_ok() && running.as_bool()
}

/// Follows the person's Windows setting for turning animations off.
fn animations_enabled() -> bool {
    let mut enabled = BOOL(1);
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    asked.is_err() || enabled.as_bool()
}

/// The logo's scale and turn, the name's opacity and the cover's opacity at `t` (0 to 1).
fn intro_frame(t: f32, calm: bool) -> (f32, f32, f32, f32) {
    let pop = (t / 0.5).clamp(0.0, 1.0) - 1.0;
    let overshoot = 1.0 + 2.70158 * pop.powi(3) + 1.70158 * pop.powi(2);
    let cover = 1.0 - ((t - 0.68) / 0.32).clamp(0.0, 1.0);
    let name = ((t - 0.3) / 0.25).clamp(0.0, 1.0) * cover;
    // With Windows animations off, nothing moves: the name and the cover only fade.
    if calm {
        return (1.0, 0.0, name, cover);
    }
    (0.6 + 0.4 * overshoot, -pop.powi(3) * std::f32::consts::FRAC_PI_2, name, cover)
}

fn paint_intro(ctx: &egui::Context, t: f32, calm: bool) {
    let (scale, turn, name, cover) = intro_frame(t, calm);
    let screen = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("intro")));
    painter.rect_filled(screen, 0, palette().bg.gamma_multiply(cover));
    let center = screen.center() - vec2(0.0, 34.0);

    let reach = screen.size().min_elem() * 0.62;
    let mut glow = egui::Mesh::default();
    glow.colored_vertex(center, palette().accent.gamma_multiply(0.3 * cover * scale));
    for i in 0..=64 {
        let a = i as f32 / 64.0 * std::f32::consts::TAU;
        glow.colored_vertex(center + reach * vec2(a.cos(), a.sin()), Color32::TRANSPARENT);
        if i > 0 {
            glow.add_triangle(0, i, i + 1);
        }
    }
    painter.add(glow);

    let outline = |half: f32| -> Vec<Pos2> {
        let radius = half * 0.28;
        let (sin, cos) = (turn + std::f32::consts::FRAC_PI_4).sin_cos();
        [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
            .into_iter()
            .enumerate()
            .flat_map(|(corner, (x, y)): (usize, (f32, f32))| {
                (0..=6).map(move |step| {
                    let a = (corner as f32 * 90.0 + step as f32 * 15.0).to_radians();
                    let (px, py) = (x * (half - radius) + radius * a.cos(), y * (half - radius) + radius * a.sin());
                    center + vec2(px * cos - py * sin, px * sin + py * cos)
                })
            })
            .collect()
    };
    let half = 30.0 * scale;
    let accent = palette().accent;
    let (top, bottom) = (accent.lerp_to_gamma(Color32::WHITE, 0.18), accent.lerp_to_gamma(Color32::BLACK, 0.16));
    // The plain shape gives smooth edges, which a gradient mesh doesn't have.
    painter.add(egui::Shape::convex_polygon(outline(half), palette().accent.gamma_multiply(cover), Stroke::NONE));
    let mut mark = egui::Mesh::default();
    mark.colored_vertex(center, top.lerp_to_gamma(bottom, 0.5).gamma_multiply(cover));
    let ring = outline(half - 0.6);
    let span = half * std::f32::consts::SQRT_2;
    for (i, point) in ring.iter().enumerate() {
        let shade = ((point.y - center.y + span) / (2.0 * span)).clamp(0.0, 1.0);
        mark.colored_vertex(*point, top.lerp_to_gamma(bottom, shade).gamma_multiply(cover));
        mark.add_triangle(0, i as u32 + 1, (i as u32 + 1) % ring.len() as u32 + 1);
    }
    painter.add(mark);

    painter.text(
        center + vec2(0.0, 74.0 + if calm { 0.0 } else { (1.0 - ((t - 0.3) / 0.25).clamp(0.0, 1.0)) * 8.0 }),
        egui::Align2::CENTER_CENTER,
        APP_NAME,
        egui::FontId::proportional(30.0),
        palette().text.gamma_multiply(name),
    );
}

fn web_rect(rect: Rect, ppp: f32) -> WebRect {
    WebRect {
        position: PhysicalPosition::new((rect.min.x * ppp).round() as i32, (rect.min.y * ppp).round() as i32).into(),
        size: PhysicalSize::new((rect.width() * ppp).round() as u32, (rect.height() * ppp).round() as u32).into(),
    }
}

/// Height of the strip above each page in split view, which holds its handle.
const SPLIT_HANDLE: f32 = 10.0;

/// The part of a split pane the page fills; the strip above it holds the handle.
fn split_view(pane: Rect) -> Rect {
    if pane.height() > SPLIT_HANDLE * 4.0 { pane.with_min_y(pane.top() + SPLIT_HANDLE) } else { pane }
}

/// Splits the page area for split view: side by side for two or three pages, a grid of four.
/// With more than one page there is a margin around them, so each sits on its own card.
fn split_panes(rect: Rect, count: usize) -> Vec<Rect> {
    const GAP: f32 = 6.0;
    let rect = if count > 1 { Rect::from_min_max(pos2(rect.left() + GAP, rect.top()), rect.max - vec2(GAP, GAP)) } else { rect };
    let column = |i: usize, of: usize, r: Rect| {
        let w = (r.width() - GAP * (of - 1) as f32) / of as f32;
        Rect::from_min_size(pos2(r.left() + i as f32 * (w + GAP), r.top()), vec2(w, r.height()))
    };
    match count {
        0 | 1 => vec![rect],
        2 | 3 => (0..count).map(|i| column(i, count, rect)).collect(),
        _ => {
            let h = (rect.height() - GAP) / 2.0;
            let top = Rect::from_min_size(rect.min, vec2(rect.width(), h));
            let bottom = Rect::from_min_size(pos2(rect.left(), rect.top() + h + GAP), vec2(rect.width(), h));
            vec![column(0, 2, top), column(1, 2, top), column(0, 2, bottom), column(1, 2, bottom)]
        }
    }
}

/// Background tabs stay loaded but hand their spare memory back to the system.
fn rest(view: &WebView, resting: bool) {
    let _ = view.set_visible(!resting);
    if !resting && let Ok(engine) = view.webview().cast::<ICoreWebView2_3>() {
        let _ = unsafe { engine.Resume() };
    }
    if let Ok(engine) = view.webview().cast::<ICoreWebView2_19>() {
        let level = if resting {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        };
        let _ = unsafe { engine.SetMemoryUsageTargetLevel(level) };
    }
}

fn profile(view: &WebView) -> windows::core::Result<ICoreWebView2Profile7> {
    unsafe { view.webview().cast::<ICoreWebView2_13>()?.Profile()?.cast() }
}

fn style_window(window: &impl HasWindowHandle) -> Option<HWND> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Win32(raw) = handle.as_raw() else { return None };
    let hwnd = HWND(raw.hwnd.get() as _);
    let round = DWMWCP_ROUND;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const round).cast(),
            size_of_val(&round) as u32,
        );
        // One pixel of frame is what gives a borderless window the normal Windows shadow.
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cyTopHeight: 1, ..Default::default() });
    }
    Some(hwnd)
}

fn engine_error(detail: &str) -> String {
    format!("The Chromium engine could not start. Installing the Microsoft WebView2 Runtime usually fixes this.\n\n{detail}")
}

/// Draws Ferrite's own text in Windows' interface font, Segoe UI, hinted to the pixel grid so it is
/// as sharp as the rest of Windows. egui's built-in fonts stay behind it for emoji and symbols.
fn load_fonts(ctx: &egui::Context) {
    let folder = std::env::var_os("WINDIR").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join("Fonts");
    let mut fonts = egui::FontDefinitions::default();
    let sharp = egui::FontTweak { hinting: Some(true), subpixel_binning: Some(false), ..Default::default() };
    for (name, file, family) in [("Segoe UI", "segoeui.ttf", egui::FontFamily::Proportional), ("Consolas", "consola.ttf", egui::FontFamily::Monospace)] {
        // A missing font leaves egui's own in place.
        if let Ok(bytes) = fs::read(folder.join(file)) {
            fonts.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_owned(bytes).tweak(sharp.clone())));
            fonts.families.entry(family).or_default().insert(0, name.into());
        }
    }
    ctx.set_fonts(fonts);
    ctx.all_styles_mut(|style| {
        use egui::{FontId, TextStyle};
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Body, FontId::proportional(13.5)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Heading, FontId::proportional(20.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        style.spacing.button_padding = vec2(10.0, 4.0);
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.animation_time = 0.12;
    });
}

fn apply_theme(ctx: &egui::Context) {
    let p = palette();
    let mut visuals = if p.is_light() { egui::Visuals::light() } else { egui::Visuals::dark() };
    visuals.text_options.subpixel_binning = false;
    // Flat buttons that only show a fill when pointed at, like the rest of the window.
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.weak_bg_fill = p.field;
    visuals.widgets.inactive.bg_fill = p.field;
    visuals.widgets.hovered.weak_bg_fill = p.hover;
    visuals.widgets.hovered.bg_fill = p.hover;
    visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    visuals.widgets.active.weak_bg_fill = p.hover.lerp_to_gamma(p.accent, 0.25);
    visuals.widgets.active.bg_stroke = Stroke::NONE;
    visuals.popup_shadow = egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if p.is_light() { 40 } else { 90 }) };
    visuals.selection.bg_fill = p.accent.gamma_multiply(0.45);
    visuals.selection.stroke = Stroke::new(1.0, p.text);
    visuals.hyperlink_color = p.accent;
    visuals.panel_fill = p.bg;
    let corner = CornerRadius::same(settings::radius().div_ceil(2));
    for widget in [&mut visuals.widgets.noninteractive, &mut visuals.widgets.inactive, &mut visuals.widgets.hovered, &mut visuals.widgets.active, &mut visuals.widgets.open] {
        widget.corner_radius = corner;
    }
    visuals.window_corner_radius = CornerRadius::same(settings::radius() + 2);
    visuals.menu_corner_radius = CornerRadius::same(settings::radius());
    ctx.set_visuals(visuals);
}

/// A line that blends from the accent into the gradient colour.
fn gradient_line(painter: &egui::Painter, from: Pos2, to: Pos2, width: f32) {
    let p = palette();
    let mut mesh = egui::Mesh::default();
    let normal = (to - from).normalized().rot90() * width / 2.0;
    for (point, color) in [(from, p.accent), (to, p.accent2)] {
        mesh.colored_vertex(point - normal, color);
        mesh.colored_vertex(point + normal, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(mesh);
}

fn page_background() -> (u8, u8, u8, u8) {
    let bg = palette().bg;
    (bg.r(), bg.g(), bg.b(), 255)
}

fn request_kind(context: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    match context {
        // The tab's own page never gets here, so a document request is always a frame inside it.
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "sub_frame",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xhr",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT => "csp_report",
        _ => "other",
    }
}

/// Borderless windows keep a thin strip at their edges for resizing; works for the panel window too.
fn resize_edges(ctx: &egui::Context) {
    let (maximized, pointer, pressed) = ctx.input(|i| {
        (i.viewport().maximized.unwrap_or(false), i.pointer.hover_pos(), i.pointer.primary_pressed())
    });
    let Some(p) = pointer.filter(|_| !maximized) else { return };
    let r = ctx.content_rect();
    let (w, e) = (p.x <= r.left() + RESIZE_EDGE, p.x >= r.right() - RESIZE_EDGE);
    let (n, s) = (p.y <= r.top() + RESIZE_EDGE, p.y >= r.bottom() - RESIZE_EDGE);
    let (direction, cursor) = match (w, e, n, s) {
        (true, _, true, _) => (ResizeDirection::NorthWest, CursorIcon::ResizeNwSe),
        (_, true, true, _) => (ResizeDirection::NorthEast, CursorIcon::ResizeNeSw),
        (true, _, _, true) => (ResizeDirection::SouthWest, CursorIcon::ResizeNeSw),
        (_, true, _, true) => (ResizeDirection::SouthEast, CursorIcon::ResizeNwSe),
        (true, ..) => (ResizeDirection::West, CursorIcon::ResizeHorizontal),
        (_, true, ..) => (ResizeDirection::East, CursorIcon::ResizeHorizontal),
        (_, _, true, _) => (ResizeDirection::North, CursorIcon::ResizeVertical),
        (_, _, _, true) => (ResizeDirection::South, CursorIcon::ResizeVertical),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if pressed {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

fn page_column(ui: &mut egui::Ui, widest: f32) -> egui::Ui {
    let area = ui.max_rect();
    let half = (area.width() - 40.0).clamp(240.0, widest) / 2.0;
    let rect = Rect::from_min_max(pos2(area.center().x - half, area.top() + 24.0), pos2(area.center().x + half, area.bottom()));
    ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)))
}

fn download_row(ui: &mut egui::Ui, item: &Download) -> Option<DownloadAction> {
    let p = palette();
    let mut action = None;
    let missing = item.state == DownloadState::Done && !std::path::Path::new(&item.path).exists();
    egui::Frame::new().fill(p.bar).corner_radius(8).inner_margin(12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width() - 210.0).max(120.0));
                ui.add(egui::Label::new(egui::RichText::new(item.name()).size(14.0).color(p.text)).truncate());
                let status = if missing { "File moved or deleted".to_string() } else { item.status() };
                ui.label(egui::RichText::new(status).size(12.0).color(p.muted));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut button = |label: &str, chosen: DownloadAction| {
                    if ui.button(label).on_hover_text(format!("{label} {}", item.name())).clicked() {
                        action = Some(chosen);
                    }
                };
                match item.state {
                    DownloadState::Running => {
                        button("Cancel", DownloadAction::Cancel);
                        button("Pause", DownloadAction::Pause);
                    }
                    DownloadState::Paused => {
                        button("Cancel", DownloadAction::Cancel);
                        button("Resume", DownloadAction::Resume);
                    }
                    DownloadState::Done if !missing => {
                        button("Remove", DownloadAction::Remove);
                        button("Show in folder", DownloadAction::Show);
                        button("Open", DownloadAction::Open);
                    }
                    _ => button("Remove", DownloadAction::Remove),
                }
            });
        });
        if item.active() {
            ui.add_space(6.0);
            let bar = egui::ProgressBar::new(item.progress().unwrap_or(0.0)).desired_height(4.0).fill(p.accent);
            ui.add(bar);
        }
    });
    ui.add_space(6.0);
    action
}

/// Whether two addresses are the same page, ignoring the part after `#`.
fn same_page(a: &str, b: &str) -> bool {
    a.split('#').next() == b.split('#').next()
}

fn swatch(ui: &mut egui::Ui, color: Color32, name: &str, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, name));
    ui.painter().circle_filled(rect.center(), 10.5, color);
    if selected || response.hovered() || response.has_focus() {
        ui.painter().circle_stroke(rect.center(), 13.5, Stroke::new(2.0, palette().text));
    }
    response.on_hover_text(name)
}

/// Text made safe to place in a page, since titles come from websites.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// The kind of picture, read from its first bytes; anything else is refused.
fn picture_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

/// Keeps a widget's part of the start page, or cuts it out.
fn keep_section(page: &str, key: &str, on: bool) -> String {
    let (start, end) = (format!("<!--{key}{{-->"), format!("<!--}}{key}-->"));
    match (page.find(&start), page.find(&end)) {
        (Some(from), Some(to)) if on => format!("{}{}{}", &page[..from], &page[from + start.len()..to], &page[to + end.len()..]),
        (Some(from), Some(to)) => format!("{}{}", &page[..from], &page[to + end.len()..]),
        _ => page.to_string(),
    }
}

/// A row of site tiles: the saved icon when there is one, else the site's first letter.
fn tiles(title: &str, sites: &[(String, String)], icon_folder: &std::path::Path) -> String {
    if sites.is_empty() {
        return String::new();
    }
    let mut html = format!("<nav class=\"tiles\" aria-label=\"{0}\"><h2>{0}</h2>", escape(title));
    for (url, name) in sites.iter().filter(|(url, _)| history::worth_keeping(url)) {
        let host = history::host(url);
        let icon = match icons::key(url).filter(|key| icon_folder.join(format!("{key}.png")).is_file()) {
            Some(key) => format!("<img src=\"/icon/{key}.png\" alt=\"\">"),
            None => escape(&host.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default()),
        };
        let name = if name.trim().is_empty() { host } else { name.trim() };
        html.push_str(&format!("<a class=\"tile\" href=\"{}\" title=\"{}\"><span class=\"icon\">{icon}</span><span class=\"name\">{}</span></a>", escape(url), escape(url), escape(name)));
    }
    html.push_str("</nav>");
    html
}

fn start_page(data: &std::path::Path) -> String {
    let engine = search_engine();
    let mut page = START_PAGE
        .replace("/*theme*/", &palette().css())
        .replace("https://duckduckgo.com/", engine.action)
        .replace("name=\"q\"", &format!("name=\"{}\"", engine.field))
        .replace("Search the web", &format!("Search with {}", engine.name));
    for (key, _) in settings::WIDGETS {
        page = keep_section(&page, key, settings::widget_on(key));
    }
    let dot = if changelog::unseen(data) { r#"<span class="dot"></span><span class="hidden">, not read yet</span>"# } else { "" };
    page = page.replace("<!--dot-->", dot);
    let icon_folder = data.join("Icons");
    if settings::widget_on("topsites") {
        let mut visits = History::load(&data.join("History.txt")).map(|h| h.visits).unwrap_or_default();
        visits.sort_by(|a, b| b.count.cmp(&a.count).then(b.last.cmp(&a.last)));
        let top: Vec<(String, String)> = visits.into_iter().take(8).map(|v| (v.url, v.title)).collect();
        page = page.replace("<!--topsites-->", &tiles("Most visited", &top, &icon_folder));
    }
    if settings::widget_on("bookmarks") {
        let marks: Vec<(String, String)> = saved::read(&data.join("Bookmarks.txt")).unwrap_or_default().into_iter().take(8).map(|e| (e.url, e.title)).collect();
        page = page.replace("<!--bookmarks-->", &tiles("Bookmarks", &marks, &icon_folder));
    }
    if settings::widget_on("weather") {
        page = page.replace("<!--weather-->", &weather::widget(data));
    }
    page = page.replace("<!--customize-->", &customize_panel(data));
    if settings::wallpaper_on() && data.join("Wallpaper.img").is_file() {
        page = page.replacen("<body>", "<body class=\"wallpaper\">", 1);
    }
    page
}

/// The start page's Customize button and the panel it opens: which widgets show, and the weather's
/// city and unit. Sending it goes to `START_CHOICE`, which Ferrite reads instead of loading.
fn customize_panel(data: &std::path::Path) -> String {
    let mut html = format!("<details class=\"customize\"><summary>Customize</summary><form action=\"{}\" method=\"get\"><h2>Start page</h2>", START_CHOICE.trim_end_matches('?'));
    for (key, name) in settings::WIDGETS {
        let on = if settings::widget_on(key) { " checked" } else { "" };
        html.push_str(&format!("<label><input type=\"checkbox\" name=\"w\" value=\"{key}\"{on}>{}</label>", escape(name)));
    }
    let city = weather::load_place(data).map(|p| p.name).unwrap_or_default();
    let fahrenheit = settings::fahrenheit();
    html.push_str(&format!(
        "<input class=\"city\" name=\"city\" value=\"{}\" placeholder=\"City for the weather\" aria-label=\"City for the weather\" autocomplete=\"off\" maxlength=\"80\">\
         <div class=\"units\"><label><input type=\"radio\" name=\"unit\" value=\"c\"{}>\u{b0}C</label><label><input type=\"radio\" name=\"unit\" value=\"f\"{}>\u{b0}F</label></div>\
         <p class=\"note\">Only the city's map position is sent, to Open-Meteo.</p><button type=\"submit\">Save</button></form></details>",
        escape(&city),
        if fahrenheit { "" } else { " checked" },
        if fahrenheit { " checked" } else { "" },
    ));
    html
}

fn home_response(path: &str) -> Response<Cow<'static, [u8]>> {
    let data = data_folder();
    const HTML: &str = "text/html; charset=utf-8";
    let missing = (404, "text/plain", Vec::new());
    let (status, kind, body) = match path {
        "/" => (200, HTML, start_page(&data).into_bytes()),
        "/whats-new" => {
            changelog::mark_seen(&data);
            (200, HTML, changelog::page(&palette().css()).into_bytes())
        }
        "/clock.js" => (200, "text/javascript; charset=utf-8", CLOCK_SCRIPT.as_bytes().to_vec()),
        "/wallpaper" => fs::read(data.join("Wallpaper.img")).ok().and_then(|b| picture_type(&b).map(|kind| (200, kind, b))).unwrap_or(missing),
        _ => match path.strip_prefix("/icon/").and_then(|name| name.strip_suffix(".png")).filter(|key| icons::is_key(key)) {
            Some(key) => fs::read(data.join("Icons").join(format!("{key}.png"))).map_or(missing, |b| (200, "image/png", b)),
            None => missing,
        },
    };
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, kind)
        .header("Content-Security-Policy", HOME_CSP)
        .header("Cache-Control", "no-store")
        .body(Cow::Owned(body))
        .expect("static response headers are valid")
}

fn read_stream(stream: &IStream) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 65536];
    unsafe {
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
        loop {
            let mut read = 0;
            stream.Read(chunk.as_mut_ptr().cast(), chunk.len() as u32, Some(&mut read)).ok().ok()?;
            if read == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..read as usize]);
        }
    }
    Some(bytes)
}

fn save_shot(
    window: &egui::ColorImage,
    page: Option<&[u8]>,
    origin: (i64, i64),
    path: &std::path::Path,
) -> Result<(), String> {
    let raw: Vec<u8> = window.pixels.iter().flat_map(|p| [p.r(), p.g(), p.b(), 255]).collect();
    let mut canvas = image::RgbaImage::from_raw(window.size[0] as u32, window.size[1] as u32, raw)
        .ok_or("the window picture had the wrong size")?;
    if let Some(png) = page {
        let picture = image::load_from_memory(png).map_err(|e| e.to_string())?.to_rgba8();
        image::imageops::replace(&mut canvas, &picture, origin.0, origin.1);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    canvas.save(path).map_err(|e| e.to_string())
}

#[derive(Clone, Copy)]
enum Icon {
    Back,
    Forward,
    Reload,
    Stop,
    Home,
    Plus,
    Key,
    Minimize,
    Maximize,
    Restore,
    CloseWindow,
    Star,
    StarOn,
    Gear,
    Clock,
    Download,
    List,
    Groups,
    Puzzle,
    Split,
    Copy,
    Check,
}

fn icon_button(ui: &mut egui::Ui, rect: Rect, icon: Icon, label: &str, enabled: bool) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect, ui.scope_id().with(label), sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    // The hover fill fades in and out instead of snapping.
    let shown = ui.ctx().animate_bool_with_time(response.id, enabled && response.hovered(), 0.12);
    if shown > 0.0 {
        let pressed = if response.is_pointer_button_down_on() { 0.94 } else { 1.0 };
        ui.painter().rect_filled(rect.scale_from_center(pressed), 7, palette().hover.gamma_multiply(shown));
    }
    let color = match icon {
        Icon::StarOn => palette().accent,
        _ if !enabled => palette().disabled,
        _ if response.hovered() => palette().text,
        _ => palette().muted,
    };
    paint_icon(ui.painter(), rect.center(), icon, Stroke::new(1.7, color));
    response
}

fn caption_button(ui: &mut egui::Ui, rect: Rect, icon: Icon, label: &str, danger: bool) -> egui::Response {
    let response = ui.interact(rect, ui.scope_id().with(label), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    if response.hovered() {
        ui.painter().rect_filled(rect, 0, if danger { CLOSE_RED } else { palette().hover });
    }
    let color = if response.hovered() { Color32::WHITE } else { palette().muted };
    paint_icon(ui.painter(), rect.center(), icon, Stroke::new(1.1, color));
    response
}

fn paint_icon(painter: &egui::Painter, c: Pos2, icon: Icon, stroke: Stroke) {
    let line = |points: &[(f32, f32)]| {
        let points = points.iter().map(|&(x, y)| c + vec2(x, y)).collect();
        painter.add(egui::Shape::line(points, stroke));
    };
    match icon {
        Icon::Back => {
            line(&[(6.0, 0.0), (-6.0, 0.0)]);
            line(&[(-1.0, -5.0), (-6.0, 0.0), (-1.0, 5.0)]);
        }
        Icon::Forward => {
            line(&[(-6.0, 0.0), (6.0, 0.0)]);
            line(&[(1.0, -5.0), (6.0, 0.0), (1.0, 5.0)]);
        }
        Icon::Reload => {
            let arc: Vec<(f32, f32)> = (0..=24)
                .map(|i| {
                    let a = (-10.0 + i as f32 * 310.0_f32 / 24.0).to_radians();
                    (6.0 * a.cos(), 6.0 * a.sin())
                })
                .collect();
            line(&arc);
            line(&[(1.6, -9.0), (3.0, -5.2), (-0.9, -4.5)]);
        }
        Icon::Stop => {
            line(&[(-5.0, -5.0), (5.0, 5.0)]);
            line(&[(5.0, -5.0), (-5.0, 5.0)]);
        }
        Icon::Home => {
            line(&[(-7.0, 0.0), (0.0, -6.5), (7.0, 0.0)]);
            line(&[(-5.0, -1.0), (-5.0, 6.0), (5.0, 6.0), (5.0, -1.0)]);
        }
        Icon::Plus => {
            line(&[(-5.5, 0.0), (5.5, 0.0)]);
            line(&[(0.0, -5.5), (0.0, 5.5)]);
        }
        Icon::Key => {
            painter.circle_stroke(c + vec2(-4.0, 0.0), 3.6, stroke);
            line(&[(-0.4, 0.0), (7.5, 0.0), (7.5, 3.0)]);
            line(&[(4.5, 0.0), (4.5, 2.5)]);
        }
        Icon::Minimize => line(&[(-5.0, 0.5), (5.0, 0.5)]),
        Icon::Maximize => line(&[(-5.0, -5.0), (5.0, -5.0), (5.0, 5.0), (-5.0, 5.0), (-5.0, -5.0)]),
        Icon::Restore => {
            line(&[(-5.0, -2.5), (2.5, -2.5), (2.5, 5.0), (-5.0, 5.0), (-5.0, -2.5)]);
            line(&[(-2.5, -2.5), (-2.5, -5.0), (5.0, -5.0), (5.0, 2.5), (2.5, 2.5)]);
        }
        Icon::CloseWindow => {
            line(&[(-5.0, -5.0), (5.0, 5.0)]);
            line(&[(5.0, -5.0), (-5.0, 5.0)]);
        }
        Icon::Clock => {
            painter.circle_stroke(c, 6.8, stroke);
            line(&[(0.0, -3.8), (0.0, 0.0), (2.8, 1.8)]);
        }
        Icon::Download => {
            line(&[(0.0, -6.5), (0.0, 3.0)]);
            line(&[(-4.0, -0.8), (0.0, 3.2), (4.0, -0.8)]);
            line(&[(-6.0, 6.0), (6.0, 6.0)]);
        }
        Icon::Gear => {
            painter.circle_stroke(c, 3.4, stroke);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let spoke = vec2(a.cos(), a.sin());
                painter.line_segment([c + spoke * 5.2, c + spoke * 7.6], stroke);
            }
        }
        Icon::Groups => {
            line(&[(-7.0, -2.0), (-7.0, -6.0), (1.0, -6.0), (1.0, -2.0)]);
            line(&[(-1.0, -2.0), (-1.0, -4.0), (7.0, -4.0), (7.0, 0.0)]);
            line(&[(-7.0, -2.0), (7.0, -2.0), (7.0, 6.0), (-7.0, 6.0), (-7.0, -2.0)]);
        }
        Icon::Puzzle => {
            line(&[(-6.0, -6.0), (-1.5, -6.0)]);
            painter.circle_stroke(c + vec2(0.0, -6.5), 1.6, stroke);
            line(&[(1.5, -6.0), (6.0, -6.0), (6.0, -1.5)]);
            painter.circle_stroke(c + vec2(6.5, 0.0), 1.6, stroke);
            line(&[(6.0, 1.5), (6.0, 6.0), (-6.0, 6.0), (-6.0, -6.0)]);
        }
        Icon::List => {
            for y in [-4.5, 0.0, 4.5] {
                painter.circle_filled(c + vec2(-5.5, y), 1.1, stroke.color);
                line(&[(-2.5, y), (6.0, y)]);
            }
        }
        Icon::Split => {
            line(&[(-7.0, -5.5), (-1.2, -5.5), (-1.2, 5.5), (-7.0, 5.5), (-7.0, -5.5)]);
            line(&[(1.2, -5.5), (7.0, -5.5), (7.0, 5.5), (1.2, 5.5), (1.2, -5.5)]);
        }
        Icon::Copy => {
            line(&[(-2.0, -6.0), (6.0, -6.0), (6.0, 3.0)]);
            line(&[(-6.0, -2.5), (3.0, -2.5), (3.0, 6.5), (-6.0, 6.5), (-6.0, -2.5)]);
        }
        Icon::Check => line(&[(-5.5, 0.5), (-1.5, 4.5), (6.0, -4.5)]),
        Icon::Star | Icon::StarOn => {
            let point = |i: usize, radius: f32| {
                let a = (-90.0 + i as f32 * 36.0_f32).to_radians();
                (radius * a.cos(), radius * a.sin())
            };
            let outline: Vec<(f32, f32)> = (0..=10).map(|i| point(i, if i % 2 == 0 { 7.0 } else { 3.0 })).collect();
            line(&outline);
            if matches!(icon, Icon::StarOn) {
                let core = (0..5).map(|i| point(i * 2 + 1, 3.0)).map(|(x, y)| c + vec2(x, y)).collect();
                painter.add(egui::Shape::convex_polygon(core, stroke.color, Stroke::NONE));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_page_widgets_switch_on_and_off_and_titles_are_made_safe() {
        let page = "a<!--clock{-->CLOCK<!--}clock-->b";
        assert_eq!(keep_section(page, "clock", true), "aCLOCKb");
        assert_eq!(keep_section(page, "clock", false), "ab");
        assert_eq!(keep_section(page, "search", false), page);
        assert_eq!(escape(r#"<script>"x"&'y'"#), "&lt;script&gt;&quot;x&quot;&amp;&#39;y&#39;");
        let folder = std::env::temp_dir();
        let html = tiles("Most visited", &[("https://a.example/".into(), "<b>Hi</b>".into()), ("javascript:alert(1)".into(), "bad".into())], &folder);
        assert!(html.contains("&lt;b&gt;Hi&lt;/b&gt;") && html.contains("href=\"https://a.example/\""));
        assert!(!html.contains("javascript"), "only web addresses become tiles");
        assert!(tiles("Bookmarks", &[], &folder).is_empty());
        let (all_off, all_on) = (START_PAGE.to_string(), START_PAGE.to_string());
        let stripped = settings::WIDGETS.iter().fold(all_off, |page, (key, _)| keep_section(&page, key, false));
        assert!(!stripped.contains("<form") && !stripped.contains("clock.js") && !stripped.contains("<ul>"));
        let kept = settings::WIDGETS.iter().fold(all_on, |page, (key, _)| keep_section(&page, key, true));
        assert!(kept.contains("<form") && kept.contains("clock.js") && !kept.contains("{-->"));
    }

    #[test]
    fn only_real_pictures_become_wallpapers() {
        assert_eq!(picture_type(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
        assert_eq!(picture_type(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(picture_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(picture_type(b"GIF89a"), Some("image/gif"));
        assert_eq!(picture_type(b"<html>"), None);
        assert_eq!(picture_type(b"MZ\x90\0"), None);
        assert!(icons::is_key("example.com") && !icons::is_key("..") && !icons::is_key("a/b") && !icons::is_key(""));
    }

    #[test]
    fn address_bar_tells_sites_from_searches() {
        assert_eq!(to_url("example.com"), "https://example.com");
        assert_eq!(to_url(" example.com/a?b=1 "), "https://example.com/a?b=1");
        assert_eq!(to_url("http://example.com"), "http://example.com");
        assert_eq!(to_url("localhost:3000"), "http://localhost:3000");
        assert_eq!(to_url("192.168.1.1"), "http://192.168.1.1");
        assert_eq!(to_url("rust browser"), format!("{}rust%20browser", search_engine().prefix()));
        assert_eq!(to_url("3.14"), format!("{}3.14", search_engine().prefix()));
        assert_eq!(to_url("e.g."), format!("{}e.g.", search_engine().prefix()));
        assert_eq!(to_url("c++"), format!("{}c%2B%2B", search_engine().prefix()));
    }

    #[test]
    fn address_bar_never_runs_scripts_or_opens_files() {
        for input in ["javascript:alert(1)", "file:///C:/Windows/win.ini", "data:text/html,hi"] {
            assert!(to_url(input).starts_with(&search_engine().prefix()), "{input}");
        }
    }

    #[test]
    fn pages_can_only_lead_to_web_addresses() {
        assert!(allowed("https://example.com") && allowed("HTTP://example.com") && allowed("about:blank"));
        assert!(allowed(&PROTON_PASS.panel_url()));
        assert!(!allowed("chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/popup.html"));
        for url in ["file:///C:/x", "javascript:alert(1)", "ms-settings:", "mailto:a@b.c"] {
            assert!(!allowed(url), "{url}");
        }
    }

    #[test]
    fn intro_starts_covered_and_ends_clear() {
        assert_eq!(intro_frame(0.0, false), (0.6, std::f32::consts::FRAC_PI_2, 0.0, 1.0));
        let (scale, turn, name, cover) = intro_frame(1.0, false);
        assert!((scale - 1.0).abs() < 1e-4 && turn.abs() < 1e-4 && name == 0.0 && cover == 0.0);
        assert!(intro_frame(0.6, false).2 == 1.0 && intro_frame(0.6, false).3 == 1.0);
    }

    #[test]
    fn calm_intro_never_moves_the_logo() {
        for t in [0.0, 0.2, 0.5, 0.8, 1.0] {
            let (scale, turn, ..) = intro_frame(t, true);
            assert!(scale == 1.0 && turn == 0.0);
        }
        assert_eq!(intro_frame(1.0, true).3, 0.0);
    }

    #[test]
    fn a_chosen_page_is_recognised_despite_its_fragment() {
        assert!(same_page("https://a.example/x#top", "https://a.example/x"));
        assert!(!same_page("https://a.example/x", "https://a.example/y"));
    }

    #[test]
    fn page_shortcuts_need_ctrl() {
        assert!(matches!(accelerator('T' as u32, true, false, false), Some(Command::NewTab)));
        assert!(matches!(accelerator(VK_TAB.0 as u32, true, true, false), Some(Command::PrevTab)));
        assert!(accelerator('T' as u32, false, false, false).is_none());
        assert!(accelerator('T' as u32, true, false, true).is_none());
        assert!(matches!(accelerator('X' as u32, true, true, false), Some(Command::Passwords)));
        assert!(accelerator('X' as u32, true, false, false).is_none());
        assert!(matches!(accelerator('T' as u32, true, true, false), Some(Command::ReopenTab)));
        assert!(matches!(accelerator('D' as u32, true, false, false), Some(Command::Bookmark)));
        assert!(matches!(accelerator(VK_COMMA, true, false, false), Some(Command::Settings)));
        assert!(matches!(accelerator('H' as u32, true, false, false), Some(Command::History)));
        assert!(matches!(accelerator('J' as u32, true, false, false), Some(Command::Downloads)));
    }
}

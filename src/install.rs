//! Installing, uninstalling and offering Ferrite as the default browser, all for the current user.

use std::{
    env, fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

use eframe::egui;
use windows::{
    Win32::{
        Foundation::ERROR_SUCCESS,
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile},
            Registry::{
                HKEY, HKEY_CURRENT_USER, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RRF_RT_REG_SZ, RegDeleteKeyValueW,
                RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
            },
        },
        UI::{
            Shell::{IShellLinkW, ShellExecuteW, ShellLink},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, Interface, PCWSTR, w},
};

use crate::{logo, saved};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const PROG_ID: &str = "FerriteURL";
const CLIENT_KEY: &str = r"Software\Clients\StartMenuInternet\Ferrite";
const REGISTERED_APPS: &str = r"Software\RegisteredApplications";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Ferrite";
const USER_CHOICE: &str = r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice";

fn set_text(root: HKEY, key: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    let (key_text, name_text) = (HSTRING::from(key), name.map(HSTRING::from));
    let name_pointer = name_text.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
    let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let status = unsafe {
        RegSetKeyValueW(root, &key_text, name_pointer, REG_SZ.0, Some(wide.as_ptr().cast()), (wide.len() * 2) as u32)
    };
    if status == ERROR_SUCCESS { Ok(()) } else { Err(format!("could not write {key} to the registry")) }
}

fn set_number(root: HKEY, key: &str, name: &str, value: u32) -> Result<(), String> {
    let status = unsafe {
        RegSetKeyValueW(root, &HSTRING::from(key), &HSTRING::from(name), REG_DWORD.0, Some((&raw const value).cast()), 4)
    };
    if status == ERROR_SUCCESS { Ok(()) } else { Err(format!("could not write {key} to the registry")) }
}

fn read_text(root: HKEY, key: &str, name: &str) -> Option<String> {
    let mut buffer = [0u16; 260];
    let mut bytes = (buffer.len() * 2) as u32;
    let mut kind = REG_VALUE_TYPE::default();
    let status = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_SZ,
            Some(&mut kind),
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    (status == ERROR_SUCCESS).then(|| {
        let length = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..length])
    })
}

/// Lists Ferrite with Windows as a browser. Windows still lets only the person pick the default.
pub fn register_browser(root: HKEY, exe: &Path) -> Result<(), String> {
    let exe = exe.to_string_lossy();
    let open_page = format!("\"{exe}\" \"%1\"");
    let open_app = format!("\"{exe}\"");
    let icon = format!("{exe},0");
    let class = format!(r"Software\Classes\{PROG_ID}");
    let capabilities = format!(r"{CLIENT_KEY}\Capabilities");
    set_text(root, &class, None, "Ferrite Web Address")?;
    set_text(root, &class, Some("URL Protocol"), "")?;
    set_text(root, &class, Some("FriendlyTypeName"), "Ferrite Web Address")?;
    set_text(root, &format!(r"{class}\DefaultIcon"), None, &icon)?;
    set_text(root, &format!(r"{class}\shell\open\command"), None, &open_page)?;
    set_text(root, CLIENT_KEY, None, "Ferrite")?;
    set_text(root, &format!(r"{CLIENT_KEY}\DefaultIcon"), None, &icon)?;
    set_text(root, &format!(r"{CLIENT_KEY}\shell\open\command"), None, &open_app)?;
    set_text(root, &capabilities, Some("ApplicationName"), "Ferrite")?;
    set_text(root, &capabilities, Some("ApplicationDescription"), "A fast, private web browser")?;
    set_text(root, &capabilities, Some("ApplicationIcon"), &icon)?;
    set_text(root, &format!(r"{capabilities}\StartMenu"), Some("StartMenuInternet"), "Ferrite")?;
    for scheme in ["http", "https"] {
        set_text(root, &format!(r"{capabilities}\URLAssociations"), Some(scheme), PROG_ID)?;
    }
    set_text(root, REGISTERED_APPS, Some("Ferrite"), &capabilities)
}

fn unregister_browser(root: HKEY) {
    unsafe {
        let _ = RegDeleteKeyValueW(root, &HSTRING::from(REGISTERED_APPS), w!("Ferrite"));
        let _ = RegDeleteTreeW(root, &HSTRING::from(CLIENT_KEY));
        let _ = RegDeleteTreeW(root, &HSTRING::from(format!(r"Software\Classes\{PROG_ID}")));
    }
}

pub fn is_default() -> bool {
    read_text(HKEY_CURRENT_USER, USER_CHOICE, "ProgId").is_some_and(|id| id == PROG_ID)
}

/// Registers this copy and opens Ferrite's page in Windows' default apps settings.
pub fn offer_as_default() -> Result<(), String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    register_browser(HKEY_CURRENT_USER, &exe)?;
    let opened = unsafe {
        ShellExecuteW(None, w!("open"), w!("ms-settings:defaultapps?registeredAppUser=Ferrite"), None, None, SW_SHOWNORMAL)
    };
    if opened.0 as isize > 32 { Ok(()) } else { Err("Windows Settings could not be opened".into()) }
}

fn install_dir() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join("Programs").join("Ferrite"))
}

fn start_menu() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("APPDATA")?).join(r"Microsoft\Windows\Start Menu\Programs"))
}

fn create_shortcut(exe: &Path, shortcut: &Path) -> Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.message())?;
        link.SetPath(&HSTRING::from(exe)).map_err(|e| e.message())?;
        link.SetIconLocation(&HSTRING::from(exe), 0).map_err(|e| e.message())?;
        link.SetDescription(w!("A fast, private web browser")).map_err(|e| e.message())?;
        let file: IPersistFile = link.cast().map_err(|e| e.message())?;
        file.Save(&HSTRING::from(shortcut), true).map_err(|e| e.message())
    }
}

pub fn installed_exe() -> Option<PathBuf> {
    Some(install_dir()?.join("ferrite.exe"))
}

/// True only for the installed copy, so builds and portable copies never replace themselves.
pub fn is_installed() -> bool {
    let real = |path: PathBuf| fs::canonicalize(path).ok();
    matches!((env::current_exe().ok().and_then(real), installed_exe().and_then(real)), (Some(a), Some(b)) if a == b)
}

/// Swaps in a new version; the person's shortcuts and default-browser choice stay as they are.
pub fn update_program(source: &Path) -> Result<(), String> {
    let dir = install_dir().ok_or("install folder not found")?;
    if !dir.join("ferrite.exe").is_file() {
        return Err("Ferrite is not installed".into());
    }
    swap_program(source, &dir)?;
    // The closed window's program file stays locked for a moment after it gives up the session.
    let previous = dir.join("ferrite.previous");
    for _ in 0..40 {
        if !previous.exists() || fs::remove_file(&previous).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    if read_text(HKEY_CURRENT_USER, UNINSTALL_KEY, "InstallLocation").is_some_and(|location| Path::new(&location) == dir) {
        let _ = set_text(HKEY_CURRENT_USER, UNINSTALL_KEY, Some("DisplayVersion"), env!("CARGO_PKG_VERSION"));
    }
    Ok(())
}

fn swap_program(source: &Path, dir: &Path) -> Result<PathBuf, String> {
    let exe = dir.join("ferrite.exe");
    let incoming = dir.join("ferrite.new");
    fs::copy(source, &incoming).map_err(|e| format!("could not copy Ferrite: {e}"))?;
    // A running program's file can be moved aside but not replaced.
    let previous = dir.join("ferrite.previous");
    let _ = fs::remove_file(&previous);
    if exe.exists() && fs::rename(&exe, &previous).is_err() {
        let _ = fs::remove_file(&incoming);
        return Err("close Ferrite and try again".into());
    }
    if let Err(e) = fs::rename(&incoming, &exe) {
        let _ = fs::rename(&previous, &exe);
        return Err(format!("could not put Ferrite in place: {e}"));
    }
    let _ = fs::remove_file(&previous);
    Ok(exe)
}

/// Copies the program in and registers it. Saved tabs, bookmarks and logins are never touched.
fn install_to(source: &Path, dir: &Path, menu: &Path, root: HKEY) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(menu).map_err(|e| e.to_string())?;
    let exe = swap_program(source, dir)?;

    create_shortcut(&exe, &menu.join("Ferrite.lnk"))?;
    register_browser(root, &exe)?;
    let text = exe.to_string_lossy();
    let size = fs::metadata(&exe).map_or(0, |m| (m.len() / 1024) as u32);
    set_text(root, UNINSTALL_KEY, Some("DisplayName"), "Ferrite")?;
    set_text(root, UNINSTALL_KEY, Some("DisplayVersion"), env!("CARGO_PKG_VERSION"))?;
    set_text(root, UNINSTALL_KEY, Some("Publisher"), "Ferrite")?;
    set_text(root, UNINSTALL_KEY, Some("DisplayIcon"), &format!("{text},0"))?;
    set_text(root, UNINSTALL_KEY, Some("InstallLocation"), &dir.to_string_lossy())?;
    set_text(root, UNINSTALL_KEY, Some("UninstallString"), &format!("\"{text}\" --uninstall"))?;
    set_number(root, UNINSTALL_KEY, "NoModify", 1)?;
    set_number(root, UNINSTALL_KEY, "NoRepair", 1)?;
    set_number(root, UNINSTALL_KEY, "EstimatedSize", size)?;
    Ok(exe)
}

fn remove_registration(menu: &Path, root: HKEY) {
    let _ = fs::remove_file(menu.join("Ferrite.lnk"));
    unregister_browser(root);
    let _ = unsafe { RegDeleteTreeW(root, &HSTRING::from(UNINSTALL_KEY)) };
}

/// Removes the program but keeps the person's data. The folder goes once this process has exited.
fn uninstall() -> Result<(), String> {
    let (dir, menu) = (install_dir().ok_or("install folder not found")?, start_menu().ok_or("Start menu not found")?);
    let data = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("data folder not found")?).join("Ferrite");
    if saved::lock(&data.join("Session.lock")).is_none() {
        return Err("close Ferrite and try again".into());
    }
    remove_registration(&menu, HKEY_CURRENT_USER);
    // Only ever the exact install folder, and only when running from it.
    let running_from = env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf));
    if running_from.as_deref() == Some(dir.as_path()) {
        let system = env::var_os("SystemRoot").ok_or("Windows folder not found")?;
        Command::new(Path::new(&system).join("System32").join("cmd.exe"))
            .current_dir(&system)
            .raw_arg(format!("/c ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"", dir.display()))
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

enum Stage {
    Ready,
    Installed(PathBuf),
    Removed,
    Failed(String),
}

struct Setup {
    removing: bool,
    stage: Stage,
    logo: Option<egui::TextureHandle>,
}

impl eframe::App for Setup {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let logo = self.logo.get_or_insert_with(|| {
            let image = egui::ColorImage::from_rgba_unmultiplied([128, 128], &logo::logo_rgba(128));
            ctx.load_texture("logo", image, egui::TextureOptions::LINEAR)
        });
        let logo = logo.clone();
        egui::CentralPanel::default().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(14.0);
                ui.add(egui::Image::new(&logo).fit_to_exact_size(egui::vec2(84.0, 84.0)));
                let title = if self.removing { "Uninstall Ferrite" } else { "Install Ferrite" };
                ui.label(egui::RichText::new(title).size(24.0).strong());
                ui.add_space(8.0);
                let text = match &self.stage {
                    Stage::Ready if self.removing => "Removes the app. Your bookmarks, history and logins stay on this PC.".to_string(),
                    Stage::Ready => "Installs for your Windows account. No administrator rights needed.".to_string(),
                    Stage::Installed(_) => "Ferrite is installed and in your Start menu.".to_string(),
                    Stage::Removed => "Ferrite has been removed.".to_string(),
                    Stage::Failed(e) => format!("That didn't work: {e}."),
                };
                ui.label(text);
                ui.add_space(16.0);
                match &self.stage {
                    Stage::Ready | Stage::Failed(_) => {
                        let action = if self.removing { "Uninstall" } else { "Install" };
                        if ui.add_sized([150.0, 34.0], egui::Button::new(action)).clicked() {
                            self.stage = if self.removing {
                                uninstall().map_or_else(Stage::Failed, |()| Stage::Removed)
                            } else {
                                run_install().map_or_else(Stage::Failed, Stage::Installed)
                            };
                        }
                    }
                    Stage::Installed(exe) => {
                        if ui.add_sized([150.0, 34.0], egui::Button::new("Open Ferrite")).clicked() {
                            let _ = Command::new(exe).spawn();
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    Stage::Removed => {
                        if ui.add_sized([150.0, 34.0], egui::Button::new("Close")).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                }
            });
        });
    }
}

fn run_install() -> Result<PathBuf, String> {
    let source = env::current_exe().map_err(|e| e.to_string())?;
    let (dir, menu) = (install_dir().ok_or("install folder not found")?, start_menu().ok_or("Start menu not found")?);
    install_to(&source, &dir, &menu, HKEY_CURRENT_USER)
}

/// True when this copy of the program is the installer.
pub fn is_setup_program() -> bool {
    env::current_exe().ok().and_then(|exe| exe.file_stem().map(|s| s.to_string_lossy().to_lowercase())).is_some_and(|stem| stem.contains("setup"))
}

pub fn run_setup(removing: bool) -> eframe::Result {
    let icon = egui::IconData { rgba: logo::logo_rgba(64), width: 64, height: 64 };
    let viewport = egui::ViewportBuilder::default()
        .with_title(if removing { "Uninstall Ferrite" } else { "Ferrite Setup" })
        .with_inner_size([460.0, 300.0])
        .with_resizable(false)
        .with_maximize_button(false)
        .with_icon(std::sync::Arc::new(icon));
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "Ferrite Setup",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(Setup { removing, stage: Stage::Ready, logo: None }))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{KEY_ALL_ACCESS, RegCloseKey, RegLoadAppKeyW};

    // A private registry file, so tests never touch the real Windows registry.
    fn private_registry(file: &Path) -> HKEY {
        let mut key = HKEY::default();
        let status = unsafe { RegLoadAppKeyW(&HSTRING::from(file), &mut key, KEY_ALL_ACCESS.0, 0, None) };
        assert_eq!(status, ERROR_SUCCESS);
        key
    }

    #[test]
    fn install_update_and_remove() {
        let root = env::temp_dir().join(format!("ferrite-install-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (dir, menu) = (root.join("Programs").join("Ferrite"), root.join("Menu"));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("Ferrite-Setup.exe");
        fs::write(&source, "version one").unwrap();
        let registry = private_registry(&root.join("hive.dat"));

        let exe = install_to(&source, &dir, &menu, registry).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "version one");
        assert!(menu.join("Ferrite.lnk").is_file());
        let quoted = format!("\"{}\"", exe.display());
        assert_eq!(read_text(registry, r"Software\Classes\FerriteURL\shell\open\command", ""), Some(format!("{quoted} \"%1\"")));
        assert_eq!(read_text(registry, UNINSTALL_KEY, "UninstallString"), Some(format!("{quoted} --uninstall")));
        assert_eq!(read_text(registry, &format!(r"{CLIENT_KEY}\Capabilities\URLAssociations"), "https").as_deref(), Some(PROG_ID));
        assert!(read_text(registry, REGISTERED_APPS, "Ferrite").is_some());

        fs::write(&source, "version two").unwrap();
        install_to(&source, &dir, &menu, registry).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "version two");
        assert!(!dir.join("ferrite.new").exists() && !dir.join("ferrite.previous").exists());

        remove_registration(&menu, registry);
        assert!(!menu.join("Ferrite.lnk").exists());
        assert!(read_text(registry, UNINSTALL_KEY, "DisplayName").is_none());
        assert!(read_text(registry, REGISTERED_APPS, "Ferrite").is_none());
        assert!(read_text(registry, CLIENT_KEY, "").is_none());
        let _ = unsafe { RegCloseKey(registry) };
        let _ = fs::remove_dir_all(&root);
    }
}

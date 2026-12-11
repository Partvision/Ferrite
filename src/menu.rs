//! Right-click menus as real Windows menus. A web page is drawn in a window of its own that sits
//! above anything painted in Ferrite's window, so menus painted there would be hidden behind it.

use windows::{
    Win32::{
        Foundation::{HWND, POINT},
        UI::WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, HMENU, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
            SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx,
        },
    },
    core::HSTRING,
};

pub enum Item {
    Action { label: String, checked: bool, enabled: bool },
    Sub(String, Vec<Item>),
    Separator,
}

pub fn action(label: impl Into<String>) -> Item {
    Item::Action { label: label.into(), checked: false, enabled: true }
}

pub fn checked(label: impl Into<String>, checked: bool) -> Item {
    Item::Action { label: label.into(), checked, enabled: true }
}

/// Builds the menu, numbering actions from 1 in the order they appear, submenus included.
fn build(menu: HMENU, items: &[Item], next: &mut u32) {
    for item in items {
        unsafe {
            match item {
                Item::Action { label, checked, enabled } => {
                    let mut flags = MF_STRING;
                    if *checked {
                        flags |= MF_CHECKED;
                    }
                    if !*enabled {
                        flags |= MF_GRAYED;
                    }
                    // An ampersand would underline the next letter instead of showing.
                    let _ = AppendMenuW(menu, flags, *next as usize, &HSTRING::from(label.replace('&', "&&")));
                    *next += 1;
                }
                Item::Sub(label, children) => {
                    let Ok(sub) = CreatePopupMenu() else { continue };
                    build(sub, children, next);
                    let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, &HSTRING::from(label.replace('&', "&&")));
                }
                Item::Separator => drop(AppendMenuW(menu, MF_SEPARATOR, 0, None)),
            }
        }
    }
}

/// Shows the menu at the pointer and returns the chosen action's number (counted from 0), if any.
pub fn show(owner: Option<HWND>, items: &[Item]) -> Option<usize> {
    let owner = owner?;
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        build(menu, items, &mut 1);
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Without this the menu stays open when the person clicks elsewhere.
        let _ = SetForegroundWindow(owner);
        let chosen = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, owner, None).0;
        // Submenus are destroyed with the menu that holds them.
        let _ = DestroyMenu(menu);
        usize::try_from(chosen).ok().filter(|c| *c > 0).map(|c| c - 1)
    }
}

//! Windows' own boxes for choosing a file to open or a place to save.

use std::path::PathBuf;

use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
        UI::Shell::{Common::COMDLG_FILTERSPEC, FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, SIGDN_FILESYSPATH},
    },
    core::{HSTRING, Interface, PCWSTR},
};

fn run(dialog: &IFileDialog, owner: Option<HWND>, title: &str, filter: (&str, &str)) -> Option<PathBuf> {
    let (name, pattern) = (HSTRING::from(filter.0), HSTRING::from(filter.1));
    unsafe {
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(pattern.as_ptr()) }]).ok()?;
        dialog.SetTitle(&HSTRING::from(title)).ok()?;
        dialog.Show(owner).ok()?;
        let chosen = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = chosen.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(chosen.0.cast()));
        path
    }
}

/// `filter` is a description and a pattern, such as ("Pictures", "*.png;*.jpg").
pub fn open(owner: Option<HWND>, title: &str, filter: (&str, &str)) -> Option<PathBuf> {
    let dialog: IFileOpenDialog = unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()? };
    run(&dialog.cast().ok()?, owner, title, filter)
}

pub fn save(owner: Option<HWND>, title: &str, filter: (&str, &str), name: &str, extension: &str) -> Option<PathBuf> {
    let dialog: IFileSaveDialog = unsafe { CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()? };
    unsafe {
        dialog.SetFileName(&HSTRING::from(name)).ok()?;
        dialog.SetDefaultExtension(&HSTRING::from(extension)).ok()?;
    }
    run(&dialog.cast().ok()?, owner, title, filter)
}

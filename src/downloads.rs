//! The downloads list: live progress from the engine, kept between sessions.

use std::{
    cell::{Cell, RefCell},
    os::windows::process::CommandExt,
    path::Path,
    process::Command,
    rc::Rc,
    time::{SystemTime, UNIX_EPOCH},
};

use eframe::egui;
use webview2_com::{
    BytesReceivedChangedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON, COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED,
        COREWEBVIEW2_DOWNLOAD_STATE, COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED, COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS,
        ICoreWebView2DownloadOperation,
    },
    StateChangedEventHandler, take_pwstr,
};
use windows::{
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    core::{BOOL, HSTRING, PWSTR, w},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Running,
    Paused,
    Done,
    Failed,
    Cancelled,
}

pub struct Download {
    pub id: u64,
    pub url: String,
    pub path: String,
    pub received: i64,
    pub total: i64,
    pub state: State,
    pub finished: u64,
    pub operation: Option<ICoreWebView2DownloadOperation>,
}

pub type List = Rc<RefCell<Vec<Download>>>;

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Download {
    pub fn name(&self) -> String {
        Path::new(&self.path).file_name().map_or_else(|| self.path.clone(), |n| n.to_string_lossy().into_owned())
    }

    pub fn active(&self) -> bool {
        matches!(self.state, State::Running | State::Paused)
    }

    pub fn progress(&self) -> Option<f32> {
        (self.total > 0).then(|| (self.received as f32 / self.total as f32).clamp(0.0, 1.0))
    }

    pub fn status(&self) -> String {
        let size = if self.total > 0 {
            format!("{} of {}", size_text(self.received), size_text(self.total))
        } else {
            size_text(self.received)
        };
        match self.state {
            State::Running => size,
            State::Paused => format!("Paused, {size}"),
            State::Done => size_text(self.total.max(self.received)),
            State::Failed => "Failed".to_string(),
            State::Cancelled => "Cancelled".to_string(),
        }
    }
}

pub fn size_text(bytes: i64) -> String {
    let value = bytes.max(0) as f64;
    match value {
        v if v >= 1e9 => format!("{:.2} GB", v / 1e9),
        v if v >= 1e6 => format!("{:.1} MB", v / 1e6),
        v if v >= 1e3 => format!("{:.0} KB", v / 1e3),
        v => format!("{v:.0} B"),
    }
}

fn classify(state: COREWEBVIEW2_DOWNLOAD_STATE, reason: COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON, can_resume: bool) -> State {
    if state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
        State::Running
    } else if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
        State::Done
    } else if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED {
        State::Cancelled
    } else if can_resume {
        State::Paused
    } else {
        State::Failed
    }
}

fn refresh(list: &List, dirty: &Cell<bool>, id: u64, operation: &ICoreWebView2DownloadOperation) {
    let (mut received, mut total, mut path) = (0, 0, PWSTR::null());
    let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
    let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
    let mut can_resume = BOOL(0);
    unsafe {
        let _ = operation.BytesReceived(&mut received);
        let _ = operation.TotalBytesToReceive(&mut total);
        let _ = operation.State(&mut state);
        let _ = operation.InterruptReason(&mut reason);
        let _ = operation.CanResume(&mut can_resume);
        let _ = operation.ResultFilePath(&mut path);
    }
    let path = take_pwstr(path);
    let mut list = list.borrow_mut();
    let Some(entry) = list.iter_mut().find(|d| d.id == id) else { return };
    entry.received = received;
    entry.total = total;
    if !path.is_empty() {
        entry.path = path;
    }
    let new_state = classify(state, reason, can_resume.as_bool());
    if new_state != entry.state {
        entry.state = new_state;
        dirty.set(true);
    }
    if matches!(new_state, State::Done | State::Failed | State::Cancelled) {
        entry.finished = now();
        entry.operation = None;
    }
}

/// Adds a download the engine just started and follows it to the end.
pub fn track(list: &List, dirty: &Rc<Cell<bool>>, ctx: &egui::Context, operation: ICoreWebView2DownloadOperation, path: String) {
    let mut url = PWSTR::null();
    let _ = unsafe { operation.Uri(&mut url) };
    let id = list.borrow().iter().map(|d| d.id).max().unwrap_or(0) + 1;
    list.borrow_mut().insert(0, Download {
        id,
        url: take_pwstr(url),
        path,
        received: 0,
        total: 0,
        state: State::Running,
        finished: now(),
        operation: Some(operation.clone()),
    });
    dirty.set(true);
    let mut token = Default::default();
    let (bytes_list, bytes_dirty, bytes_ctx) = (list.clone(), dirty.clone(), ctx.clone());
    let (state_list, state_dirty, state_ctx) = (list.clone(), dirty.clone(), ctx.clone());
    unsafe {
        let _ = operation.add_BytesReceivedChanged(
            &BytesReceivedChangedEventHandler::create(Box::new(move |operation, _| {
                if let Some(operation) = operation {
                    refresh(&bytes_list, &bytes_dirty, id, &operation);
                    bytes_ctx.request_repaint_after(std::time::Duration::from_millis(120));
                }
                Ok(())
            })),
            &mut token,
        );
        let _ = operation.add_StateChanged(
            &StateChangedEventHandler::create(Box::new(move |operation, _| {
                if let Some(operation) = operation {
                    refresh(&state_list, &state_dirty, id, &operation);
                    state_ctx.request_repaint();
                }
                Ok(())
            })),
            &mut token,
        );
    }
    refresh(list, dirty, id, &operation);
    ctx.request_repaint();
}

/// Opens a finished file with its usual app, only ever from a click on that file's row.
pub fn open_file(path: &str) {
    if Path::new(path).is_file() {
        unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(path), None, None, SW_SHOWNORMAL) };
    }
}

pub fn show_in_folder(path: &str) {
    if let (true, Some(system)) = (Path::new(path).exists(), std::env::var_os("SystemRoot")) {
        let _ = Command::new(Path::new(&system).join("explorer.exe")).raw_arg(format!("/select,\"{path}\"")).spawn();
    }
}

/// Finished downloads only: one still running can't be picked up again after a restart.
pub fn render(list: &[Download]) -> String {
    list.iter()
        .filter(|d| !d.path.contains(['\t', '\r', '\n']) && !d.url.contains(['\t', '\r', '\n']))
        .map(|d| {
            let state = match d.state {
                State::Done => "done",
                State::Cancelled => "cancelled",
                _ => "failed",
            };
            format!("{state}\t{}\t{}\t{}\t{}\n", d.finished, d.total.max(d.received), d.path, d.url)
        })
        .collect()
}

pub fn parse(text: &str) -> Vec<Download> {
    text.lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let mut parts = line.splitn(5, '\t');
            let state = match parts.next()? {
                "done" => State::Done,
                "cancelled" => State::Cancelled,
                "failed" => State::Failed,
                _ => return None,
            };
            let finished = parts.next()?.parse().ok()?;
            let total = parts.next()?.parse().ok()?;
            let path = parts.next()?.to_string();
            let url = parts.next().unwrap_or("").to_string();
            Some(Download { id: index as u64 + 1, url, path, received: total, total, state, finished, operation: None })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(state: State) -> Download {
        Download { id: 1, url: "https://a.example/f.zip".into(), path: r"C:\Users\x\Downloads\f.zip".into(), received: 500, total: 1000, state, finished: 9, operation: None }
    }

    #[test]
    fn a_running_download_comes_back_as_failed() {
        let list = parse(&render(&[entry(State::Done), entry(State::Running), entry(State::Cancelled)]));
        assert_eq!(list.iter().map(|d| d.state).collect::<Vec<_>>(), [State::Done, State::Failed, State::Cancelled]);
        assert_eq!((list[0].name().as_str(), list[0].total, list[0].finished), ("f.zip", 1000, 9));
    }

    #[test]
    fn bad_lines_are_skipped() {
        assert!(parse("nonsense\nunknown\t1\t2\tC:\\a\tb\ndone\tx\t2\tC:\\a\tb\n").is_empty());
    }

    #[test]
    fn states_from_the_engine() {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_FAILED, COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED,
        };
        let none = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
        assert_eq!(classify(COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS, none, false), State::Running);
        assert_eq!(classify(COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED, none, false), State::Done);
        let stopped = COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED;
        assert_eq!(classify(stopped, COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED, false), State::Cancelled);
        assert_eq!(classify(stopped, COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_FAILED, true), State::Paused);
        assert_eq!(classify(stopped, COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_FAILED, false), State::Failed);
    }

    #[test]
    fn sizes_read_well() {
        assert_eq!(size_text(512), "512 B");
        assert_eq!(size_text(2_600), "3 KB");
        assert_eq!(size_text(12_300_000), "12.3 MB");
        assert_eq!(size_text(1_250_000_000), "1.25 GB");
    }
}

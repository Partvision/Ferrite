//! Keeps Ferrite to one window: a second launch hands its web address to the first and exits.

use std::{
    fs::File,
    io::{Read, Write},
    mem::ManuallyDrop,
    os::windows::io::{AsRawHandle, FromRawHandle},
    path::Path,
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND},
        System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId,
            PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
        },
        UI::WindowsAndMessaging::AllowSetForegroundWindow,
    },
    core::HSTRING,
};

const MAX_MESSAGE: usize = 8192;

/// One pipe per data folder, so separate profiles never talk to each other.
pub fn pipe_name(data: &Path) -> String {
    let hash = data
        .to_string_lossy()
        .to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!(r"\\.\pipe\Ferrite-{hash:016x}")
}

/// Passes `message` to a running Ferrite. False means none is running.
pub fn send(name: &str, message: &str) -> bool {
    for _ in 0..10 {
        match File::options().write(true).open(name) {
            Ok(mut pipe) => {
                let mut server = 0;
                let handle = HANDLE(pipe.as_raw_handle());
                if unsafe { GetNamedPipeServerProcessId(handle, &mut server) }.is_ok() {
                    // Lets the running window come to the front for this click.
                    let _ = unsafe { AllowSetForegroundWindow(server) };
                }
                return pipe.write_all(message.as_bytes()).is_ok();
            }
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => std::thread::sleep(Duration::from_millis(60)),
            Err(_) => return false,
        }
    }
    false
}

/// Listens for later launches on a background thread for as long as Ferrite runs.
pub fn serve(name: &str, on_message: impl Fn(String) + Send + 'static) {
    let name = HSTRING::from(name);
    let pipe = unsafe {
        CreateNamedPipeW(
            &name,
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            MAX_MESSAGE as u32,
            0,
            None,
        )
    };
    if pipe == INVALID_HANDLE_VALUE {
        return;
    }
    let raw = pipe.0 as isize;
    std::thread::spawn(move || {
        let pipe = HANDLE(raw as _);
        let mut reader = ManuallyDrop::new(unsafe { File::from_raw_handle(pipe.0) });
        loop {
            // A quick sender may already have connected, or even written and left; its message still waits.
            let connected = unsafe { ConnectNamedPipe(pipe, None) };
            if connected.is_err_and(|e| e.code() != ERROR_PIPE_CONNECTED.to_hresult() && e.code() != ERROR_NO_DATA.to_hresult()) {
                let _ = unsafe { DisconnectNamedPipe(pipe) };
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            let mut bytes = Vec::new();
            let read = (&mut *reader as &mut File).take(MAX_MESSAGE as u64).read_to_end(&mut bytes);
            let _ = unsafe { DisconnectNamedPipe(pipe) };
            if read.is_ok()
                && let Ok(text) = String::from_utf8(bytes)
            {
                on_message(text);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn profiles_get_their_own_pipe() {
        assert_eq!(pipe_name(Path::new(r"C:\A\Ferrite")), pipe_name(Path::new(r"c:\a\ferrite")));
        assert_ne!(pipe_name(Path::new(r"C:\A\Ferrite")), pipe_name(Path::new(r"C:\B\Ferrite")));
    }

    #[test]
    fn a_second_launch_reaches_the_first() {
        let name = pipe_name(&std::env::temp_dir().join(format!("ferrite-pipe-{}", std::process::id())));
        assert!(!send(&name, "nobody home"));
        let (tx, rx) = mpsc::channel();
        serve(&name, move |text| drop(tx.send(text)));
        for message in ["https://a.example/", "", "https://b.example/"] {
            assert!(send(&name, message));
            assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), message);
        }
    }
}

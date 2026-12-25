#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod bitmap;
#[cfg(windows)]
mod overlay;
#[cfg(windows)]
mod panel;
#[cfg(windows)]
mod pin;
#[cfg(windows)]
mod recognize;
#[cfg(windows)]
mod render;
#[cfg(windows)]
mod shortcut;
#[cfg(windows)]
mod translate;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod update;

#[cfg(windows)]
fn main() {
    translate::worker_entry();
    if let Err(message) = tray::run() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let message: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                message.as_ptr(),
                windows_sys::core::w!("拓片"),
                MB_ICONERROR | MB_OK,
            );
        }
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("请在 Windows 上运行拓片 Windows 版。");
    std::process::exit(1);
}

// An explicit synthetic input for exercising the packaged UI on a non-interactive desktop.
// It replaces only the desktop read. Editing, recognition and clipboard paths are unchanged.
#[cfg(windows)]
fn fixture() -> Option<std::path::PathBuf> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != "--test-image" {
        return None;
    }
    args.next().map(Into::into)
}

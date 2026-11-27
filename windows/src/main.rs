#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod bitmap;
#[cfg(windows)]
mod overlay;
#[cfg(windows)]
mod pin;
#[cfg(windows)]
mod tray;

#[cfg(windows)]
fn main() {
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

use std::io;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::core::w;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::PtInRect;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TRAY_EVENT: u32 = WM_APP + 1;
const CAPTURE: u32 = WM_APP + 2;
const HOTKEY: i32 = 1;
const ICON_RETRY_TIMER: usize = 1;
const ICON_RETRIES: u8 = 3;
const CMD_CAPTURE: i32 = 1;
const CMD_QUIT: i32 = 2;
// The Windows SDK defines NIN_KEYSELECT as NIN_SELECT | NINF_KEY.
const KEY_SELECT: u32 = NIN_SELECT | 1;

struct Tray {
    icon: HICON,
    hotkey: bool,
    version4: bool,
    taskbar_created: u32,
    icon_retries: u8,
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            DestroyIcon(self.icon);
        }
    }
}

fn error(action: &str) -> String {
    format!("{action}：{}", io::Error::last_os_error())
}

// A monochrome viewfinder with a white line and a dark outline works on both taskbar themes.
unsafe fn viewfinder(instance: HINSTANCE) -> HICON {
    let rows: [u16; 16] = [
        0, 0, 0x3c3c, 0x2004, 0x2004, 0x2004, 0, 0x0180, 0x0180, 0, 0x2004, 0x2004, 0x2004, 0x3c3c,
        0, 0,
    ];
    let mut and_mask = [0; 32];
    let mut xor_mask = [0; 32];
    for (y, line) in rows.iter().copied().enumerate() {
        let above = if y == 0 { 0 } else { rows[y - 1] };
        let below = rows.get(y + 1).copied().unwrap_or(0);
        let opaque = line | (line << 1) | (line >> 1) | above | below;
        and_mask[y * 2..y * 2 + 2].copy_from_slice(&(!opaque).to_be_bytes());
        xor_mask[y * 2..y * 2 + 2].copy_from_slice(&line.to_be_bytes());
    }
    CreateIcon(instance, 16, 16, 1, 1, and_mask.as_ptr(), xor_mask.as_ptr())
}

unsafe fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..zeroed()
    }
}

unsafe fn add_icon(hwnd: HWND, tray: *mut Tray) -> bool {
    KillTimer(hwnd, ICON_RETRY_TIMER);
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = TRAY_EVENT;
    data.hIcon = (*tray).icon;
    let tip = if (*tray).hotkey {
        "拓片 · 截图（Ctrl+Alt+S）"
    } else {
        "拓片 · 点击截图（快捷键已被占用）"
    };
    for (slot, unit) in data.szTip.iter_mut().zip(tip.encode_utf16()) {
        *slot = unit;
    }
    if Shell_NotifyIconW(NIM_ADD, &data) == 0 && Shell_NotifyIconW(NIM_MODIFY, &data) == 0 {
        // Explorer can broadcast before its notification area is ready. Retry briefly only then.
        if (*tray).icon_retries > 0 {
            (*tray).icon_retries -= 1;
            SetTimer(hwnd, ICON_RETRY_TIMER, 1000, None);
        }
        return false;
    }
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    (*tray).version4 = Shell_NotifyIconW(NIM_SETVERSION, &data) != 0;
    true
}

unsafe fn popup(hwnd: HWND, hotkey: bool) {
    // WM_CONTEXTMENU does not guarantee packed anchor coordinates in a tray callback.
    let mut point: POINT = zeroed();
    GetCursorPos(&mut point);
    let id = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..zeroed()
    };
    let mut rect: RECT = zeroed();
    if Shell_NotifyIconGetRect(&id, &mut rect) >= 0 && PtInRect(&rect, point) == 0 {
        point = POINT {
            x: rect.left,
            y: rect.top,
        };
    }
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let capture = if hotkey {
        w!("截图（Ctrl+Alt+S）")
    } else {
        w!("截图（快捷键已被占用）")
    };
    AppendMenuW(menu, MF_STRING, CMD_CAPTURE as usize, capture);
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, CMD_QUIT as usize, w!("退出拓片"));
    SetForegroundWindow(hwnd);
    let command = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        point.x,
        point.y,
        0,
        hwnd,
        null(),
    );
    DestroyMenu(menu);
    // Posting a message lets Explorer dismiss the menu before the screen is sampled.
    PostMessageW(hwnd, WM_NULL, 0, 0);
    match command {
        CMD_CAPTURE => {
            PostMessageW(hwnd, CAPTURE, 0, 0);
        }
        CMD_QUIT => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        _ => {
            Shell_NotifyIconW(NIM_SETFOCUS, &icon_data(hwnd));
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let tray = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Tray;
    if !tray.is_null() && msg != 0 && msg == (*tray).taskbar_created {
        // Explorer discarded all notification icons when it restarted.
        (*tray).icon_retries = ICON_RETRIES;
        add_icon(hwnd, tray);
        return 0;
    }
    match msg {
        WM_TIMER if wp == ICON_RETRY_TIMER && !tray.is_null() => {
            add_icon(hwnd, tray);
            0
        }
        TRAY_EVENT if !tray.is_null() => {
            let event = (lp as u32) & 0xffff;
            let modern = (*tray).version4;
            if matches!(event, NIN_SELECT | KEY_SELECT) || (!modern && event == WM_LBUTTONUP) {
                PostMessageW(hwnd, CAPTURE, 0, 0);
            } else if (modern && event == WM_CONTEXTMENU) || (!modern && event == WM_RBUTTONUP) {
                popup(hwnd, (*tray).hotkey);
            }
            0
        }
        WM_HOTKEY if wp == HOTKEY as usize => {
            PostMessageW(hwnd, CAPTURE, 0, 0);
            0
        }
        CAPTURE => {
            if let Err(reason) = crate::overlay::show(hwnd) {
                let message: Vec<u16> = reason.encode_utf16().chain(Some(0)).collect();
                MessageBoxW(
                    hwnd,
                    message.as_ptr(),
                    w!("拓片 · 截图失败"),
                    MB_OK | MB_ICONERROR,
                );
            }
            0
        }
        WM_DESTROY => {
            if !tray.is_null() {
                if (*tray).hotkey {
                    UnregisterHotKey(hwnd, HOTKEY);
                }
                Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn primary() -> Result<(), String> {
    let instance = GetModuleHandleW(null());
    if instance.is_null() {
        return Err(error("无法获取应用模块"));
    }
    crate::overlay::register(instance)?;
    crate::pin::register(instance)?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance,
        lpszClassName: w!("Tapian.Tray"),
        ..zeroed()
    };
    if RegisterClassW(&class) == 0 {
        return Err(error("无法注册托盘窗口"));
    }
    let icon = viewfinder(instance);
    if icon.is_null() {
        return Err(error("无法创建托盘图标"));
    }
    let mut tray = Tray {
        icon,
        hotkey: false,
        version4: false,
        taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
        icon_retries: ICON_RETRIES,
    };
    // A hidden top-level window, unlike HWND_MESSAGE, receives Explorer's TaskbarCreated broadcast.
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        class.lpszClassName,
        w!("拓片"),
        WS_POPUP,
        0,
        0,
        0,
        0,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if hwnd.is_null() {
        return Err(error("无法创建托盘窗口"));
    }
    let state = &raw mut tray;
    SetLastError(0);
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
    if GetLastError() != 0 {
        let reason = error("无法初始化托盘窗口");
        DestroyWindow(hwnd);
        return Err(reason);
    }
    (*state).hotkey = RegisterHotKey(
        hwnd,
        HOTKEY,
        MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
        b'S' as u32,
    ) != 0;
    if !add_icon(hwnd, state) && !(*state).hotkey {
        DestroyWindow(hwnd);
        return Err("通知图标和全局快捷键均不可用。请在 Windows 桌面启动后重试。".into());
    }
    let mut message: MSG = zeroed();
    let result = loop {
        match GetMessageW(&mut message, null_mut(), 0, 0) {
            0 => break Ok(()),
            -1 => break Err(error("读取窗口消息失败")),
            _ => {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    };
    if IsWindow(hwnd) != 0 {
        DestroyWindow(hwnd);
    }
    result
}

pub fn run() -> Result<(), String> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let lock = CreateMutexW(null(), 0, w!("Local\\Tapian.ScreenCapture"));
        if lock.is_null() {
            return Err(error("无法创建应用实例"));
        }
        let result = if GetLastError() == ERROR_ALREADY_EXISTS {
            let hwnd = FindWindowW(w!("Tapian.Tray"), null());
            if !hwnd.is_null() {
                PostMessageW(hwnd, CAPTURE, 0, 0);
            }
            Ok(())
        } else {
            primary()
        };
        CloseHandle(lock);
        result
    }
}

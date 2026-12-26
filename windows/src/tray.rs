use crate::{
    panel,
    render::wide,
    shortcut::{Binding, Key},
    update,
};
use std::io;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::core::w;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::PtInRect;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForSystem, GetSystemMetricsForDpi, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TRAY_EVENT: u32 = WM_APP + 1;
const CAPTURE: u32 = WM_APP + 2;
const ACCEPT_HANDOFF: u32 = WM_APP + 3;
const READY: u32 = WM_APP + 4;
const DELAY_TIMER: usize = 2;
const UPDATE_TIMER: usize = 3;
const CMD_DELAY: i32 = 3;
const CMD_PASTE: i32 = 4;
const CMD_SHORTCUT: i32 = 5;
const CMD_MEMORY: i32 = 6;
const CMD_UPDATE: i32 = 7;
const CMD_AUTO: i32 = 8;
const ICON_RETRY_TIMER: usize = 1;
const ICON_RETRIES: u8 = 3;
const CMD_CAPTURE: i32 = 1;
const CMD_QUIT: i32 = 2;
// The Windows SDK defines NIN_KEYSELECT as NIN_SELECT | NINF_KEY.
const KEY_SELECT: u32 = NIN_SELECT | 1;

struct Tray {
    icon: HICON,
    shortcut: Binding,
    updates: update::Updates,
    handoff: Option<update::Handoff>,
    delayed: bool,
    ending: bool,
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
    let tip = format!("拓片便携版 · 截图（{}）", key_label(tray));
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

unsafe fn key_label(ptr: *mut Tray) -> String {
    let key = (*ptr).shortcut.key.label();
    if (*ptr).shortcut.id == 0 {
        format!("{key}，不可用，点击图标截图")
    } else {
        key
    }
}

pub unsafe fn change(hwnd: HWND, key: Key) -> Result<(), String> {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Tray;
    if ptr.is_null() {
        return Err("无法访问托盘窗口。".into());
    }
    (*ptr).shortcut.change(hwnd, key)?;
    add_icon(hwnd, ptr);
    Ok(())
}

unsafe fn popup(hwnd: HWND, ptr: *mut Tray) {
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
    let label = format!("截图（{}）", key_label(ptr));
    AppendMenuW(menu, MF_STRING, CMD_CAPTURE as usize, wide(&label).as_ptr());
    AppendMenuW(menu, MF_STRING, CMD_DELAY as usize, w!("延时 3 秒截图"));
    AppendMenuW(menu, MF_STRING, CMD_PASTE as usize, w!("从剪贴板贴图"));
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(
        menu,
        MF_STRING,
        CMD_SHORTCUT as usize,
        w!("设置截图快捷键…"),
    );
    AppendMenuW(menu, MF_STRING, CMD_MEMORY as usize, w!("内存占用记录…"));
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    let updates = &(*ptr).updates;
    let checked = if updates.enabled() {
        MF_CHECKED
    } else {
        MF_UNCHECKED
    };
    AppendMenuW(
        menu,
        MF_STRING | checked,
        CMD_AUTO as usize,
        w!("自动更新（空闲时重启）"),
    );
    let flags = if updates.active() {
        MF_GRAYED
    } else {
        MF_STRING
    };
    let label = format!("检查更新…（当前 {}）", update::LOCAL);
    AppendMenuW(menu, flags, CMD_UPDATE as usize, wide(&label).as_ptr());
    if !updates.status.is_empty() {
        let status = updates.status.replace('&', "&&");
        AppendMenuW(menu, MF_GRAYED, 0, wide(&status).as_ptr());
    }
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, CMD_QUIT as usize, w!("退出拓片便携版"));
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
    if command != 0 {
        PostMessageW(hwnd, WM_COMMAND, command as usize, 0);
    } else {
        Shell_NotifyIconW(NIM_SETFOCUS, &icon_data(hwnd));
    }
}

unsafe fn run_command(hwnd: HWND, ptr: *mut Tray, cmd: i32) -> Result<(), String> {
    match cmd {
        CMD_QUIT => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        CMD_CAPTURE => {
            PostMessageW(hwnd, CAPTURE, 0, 0);
        }
        CMD_DELAY => {
            if SetTimer(hwnd, DELAY_TIMER, 3000, None) == 0 {
                return Err("无法设置延时截图。".into());
            }
            (*ptr).delayed = true;
        }
        CMD_PASTE => crate::pin::paste(hwnd)?,
        CMD_SHORTCUT | CMD_MEMORY => panel::open(hwnd, cmd == CMD_MEMORY, key_label(ptr))?,
        CMD_UPDATE => {
            if SetTimer(hwnd, UPDATE_TIMER, 500, None) == 0 {
                return Err("无法启动更新检查。".into());
            }
            (*ptr).updates.check(true)?;
        }
        CMD_AUTO => (*ptr).updates.toggle()?,
        _ => {}
    }
    Ok(())
}
unsafe fn abort_handoff(hwnd: HWND, tray: *mut Tray) {
    if let Some(handoff) = (*tray).handoff.take() {
        let restore_key = handoff.accepted && (*tray).shortcut.id != 0;
        (*tray).updates.failed(handoff.rollback());
        if restore_key && !(*tray).shortcut.key.register(hwnd, (*tray).shortcut.id) {
            (*tray).shortcut.id = 0;
            add_icon(hwnd, tray);
        }
    }
}

// Called only by our outer message loop, never from TrackPopupMenu, a
// file dialog, a MessageBox, or another nested Windows message pump.
unsafe fn update_tick(hwnd: HWND, tray: *mut Tray) {
    if (*tray).ending {
        return;
    }
    if let Some(handoff) = &mut (*tray).handoff {
        if handoff.failed() {
            abort_handoff(hwnd, tray);
        }
        return;
    }
    let busy =
        (*tray).delayed || crate::overlay::active() || crate::pin::active() || panel::active();
    (*tray).handoff = (*tray).updates.tick(busy, hwnd as usize);
    let interval = if (*tray).handoff.is_some() {
        150
    } else if (*tray).updates.active() {
        500
    } else {
        15000
    };
    SetTimer(hwnd, UPDATE_TIMER, interval, None);
    if !busy {
        if let Some(text) = (*tray).updates.feedback() {
            MessageBoxW(
                hwnd,
                wide(&text).as_ptr(),
                w!("拓片 · 检查更新"),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let tray = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Tray;
    if !tray.is_null() && (*tray).handoff.is_some() {
        if matches!(msg, ACCEPT_HANDOFF | READY) {
            let handoff = (*tray).handoff.as_mut().unwrap();
            if wp != handoff.pid() as usize {
                return 0;
            }
            if msg == ACCEPT_HANDOFF && !handoff.accepted {
                let id = (*tray).shortcut.id;
                if id != 0 && UnregisterHotKey(hwnd, id) == 0 {
                    return 0;
                }
                handoff.accepted = true;
                return if id == 0 { 1 } else { 2 };
            }
            let mut pid = 0;
            GetWindowThreadProcessId(lp as HWND, &mut pid);
            if msg == READY && handoff.accepted && pid == handoff.pid() {
                // Both processes hold the same single-instance mutex until this point.
                (*tray).handoff = None;
                (*tray).shortcut.id = 0;
                DestroyWindow(hwnd);
                return 1;
            }
            return 0;
        }
        // A new user action wins the race against an unconfirmed restart.
        if matches!(
            msg,
            WM_COMMAND | WM_CLOSE | WM_QUERYENDSESSION | WM_ENDSESSION | WM_HOTKEY | CAPTURE
        ) || msg == TRAY_EVENT
            && matches!(
                lp as u32 & 0xffff,
                NIN_SELECT | KEY_SELECT | WM_LBUTTONUP | WM_RBUTTONUP | WM_CONTEXTMENU
            )
        {
            abort_handoff(hwnd, tray);
        }
    }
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
                popup(hwnd, tray);
            }
            0
        }
        WM_COMMAND if !tray.is_null() => {
            if let Err(e) = run_command(hwnd, tray, wp as i32) {
                MessageBoxW(
                    hwnd,
                    wide(&e).as_ptr(),
                    w!("拓片便携版"),
                    MB_OK | MB_ICONWARNING,
                );
            }
            0
        }
        WM_TIMER if wp == DELAY_TIMER && !tray.is_null() => {
            KillTimer(hwnd, DELAY_TIMER);
            (*tray).delayed = false;
            PostMessageW(hwnd, CAPTURE, 0, 0);
            0
        }
        WM_QUERYENDSESSION | WM_ENDSESSION if !tray.is_null() => {
            (*tray).ending = msg == WM_QUERYENDSESSION || wp != 0;
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_CLOSE if crate::overlay::save::defer_quit() => 0,
        WM_HOTKEY if !tray.is_null() && wp != 0 && wp == (*tray).shortcut.id as usize => {
            PostMessageW(hwnd, CAPTURE, 0, 0);
            0
        }
        CAPTURE if !panel::recording() => {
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
                abort_handoff(hwnd, tray);
                KillTimer(hwnd, UPDATE_TIMER);
                if (*tray).shortcut.id != 0 {
                    UnregisterHotKey(hwnd, (*tray).shortcut.id);
                }
                Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn primary(parent: HWND) -> Result<(), String> {
    let instance = GetModuleHandleW(null());
    if instance.is_null() {
        return Err(error("无法获取应用模块"));
    }
    // Group 101 is also the first icon extracted by Explorer for the EXE and shortcuts.
    let resource = 101 as *const u16;
    let large = LoadIconW(instance, resource);
    let side = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem());
    // LoadIconW is shared. The small icon is owned by Tray and used for the full event loop.
    let icon = LoadImageW(instance, resource, IMAGE_ICON, side, side, LR_DEFAULTCOLOR);
    if large.is_null() || icon.is_null() {
        return Err(error("无法加载拓片图标"));
    }
    let mut tray = Tray {
        icon,
        shortcut: Binding {
            key: Key::load(),
            id: 0,
        },
        updates: update::Updates::new(),
        handoff: None,
        delayed: false,
        ending: false,
        version4: false,
        taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
        icon_retries: ICON_RETRIES,
    };
    let base = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        hInstance: instance,
        hIcon: large,
        hIconSm: icon,
        ..zeroed()
    };
    crate::overlay::register(base)?;
    crate::pin::register(base)?;
    panel::register(base)?;
    let class = WNDCLASSEXW {
        lpfnWndProc: Some(wndproc),
        lpszClassName: w!("Tapian.Portable.Tray"),
        ..base
    };
    if RegisterClassExW(&class) == 0 {
        return Err(error("无法注册托盘窗口"));
    }
    // A hidden top-level window, unlike HWND_MESSAGE, receives Explorer's TaskbarCreated broadcast.
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        class.lpszClassName,
        w!("拓片便携版"),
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
    let transfer = if parent.is_null() {
        0
    } else {
        SendMessageW(parent, ACCEPT_HANDOFF, std::process::id() as usize, 0)
    };
    if !parent.is_null() && transfer == 0 {
        DestroyWindow(hwnd);
        return Ok(());
    }
    if (*state).shortcut.key.register(hwnd, 1) {
        (*state).shortcut.id = 1;
    }
    if !add_icon(hwnd, state)
        && (!parent.is_null() || (*state).shortcut.id == 0)
        && crate::fixture().is_none()
    {
        DestroyWindow(hwnd);
        return Err("通知图标和全局快捷键均不可用。请在 Windows 桌面启动后重试。".into());
    }
    let timer = SetTimer(hwnd, UPDATE_TIMER, 15000, None);
    if timer == 0 {
        (*state).updates.status = "更新定时器不可用。".into();
    }
    if !parent.is_null() {
        if timer == 0
            || transfer == 2 && (*state).shortcut.id == 0
            || SendMessageW(parent, READY, std::process::id() as usize, hwnd as isize) == 0
        {
            DestroyWindow(hwnd);
            return Ok(());
        }
        (*state).updates.status = "已更新并重启。".into();
    }
    let mut message: MSG = zeroed();
    let result = loop {
        match GetMessageW(&mut message, null_mut(), 0, 0) {
            0 => break Ok(()),
            -1 => break Err(error("读取窗口消息失败")),
            _ if message.hwnd == hwnd
                && message.message == WM_TIMER
                && message.wParam == UPDATE_TIMER =>
            {
                update_tick(hwnd, state);
            }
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
        // windows-rs caches agile OCR factories between worker threads.
        // Keep the MTA alive until the tray host exits.
        use windows_sys::Win32::System::Com::*;
        struct Apartment(CO_MTA_USAGE_COOKIE);
        impl Drop for Apartment {
            fn drop(&mut self) {
                unsafe {
                    CoDecrementMTAUsage(self.0);
                }
            }
        }
        let mut cookie = null_mut();
        if CoIncrementMTAUsage(&mut cookie) < 0 {
            return Err("无法初始化 Windows 识别组件。".into());
        }
        let _apartment = Apartment(cookie);
        let name = if let Some(image) = crate::fixture() {
            // Isolated tests in separate worktrees must not activate one another.
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut hash = DefaultHasher::new();
            image.hash(&mut hash);
            wide(&format!(
                "Local\\Tapian.Portable.Synthetic.{}",
                hash.finish()
            ))
        } else {
            wide("Local\\Tapian.Portable.ScreenCapture")
        };
        let lock = CreateMutexW(null(), 0, name.as_ptr());
        if lock.is_null() {
            return Err(error("无法创建应用实例"));
        }
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let parent = std::env::var("TAPIAN_HANDOFF")
            .ok()
            .and_then(|s| s.parse::<usize>().ok());
        let result = if let Some(parent) = parent {
            // A cancelled handoff must never resurrect an instance after Quit.
            if exists
                && parent != 0
                && FindWindowW(w!("Tapian.Portable.Tray"), null()) == parent as HWND
            {
                let _ = primary(parent as HWND);
            }
            Ok(())
        } else if exists {
            let hwnd = FindWindowW(w!("Tapian.Portable.Tray"), null());
            if !hwnd.is_null() {
                PostMessageW(hwnd, CAPTURE, 0, 0);
            }
            Ok(())
        } else {
            primary(null_mut())
        };
        CloseHandle(lock);
        result
    }
}

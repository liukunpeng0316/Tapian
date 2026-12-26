use crate::bitmap::Frame;
use std::cell::Cell;
use std::io;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use windows_sys::core::w;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::MK_SHIFT;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

thread_local! { static OPEN: Cell<usize> = const { Cell::new(0) }; }

pub fn active() -> bool {
    OPEN.with(|s| s.get() != 0)
}

struct Pin {
    frame: Frame,
    zoom: f64,
    min_zoom: f64,
    alpha: u8,
}

pub unsafe fn register(base: WNDCLASSEXW) -> Result<(), String> {
    let class = WNDCLASSEXW {
        style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wndproc),
        hCursor: LoadCursorW(null_mut(), IDC_SIZEALL),
        lpszClassName: w!("Tapian.Pin"),
        ..base
    };
    if RegisterClassExW(&class) == 0 {
        return Err(format!("无法注册贴图窗口：{}", io::Error::last_os_error()));
    }
    Ok(())
}

pub unsafe fn show(owner: HWND, frame: Frame) -> Result<(), String> {
    open(owner, frame, 1.0)
}

pub unsafe fn paste(owner: HWND) -> Result<(), String> {
    let mut frame = crate::bitmap::from_clipboard(owner)?;
    let mut cursor: POINT = zeroed();
    // A non-input desktop has no cursor; fall back to the primary origin.
    if GetCursorPos(&mut cursor) == 0 {
        cursor = POINT { x: 0, y: 0 };
    }
    let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        return Err("无法确定贴图位置。".into());
    }
    let r = info.rcWork;
    let zoom = 1f64
        .min((r.right - r.left) as f64 * 0.8 / frame.width as f64)
        .min((r.bottom - r.top) as f64 * 0.8 / frame.height as f64);
    frame.x = r.left + (r.right - r.left - (frame.width as f64 * zoom).round() as i32) / 2;
    frame.y = r.top + (r.bottom - r.top - (frame.height as f64 * zoom).round() as i32) / 2;
    open(owner, frame, zoom)
}

unsafe fn open(owner: HWND, frame: Frame, zoom: f64) -> Result<(), String> {
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
        w!("Tapian.Pin"),
        w!("拓片 · 贴图"),
        WS_POPUP,
        frame.x,
        frame.y,
        (frame.width as f64 * zoom).round().max(1.0) as i32,
        (frame.height as f64 * zoom).round().max(1.0) as i32,
        owner,
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if hwnd.is_null() {
        return Err(format!("无法打开贴图：{}", io::Error::last_os_error()));
    }
    // The window owns only the cropped pixels, independently of the capture overlay.
    let state = Box::into_raw(Box::new(Pin {
        frame,
        zoom,
        // A tall clipboard image may start below the usual 10% minimum.
        min_zoom: zoom.min(0.1),
        alpha: 255,
    }));
    SetLastError(0);
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
    if GetLastError() != 0 {
        let error = io::Error::last_os_error();
        drop(Box::from_raw(state));
        DestroyWindow(hwnd);
        return Err(format!("无法初始化贴图：{error}"));
    }
    OPEN.with(|s| s.set(s.get() + 1));
    if SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0 {
        let error = io::Error::last_os_error();
        DestroyWindow(hwnd);
        return Err(format!("无法显示贴图：{error}"));
    }
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    Ok(())
}

unsafe fn zoom(hwnd: HWND, state: *mut Pin, wp: WPARAM, lp: LPARAM) {
    let mut rect: RECT = zeroed();
    if GetWindowRect(hwnd, &mut rect) == 0 {
        return;
    }
    let old_width = rect.right - rect.left;
    let old_height = rect.bottom - rect.top;
    if old_width <= 0 || old_height <= 0 {
        return;
    }

    // A precision wheel can send several sub-detent messages for one notch.
    let delta = (wp >> 16) as i16 as i32;
    let pin = &*state;
    if wp as u32 & MK_SHIFT != 0 {
        let alpha = (pin.alpha as i32 + (delta as f64 * 0.17).round() as i32).clamp(51, 255) as u8;
        if SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA) != 0
            && GetWindowLongPtrW(hwnd, GWLP_USERDATA) == state as isize
        {
            (*state).alpha = alpha;
        }
        return;
    }
    let factor = (pin.zoom * (delta as f64 / 1200.0).clamp(-1., 1.).exp()).clamp(pin.min_zoom, 4.0);
    if factor == pin.zoom {
        return;
    }
    let width = (pin.frame.width as f64 * factor).round().max(1.0) as i32;
    let height = (pin.frame.height as f64 * factor).round().max(1.0) as i32;

    let x = (lp as i16 as i32 - rect.left).clamp(0, old_width);
    let y = ((lp >> 16) as i16 as i32 - rect.top).clamp(0, old_height);
    let left = rect.left + x - (x as f64 * width as f64 / old_width as f64).round() as i32;
    let top = rect.top + y - (y as f64 * height as f64 / old_height as f64).round() as i32;
    if SetWindowPos(
        hwnd,
        null_mut(),
        left,
        top,
        width,
        height,
        SWP_NOZORDER | SWP_NOACTIVATE,
    ) != 0
        && GetWindowLongPtrW(hwnd, GWLP_USERDATA) == state as isize
    {
        (*state).zoom = factor;
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Pin;
    match msg {
        WM_PAINT | WM_PRINTCLIENT => {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = if msg == WM_PAINT {
                BeginPaint(hwnd, &mut paint)
            } else {
                wp as _
            };
            if !state.is_null() && !dc.is_null() {
                let mut rect: RECT = zeroed();
                if GetClientRect(hwnd, &mut rect) != 0 {
                    (*state).frame.paint(dc, 0, 0, rect.right, rect.bottom);
                }
            }
            if msg == WM_PAINT {
                EndPaint(hwnd, &paint);
            }
            0
        }
        WM_ERASEBKGND => 1,
        // A borderless caption uses the system drag loop, including across monitors.
        WM_NCHITTEST => HTCAPTION as LRESULT,
        WM_NCLBUTTONDBLCLK | WM_NCRBUTTONUP | WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL
            if !state.is_null() && (msg == WM_MOUSEWHEEL || wp as u32 & MK_SHIFT != 0) =>
        {
            zoom(hwnd, state, wp, lp);
            0
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if !state.is_null() {
                OPEN.with(|s| s.set(s.get() - 1));
                drop(Box::from_raw(state));
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

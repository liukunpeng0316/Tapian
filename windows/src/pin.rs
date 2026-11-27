use crate::bitmap::Frame;
use std::io;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use windows_sys::core::w;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Pin {
    frame: Frame,
    zoom_steps: i32,
    wheel_delta: i32,
}

pub unsafe fn register(instance: HINSTANCE) -> Result<(), String> {
    let class = WNDCLASSW {
        style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wndproc),
        hInstance: instance,
        hCursor: LoadCursorW(null_mut(), IDC_SIZEALL),
        lpszClassName: w!("Tapian.Pin"),
        ..zeroed()
    };
    if RegisterClassW(&class) == 0 {
        return Err(format!("无法注册贴图窗口：{}", io::Error::last_os_error()));
    }
    Ok(())
}

pub unsafe fn show(owner: HWND, frame: Frame) -> Result<(), String> {
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        w!("Tapian.Pin"),
        w!("拓片 · 贴图"),
        WS_POPUP,
        frame.x,
        frame.y,
        frame.width,
        frame.height,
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
        zoom_steps: 0,
        wheel_delta: 0,
    }));
    SetLastError(0);
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
    if GetLastError() != 0 {
        let error = io::Error::last_os_error();
        drop(Box::from_raw(state));
        DestroyWindow(hwnd);
        return Err(format!("无法初始化贴图：{error}"));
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
    let pin = &mut *state;
    pin.wheel_delta += delta;
    let next = (pin.zoom_steps + pin.wheel_delta / 120).clamp(-8, 8);
    pin.wheel_delta %= 120;
    if pin.zoom_steps == next {
        return;
    }
    pin.zoom_steps = next;
    let factor = 1.2_f64.powi(next);
    let width = (pin.frame.width as f64 * factor).round().max(1.0) as i32;
    let height = (pin.frame.height as f64 * factor).round().max(1.0) as i32;

    let x = (lp as i16 as i32 - rect.left).clamp(0, old_width);
    let y = ((lp >> 16) as i16 as i32 - rect.top).clamp(0, old_height);
    let left = rect.left + x - (x as f64 * width as f64 / old_width as f64).round() as i32;
    let top = rect.top + y - (y as f64 * height as f64 / old_height as f64).round() as i32;
    SetWindowPos(
        hwnd,
        null_mut(),
        left,
        top,
        width,
        height,
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Pin;
    match msg {
        WM_PAINT => {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            if !state.is_null() && !dc.is_null() {
                let mut rect: RECT = zeroed();
                if GetClientRect(hwnd, &mut rect) != 0 {
                    (*state).frame.paint(dc, 0, 0, rect.right, rect.bottom);
                }
            }
            EndPaint(hwnd, &paint);
            0
        }
        WM_ERASEBKGND => 1,
        // A borderless caption uses the system drag loop, including across monitors.
        WM_NCHITTEST => HTCAPTION as LRESULT,
        WM_NCLBUTTONDBLCLK | WM_NCRBUTTONUP | WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_MOUSEWHEEL if !state.is_null() => {
            zoom(hwnd, state, wp, lp);
            0
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if !state.is_null() {
                drop(Box::from_raw(state));
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

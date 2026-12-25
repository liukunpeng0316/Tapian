//! Small modeless tools. No monitoring timer is installed before the graph opens.
use crate::{
    render::*,
    shortcut::{Key, DEFAULT},
};
use std::{
    cell::Cell,
    collections::VecDeque,
    mem::zeroed,
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, ProcessStatus::*, Threading::GetCurrentProcess},
        UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

thread_local! {
    static MEMORY:Cell<HWND>=const{Cell::new(null_mut())};
    static SHORTCUT:Cell<HWND>=const{Cell::new(null_mut())};
}
const CLASS: *const u16 = w!("Tapian.Panel");
const PERIOD: f64 = 120.;
const INTERVAL: u32 = 250;

#[derive(Default)]
struct History {
    values: VecDeque<(f64, Option<f64>)>,
    peak: f64,
}
impl History {
    fn append(&mut self, t: f64, value: Option<f64>) {
        if let Some(v) = value {
            self.peak = self.peak.max(v);
        }
        self.values.push_back((t, value));
        while self
            .values
            .front()
            .is_some_and(|(time, _)| *time < t - PERIOD)
        {
            self.values.pop_front();
        }
    }
}

struct Panel {
    memory: bool,
    start: Instant,
    history: History,
    shortcut: String,
    error: String,
}
pub fn recording() -> bool {
    SHORTCUT.with(|s| !s.get().is_null())
}
pub fn active() -> bool {
    recording() || MEMORY.with(|s| !s.get().is_null())
}
pub unsafe fn register(base: WNDCLASSEXW) -> Result<(), String> {
    let class = WNDCLASSEXW {
        lpfnWndProc: Some(proc),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: CLASS,
        ..base
    };
    if RegisterClassExW(&class) == 0 {
        return Err("无法注册工具窗口。".into());
    }
    Ok(())
}
pub unsafe fn open(owner: HWND, memory: bool, shortcut: String) -> Result<(), String> {
    let slot = if memory { &MEMORY } else { &SHORTCUT };
    let previous = slot.with(Cell::get);
    if !previous.is_null() {
        SetForegroundWindow(previous);
        return Ok(());
    }
    let title = if memory {
        w!("拓片 · 内存占用记录")
    } else {
        w!("拓片 · 设置截图快捷键")
    };
    let window = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        CLASS,
        title,
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        540,
        300,
        owner,
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if window.is_null() {
        return Err("无法打开工具窗口。".into());
    }
    let raw = Box::into_raw(Box::new(Panel {
        memory,
        start: Instant::now(),
        history: History::default(),
        shortcut,
        error: String::new(),
    }));
    SetWindowLongPtrW(window, GWLP_USERDATA, raw as isize);
    if GetWindowLongPtrW(window, GWLP_USERDATA) != raw as isize {
        drop(Box::from_raw(raw));
        DestroyWindow(window);
        return Err("无法初始化工具窗口。".into());
    }
    slot.with(|s| s.set(window));
    let dpi = GetDpiForWindow(window).max(96) as i32;
    SetWindowPos(
        window,
        null_mut(),
        0,
        0,
        560 * dpi / 96,
        (if memory { 330 } else { 220 }) * dpi / 96,
        SWP_NOMOVE | SWP_NOZORDER,
    );
    if memory {
        SetTimer(window, 1, INTERVAL, None);
        SendMessageW(window, WM_TIMER, 1, 0);
    }
    ShowWindow(window, SW_SHOW);
    SetForegroundWindow(window);
    SetFocus(window);
    Ok(())
}

unsafe fn apply(hwnd: HWND, ptr: *mut Panel, key: Key) {
    match crate::tray::change(GetWindow(hwnd, GW_OWNER), key) {
        Ok(()) => {
            DestroyWindow(hwnd);
        }
        Err(e) => {
            (*ptr).error = e;
            InvalidateRect(hwnd, null(), 0);
        }
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Panel;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    match msg {
        WM_TIMER if (*ptr).memory => {
            let mut counters: PROCESS_MEMORY_COUNTERS = zeroed();
            counters.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            let ok = GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb);
            let now = (*ptr).start.elapsed().as_secs_f64();
            (*ptr).history.append(
                now,
                (ok != 0).then_some(counters.WorkingSetSize as f64 / 1048576.),
            );
            InvalidateRect(hwnd, null(), 0);
        }
        WM_PRINTCLIENT if wp != 0 => paint(hwnd, wp as HDC, &*ptr),
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            if !dc.is_null() {
                paint(hwnd, dc, &*ptr);
            }
            EndPaint(hwnd, &ps);
        }
        WM_DPICHANGED => {
            let r = *(lp as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            InvalidateRect(hwnd, null(), 0);
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if wp as u16 == VK_ESCAPE => {
            DestroyWindow(hwnd);
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if !(*ptr).memory && lp & (1 << 30) == 0 => {
            if let Some(key) = Key::capture(wp as u16) {
                apply(hwnd, ptr, key);
            }
        }
        WM_LBUTTONUP if !(*ptr).memory => {
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            let x = lp as i16 as i32 * 96 / dpi;
            let y = (lp >> 16) as i16 as i32 * 96 / dpi;
            if (128..164).contains(&y) {
                if (22..240).contains(&x) {
                    apply(hwnd, ptr, DEFAULT);
                } else if (418..518).contains(&x) {
                    DestroyWindow(hwnd);
                }
            }
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let panel = Box::from_raw(ptr);
            if panel.memory {
                KillTimer(hwnd, 1);
                MEMORY.with(|s| s.set(null_mut()));
            } else {
                SHORTCUT.with(|s| s.set(null_mut()));
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

unsafe fn paint(hwnd: HWND, dc: HDC, p: &Panel) {
    let mut rect: RECT = zeroed();
    GetClientRect(hwnd, &mut rect);
    fill(dc, rect, rgb(247, 249, 252));
    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
    let px = |x: i32| x * dpi / 96;
    let area = |a, b, c, d| RECT {
        left: px(a),
        top: px(b),
        right: px(c),
        bottom: px(d),
    };
    let dark = rgb(22, 33, 52);
    let muted = rgb(78, 96, 119);
    let blue = rgb(25, 102, 204);
    let large = font(px(24), FW_BOLD);
    let small = font(px(14), FW_NORMAL);
    let old = SelectObject(dc, large);
    if p.memory {
        let (now, current) = p.history.values.back().copied().unwrap_or_default();
        let label = current.map_or_else(|| "暂无读数".into(), |v| format!("{v:.1} MiB"));
        text(dc, area(22, 10, 240, 52), &label, dark, DT_LEFT);
        SelectObject(dc, small);
        text(
            dc,
            area(240, 14, 520, 50),
            "拓片进程工作集 · 含记录窗口",
            muted,
            DT_RIGHT,
        );
        let max = p
            .history
            .values
            .iter()
            .filter_map(|(_, v)| *v)
            .fold(0., f64::max);
        let top = (max / 20.).ceil().max(1.) * 20.;
        for i in 0..3 {
            let y = 70 + 70 * i;
            line(
                dc,
                &[(px(24), px(y)), (px(442), px(y))],
                rgb(216, 222, 230),
                1,
            );
            text(
                dc,
                area(450, y - 12, 540, y + 12),
                &format!("{:.0} MiB", top * (2 - i) as f64 / 2.),
                muted,
                DT_LEFT,
            );
        }
        let mut prev = None;
        for &(t, val) in &p.history.values {
            if let Some(v) = val {
                let pt = (
                    px(442) - ((now - t) / PERIOD * px(418) as f64).round() as i32,
                    px(210) - (v / top * px(140) as f64).round() as i32,
                );
                if let Some((last, time)) = prev {
                    if t - time < 1. {
                        line(dc, &[last, pt], blue, px(2));
                    }
                }
                prev = Some((pt, t));
            } else {
                prev = None;
            }
        }
        text(dc, area(22, 214, 220, 238), "2 分钟前", muted, DT_LEFT);
        text(dc, area(290, 214, 442, 238), "现在", muted, DT_RIGHT);
        text(
            dc,
            area(22, 244, 530, 282),
            &format!(
                "本次采样峰值 {:.1} MiB    ·    每 0.25 秒采样    ·    关闭后停止记录",
                p.history.peak
            ),
            dark,
            DT_LEFT,
        );
    } else {
        text(dc, area(22, 12, 532, 52), &p.shortcut, dark, DT_LEFT);
        SelectObject(dc, small);
        text(
            dc,
            area(22, 55, 535, 85),
            "请按新组合键，包含 Ctrl、Alt 或 Win，也可单独按功能键。",
            muted,
            DT_LEFT,
        );
        if p.error.is_empty() {
            text(
                dc,
                area(22, 85, 535, 112),
                "按键后自动保存到程序目录，按 Esc 取消。",
                muted,
                DT_LEFT,
            );
        } else {
            text(
                dc,
                area(22, 85, 535, 112),
                &p.error,
                rgb(176, 43, 38),
                DT_LEFT,
            );
        }
        for (r, label, bg, fg) in [
            (
                area(22, 128, 240, 164),
                "恢复默认 Ctrl+Alt+S",
                blue,
                0xffffff,
            ),
            (area(418, 128, 518, 164), "取消", rgb(225, 231, 239), dark),
        ] {
            fill(dc, r, bg);
            text(dc, r, label, fg, DT_CENTER);
        }
    }
    SelectObject(dc, old);
    DeleteObject(large);
    DeleteObject(small);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_expires_but_session_peak_remains() {
        let mut h = History::default();
        h.append(0., Some(50.));
        h.append(1., None);
        h.append(121., Some(10.));
        assert_eq!(h.values.len(), 2);
        assert_eq!(h.peak, 50.);
    }
}

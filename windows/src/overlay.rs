//! A single frozen-monitor selection window, owned by the tray's UI thread.
use std::cell::Cell;
use std::mem::zeroed;
use std::ptr::{null, null_mut};

use snapcore::{snap_selection, PixelRect};
use windows_sys::w;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::bitmap::{capture_at_cursor, copy_to_clipboard, Frame};
use crate::pin;

const CLASS: *const u16 = w!("TapianCaptureOverlay");
const TITLE: *const u16 = w!("拓片 · 截图");
const BLUE: COLORREF = 0x00ff913a;
thread_local! { static ACTIVE: Cell<HWND> = const { Cell::new(null_mut()) }; }

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Point {
    x: i32,
    y: i32,
}

impl Point {
    fn from_message(value: LPARAM) -> Self {
        Self {
            x: value as i16 as i32,
            y: (value >> 16) as i16 as i32,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Area {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Area {
    fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        }
    }
    fn width(self) -> i32 {
        self.right - self.left
    }
    fn height(self) -> i32 {
        self.bottom - self.top
    }
    fn empty(self) -> bool {
        self.width() <= 0 || self.height() <= 0
    }
    fn contains(self, p: Point) -> bool {
        p.x >= self.left && p.x < self.right && p.y >= self.top && p.y < self.bottom
    }
    fn grow(self, n: i32) -> Self {
        Self {
            left: self.left - n,
            top: self.top - n,
            right: self.right + n,
            bottom: self.bottom + n,
        }
    }
    fn rect(self) -> RECT {
        RECT {
            left: self.left,
            top: self.top,
            right: self.right,
            bottom: self.bottom,
        }
    }
    fn excluding(self, b: Self, mut visit: impl FnMut(Self)) {
        if self.empty() {
            return;
        }
        let middle = Self {
            left: self.left.max(b.left),
            top: self.top.max(b.top),
            right: self.right.min(b.right),
            bottom: self.bottom.min(b.bottom),
        };
        if middle.empty() {
            visit(self);
            return;
        }
        for strip in [
            Self {
                bottom: middle.top,
                ..self
            },
            Self {
                top: middle.bottom,
                ..self
            },
            Self {
                left: self.left,
                right: middle.left,
                ..middle
            },
            Self {
                left: middle.right,
                right: self.right,
                ..middle
            },
        ] {
            if !strip.empty() {
                visit(strip)
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Copy,
    Pin,
    Cancel,
}
const ACTIONS: [Action; 3] = [Action::Copy, Action::Pin, Action::Cancel];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Create,
    Move,
    Resize(i32, i32),
    Button(Action),
}

#[derive(Clone, Copy)]
struct Drag {
    hit: Hit,
    origin: Point,
    before: Area,
}

impl Drag {
    fn selection(self, point: Point, width: i32, height: i32) -> Area {
        let dx = point.x - self.origin.x;
        let dy = point.y - self.origin.y;
        let mut r = self.before;
        match self.hit {
            Hit::Create => {
                if point == self.origin {
                    return Area::default();
                }
                // Mouse positions address individual pixels; the crop uses exclusive far edges.
                let x = point.x.clamp(0, width - 1);
                let y = point.y.clamp(0, height - 1);
                let a = Point {
                    x: self.origin.x.clamp(0, width - 1),
                    y: self.origin.y.clamp(0, height - 1),
                };
                Area {
                    left: a.x.min(x),
                    top: a.y.min(y),
                    right: a.x.max(x) + 1,
                    bottom: a.y.max(y) + 1,
                }
            }
            Hit::Move => Area::new(
                (r.left + dx).clamp(0, width - r.width()),
                (r.top + dy).clamp(0, height - r.height()),
                r.width(),
                r.height(),
            ),
            Hit::Resize(h, v) => {
                if h < 0 {
                    r.left = (r.left + dx).clamp(0, r.right - 1)
                }
                if h > 0 {
                    r.right = (r.right + dx).clamp(r.left + 1, width)
                }
                if v < 0 {
                    r.top = (r.top + dy).clamp(0, r.bottom - 1)
                }
                if v > 0 {
                    r.bottom = (r.bottom + dy).clamp(r.top + 1, height)
                }
                r
            }
            Hit::Button(_) => r,
        }
    }
}

struct Overlay {
    owner: HWND,
    frame: Frame,
    selection: Area,
    drag: Option<Drag>,
    dpi: i32,
    black: HDC,
    font: HFONT,
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            if !self.black.is_null() {
                DeleteDC(self.black);
            }
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
        }
    }
}

impl Overlay {
    fn px(&self, n: i32) -> i32 {
        ((n * self.dpi + 48) / 96).max(1)
    }

    unsafe fn update_dpi(&mut self, hwnd: HWND) {
        self.dpi = GetDpiForWindow(hwnd).max(96) as i32;
        if !self.font.is_null() {
            DeleteObject(self.font);
        }
        self.font = CreateFontW(
            -self.px(14),
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.into(),
            OUT_DEFAULT_PRECIS.into(),
            CLIP_DEFAULT_PRECIS.into(),
            DEFAULT_QUALITY.into(),
            DEFAULT_PITCH.into(),
            w!("Microsoft YaHei UI"),
        );
    }

    // With no selection this same strip displays the initial capture instructions.
    fn strip(&self) -> Area {
        if self.drag.is_some_and(|d| !matches!(d.hit, Hit::Button(_))) {
            return Area::default();
        }
        let (w, h) = (self.frame.width, self.frame.height);
        let gap = self.px(8);
        let height = self.px(32).min(h);
        let r = self.selection;
        if r.empty() {
            return Area::new(
                gap.min(w - 1),
                (h - height - gap).max(0),
                self.px(240).min((w - gap).max(1)),
                height,
            );
        }
        let width = self.px(156).min(w);
        let x = (r.right - width).clamp(0, w - width);
        let y = if r.bottom + gap + height <= h {
            r.bottom + gap
        } else if r.top >= gap + height {
            r.top - gap - height
        } else {
            (r.bottom - height - gap).clamp(0, h - height)
        };
        Area::new(x, y, width, height)
    }

    fn hit(&self, p: Point) -> Hit {
        let r = self.selection;
        if r.empty() {
            return Hit::Create;
        }
        let bar = self.strip();
        if bar.contains(p) {
            for (index, action) in ACTIONS.into_iter().enumerate() {
                if button_area(bar, index).contains(p) {
                    return Hit::Button(action);
                }
            }
        }
        let margin = self.px(7);
        if !r.grow(margin).contains(p) {
            return Hit::Create;
        }
        let edge = |pos, low, high| {
            let inner = margin.min((high - low) / 4);
            if pos < low + inner {
                -1
            } else if pos >= high - inner {
                1
            } else {
                0
            }
        };
        let x = edge(p.x, r.left, r.right);
        let y = edge(p.y, r.top, r.bottom);
        if x == 0 && y == 0 {
            Hit::Move
        } else {
            Hit::Resize(x, y)
        }
    }

    unsafe fn cursor(&self, p: Point) {
        let hit = self.drag.map(|d| d.hit).unwrap_or_else(|| self.hit(p));
        let id = match hit {
            Hit::Create => IDC_CROSS,
            Hit::Move => IDC_SIZEALL,
            Hit::Button(_) => IDC_HAND,
            Hit::Resize(0, _) => IDC_SIZENS,
            Hit::Resize(_, 0) => IDC_SIZEWE,
            Hit::Resize(x, y) if x == y => IDC_SIZENWSE,
            Hit::Resize(_, _) => IDC_SIZENESW,
        };
        SetCursor(LoadCursorW(null_mut(), id));
    }

    unsafe fn invalidate(&self, hwnd: HWND, old: Area, old_strip: Area) {
        let dirty = |r: Area| {
            if !r.empty() {
                InvalidateRect(hwnd, &r.rect(), 0);
            }
        };
        let current = self.selection;
        if old != current {
            // Only changed shading, borders and handles need repainting while the mouse moves.
            old.excluding(current, dirty);
            current.excluding(old, dirty);
            let margin = self.px(5);
            for r in [old, current] {
                if !r.empty() {
                    r.grow(margin).excluding(r.grow(-margin), dirty)
                }
            }
        }
        let strip = self.strip();
        if strip != old_strip {
            dirty(old_strip);
            dirty(strip);
        }
    }

    fn crop_rect(&self) -> PixelRect {
        let r = self.selection;
        snap_selection(
            self.frame.width as u32,
            self.frame.height as u32,
            r.left as f64,
            r.top as f64,
            r.right as f64,
            r.bottom as f64,
        )
    }

    unsafe fn paint(&self, dc: HDC, update: RECT) {
        self.frame
            .paint(dc, 0, 0, self.frame.width, self.frame.height);
        let r = self.selection;
        if !self.black.is_null() {
            let dirty = Area {
                left: update.left,
                top: update.top,
                right: update.right,
                bottom: update.bottom,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 85,
                AlphaFormat: 0,
            };
            dirty.excluding(r, |band| {
                AlphaBlend(
                    dc,
                    band.left,
                    band.top,
                    band.width(),
                    band.height(),
                    self.black,
                    0,
                    0,
                    1,
                    1,
                    blend,
                );
            });
        }
        if !r.empty() {
            let brush = GetStockObject(DC_BRUSH);
            SetDCBrushColor(dc, BLUE);
            let border = self.px(2);
            r.excluding(r.grow(-border), |band| {
                FillRect(dc, &band.rect(), brush);
            });
            let half = self.px(3);
            for (cx, cy) in [
                (r.left, r.top),
                ((r.left + r.right) / 2, r.top),
                (r.right - 1, r.top),
                (r.left, (r.top + r.bottom) / 2),
                (r.right - 1, (r.top + r.bottom) / 2),
                (r.left, r.bottom - 1),
                ((r.left + r.right) / 2, r.bottom - 1),
                (r.right - 1, r.bottom - 1),
            ] {
                let handle = Area::new(cx - half, cy - half, 2 * half + 1, 2 * half + 1);
                FillRect(dc, &handle.rect(), brush);
            }
        }
        let bar = self.strip();
        if bar.empty() {
            return;
        }
        let brush = GetStockObject(DC_BRUSH);
        SetDCBrushColor(dc, 0x002c2724);
        FillRect(dc, &bar.rect(), brush);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0x00ffffff);
        let font = if self.font.is_null() {
            GetStockObject(DEFAULT_GUI_FONT)
        } else {
            self.font
        };
        let previous_font = SelectObject(dc, font);
        if r.empty() {
            label(dc, bar, w!("拖动框选 · 右键或 Esc 取消"));
        } else {
            for (i, text) in [w!("复制"), w!("贴图"), w!("取消")].into_iter().enumerate() {
                label(dc, button_area(bar, i), text);
            }
        }
        SelectObject(dc, previous_font);
    }
}

fn button_area(bar: Area, index: usize) -> Area {
    let x = |i: usize| bar.left + (bar.width() * i as i32 / ACTIONS.len() as i32);
    Area {
        left: x(index),
        right: x(index + 1),
        ..bar
    }
}

unsafe fn label(dc: HDC, area: Area, text: *const u16) {
    DrawTextW(
        dc,
        text,
        -1,
        &mut area.rect(),
        DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX,
    );
}

pub unsafe fn register(instance: HINSTANCE) -> Result<(), String> {
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        hCursor: LoadCursorW(null_mut(), IDC_CROSS),
        lpszClassName: CLASS,
        ..zeroed()
    };
    if RegisterClassW(&class) == 0 {
        return Err(format!(
            "注册截图窗口失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

pub unsafe fn show(owner: HWND) -> Result<(), String> {
    let existing = ACTIVE.with(Cell::get);
    if !existing.is_null() && IsWindow(existing) != 0 {
        SetForegroundWindow(existing);
        return Ok(());
    }
    let frame = capture_at_cursor()?;
    if frame.width <= 0 || frame.height <= 0 {
        return Err("屏幕尺寸无效".into());
    }
    let (x, y, w, h) = (frame.x, frame.y, frame.width, frame.height);
    let black = CreateCompatibleDC(null_mut());
    if !black.is_null() {
        PatBlt(black, 0, 0, 1, 1, BLACKNESS);
    }
    // The stack slot owns the frame until WM_NCCREATE transfers it to the window.
    let mut pending = Some(Box::new(Overlay {
        owner,
        frame,
        selection: Area::default(),
        drag: None,
        dpi: 96,
        black,
        font: null_mut(),
    }));
    let hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        CLASS,
        TITLE,
        WS_POPUP,
        x,
        y,
        w,
        h,
        owner,
        null_mut(),
        GetModuleHandleW(null()),
        (&mut pending as *mut Option<Box<Overlay>>).cast(),
    );
    if hwnd.is_null() {
        return Err(format!(
            "打开截图窗口失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    ACTIVE.with(|slot| slot.set(hwnd));
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    SetFocus(hwnd);
    Ok(())
}

// No borrow of window-owned state is held while a call can dispatch input, a modal dialog,
// clipboard notifications, or WM_NCDESTROY back into the window procedure.
unsafe fn finish(hwnd: HWND, action: Action) {
    if action == Action::Cancel {
        DestroyWindow(hwnd);
        return;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Overlay;
    if ptr.is_null() {
        return;
    }
    let (owner, crop) = {
        let state = &*ptr;
        if state.selection.empty() {
            return;
        }
        (state.owner, state.frame.crop(state.crop_rect()))
    };
    let result = crop.and_then(|frame| match action {
        Action::Copy => copy_to_clipboard(hwnd, &frame),
        Action::Pin => pin::show(owner, frame),
        Action::Cancel => Ok(()),
    });
    match result {
        Ok(()) => {
            DestroyWindow(hwnd);
        }
        Err(message) => {
            let text: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
            MessageBoxW(hwnd, text.as_ptr(), TITLE, MB_ICONWARNING | MB_OK);
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let create = &*(lp as *const CREATESTRUCTW);
        let slot = &mut *(create.lpCreateParams as *mut Option<Box<Overlay>>);
        let Some(state) = slot.take() else { return 0 };
        let raw = Box::into_raw(state);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
        if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != raw as isize {
            drop(Box::from_raw(raw));
            return 0;
        }
        return 1;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Overlay;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    match msg {
        WM_CREATE => {
            (*ptr).update_dpi(hwnd);
            0
        }
        WM_DISPLAYCHANGE | WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DPICHANGED => {
            (*ptr).update_dpi(hwnd);
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            if !dc.is_null() {
                (*ptr).paint(dc, paint.rcPaint);
            }
            EndPaint(hwnd, &paint);
            0
        }
        WM_SETCURSOR => {
            let mut cursor: POINT = zeroed();
            if GetCursorPos(&mut cursor) != 0 && ScreenToClient(hwnd, &mut cursor) != 0 {
                (*ptr).cursor(Point {
                    x: cursor.x,
                    y: cursor.y,
                });
                return 1;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_LBUTTONDOWN => {
            let point = Point::from_message(lp);
            {
                let state = &mut *ptr;
                let old = state.selection;
                let strip = state.strip();
                let hit = state.hit(point);
                state.drag = Some(Drag {
                    hit,
                    origin: point,
                    before: old,
                });
                if hit == Hit::Create {
                    state.selection = Area::default();
                }
                state.invalidate(hwnd, old, strip);
            }
            SetCapture(hwnd);
            0
        }
        WM_MOUSEMOVE | WM_LBUTTONUP => {
            let point = Point::from_message(lp);
            let release = msg == WM_LBUTTONUP;
            let action = {
                let state = &mut *ptr;
                let old = state.selection;
                let strip = state.strip();
                let drag = state.drag;
                if let Some(d) = drag {
                    state.selection = d.selection(point, state.frame.width, state.frame.height);
                }
                if release {
                    state.drag = None;
                }
                state.invalidate(hwnd, old, strip);
                state.cursor(point);
                if release {
                    match drag.map(|d| d.hit) {
                        Some(Hit::Button(a)) if state.hit(point) == Hit::Button(a) => Some(a),
                        _ => None,
                    }
                } else {
                    None
                }
            };
            if release && GetCapture() == hwnd {
                ReleaseCapture();
            }
            if let Some(a) = action {
                finish(hwnd, a);
            }
            0
        }
        WM_CAPTURECHANGED => {
            let state = &mut *ptr;
            if let Some(d) = state.drag {
                let old = state.selection;
                let strip = state.strip();
                state.drag = None;
                state.selection = d.before;
                state.invalidate(hwnd, old, strip);
            }
            0
        }
        WM_KEYDOWN => {
            let code = wp as u16;
            match code {
                VK_ESCAPE => finish(hwnd, Action::Cancel),
                VK_RETURN => finish(hwnd, Action::Copy),
                0x43 if GetKeyState(VK_CONTROL.into()) < 0 => finish(hwnd, Action::Copy),
                0x50 if GetKeyState(VK_CONTROL.into()) >= 0 && GetKeyState(VK_MENU.into()) >= 0 => {
                    finish(hwnd, Action::Pin)
                }
                _ => {}
            }
            0
        }
        WM_RBUTTONUP => {
            finish(hwnd, Action::Cancel);
            0
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            ACTIVE.with(|slot| {
                if slot.get() == hwnd {
                    slot.set(null_mut());
                }
            });
            drop(Box::from_raw(ptr));
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversed_drag_covers_both_screen_edges() {
        let drag = Drag {
            hit: Hit::Create,
            origin: Point { x: 99, y: 59 },
            before: Area::default(),
        };
        assert!(drag.selection(Point { x: -5, y: -12 }, 100, 60) == Area::new(0, 0, 100, 60));
        assert!(drag.selection(drag.origin, 100, 60).empty());
    }

    #[test]
    fn move_and_resize_preserve_bounds_and_at_least_one_pixel() {
        let mut drag = Drag {
            hit: Hit::Move,
            origin: Point { x: 25, y: 25 },
            before: Area::new(10, 10, 30, 30),
        };
        assert!(drag.selection(Point { x: 99, y: 99 }, 100, 60) == Area::new(70, 30, 30, 30));
        drag.hit = Hit::Resize(-1, 1);
        assert!(drag.selection(Point { x: 99, y: 99 }, 100, 60) == Area::new(39, 10, 1, 50));
    }

    #[test]
    fn dirty_strips_skip_the_unchanged_interior() {
        let large = Area::new(5, 5, 20, 20);
        let middle = Area::new(10, 10, 5, 7);
        let mut pixels = 0;
        large.excluding(middle, |part| {
            pixels += part.width() * part.height();
            assert!(
                part.right <= middle.left
                    || part.left >= middle.right
                    || part.bottom <= middle.top
                    || part.top >= middle.bottom
            );
        });
        assert_eq!(pixels, 400 - 35);
    }
}

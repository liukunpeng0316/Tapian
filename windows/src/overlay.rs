//! A single frozen-monitor selection window, owned by the tray's UI thread.
mod bar;
mod input;
mod marks;
mod review;
pub(crate) mod save;
use crate::recognize::{Kind, Output};
use bar::Action;
use marks::Mark;
use review::Review;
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

pub fn active() -> bool {
    ACTIVE.with(|s| !s.get().is_null())
}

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
    fn handles(self) -> [(i32, i32); 8] {
        let mid_x = (self.left + self.right) / 2;
        let mid_y = (self.top + self.bottom) / 2;
        [
            (self.left, self.top),
            (mid_x, self.top),
            (self.right - 1, self.top),
            (self.left, mid_y),
            (self.right - 1, mid_y),
            (self.left, self.bottom - 1),
            (mid_x, self.bottom - 1),
            (self.right - 1, self.bottom - 1),
        ]
    }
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
    fn intersection(self, b: Self) -> Self {
        Self {
            left: self.left.max(b.left),
            top: self.top.max(b.top),
            right: self.right.min(b.right),
            bottom: self.bottom.min(b.bottom),
        }
    }
    fn union(self, b: Self) -> Self {
        Self {
            left: self.left.min(b.left),
            top: self.top.min(b.top),
            right: self.right.max(b.right),
            bottom: self.bottom.max(b.bottom),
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
enum Hit {
    Create,
    Move,
    Resize(i32, i32),
    Button(Action),
    Draw,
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
            Hit::Button(_) | Hit::Draw => r,
        }
    }
}

struct Overlay {
    owner: HWND,
    frame: crate::render::Surface,
    selection: Area,
    drag: Option<Drag>,
    dpi: i32,
    buffer: crate::render::Surface,
    update_region: HRGN,
    black: crate::render::Surface,
    font: HFONT,
    tool: Action,
    ink: COLORREF,
    hover: Option<Action>,
    palette: bool,
    picking: bool,
    mouse: Point,
    draft: Option<input::Draft>,
    job: Option<crate::recognize::Job>,
    saving: Option<save::Save>,
    review: Option<Review>,
    windows: Vec<RECT>,
    marks: Vec<Mark>,
    redo: Vec<Mark>,
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            if !self.update_region.is_null() {
                DeleteObject(self.update_region);
            }
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
        }
    }
}

impl Overlay {
    unsafe fn new(
        owner: HWND,
        frame: crate::render::Surface,
        windows: Vec<RECT>,
        pos: POINT,
    ) -> Result<Self, String> {
        let (x, y) = (frame.x, frame.y);
        let black = crate::render::Surface::new(&Frame {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
            pixels: vec![0, 0, 0, 255],
        })?;
        Ok(Self {
            owner,
            buffer: crate::render::Surface::blank(frame.width, frame.height)?,
            update_region: CreateRectRgn(0, 0, 0, 0),
            frame,
            selection: Area::default(),
            drag: None,
            dpi: 96,
            black,
            font: null_mut(),
            tool: Action::Adjust,
            ink: bar::COLORS[0].0,
            hover: None,
            palette: false,
            picking: false,
            mouse: Point {
                x: pos.x - x,
                y: pos.y - y,
            },
            draft: None,
            job: None,
            saving: None,
            review: None,
            windows,
            marks: Vec::new(),
            redo: Vec::new(),
        })
    }
    fn px(&self, n: i32) -> i32 {
        ((n * self.dpi + 48) / 96).max(1)
    }

    unsafe fn update_dpi(&mut self, hwnd: HWND) {
        self.dpi = GetDpiForWindow(hwnd).max(96) as i32;
        if !self.font.is_null() {
            DeleteObject(self.font);
        }
        self.font = crate::render::font(self.px(14), FW_NORMAL);
        if let Some(mut card) = self.review.take() {
            card.layout(self);
            self.review = Some(card);
        }
    }

    fn hit(&self, p: Point) -> Hit {
        let r = self.selection;
        if let Some(a) = self.button(p) {
            return Hit::Button(a);
        }
        if self.picking
            || self.tool == Action::Window
            || (self.tool != Action::Adjust && r.contains(p))
        {
            return Hit::Draw;
        }
        if r.empty() {
            return Hit::Create;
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
        if let Some(card) = &self.review {
            let id = if card.button.contains(p) {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            SetCursor(LoadCursorW(null_mut(), id));
            return;
        }
        let hit = self.drag.map(|d| d.hit).unwrap_or_else(|| self.hit(p));
        let id = match hit {
            Hit::Draw if self.tool == Action::Text && !self.picking => IDC_IBEAM,
            Hit::Create | Hit::Draw => IDC_CROSS,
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
            let margin = self.px(6);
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

    unsafe fn invalidate_controls(&self, hwnd: HWND) {
        let bar = self.strip();
        if !bar.empty() {
            InvalidateRect(hwnd, &bar.rect(), 0);
        }
        if let Some((hint, _)) = self.hint() {
            InvalidateRect(hwnd, &hint.rect(), 0);
        }
    }

    unsafe fn invalidate_handles(&self, hwnd: HWND) {
        if !self.selection.empty() {
            for (x, y) in self.selection.handles() {
                InvalidateRect(hwnd, &Area::new(x, y, 1, 1).grow(self.px(5)).rect(), 0);
            }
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

    unsafe fn paint(&self, target: HDC, update: RECT, clip: HRGN) {
        let dirty = Area {
            left: update.left,
            top: update.top,
            right: update.right,
            bottom: update.bottom,
        }
        .intersection(self.bounds());
        if dirty.empty() {
            return;
        }
        // Never expose the unshaded frame between restoring it and drawing the
        // marks, mask and controls. BeginPaint clips the final copy to the update region.
        let dc = self.buffer.dc;
        if !clip.is_null() && SelectClipRgn(dc, clip) == 0 {
            return;
        }
        let ok = IntersectClipRect(dc, dirty.left, dirty.top, dirty.right, dirty.bottom) != 0
            && self.compose(dc, dirty);
        SelectClipRgn(dc, null_mut());
        if !ok {
            FillRect(target, &dirty.rect(), GetStockObject(BLACK_BRUSH));
            return;
        }
        BitBlt(
            target,
            dirty.left,
            dirty.top,
            dirty.width(),
            dirty.height(),
            dc,
            dirty.left,
            dirty.top,
            SRCCOPY,
        );
    }

    unsafe fn compose(&self, dc: HDC, dirty: Area) -> bool {
        if BitBlt(
            dc,
            dirty.left,
            dirty.top,
            dirty.width(),
            dirty.height(),
            self.frame.dc,
            dirty.left,
            dirty.top,
            SRCCOPY,
        ) == 0
        {
            return false;
        }
        let r = self.selection;
        if self.picking {
            self.draw_bar(dc);
            return true;
        }
        if !self.draw_marks(dc, dirty) {
            return false;
        }
        {
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 85,
                AlphaFormat: 0,
            };
            let mut ok = true;
            dirty.excluding(r, |band| {
                ok &= AlphaBlend(
                    dc,
                    band.left,
                    band.top,
                    band.width(),
                    band.height(),
                    self.black.dc,
                    0,
                    0,
                    1,
                    1,
                    blend,
                ) != 0;
            });
            if !ok {
                return false;
            }
        }
        if !r.empty() {
            let brush = GetStockObject(DC_BRUSH);
            SetDCBrushColor(dc, BLUE);
            let border = self.px(2);
            r.excluding(r.grow(-border), |band| {
                FillRect(dc, &band.rect(), brush);
            });
            let highlighted = self
                .drag
                .map(|d| d.hit)
                .unwrap_or_else(|| self.hit(self.mouse));
            for (cx, cy) in r.handles() {
                let active = matches!(highlighted, Hit::Resize(_, _))
                    && self.hit(Point { x: cx, y: cy }) == highlighted;
                let half = self.px(if active { 5 } else { 3 });
                SetDCBrushColor(dc, if active { 0x00ffdc88 } else { BLUE });
                let handle = Area::new(cx - half, cy - half, 2 * half + 1, 2 * half + 1);
                FillRect(dc, &handle.rect(), brush);
            }
        }
        if let Some(card) = &self.review {
            card.draw(self, dc);
        } else {
            self.draw_bar(dc);
        }
        true
    }
}

pub unsafe fn register(base: WNDCLASSEXW) -> Result<(), String> {
    let class = WNDCLASSEXW {
        lpfnWndProc: Some(window_proc),
        hCursor: LoadCursorW(null_mut(), IDC_CROSS),
        lpszClassName: CLASS,
        ..base
    };
    if RegisterClassExW(&class) == 0 {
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
    let frame = if let Some(path) = crate::fixture() {
        let pattern =
            crate::bitmap::decode_png(&std::fs::read(path).map_err(|_| "无法读取测试图")?)
                .map_err(|_| "测试图无效")?;
        let canvas = crate::render::Surface::new(&pattern)?;
        drop(pattern);
        crate::bitmap::capture_dc(
            canvas.dc,
            Area::new(0, 0, canvas.width, canvas.height).rect(),
        )?
    } else {
        capture_at_cursor()?
    };
    let mut windows = Vec::new();
    EnumWindows(
        Some(collect_window),
        (&mut windows as *mut Vec<RECT>) as isize,
    );
    let mut pos: POINT = zeroed();
    GetCursorPos(&mut pos);
    if frame.width <= 0 || frame.height <= 0 {
        return Err("屏幕尺寸无效".into());
    }
    let (x, y, w, h) = (frame.x, frame.y, frame.width, frame.height);
    // The stack slot owns the frame until WM_NCCREATE transfers it to the window.
    let mut pending = Some(Box::new(Overlay::new(owner, frame, windows, pos)?));
    let hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        CLASS,
        TITLE,
        WS_POPUP | WS_CLIPCHILDREN,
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

unsafe fn warn(hwnd: HWND, s: &str) {
    MessageBoxW(
        hwnd,
        crate::render::wide(s).as_ptr(),
        TITLE,
        MB_ICONWARNING | MB_OK,
    );
}
unsafe fn down(k: u16) -> bool {
    GetKeyState(k as i32) < 0
}

unsafe extern "system" fn collect_window(hwnd: HWND, lp: LPARAM) -> BOOL {
    use windows_sys::Win32::Graphics::Dwm::*;
    if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || hwnd == GetShellWindow() {
        return 1;
    }
    let mut class = [0u16; 64];
    let len = GetClassNameW(hwnd, class.as_mut_ptr(), 64);
    if matches!(
        String::from_utf16_lossy(&class[..len as usize]).as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "TapianCaptureOverlay"
    ) {
        return 1;
    }
    let mut cloak: u32 = 0;
    DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED as u32,
        (&mut cloak as *mut u32).cast(),
        4,
    );
    if cloak != 0 {
        return 1;
    }
    let mut r: RECT = zeroed();
    let status = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
        (&mut r as *mut RECT).cast(),
        size_of::<RECT>() as u32,
    );
    if (status < 0 || r.left >= r.right || r.top >= r.bottom) && GetWindowRect(hwnd, &mut r) == 0 {
        return 1;
    }
    (*(lp as *mut Vec<RECT>)).push(r);
    1
}
impl Overlay {
    fn bounds(&self) -> Area {
        Area::new(0, 0, self.frame.width, self.frame.height)
    }
    fn window(&mut self, p: Point) -> bool {
        for rect in &self.windows {
            let area = Area {
                left: rect.left - self.frame.x,
                top: rect.top - self.frame.y,
                right: rect.right - self.frame.x,
                bottom: rect.bottom - self.frame.y,
            }
            .intersection(self.bounds());
            if area.contains(p) {
                self.selection = area;
                return true;
            }
        }
        false
    }
    fn nudge(&mut self, key: u16, shift: bool) {
        let r = self.selection;
        if r.empty() {
            return;
        }
        let dx = (key == VK_RIGHT) as i32 - (key == VK_LEFT) as i32;
        let dy = (key == VK_DOWN) as i32 - (key == VK_UP) as i32;
        if shift {
            self.selection.right = (r.right + dx).clamp(r.left + 1, self.frame.width);
            self.selection.top = (r.top + dy).clamp(0, r.bottom - 1);
        } else {
            self.selection = Area::new(
                (r.left + dx).clamp(0, self.frame.width - r.width()),
                (r.top + dy).clamp(0, self.frame.height - r.height()),
                r.width(),
                r.height(),
            );
        }
    }
    fn cancel_job(&mut self, hwnd: HWND) {
        self.job = None;
        unsafe {
            KillTimer(hwnd, 1);
            InvalidateRect(hwnd, null(), 0);
        }
    }
}

unsafe fn perform(hwnd: HWND, action: Action) {
    use Action::*;
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Overlay;
    if ptr.is_null() {
        return;
    }
    if (*ptr).review.is_some() {
        if action == Cancel {
            (*ptr).review = None;
            (*ptr).hover = None;
            SetWindowTextW(hwnd, TITLE);
            InvalidateRect(hwnd, null(), 0);
        }
        return;
    }
    if (*ptr).job.is_some() {
        if action == Cancel {
            (*ptr).cancel_job(hwnd);
        }
        return;
    }
    if (*ptr).picking {
        if action == Cancel {
            (*ptr).picking = false;
            InvalidateRect(hwnd, null(), 0);
        }
        return;
    }
    if action == Cancel {
        DestroyWindow(hwnd);
        return;
    }
    if !input::accept(hwnd, true) {
        return;
    }
    let state = &mut *ptr;
    let controls_only = matches!(
        action,
        Adjust | Window | Rect | Arrow | Pen | Number | Redact | Mosaic | Text | Color | Ink(_)
    );
    if controls_only || action == Save {
        state.invalidate_controls(hwnd);
    }
    state.palette = action == Color && !state.palette;
    state.hover = None;
    match action {
        Adjust | Window | Rect | Arrow | Pen | Number | Redact | Mosaic | Text => {
            state.tool = if action == state.tool { Adjust } else { action };
        }
        Color => {}
        Ink(i) => state.ink = bar::COLORS[i].0,
        Picker => state.picking = true,
        Full => state.selection = state.bounds(),
        Undo => {
            if let Some(m) = state.marks.pop() {
                state.redo.push(m);
            }
        }
        Copy => {
            if state.selection.empty() {
                return;
            }
            match state.with_export(|image, rect| copy_to_clipboard(hwnd, image, rect)) {
                Ok(()) => {
                    DestroyWindow(hwnd);
                    return;
                }
                Err(e) => warn(hwnd, &e),
            }
        }
        _ => {
            if state.selection.empty() {
                return;
            }
            if action == Save {
                save::begin(hwnd, ptr);
                return;
            }
            let owner = state.owner;
            let Ok(image) = state.export() else {
                warn(hwnd, "无法生成选区图像，请重试。");
                return;
            };
            let result = match action {
                Pin => pin::show(owner, image).map(|_| true),
                Ocr | Qr | Translate => {
                    let kind = match action {
                        Ocr => Kind::Ocr,
                        Qr => Kind::Qr,
                        _ => Kind::Translate,
                    };
                    crate::recognize::Job::start(image, kind).and_then(|job| {
                        if SetTimer(hwnd, 1, 60, None) == 0 {
                            return Err("无法启动识别进度。".into());
                        }
                        (*ptr).job = Some(job);
                        Ok(false)
                    })
                }
                _ => Ok(false),
            };
            match result {
                Ok(true) => {
                    DestroyWindow(hwnd);
                    return;
                }
                Err(e) => warn(hwnd, &e),
                _ => {}
            }
        }
    }
    if controls_only {
        (*ptr).invalidate_controls(hwnd);
    } else {
        InvalidateRect(hwnd, null(), 0);
    }
}

unsafe fn poll_job(hwnd: HWND, ptr: *mut Overlay) {
    use std::sync::mpsc::TryRecvError;
    let Some(job) = &(*ptr).job else {
        return;
    };
    let value = match job.result.try_recv() {
        Ok(v) => v,
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => Err("识别已中止，请重试。".into()),
    };
    let kind = job.kind;
    (*ptr).cancel_job(hwnd);
    let result = match value {
        Ok(Output::Copy(s)) => crate::bitmap::copy_text(hwnd, &s),
        Ok(Output::Preview(source)) => {
            // Confirmation pumps window messages. Recheck ownership before
            // starting the paid request and never start it without a timer.
            let request = crate::translate::confirm(hwnd, &source);
            if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != ptr as isize {
                return;
            }
            let error = match request {
                Ok(None) => return,
                Ok(Some(req)) if SetTimer(hwnd, 1, 60, None) != 0 => {
                    match crate::recognize::Job::send(req, source) {
                        Ok(job) => {
                            (*ptr).job = Some(job);
                            InvalidateRect(hwnd, null(), 0);
                            return;
                        }
                        Err(e) => {
                            KillTimer(hwnd, 1);
                            e
                        }
                    }
                }
                Ok(Some(_)) => "无法启动翻译进度，尚未发送。".into(),
                Err(e) => e,
            };
            (*ptr).review = Some(Review::new(&*ptr, String::new(), Err(error)));
            SetWindowTextW(hwnd, w!("拓片 · 翻译提示"));
            InvalidateRect(hwnd, null(), 0);
            return;
        }
        Ok(Output::Translation {
            source,
            target,
            pending,
        }) => {
            let mut card = Review::new(&*ptr, source, Ok(target));
            card.saved = pending.map(|change| change.commit());
            let title = match card.saved {
                Some(true) => w!("拓片 · 翻译完成 · 密钥已保存"),
                Some(false) => w!("拓片 · 翻译完成 · 密钥保存失败"),
                None => w!("拓片 · 翻译完成"),
            };
            (*ptr).review = Some(card);
            SetWindowTextW(hwnd, title);
            return;
        }
        Err(e) if matches!(kind, Kind::Translate | Kind::Request) => {
            (*ptr).review = Some(Review::new(&*ptr, String::new(), Err(e)));
            SetWindowTextW(hwnd, w!("拓片 · 翻译提示"));
            return;
        }
        Err(e) => Err(e),
    };
    match result {
        Ok(()) => {
            DestroyWindow(hwnd);
        }
        Err(e) => warn(hwnd, &e),
    }
}

unsafe fn pointer_down(hwnd: HWND, ptr: *mut Overlay, p: Point) {
    if let Some(card) = &mut (*ptr).review {
        card.pressed = card.button.contains(p);
        if !card.area.contains(p) {
            perform(hwnd, Action::Cancel);
        }
        return;
    }
    if (*ptr).job.is_some() {
        (*ptr).cancel_job(hwnd);
        return;
    }
    if !input::accept(hwnd, true) {
        return;
    }
    let state = &mut *ptr;
    state.mouse = p;
    if state.picking {
        state.pick(p);
        InvalidateRect(hwnd, null(), 0);
        return;
    }
    let hit = state.hit(p);
    let old = state.selection;
    if !matches!(hit, Hit::Button(_)) {
        if state.strip().contains(p) && !old.empty() {
            return;
        }
        state.invalidate_controls(hwnd);
        state.palette = false;
        state.hover = None;
        if state.tool == Action::Window {
            state.tool = Action::Adjust;
            let ok = state.window(p);
            InvalidateRect(hwnd, null(), 0);
            if !ok {
                warn(hwnd, "此处没有可选的窗口。");
            }
            return;
        }
        if hit == Hit::Draw {
            if state.tool == Action::Text {
                input::begin(hwnd, p);
                return;
            }
            let value = if state.tool == Action::Number {
                (state
                    .marks
                    .iter()
                    .filter(|m| m.tool == Action::Number)
                    .count()
                    + 1)
                .to_string()
            } else {
                String::new()
            };
            state.marks.push(Mark::new(state, p, value));
            if state.tool == Action::Number {
                state.redo.clear();
                let digits = state.marks.last().unwrap().value.len() as i32;
                InvalidateRect(
                    hwnd,
                    &Area::new(p.x, p.y, 1, 1)
                        .grow(state.px((5 * digits + 4).max(11)))
                        .rect(),
                    0,
                );
                state.invalidate_controls(hwnd);
                return;
            }
            InvalidateRect(
                hwnd,
                &Area::new(p.x, p.y, 1, 1).grow(state.px(18)).rect(),
                0,
            );
        }
    }
    state.drag = Some(Drag {
        hit,
        origin: p,
        before: old,
    });
    if hit == Hit::Create {
        state.selection = Area::default();
        InvalidateRect(hwnd, null(), 0);
    } else if matches!(hit, Hit::Move | Hit::Resize(_, _)) {
        state.invalidate_handles(hwnd);
    }
    SetCapture(hwnd);
}

unsafe fn pointer_move(hwnd: HWND, ptr: *mut Overlay, p: Point, release: bool) {
    let state = &mut *ptr;
    if let Some(card) = &mut state.review {
        let on_button = card.button.contains(p);
        if on_button != card.button.contains(state.mouse) {
            InvalidateRect(hwnd, &card.button.rect(), 0);
        }
        state.mouse = p;
        if release && std::mem::take(&mut card.pressed) && on_button {
            review::copy(hwnd, ptr);
            return;
        }
        state.cursor(p);
        return;
    }
    let previous = state.hit(state.mouse);
    let Some(d) = state.drag else {
        let current = state.hit(p);
        if previous != current
            && (matches!(previous, Hit::Resize(_, _)) || matches!(current, Hit::Resize(_, _)))
        {
            state.invalidate_handles(hwnd);
        }
        let hover = state.button(p);
        if hover != state.hover || state.picking {
            state.invalidate_controls(hwnd);
            state.hover = hover;
            state.mouse = p;
            state.invalidate_controls(hwnd);
        }
        state.mouse = p;
        state.cursor(p);
        return;
    };
    state.mouse = p;
    let old = state.selection;
    let strip = state.strip();
    if d.hit == Hit::Draw {
        if let Some(m) = state.marks.last_mut() {
            let dirty = m.extend(p);
            if !dirty.empty() {
                InvalidateRect(hwnd, &dirty.rect(), 0);
            }
        }
    } else {
        state.selection = d.selection(p, state.frame.width, state.frame.height);
    }
    if release {
        if d.hit == Hit::Create {
            if state.selection.empty() {
                state.selection = d.before;
            } else {
                state.marks.clear();
                state.redo.clear();
            }
        }
        if d.hit == Hit::Draw {
            if p == d.origin && state.tool != Action::Pen {
                state.marks.pop();
                InvalidateRect(
                    hwnd,
                    &Area::new(p.x, p.y, 1, 1).grow(state.px(18)).rect(),
                    0,
                );
            } else {
                state.redo.clear();
            }
        }
        state.drag = None;
    }
    state.invalidate(hwnd, old, strip);
    state.cursor(p);
    if release {
        let action = match d.hit {
            Hit::Button(a) if state.button(p) == Some(a) => Some(a),
            _ => None,
        };
        if action.is_none() {
            if d.hit == Hit::Create {
                InvalidateRect(hwnd, null(), 0);
            } else {
                state.invalidate_controls(hwnd);
                if matches!(d.hit, Hit::Move | Hit::Resize(_, _)) {
                    state.invalidate_handles(hwnd);
                }
            }
        }
        if GetCapture() == hwnd {
            ReleaseCapture();
        }
        if let Some(action) = action {
            perform(hwnd, action);
        }
    }
}

unsafe fn key(hwnd: HWND, ptr: *mut Overlay, k: u16) {
    let ctrl = down(VK_CONTROL);
    let shift = down(VK_SHIFT);
    if k == VK_ESCAPE {
        perform(hwnd, Action::Cancel);
        return;
    }
    if (*ptr).job.is_some() || (*ptr).drag.is_some() {
        return;
    }
    if (*ptr).review.is_some() {
        match k {
            VK_RETURN => review::copy(hwnd, ptr),
            0x43 if ctrl => review::copy(hwnd, ptr),
            VK_UP | VK_PRIOR => (*ptr).scroll_review(hwnd, -1),
            VK_DOWN | VK_NEXT => (*ptr).scroll_review(hwnd, 1),
            _ => {}
        }
        return;
    }
    if (*ptr).picking {
        if k == 0x43 && !ctrl && !down(VK_MENU) {
            let mouse = (*ptr).mouse;
            if let Some(s) = (*ptr).pick(mouse) {
                if let Err(e) = crate::bitmap::copy_text(hwnd, &s) {
                    warn(hwnd, &e);
                }
            }
            InvalidateRect(hwnd, null(), 0);
        }
        return;
    }
    match k {
        VK_RETURN => perform(hwnd, Action::Copy),
        0x43 if ctrl => perform(hwnd, Action::Copy),
        0x50 if !ctrl && !down(VK_MENU) => perform(hwnd, Action::Pin),
        0x53 if ctrl => perform(hwnd, Action::Save),
        0x41 if ctrl => perform(hwnd, Action::Full),
        0x59 | 0x5a if ctrl && (k == 0x59 || shift) => {
            if let Some(mark) = (*ptr).redo.pop() {
                (*ptr).marks.push(mark);
            }
            InvalidateRect(hwnd, null(), 0);
        }
        0x5a if ctrl => perform(hwnd, Action::Undo),
        VK_SPACE => {
            let mouse = (*ptr).mouse;
            if !(*ptr).window(mouse) {
                warn(hwnd, "此处没有可选的窗口。");
            }
            InvalidateRect(hwnd, null(), 0);
        }
        VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT => {
            (*ptr).nudge(k, shift);
            InvalidateRect(hwnd, null(), 0);
        }
        _ => {}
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
        WM_DISPLAYCHANGE if (*ptr).saving.is_some() => {
            (*ptr).saving.as_mut().unwrap().obsolete = true;
            0
        }
        WM_KEYDOWN | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_CLOSE
            if (*ptr).saving.is_some() =>
        {
            0
        }
        WM_TIMER if wp == save::TIMER => {
            save::poll(hwnd, ptr);
            0
        }
        WM_CREATE => {
            (*ptr).update_dpi(hwnd);
            0
        }
        WM_CTLCOLOREDIT if (*ptr).draft.is_some() => {
            let dc = wp as HDC;
            let color = (*ptr).ink;
            let bg = marks::contrast(color);
            SetTextColor(dc, color);
            SetBkColor(dc, bg);
            SetDCBrushColor(dc, bg);
            GetStockObject(DC_BRUSH) as LRESULT
        }
        WM_COMMAND
            if (wp >> 16) as u32 == EN_CHANGE
                && (*ptr).draft.as_ref().is_some_and(|d| d.hwnd == lp as HWND) =>
        {
            input::layout(ptr);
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
        WM_PRINTCLIENT if wp != 0 => {
            (*ptr).paint(wp as HDC, (*ptr).bounds().rect(), null_mut());
            0
        }
        WM_PAINT => {
            // Save the thin invalidated strips before BeginPaint validates them.
            // Their bounding box alone can span an entire 4K selection.
            let mut clip = (*ptr).update_region;
            if clip.is_null() || GetUpdateRgn(hwnd, clip, 0) != COMPLEXREGION {
                clip = null_mut();
            }
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            if !dc.is_null() {
                (*ptr).paint(dc, paint.rcPaint, clip);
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
            pointer_down(hwnd, ptr, Point::from_message(lp));
            0
        }
        WM_MOUSEMOVE | WM_LBUTTONUP => {
            pointer_move(hwnd, ptr, Point::from_message(lp), msg == WM_LBUTTONUP);
            0
        }
        WM_MOUSEWHEEL if (*ptr).review.is_some() => {
            (*ptr).scroll_review(hwnd, -((wp >> 16) as i16 as i32).signum());
            0
        }
        WM_CAPTURECHANGED => {
            if let Some(d) = (*ptr).drag.take() {
                if d.hit == Hit::Draw {
                    (*ptr).marks.pop();
                }
                (*ptr).selection = d.before;
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_KEYDOWN => {
            key(hwnd, ptr, wp as u16);
            0
        }
        WM_RBUTTONUP => {
            perform(hwnd, Action::Cancel);
            0
        }
        WM_TIMER if wp == 1 => {
            poll_job(hwnd, ptr);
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

    fn example() -> Overlay {
        let mut pattern =
            crate::bitmap::decode_png(include_bytes!("../tests/pattern.png")).unwrap();
        pattern.x = -1100;
        pattern.y = -300;
        let rect = RECT {
            left: -1190,
            top: -310,
            right: -800,
            bottom: 0,
        };
        unsafe {
            Overlay::new(
                null_mut(),
                crate::render::Surface::new(&pattern).unwrap(),
                vec![rect],
                POINT { x: -1050, y: -280 },
            )
            .unwrap()
        }
    }
    #[test]
    fn paint_presents_only_the_composited_bitmap() {
        // Record the destination operations, not just the final pixels. A final
        // screenshot alone cannot detect the original frame flashing under the mask.
        unsafe extern "system" fn record(
            _: HDC,
            _: *const HANDLETABLE,
            entry: *const ENHMETARECORD,
            _: i32,
            data: LPARAM,
        ) -> BOOL {
            let kind = (*entry).iType;
            if !matches!(kind, EMR_HEADER | EMR_EOF) {
                (*(data as *mut Vec<u32>)).push(kind);
            }
            1
        }
        let mut view = example();
        view.selection = Area::new(40, 240, 300, 140);
        unsafe {
            let dc = CreateEnhMetaFileW(null_mut(), null(), null(), null());
            assert!(!dc.is_null());
            view.paint(dc, view.bounds().rect(), null_mut());
            let file = CloseEnhMetaFile(dc);
            let mut calls = Vec::<u32>::new();
            let ok = EnumEnhMetaFile(
                null_mut(),
                file,
                Some(record),
                (&mut calls as *mut Vec<u32>).cast(),
                null(),
            );
            DeleteEnhMetaFile(file);
            assert_ne!(ok, 0);
            assert_eq!(calls, [EMR_BITBLT]);
        }
    }

    #[test]
    fn partial_paints_restore_the_mask_and_preserve_pixels_outside_the_update() {
        let mut view = example();
        unsafe {
            let output =
                crate::render::Surface::blank(view.frame.width, view.frame.height).unwrap();
            // Two bands with an unchanged gap inside their bounding rectangle.
            let clip = view.update_region;
            SetRectRgn(clip, 20, 280, 120, 340);
            let top = CreateRectRgn(20, 240, 120, 250);
            let kind = CombineRgn(clip, clip, top, RGN_OR);
            DeleteObject(top);
            assert_eq!(kind, COMPLEXREGION);
            for dpi in [96, 120, 144, 192, 240] {
                view.dpi = dpi;
                view.selection = Area::new(40, 240, 300, 140);
                view.paint(output.dc, view.bounds().rect(), null_mut());
                let shaded = GetPixel(output.dc, 25, 310);
                assert_ne!(shaded, view.sample(Point { x: 25, y: 310 }).unwrap());
                assert_eq!(GetPixel(output.dc, 40, 310), BLUE);
                view.selection.left = 90;
                view.paint(output.dc, Area::new(20, 240, 100, 100).rect(), clip);
                assert_eq!(GetPixel(output.dc, 40, 310), shaded);
                assert_eq!(GetPixel(output.dc, 90, 310), BLUE);
                assert_eq!(GetPixel(output.dc, 40, 260), BLUE);
                assert_eq!(GetPixel(output.dc, 40, 245), shaded);
            }
        }
    }

    #[test]
    fn clipped_window_and_pixel_nudge_at_negative_origin() {
        let mut view = example();
        assert!(view.window(view.mouse));
        assert!(view.selection == Area::new(0, 0, 300, 300));
        view.dpi = 192;
        view.nudge(VK_LEFT, false);
        view.nudge(VK_DOWN, false);
        view.nudge(VK_RIGHT, true);
        view.nudge(VK_UP, true);
        assert!(view.selection == Area::new(0, 0, 301, 301));
        view.selection = Area::new(10, 10, 1, 1);
        view.nudge(VK_LEFT, true);
        view.nudge(VK_DOWN, true);
        assert!(view.selection == Area::new(10, 10, 1, 1));
        assert_eq!(
            view.sample(Point { x: 1, y: 500 }),
            Some(crate::render::rgb(32, 144, 224))
        );
        assert!(view.sample(Point { x: 1100, y: 1 }).is_none());
    }
    #[test]
    fn toolbar_wraps_and_all_colors_stay_reachable() {
        let mut view = example();
        for dpi in [96, 120, 144, 192, 240] {
            view.dpi = dpi;
            view.selection = view.bounds();
            view.palette = true;
            let bar = view.strip();
            assert!(bar.intersection(view.bounds()) == bar);
            for (action, button) in view.buttons() {
                assert!(button.intersection(bar) == button);
                let p = Point {
                    x: button.left + 1,
                    y: button.top + 1,
                };
                assert_eq!(view.button(p), Some(action));
            }
            assert_eq!(view.buttons().count(), bar::ACTIONS.len() + 9);
        }
    }
    #[test]
    fn translation_card_prefers_free_space_and_scrolls_for_long_text() {
        let mut view = example();
        unsafe {
            for dpi in [96, 120, 144, 192] {
                view.dpi = dpi;
                if !view.font.is_null() {
                    DeleteObject(view.font);
                }
                view.font = crate::render::font(view.px(14), FW_NORMAL);
                for selection in [
                    Area::new(10, 5, 1020, 150),
                    Area::new(10, 510, 1020, 175),
                    Area::new(20, 5, 260, 670),
                    Area::new(820, 5, 260, 670),
                ] {
                    view.selection = selection;
                    let card = Review::new(&view, "Source".into(), Ok("译文".into()));
                    assert!(card.area.intersection(selection).empty());
                    assert!(card.area.intersection(view.bounds()) == card.area);
                    assert!(card.button.intersection(card.area) == card.button);
                }
                view.selection = view.bounds();
                let card =
                    Review::new(&view, "Source line\r\n".repeat(60), Ok("长译文".repeat(80)));
                assert!(card.area.intersection(view.bounds()) == card.area);
                assert!(card.scrollable());
                let notice = Review::new(&view, String::new(), Err("未识别到文字".into()));
                assert!(notice.button.empty());
            }
        }
    }

    #[test]
    fn export_clips_original_marks_and_keeps_redactions_opaque() {
        let mut view = example();
        view.selection = Area::new(50, 200, 100, 100);
        view.tool = Action::Redact;
        let mut mark = Mark::new(&view, Point { x: 75, y: 230 }, String::new());
        mark.extend(Point { x: 200, y: 350 });
        view.marks.push(mark);
        view.tool = Action::Mosaic;
        let mut m = Mark::new(&view, Point { x: 80, y: 230 }, String::new());
        m.extend(Point { x: 140, y: 295 });
        view.marks.push(m);
        view.selection = Area::new(60, 210, 160, 130);
        let frame = unsafe { view.export() }.unwrap();
        assert_eq!((frame.x, frame.y), (-1040, -90));
        let pixel = |x: usize, y: usize| {
            let i = (y * 160 + x) * 4;
            &frame.pixels[i..i + 4]
        };
        assert_eq!(pixel(55, 55), [48, 59, 255, 255]);
        assert_eq!(pixel(98, 55), [224, 144, 32, 255]);
        assert_eq!(pixel(75, 95), [224, 144, 32, 255]);
        assert!(frame.pixels.iter().skip(3).step_by(4).all(|a| *a == 255));
    }
    #[test]
    fn incremental_marks_and_picker_match_full_repaint() {
        let mut view = example();
        view.selection = Area::new(18, 54, 1010, 465);
        unsafe {
            let output = crate::render::Surface::blank(1100, 700).unwrap();
            let expected = crate::render::Surface::blank(1100, 700).unwrap();
            for scale in [96, 120, 144, 192, 240] {
                view.dpi = scale;
                view.marks.clear();
                view.picking = false;
                for (tool, x, y) in [(Action::Redact, 514, 410), (Action::Mosaic, 982, 452)] {
                    view.tool = tool;
                    let mut mark = Mark::new(&view, Point { x: 90, y: 140 }, String::new());
                    mark.extend(Point { x, y });
                    view.marks.push(mark);
                }
                view.tool = Action::Pen;
                let first = Point { x: 67, y: 71 };
                view.marks.push(Mark::new(&view, first, String::new()));
                view.drag = Some(Drag {
                    hit: Hit::Draw,
                    origin: first,
                    before: view.selection,
                });
                view.paint(output.dc, view.bounds().rect(), null_mut());
                for i in 1i32..=384 {
                    let p = Point {
                        x: 68 + (i * 7 % 320 - 160).abs() * 5,
                        y: 170 + (i * 11 % 610 - 305).abs(),
                    };
                    let dirty = view.marks.last_mut().unwrap().extend(p);
                    view.paint(output.dc, dirty.rect(), null_mut());
                }
                view.paint(expected.dc, view.bounds().rect(), null_mut());
                assert_ne!(GdiFlush(), 0);
                assert!(output.pixels() == expected.pixels(), "pen {scale}");
                view.drag = None;
                view.picking = true;
                view.mouse = Point { x: 880, y: 340 };
                view.paint(output.dc, view.bounds().rect(), null_mut());
                let a = view.hint().unwrap().0;
                view.mouse = Point { x: 18, y: 365 };
                let b = view.hint().unwrap().0;
                assert!(a.intersection(b).empty());
                for area in [a, b] {
                    view.paint(output.dc, area.rect(), null_mut());
                }
                view.paint(expected.dc, view.bounds().rect(), null_mut());
                assert_ne!(GdiFlush(), 0);
                assert!(output.pixels() == expected.pixels(), "picker {scale}");
            }
        }
    }

    #[test]
    fn sparse_mosaic_edges_keep_the_original_grid() {
        let mut view = example();
        view.selection = Area::new(4, 10, 950, 500);
        view.tool = Action::Mosaic;
        let mut mosaic = Mark::new(&view, Point { x: 5, y: 11 }, String::new());
        mosaic.extend(Point { x: 949, y: 507 });
        view.marks.push(mosaic);
        unsafe {
            let canvas = crate::render::Surface::blank(1100, 700).unwrap();
            let expected = crate::render::Surface::blank(1100, 700).unwrap();
            view.paint(expected.dc, view.bounds().rect(), null_mut());
            let region = view.update_region;
            for area in [
                Area::new(11, 18, 22, 23),
                Area::new(918, 478, 27, 21),
                Area::new(476, 230, 9, 54),
            ] {
                let r = CreateRectRgn(area.left, area.top, area.right, area.bottom);
                CombineRgn(region, region, r, RGN_OR);
                DeleteObject(r);
            }
            SelectClipRgn(canvas.dc, region);
            view.paint(canvas.dc, view.bounds().rect(), region);
            SelectClipRgn(canvas.dc, null_mut());
            assert_ne!(GdiFlush(), 0);
            for (x, y, w, h) in [(11, 18, 22, 23), (918, 478, 27, 21), (476, 230, 9, 54)] {
                for yy in y..y + h {
                    let i = (yy * 1100 + x) * 4;
                    assert_eq!(
                        &canvas.pixels()[i..i + 4 * w],
                        &expected.pixels()[i..i + 4 * w]
                    );
                }
            }
        }
    }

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

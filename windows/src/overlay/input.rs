use super::*;
use crate::render::{font, wide};
use windows_sys::Win32::UI::Input::Ime::*;
use windows_sys::Win32::UI::{
    Controls::{EM_REPLACESEL, EM_SETSEL},
    Shell::{DefSubclassProc, SetWindowSubclass},
};

pub(super) struct Draft {
    pub hwnd: HWND,
    anchor: Point,
    font: HFONT,
}
impl Drop for Draft {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.font);
        }
    }
}

unsafe extern "system" fn edit_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_KEYDOWN {
        let key = wp as u16;
        if key == VK_RETURN || key == VK_ESCAPE {
            let im = ImmGetContext(hwnd);
            if !im.is_null() {
                let composing = ImmGetCompositionStringW(im, GCS_COMPSTR, null_mut(), 0) > 0;
                ImmReleaseContext(hwnd, im);
                if composing {
                    return DefSubclassProc(hwnd, msg, wp, lp);
                }
            }
            accept(GetParent(hwnd), key == VK_RETURN);
            return 0;
        }
        if key == 0x56 && down(VK_CONTROL) {
            SendMessageW(hwnd, WM_PASTE, 0, 0);
            return 0;
        }
        if key == 0x41 && down(VK_CONTROL) {
            SendMessageW(hwnd, EM_SETSEL, 0, -1);
            return 0;
        }
    }
    if msg == WM_CHAR && (wp == 22 || wp == 1) {
        return 0;
    }
    if msg == WM_PASTE {
        if let Some(s) = crate::bitmap::clipboard_text(hwnd) {
            let value = wide(&s.replace("\r\n", " ").replace(['\n', '\r'], " "));
            SendMessageW(hwnd, EM_REPLACESEL, 1, value.as_ptr() as isize);
            return 0;
        }
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

pub(super) unsafe fn begin(hwnd: HWND, p: Point) {
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Overlay;
    let r = (*state).selection;
    let height = (*state).px(30);
    if r.width() < (*state).px(24) || r.height() < height {
        warn(hwnd, "选区太小，放大后再输入文字。");
        return;
    }
    let x = p.x.min(r.right - (*state).px(24));
    let w = (*state).px(180).min(r.right - x);
    let mut y = (p.y - height / 2).clamp(r.top, r.bottom - height);
    let bar = (*state).strip();
    if !bar.intersection(Area::new(x, y, w, height)).empty() && bar.top - height >= r.top {
        y = bar.top - height;
    }
    let f = font((*state).px(18), FW_MEDIUM);
    let edit = CreateWindowExW(
        WS_EX_CLIENTEDGE,
        w!("EDIT"),
        w!(""),
        WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
        x,
        y,
        w,
        height,
        hwnd,
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if edit.is_null() || SetWindowSubclass(edit, Some(edit_proc), 1, 0) == 0 {
        if !edit.is_null() {
            DestroyWindow(edit);
        }
        DeleteObject(f);
        warn(hwnd, "无法打开文字输入框。");
        return;
    }
    (*state).draft = Some(Draft {
        hwnd: edit,
        anchor: Point { x: p.x, y },
        font: f,
    });
    SendMessageW(edit, WM_SETFONT, f as usize, 1);
    SetFocus(edit);
}

// Keep a long label on screen as it grows toward the right edge.
pub(super) unsafe fn layout(ptr: *mut Overlay) {
    let Some(draft) = (*ptr).draft.as_ref() else {
        return;
    };
    let (edit, anchor, f) = (draft.hwnd, draft.anchor, draft.font);
    let n = GetWindowTextLengthW(edit);
    let mut buf = vec![0u16; n as usize + 1];
    let length = GetWindowTextW(edit, buf.as_mut_ptr(), n + 1);
    let dc = GetDC(edit);
    let old = SelectObject(dc, f);
    let mut size: SIZE = zeroed();
    GetTextExtentPoint32W(dc, buf.as_ptr(), length, &mut size);
    SelectObject(dc, old);
    ReleaseDC(edit, dc);
    let r = (*ptr).selection;
    let needed = (size.cx + (*ptr).px(12)).clamp((*ptr).px(24), r.width().max((*ptr).px(24)));
    let x = anchor.x.min(r.right - needed).max(r.left);
    let width = needed.max((*ptr).px(180)).min(r.right - x);
    SetWindowPos(
        edit,
        null_mut(),
        x,
        anchor.y,
        width,
        (*ptr).px(30),
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
}

pub(super) unsafe fn accept(hwnd: HWND, commit: bool) -> bool {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Overlay;
    if ptr.is_null() {
        return false;
    }
    let Some(draft) = (*ptr).draft.as_ref() else {
        return true;
    };
    let (edit, anchor, f) = (draft.hwnd, draft.anchor, draft.font);
    if commit {
        let mut buf = vec![0u16; GetWindowTextLengthW(edit) as usize + 1];
        let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
        let value = String::from_utf16_lossy(&buf[..n as usize]).replace(['\r', '\n'], " ");
        if !value.trim().is_empty() {
            let dc = GetDC(edit);
            let previous = SelectObject(dc, f);
            let mut size: SIZE = zeroed();
            let ok = GetTextExtentPoint32W(dc, buf.as_ptr(), n, &mut size);
            SelectObject(dc, previous);
            ReleaseDC(edit, dc);
            let r = (*ptr).selection;
            if ok == 0 || size.cx > r.width() {
                warn(
                    hwnd,
                    "这行文字超出选区宽度，请缩短后确认，或按 Esc 取消输入。",
                );
                SetFocus(edit);
                return false;
            }
            let mark = Mark::new(
                &*ptr,
                Point {
                    x: anchor.x.min(r.right - size.cx),
                    ..anchor
                },
                value,
            );
            (*ptr).marks.push(mark);
            (*ptr).redo.clear();
        }
    }
    let draft = (*ptr).draft.take();
    DestroyWindow(edit);
    drop(draft);
    SetFocus(hwnd);
    InvalidateRect(hwnd, null(), 0);
    true
}

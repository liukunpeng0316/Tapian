//! Keep the selection alive through the modal chooser and the background PNG write.
use super::*;
use std::thread::JoinHandle;

pub(super) const TIMER: usize = 2;

#[derive(Default)]
pub(super) struct Save {
    worker: Option<JoinHandle<Result<(), String>>>,
    quit: bool,
    pub(super) obsolete: bool,
}

// A normal tray exit must not terminate a writer between staging and replacement.
// A failed or cancelled save discards the quit request so the user can retry.
pub(crate) unsafe fn defer_quit() -> bool {
    let hwnd = ACTIVE.with(Cell::get);
    if hwnd.is_null() {
        return false;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Overlay;
    let Some(save) = ptr.as_mut().and_then(|view| view.saving.as_mut()) else {
        return false;
    };
    save.quit = true;
    true
}

unsafe fn resume(hwnd: HWND, ptr: *mut Overlay, error: Option<String>) {
    if let Some(message) = error {
        warn(hwnd, &message);
    }
    if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == ptr as isize {
        // A modal dialog may have pumped a display change, even while a
        // failure was being reported. Never resume a stale monitor crop.
        if obsolete(ptr) {
            DestroyWindow(hwnd);
            return;
        }
        (*ptr).invalidate_controls(hwnd);
        (*ptr).saving = None;
        SetFocus(hwnd);
        if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == ptr as isize {
            (*ptr).invalidate_controls(hwnd);
        }
    }
}

unsafe fn obsolete(ptr: *mut Overlay) -> bool {
    (*ptr).saving.as_ref().is_some_and(|s| s.obsolete)
}

pub(super) unsafe fn begin(hwnd: HWND, ptr: *mut Overlay) {
    // The chooser pumps messages. Block mutations before opening it and recheck
    // the owning window before reading any pixels or starting a writer.
    (*ptr).saving = Some(Save::default());
    let choice = crate::bitmap::save_dialog(hwnd);
    if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != ptr as isize {
        return;
    }
    let path = match choice {
        Ok(Some(path)) => path,
        other => return resume(hwnd, ptr, other.err()),
    };
    if obsolete(ptr) {
        return resume(hwnd, ptr, Some("显示器已变化，请重新截图后再保存。".into()));
    }
    let image = match (*ptr).export() {
        Ok(image) => image,
        Err(e) => return resume(hwnd, ptr, Some(e)),
    };
    if SetTimer(hwnd, TIMER, 16, None) == 0 {
        return resume(hwnd, ptr, Some("无法启动保存进度。".into()));
    }
    // No HWND or borrowed pixels cross threads. The handle belongs to this
    // overlay only; there are no posted completion messages to a reused HWND.
    match std::thread::Builder::new().spawn(move || {
        crate::bitmap::save_png(&path, image).map_err(|e| format!("保存 PNG 失败：{e}"))
    }) {
        Ok(worker) => {
            (*ptr).saving.as_mut().unwrap().worker = Some(worker);
            (*ptr).invalidate_controls(hwnd);
        }
        Err(e) => {
            KillTimer(hwnd, TIMER);
            resume(hwnd, ptr, Some(format!("无法启动保存：{e}")));
        }
    }
}

pub(super) unsafe fn poll(hwnd: HWND, ptr: *mut Overlay) {
    let Some(save) = &mut (*ptr).saving else {
        return;
    };
    if !save.worker.as_ref().is_some_and(JoinHandle::is_finished) {
        return;
    }
    let worker = save.worker.take().unwrap();
    let quit = save.quit;
    KillTimer(hwnd, TIMER);
    match worker.join() {
        Ok(Ok(())) => {
            let owner = (*ptr).owner;
            DestroyWindow(hwnd);
            if quit {
                SendMessageW(owner, WM_CLOSE, 0, 0);
            }
        }
        Ok(Err(e)) => resume(hwnd, ptr, Some(e)),
        Err(_) => resume(hwnd, ptr, Some("保存中断，请重试。".into())),
    }
}

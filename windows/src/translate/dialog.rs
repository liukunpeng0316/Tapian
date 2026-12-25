use super::{
    api,
    vault::{self, Key, Version},
    Retention,
};
use crate::render::wide;
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
    },
};
use zeroize::Zeroizing;

#[derive(Clone, Copy)]
enum Page {
    New,
    Saved(Version),
    Replace(Version),
    Forget(Version),
    Unavailable,
}
impl Page {
    fn load() -> Self {
        match vault::version() {
            Ok(Some(v)) => Self::Saved(v),
            Ok(None) => Self::New,
            Err(()) => Self::Unavailable,
        }
    }
}
struct Prompt {
    preview: Vec<u16>,
    preview_only: bool,
    page: Page,
    choice: Option<(Key, Retention)>,
}

pub(super) unsafe fn ask(owner: HWND, text: &str) -> Result<Option<(Key, Retention)>, String> {
    // Packaged UI tests may inspect a synthetic image. Never open the user's
    // credential store or submit a request from that capture mode.
    let preview_only = crate::fixture().is_some();
    let mut prompt = Prompt {
        preview: wide(text),
        preview_only,
        page: if preview_only {
            Page::New
        } else {
            Page::load()
        },
        choice: None,
    };
    // Let the user switch to a password manager; we do not read its contents.
    let flags = SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE;
    SetWindowPos(owner, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
    let result = DialogBoxParamW(
        GetModuleHandleW(std::ptr::null()),
        210 as *const u16,
        owner,
        Some(dialog),
        (&raw mut prompt) as isize,
    );
    if IsWindow(owner) != 0 {
        SetWindowPos(owner, HWND_TOPMOST, 0, 0, 0, 0, flags);
    }
    if result == -1 {
        return Err("未能打开 DeepSeek 确认窗口，没有发送内容。".into());
    }
    Ok(prompt.choice)
}

unsafe fn checked(hwnd: HWND, id: i32) -> bool {
    SendDlgItemMessageW(hwnd, id, BM_GETCHECK, 0, 0) == 1
}
unsafe fn status(hwnd: HWND, value: &str) {
    SetDlgItemTextW(hwnd, 217, wide(value).as_ptr());
}
unsafe fn hint(hwnd: HWND, page: Page) {
    let remember = checked(hwnd, 218);
    status(
        hwnd,
        match page {
            Page::Saved(_) => "尚未发送。每次翻译都需要你确认。",
            Page::New if remember => "本次翻译成功后才会保存到 Windows 凭据管理器。",
            Page::Replace(_) if remember => "本次翻译成功后才会替换旧密钥。",
            Page::Replace(_) => "新密钥仅本次使用，原密钥继续保留。",
            Page::New => "未勾选记住密钥，仅本次使用。",
            Page::Forget(_) => "确认后，下次翻译需重新输入密钥。",
            Page::Unavailable => "无法读取 Windows 凭据，仅本次使用，不会更改已保存的密钥。",
        },
    );
}

unsafe fn show_page(hwnd: HWND, ptr: *mut Prompt, page: Page) {
    (*ptr).page = page;
    let saved = matches!(page, Page::Saved(_) | Page::Forget(_));
    let forgetting = matches!(page, Page::Forget(_));
    let replace = matches!(page, Page::Replace(_));
    // Never materialize the saved value in the password control, even while hidden.
    SetDlgItemTextW(hwnd, 214, w!(""));
    SendDlgItemMessageW(hwnd, 216, BM_SETCHECK, 0, 0);
    SendDlgItemMessageW(hwnd, 218, BM_SETCHECK, replace as usize, 0);
    SetDlgItemTextW(
        hwnd,
        223,
        if replace {
            w!("新的 DeepSeek API Key")
        } else {
            w!("DeepSeek API Key")
        },
    );
    SetDlgItemTextW(
        hwnd,
        218,
        if replace {
            w!("记住新密钥并替换原密钥    ·    仅本机当前用户")
        } else {
            w!("记住密钥    ·    仅本机当前 Windows 用户")
        },
    );
    SetDlgItemTextW(
        hwnd,
        219,
        if forgetting {
            w!("确认忘记")
        } else {
            w!("更换")
        },
    );
    SetDlgItemTextW(
        hwnd,
        221,
        if forgetting {
            w!("返回")
        } else {
            w!("忘记")
        },
    );
    SetDlgItemTextW(
        hwnd,
        220,
        if forgetting {
            w!("忘记本机保存的密钥？")
        } else {
            w!("已保存    ·    本机当前用户")
        },
    );
    SetDlgItemTextW(
        hwnd,
        224,
        if forgetting {
            w!("仅从本机移除，DeepSeek 平台上的密钥仍可使用。")
        } else {
            w!("保存在 Windows 凭据管理器中，无需重复填写。")
        },
    );
    for (id, visible) in [
        (214, !saved),
        (218, !saved),
        (222, replace),
        (219, saved),
        (220, saved),
        (221, saved),
        (224, saved),
        (216, !forgetting),
        (1, !forgetting),
    ] {
        ShowWindow(
            GetDlgItem(hwnd, id),
            if visible { SW_SHOW } else { SW_HIDE },
        );
    }
    windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
        GetDlgItem(hwnd, 218),
        !matches!(page, Page::Unavailable) as i32,
    );
    hint(hwnd, page);
    SetFocus(GetDlgItem(
        hwnd,
        if forgetting {
            221
        } else if saved {
            216
        } else {
            214
        },
    ));
}

unsafe fn confirm(hwnd: HWND, page: Page) -> Result<(Key, Retention), &'static str> {
    const CONSENT: &str = "请先核对文字，再勾选发送确认。";
    let expected = match page {
        Page::Saved(v) => {
            if !checked(hwnd, 216) {
                return Err(CONSENT);
            }
            let key = vault::reuse(v)
                .map_err(|_| "无法读取原密钥或密钥已变更，请重新打开翻译。尚未发送。")?;
            return Ok((key, Retention::Once));
        }
        Page::Forget(_) => return Err("请先返回发送确认页。"),
        Page::Replace(v) => Some(v),
        _ => None,
    };
    let mut buf = Zeroizing::new(vec![0u16; 2050]);
    let n = GetDlgItemTextW(hwnd, 214, buf.as_mut_ptr(), buf.len() as i32);
    let key = Zeroizing::new(String::from_utf16_lossy(&buf[..n as usize]));
    if n > 2048 || !api::valid_key(&key) {
        return Err("请填写 DeepSeek API Key，不要带空格、换行或 Bearer 前缀。");
    }
    if !checked(hwnd, 216) {
        return Err(CONSENT);
    }
    let retention = if !matches!(page, Page::Unavailable) && checked(hwnd, 218) {
        Retention::Remember(expected)
    } else {
        Retention::Once
    };
    Ok((Zeroizing::new(key.as_bytes().to_vec()), retention))
}

unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    if msg == WM_INITDIALOG {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
        let ptr = lp as *mut Prompt;
        let recipient = format!("DeepSeek 官方    ·    {}    ·    {}", api::HOST, api::MODEL);
        SetDlgItemTextW(hwnd, 215, wide(&recipient).as_ptr());
        SetDlgItemTextW(hwnd, 211, (*ptr).preview.as_ptr());
        show_page(hwnd, ptr, (*ptr).page);
        return 0;
    }
    let id = wp as u16;
    if msg == WM_CLOSE || (msg == WM_COMMAND && id == 2) {
        SetDlgItemTextW(hwnd, 214, w!(""));
        EndDialog(hwnd, 2);
        return 1;
    }
    if msg != WM_COMMAND {
        return 0;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Prompt;
    if ptr.is_null() {
        return 0;
    }
    let page = (*ptr).page;
    match (id, page) {
        (214, _) if (wp >> 16) as u32 == EN_CHANGE => {
            SendDlgItemMessageW(hwnd, 216, BM_SETCHECK, 0, 0);
            hint(hwnd, page);
        }
        (218, _) => {
            SendDlgItemMessageW(hwnd, 216, BM_SETCHECK, 0, 0);
            hint(hwnd, page);
        }
        (219, Page::Saved(v)) => show_page(hwnd, ptr, Page::Replace(v)),
        (222, Page::Replace(v)) | (221, Page::Forget(v)) => show_page(hwnd, ptr, Page::Saved(v)),
        (221, Page::Saved(v)) => show_page(hwnd, ptr, Page::Forget(v)),
        (219, Page::Forget(v)) => {
            if vault::forget(v) {
                show_page(hwnd, ptr, Page::New);
                status(hwnd, "已忘记本机密钥。尚未发送文字。");
            } else {
                show_page(hwnd, ptr, Page::load());
                status(hwnd, "未能忘记密钥。请检查 Windows 凭据管理器后重试。");
            }
        }
        (1, _) => match confirm(hwnd, page) {
            Ok(_) if (*ptr).preview_only => status(hwnd, "合成图仅用于本机检查，未发送或保存。"),
            Ok(choice) => {
                (*ptr).choice = Some(choice);
                SetDlgItemTextW(hwnd, 214, w!(""));
                EndDialog(hwnd, 1);
            }
            Err(e) => status(hwnd, e),
        },
        _ => return 0,
    }
    1
}

//! Explicit, read-only release lookup. No image or OCR data enters this module.
use crate::render::wide;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};
use windows_sys::core::w;
use windows_sys::Win32::{
    Foundation::HWND,
    Networking::WinHttp::*,
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::*},
};

const LOCAL: &str = env!("CARGO_PKG_VERSION");
const ROOT: &str = "https://github.com/liukunpeng0316/Tapian/releases/download";

#[derive(PartialEq, Debug)]
pub enum Update {
    NonePublished,
    Current,
    New {
        version: String,
        notes: String,
        url: String,
    },
}

fn version(value: &str) -> Option<[u32; 3]> {
    let mut parts = value.split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let part = parts.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) || part.len() > 1 && part.starts_with('0') {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}
fn read(status: u32, data: &[u8], local: &str) -> Result<Update, String> {
    if status == 404 {
        return Ok(Update::NonePublished);
    }
    if status != 200 {
        return Err(format!("GitHub 返回 HTTP {status}，请稍后再试。"));
    }
    let list: Vec<serde_json::Value> =
        serde_json::from_slice(data).map_err(|_| "无法读取 GitHub 发布信息。")?;
    let installed = version(local.split('-').next().unwrap_or("")).ok_or("当前版本号无效。")?;
    let entries = list.iter().filter_map(|r| {
        if r["draft"] != false || r["prerelease"] != false {
            return None;
        }
        let tag = r["tag_name"].as_str()?;
        let v = tag.strip_prefix('v')?;
        let numbers = version(v)?;
        let name = format!("Tapian-{v}-Windows-x64.zip");
        let url = format!("{ROOT}/{tag}/{name}");
        if !r["assets"].as_array()?.iter().any(|a| {
            a["name"] == name
                && a["browser_download_url"] == url
                && a["state"] == "uploaded"
                && a["size"].as_u64().is_some_and(|s| s > 0)
        }) {
            return None;
        }
        let notes = r["body"]
            .as_str()
            .unwrap_or("")
            .trim()
            .chars()
            .take(600)
            .collect::<String>();
        Some((numbers, v, notes, url))
    });
    let Some((numbers, v, notes, url)) = entries.max_by_key(|e| e.0) else {
        return Ok(Update::NonePublished);
    };
    if numbers < installed || numbers == installed && !local.contains('-') {
        return Ok(Update::Current);
    }
    Ok(Update::New {
        version: v.into(),
        notes,
        url,
    })
}
struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn net_error() -> String {
    format!(
        "无法连接 GitHub，请检查网络后再试。\n{}",
        std::io::Error::last_os_error()
    )
}
fn checked(h: *mut c_void) -> Result<Handle, String> {
    if h.is_null() {
        Err(net_error())
    } else {
        Ok(Handle(h))
    }
}
pub fn check() -> Result<Update, String> {
    unsafe {
        let session = checked(WinHttpOpen(
            w!("Tapian Windows"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 12000, 12000, 12000, 12000);
        let host = checked(WinHttpConnect(session.0, w!("api.github.com"), 443, 0))?;
        let req = checked(WinHttpOpenRequest(
            host.0,
            w!("GET"),
            w!("/repos/liukunpeng0316/Tapian/releases?per_page=100"),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&policy as *const u32).cast(),
            4,
        ) == 0
            || WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, null_mut()) == 0
        {
            return Err(net_error());
        }
        let mut status = 0u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut 4,
            null_mut(),
        ) == 0
        {
            return Err(net_error());
        }
        let mut data = Vec::new();
        let mut buf = [0u8; 16384];
        loop {
            let mut count = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut count) == 0 {
                return Err(net_error());
            }
            if count == 0 {
                break;
            }
            if data.len() + count as usize > 4 * 1024 * 1024 {
                return Err("发布信息过大，请稍后再试。".into());
            }
            data.extend_from_slice(&buf[..count as usize]);
        }
        read(status, &data, LOCAL)
    }
}

pub unsafe fn show(hwnd: HWND, result: Result<Update, String>) {
    let info = match result {
        Err(e) => format!("检查更新失败\n{e}"),
        Ok(Update::NonePublished) => {
            format!("暂未找到适用的 Windows x64 正式包。\n当前版本 {LOCAL}")
        }
        Ok(Update::Current) => format!("当前无需更新。\n当前版本 {LOCAL}"),
        Ok(Update::New {
            version,
            notes,
            url,
        }) => {
            let message=format!("发现 Windows x64 正式版 {version}，当前版本 {LOCAL}。\n\n{notes}\n\n现在通过浏览器从 GitHub 下载 ZIP？\n拓片不会自动安装或替换程序。");
            if MessageBoxW(
                hwnd,
                wide(&message).as_ptr(),
                w!("拓片 · 检查更新"),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONINFORMATION,
            ) == IDYES
                && ShellExecuteW(
                    hwnd,
                    w!("open"),
                    wide(&url).as_ptr(),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                ) as isize
                    <= 32
            {
                MessageBoxW(
                    hwnd,
                    wide(&url).as_ptr(),
                    w!("无法打开浏览器"),
                    MB_OK | MB_ICONWARNING,
                );
            }
            return;
        }
    };
    MessageBoxW(
        hwnd,
        wide(&info).as_ptr(),
        w!("拓片 · 检查更新"),
        MB_OK | MB_ICONINFORMATION,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn release(v: &str) -> serde_json::Value {
        let name = format!("Tapian-{v}-Windows-x64.zip");
        json!({"tag_name":format!("v{v}"),"draft":false,"prerelease":false,"body":" 本地测试 ",
            "assets":[{"name":name,"browser_download_url":format!("{ROOT}/v{v}/{name}"),"state":"uploaded","size":123}]})
    }
    fn parse(r: serde_json::Value, local: &str) -> Update {
        read(200, r.to_string().as_bytes(), local).unwrap()
    }
    #[test]
    fn stable_version_order_and_preview() {
        let data = json!([release("1.2.0"), release("0.10.0"), release("1.10.0")]);
        assert!(
            matches!(parse(data.clone(),"1.2.0"),Update::New{version,notes,..} if version=="1.10.0" && notes=="本地测试")
        );
        assert!(matches!(
            parse(data.clone(), "1.10.0-preview.2"),
            Update::New { .. }
        ));
        assert_eq!(parse(data, "1.10.0"), Update::Current);
        assert_eq!(parse(json!([release("1.20.0")]), "2.0.0"), Update::Current);
    }
    #[test]
    fn rejects_wrong_platform_source_draft_and_invalid_data() {
        let mut mac = release("4.0.0");
        mac["assets"][0]["name"] = json!("Tapian-4.0.0-macOS-arm64.zip");
        let mut fake = release("5.0.0");
        fake["assets"][0]["browser_download_url"] = json!("https://example.org/file.zip");
        let mut draft = release("4.0.0");
        draft["draft"] = json!(true);
        let mut pre = release("6.0.0");
        pre["prerelease"] = json!(true);
        assert_eq!(
            parse(
                json!([
                    mac,
                    fake,
                    draft,
                    pre,
                    release("3.0.09"),
                    release("3.4.5-rc"),
                    release("2.4")
                ]),
                "1.0.0"
            ),
            Update::NonePublished
        );
        assert_eq!(read(404, b"", LOCAL), Ok(Update::NonePublished));
        assert!(read(200, b"{", LOCAL).is_err());
        assert!(read(403, b"", LOCAL).is_err());
    }
}

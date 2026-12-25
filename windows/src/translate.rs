//! Separate OCR and network processes. Only the latter sees the confirmation
//! fields, and only the former sees pixels. Neither uses files for IPC.
mod api;
mod dialog;
mod english;
mod protect;
mod vault;

use std::{
    io::{Read, Write},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Child, Command, Stdio},
    ptr::null,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{JobObjects::*, Threading::CREATE_NO_WINDOW},
};
use zeroize::Zeroizing;

const FAILED: &str = "DeepSeek 请求未完成，请检查网络。未自动重试。";
const TIMEOUT: &str = "DeepSeek 请求超时，可能已计费。未自动重试。";
const OCR_FAILED: &str = "英文识别失败，请缩小选区或重新框选。";
const EMPTY: &str = "选区中未识别到英文，请重新框选。";
const INVALID: &str = "DeepSeek 未返回完整译文，已停止处理。未自动重试。";
const OCR: &str = "--ocr-pipe";
const POST: &str = "--translation-pipe";

pub struct Request {
    key: vault::Key,
    retention: Retention,
    protected: protect::Text,
}

enum Retention {
    Once,
    Remember(Option<vault::Version>),
}

// Dropping a cancelled or stale job only wipes the key. The UI owns the
// decision to commit after accepting the complete, successfully restored result.
pub(crate) struct PendingSave {
    key: vault::Key,
    expected: Option<vault::Version>,
}

impl PendingSave {
    pub fn commit(self) -> bool {
        vault::save(self.expected, &self.key)
    }
}

pub unsafe fn confirm(owner: HWND, source: &str) -> Result<Option<Request>, String> {
    let protected = protect::Text::prepare(source)?;
    let Some((key, retention)) = dialog::ask(owner, &protected.text)? else {
        return Ok(None);
    };
    if source
        .as_bytes()
        .windows(key.len())
        .any(|part| part == key.as_slice())
    {
        return Err("选区可能含有本次密钥，请遮挡后重新框选。没有发送内容。".into());
    }
    Ok(Some(Request {
        key,
        retention,
        protected,
    }))
}

impl Request {
    pub fn execute(self, stop: &AtomicBool) -> Result<(String, Option<PendingSave>), String> {
        let mut packet = Zeroizing::new(Vec::with_capacity(
            self.key.len() + 1 + self.protected.text.len(),
        ));
        packet.extend_from_slice(&self.key);
        packet.push(b'\n');
        packet.extend_from_slice(self.protected.text.as_bytes());
        let pending = match self.retention {
            Retention::Once => {
                drop(self.key);
                None
            }
            Retention::Remember(expected) => Some(PendingSave {
                key: self.key,
                expected,
            }),
        };
        let value = run(POST, packet, stop)?;
        Ok((self.protected.restore(&value)?, pending))
    }
}

pub fn read_english(
    width: i32,
    height: i32,
    mut pixels: Vec<u8>,
    stop: &AtomicBool,
) -> Result<String, String> {
    pixels.extend_from_slice(&width.to_le_bytes());
    pixels.extend_from_slice(&height.to_le_bytes());
    run(OCR, Zeroizing::new(pixels), stop)
}

// The command line never contains a secret, an endpoint or any source text.
pub fn worker_entry() {
    let Some(mode) = std::env::args().nth(1) else {
        return;
    };
    if mode != OCR && mode != POST {
        return;
    }
    let limit = if mode == OCR { 16_000_008 } else { 32768 };
    let mut data = Zeroizing::new(Vec::with_capacity(if mode == POST { 32769 } else { 0 }));
    if std::io::stdin()
        .take(limit + 1)
        .read_to_end(&mut data)
        .is_err()
        || data.len() as u64 > limit
    {
        std::process::exit(1)
    }
    let result = if mode == OCR {
        english::read(&data)
    } else {
        api::post(&data)
    };
    drop(data);
    let status = match result {
        Ok(text) if std::io::stdout().write_all(text.as_bytes()).is_ok() => 0,
        Ok(_) => 1,
        Err(code) => code,
    };
    std::process::exit(status);
}

// If Esc is followed immediately by exit, Windows still closes the private worker.
fn contain(child: &Child) -> Option<OwnedHandle> {
    unsafe {
        let handle = CreateJobObjectW(null(), null());
        if handle.is_null() {
            return None;
        }
        let job = OwnedHandle::from_raw_handle(handle);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        ) == 0
            || AssignProcessToJobObject(handle, child.as_raw_handle()) == 0
        {
            return None;
        }
        Some(job)
    }
}

fn failure(code: Option<i32>, mode: &str) -> &'static str {
    match code {
        Some(4) => EMPTY,
        _ if mode == OCR => OCR_FAILED,
        Some(401) => "DeepSeek 认证失败，请检查或更换密钥。",
        Some(402) => "DeepSeek 账户余额不足，本次未自动重试。",
        Some(403) => "DeepSeek 拒绝访问，请检查账户权限。",
        Some(429) => "DeepSeek 请求过于频繁，请稍后再试。未自动重试。",
        Some(408 | 504) => TIMEOUT,
        Some(300..=399) => "已阻止跳转，没有向其他地址发送密钥或文字。",
        Some(400 | 404 | 405 | 422) => "DeepSeek 未接受请求，请检查选区文字。",
        Some(500..=599) => "DeepSeek 服务暂时不可用，未自动重试。",
        Some(6) => INVALID,
        Some(7) => "无法连接 DeepSeek，请检查网络或系统证书。",
        _ => FAILED,
    }
}

fn run(mode: &str, request: Zeroizing<Vec<u8>>, stop: &AtomicBool) -> Result<String, String> {
    if stop.load(Ordering::Relaxed) {
        return Err("已取消".into());
    }
    let problem = failure(None, mode);
    let exe = std::env::current_exe().map_err(|_| problem)?;
    let cwd = exe.parent().ok_or(problem)?;
    let mut child = Command::new(&exe)
        .arg(mode)
        .current_dir(cwd)
        .env_clear()
        .env("SystemRoot", std::env::var_os("SystemRoot").ok_or(problem)?)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| problem)?;
    let Some(_lifetime) = contain(&child) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(problem.into());
    };
    if stop.load(Ordering::Relaxed) {
        return Err("已取消".into());
    }
    let mut stdin = child.stdin.take().ok_or(problem)?;
    let stdout = child.stdout.take().ok_or(problem)?;
    let pipe = std::thread::Builder::new()
        .spawn(move || {
            stdin.write_all(&request)?;
            drop(stdin);
            drop(request);
            let mut value = String::new();
            stdout.take(32769).read_to_string(&mut value)?;
            Ok::<_, std::io::Error>(value)
        })
        .map_err(|_| problem)?;
    let start = Instant::now();
    let status = loop {
        if stop.load(Ordering::Relaxed) {
            return Err("已取消".into());
        }
        if start.elapsed() > Duration::from_secs(35) {
            return Err(failure(Some(408), mode).into());
        }
        if let Some(status) = child.try_wait().map_err(|_| problem)? {
            break status;
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    if !status.success() {
        return Err(failure(status.code(), mode).into());
    }
    let value = pipe.join().map_err(|_| problem)?.map_err(|_| problem)?;
    if value.len() > 32768 || value.trim().is_empty() || value.contains('\0') {
        return Err(problem.into());
    }
    Ok(value)
}

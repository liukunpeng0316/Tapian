//! Private worker owns only the composited crop. Dropping the job discards late results.
use crate::bitmap::Frame;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
    Arc,
};
use windows::{
    Globalization::Language,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Security::Cryptography::CryptographicBuffer,
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ocr,
    Qr,
    Translate,
    Request,
}

pub enum Output {
    Copy(String),
    Preview(String),
    Translation {
        source: String,
        target: String,
        pending: Option<crate::translate::PendingSave>,
    },
}

pub struct Job {
    pub result: Receiver<Result<Output, String>>,
    cancel: Arc<AtomicBool>,
    pub kind: Kind,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
impl Job {
    pub fn start(frame: Frame, kind: Kind) -> Result<Self, String> {
        Self::spawn(kind, move |stop| match kind {
            Kind::Qr => decode_qr(&frame, stop).map(Output::Copy),
            Kind::Ocr => ocr(frame, stop, false).map(Output::Copy),
            Kind::Translate => ocr(frame, stop, true).map(Output::Preview),
            Kind::Request => unreachable!(),
        })
    }
    pub fn send(request: crate::translate::Request, source: String) -> Result<Self, String> {
        Self::spawn(Kind::Request, move |stop| {
            let (target, pending) = request.execute(stop)?;
            Ok(Output::Translation {
                source,
                target,
                pending,
            })
        })
    }
    fn spawn(
        kind: Kind,
        task: impl FnOnce(&AtomicBool) -> Result<Output, String> + Send + 'static,
    ) -> Result<Self, String> {
        let (tx, result) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::Builder::new()
            .spawn(move || {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let value = task(&stop);
                if !stop.load(Ordering::Relaxed) {
                    let _ = tx.send(value);
                }
            })
            .map_err(|_| "无法启动识别，请稍后重试。")?;
        Ok(Self {
            result,
            cancel,
            kind,
        })
    }
}

fn grayscale(frame: &Frame, stop: &AtomicBool) -> Result<Vec<u8>, String> {
    let mut gray = Vec::new();
    gray.try_reserve_exact(frame.pixels.len() / 4)
        .map_err(|_| "没有足够内存进行识别，请缩小选区。")?;
    for row in frame.pixels.chunks_exact(frame.width as usize * 4) {
        if stop.load(Ordering::Relaxed) {
            return Err("已取消".into());
        }
        gray.extend(
            row.chunks_exact(4)
                .map(|c| ((29 * c[0] as u32 + 150 * c[1] as u32 + 77 * c[2] as u32) >> 8) as u8),
        );
    }
    Ok(gray)
}

fn decode_qr(frame: &Frame, stop: &AtomicBool) -> Result<String, String> {
    let w = frame.width as usize;
    let h = frame.height as usize;
    if w * h > 40_000_000 {
        return Err("请缩小二维码选区后重试。".into());
    }
    let gray = grayscale(frame, stop)?;
    if stop.load(Ordering::Relaxed) {
        return Err("已取消".into());
    }
    let mut decoder = quircs::Quirc::default();
    let mut texts = Vec::new();
    for code in decoder.identify(w, h, &gray).flatten() {
        if stop.load(Ordering::Relaxed) {
            return Err("已取消".into());
        }
        if let Ok(data) = code.decode() {
            if let Ok(text) = String::from_utf8(data.payload) {
                if !text.is_empty() {
                    texts.push(text);
                }
            }
        }
    }
    if texts.is_empty() {
        Err("选区中未找到可读取的二维码。".into())
    } else {
        Ok(texts.join("\r\n"))
    }
}

fn ocr(frame: Frame, stop: &AtomicBool, english: bool) -> Result<String, String> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| "无法启动 Windows 文字识别。")?;
    let result = read_text(frame, stop, english);
    unsafe {
        RoUninitialize();
    }
    result
}

fn read_text(frame: Frame, stop: &AtomicBool, english: bool) -> Result<String, String> {
    let languages = [
        "zh-Hans-CN",
        "zh-Hans",
        "zh-CN",
        "zh-Hant",
        "en-US",
        "en-GB",
    ];
    let create = |tag: &str| {
        let lang = Language::CreateLanguage(&tag.into()).ok()?;
        OcrEngine::TryCreateFromLanguage(&lang).ok()
    };
    let engine = if english {
        // Chinese-only Windows installations split Latin words and corrupt codes.
        // Only the translation tool can use the bundled English fallback.
        let native = ["en-US", "en-GB"].into_iter().find_map(create);
        let Some(engine) = native else {
            if frame.pixels.len() / 4 > 16_000_000 {
                return Err("选区过大，请缩小英文文字区域。".into());
            }
            let gray = grayscale(&frame, stop)?;
            drop(frame.pixels);
            return crate::translate::read_english(frame.width, frame.height, gray, stop);
        };
        engine
    } else {
        languages
            .into_iter()
            .find_map(create)
            .or_else(|| OcrEngine::TryCreateFromUserProfileLanguages().ok())
            .ok_or(
                "未找到系统 OCR 语言。请在 Windows 语言设置中安装简体中文或英语的文字识别组件。",
            )?
    };
    let map_err = |err: windows::core::Error| format!("本机文字识别失败：{err}");
    let max = OcrEngine::MaxImageDimension().map_err(map_err)? as i32;
    if frame.width.max(frame.height) > max {
        return Err(format!("系统文字识别单边最多支持 {max} 像素，请缩小选区。"));
    }
    if stop.load(Ordering::Relaxed) {
        return Err("已取消".into());
    }
    let buffer = CryptographicBuffer::CreateFromByteArray(&frame.pixels).map_err(map_err)?;
    drop(frame.pixels);
    if stop.load(Ordering::Relaxed) {
        return Err("已取消".into());
    }
    let image = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        frame.width,
        frame.height,
    )
    .map_err(map_err)?;
    drop(buffer);
    if stop.load(Ordering::Relaxed) {
        return Err("已取消".into());
    }
    let task = engine.RecognizeAsync(&image).map_err(map_err)?;
    while task.Status().map_err(map_err)?.0 == 0 {
        if stop.load(Ordering::Relaxed) {
            let _ = task.Cancel();
            return Err("已取消".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let lines = task.join().map_err(map_err)?.Lines().map_err(map_err)?;
    let mut result = Vec::new();
    for line in lines {
        let value = line.Text().map_err(map_err)?.to_string_lossy();
        if !value.trim().is_empty() {
            result.push(normalize(&value));
        }
    }
    if result.is_empty() {
        Err("选区中未识别到文字。".into())
    } else {
        Ok(result.join("\r\n"))
    }
}

// Some Windows Chinese models separate every Han character with ASCII spaces.
fn normalize(s: &str) -> String {
    let han = |c: char| matches!(c, '\u{3400}'..='\u{9fff}');
    let mut chars = s.chars().peekable();
    let mut out = String::new();
    let mut previous = ' ';
    while let Some(c) = chars.next() {
        if c != ' ' || !han(previous) || !chars.peek().copied().is_some_and(han) {
            out.push(c);
        }
        previous = c;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_qr() {
        let f = crate::bitmap::decode_png(include_bytes!("../tests/pattern.png")).unwrap();
        let value = decode_qr(&f, &AtomicBool::new(false)).unwrap();
        assert!(value.contains("Tapian QR 123") && value.contains("拓片本地"));
        assert!(decode_qr(&f, &AtomicBool::new(true)).is_err());
        let blank = Frame {
            x: 0,
            y: 0,
            width: 64,
            height: 64,
            pixels: vec![255; 64 * 64 * 4],
        };
        assert!(decode_qr(&blank, &AtomicBool::new(false)).is_err());
    }
    #[test]
    #[ignore = "requires Windows Simplified Chinese OCR language pack"]
    fn mixed_ocr() {
        let f = crate::bitmap::decode_png(include_bytes!("../tests/pattern.png")).unwrap();
        let f = unsafe { crate::render::Surface::new(&f) }
            .unwrap()
            .crop(snapcore::PixelRect {
                x: 0,
                y: 0,
                width: 620,
                height: 180,
            })
            .unwrap();
        let value = ocr(f, &AtomicBool::new(false), false).unwrap();
        println!("{value}");
        assert!(value.contains("中文") && value.contains("Tapian") && value.contains("2026"));
    }
}

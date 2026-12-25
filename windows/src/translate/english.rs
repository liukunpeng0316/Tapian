//! Local English OCR when the Windows language pack is unavailable. Only the
//! short-lived OCR process touches the embedded language data. No runtime files.
use std::{
    ffi::{c_char, c_void, CStr},
    ptr::null_mut,
};
type Api = *mut c_void;
static ENGLISH: &[u8] = include_bytes!(env!("TAPIAN_ENGLISH_DATA"));

// Tesseract 5.5.2 capi.h, compiled for the same MSVC static runtime.
extern "C" {
    fn TessBaseAPICreate() -> Api;
    fn TessBaseAPIDelete(api: Api);
    fn TessBaseAPIInit5(
        api: Api,
        data: *const c_char,
        size: i32,
        language: *const c_char,
        engine: i32,
        configs: *mut *mut c_char,
        count: i32,
        vars: *mut *mut c_char,
        values: *mut *mut c_char,
        n: usize,
        non_debug: i32,
    ) -> i32;
    fn TessBaseAPISetPageSegMode(api: Api, mode: i32);
    fn TessBaseAPISetImage(
        api: Api,
        data: *const u8,
        width: i32,
        height: i32,
        depth: i32,
        stride: i32,
    );
    fn TessBaseAPIGetUTF8Text(api: Api) -> *mut c_char;
    fn TessBaseAPIMeanTextConf(api: Api) -> i32;
    fn TessDeleteText(raw: *const c_char);
}

pub(super) fn read(frame: &[u8]) -> Result<String, i32> {
    if frame.len() < 9 {
        return Err(4);
    }
    let (pixels, size) = frame.split_at(frame.len() - 8);
    let w = i32::from_le_bytes(size[..4].try_into().unwrap());
    let h = i32::from_le_bytes(size[4..].try_into().unwrap());
    if w < 1 || h < 1 || w.checked_mul(h) != Some(pixels.len() as i32) {
        return Err(4);
    }
    unsafe {
        let handle = TessBaseAPICreate();
        if handle.is_null() {
            return Err(1);
        }
        if TessBaseAPIInit5(
            handle,
            ENGLISH.as_ptr().cast(),
            ENGLISH.len() as i32,
            c"eng".as_ptr(),
            1,
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            0,
            0,
        ) != 0
        {
            TessBaseAPIDelete(handle);
            return Err(1);
        }
        TessBaseAPISetPageSegMode(handle, 6);
        TessBaseAPISetImage(handle, pixels.as_ptr(), w, h, 1, w);
        let raw = TessBaseAPIGetUTF8Text(handle);
        let mut value = String::new();
        if !raw.is_null() {
            if TessBaseAPIMeanTextConf(handle) >= 28 {
                value = CStr::from_ptr(raw)
                    .to_string_lossy()
                    .trim()
                    .lines()
                    .collect::<Vec<_>>()
                    .join("\r\n");
            }
            TessDeleteText(raw);
        }
        TessBaseAPIDelete(handle);
        if value.is_empty() {
            return Err(4);
        }
        // Slashed terminal zeros can look like Q or @ in a hexadecimal prefix.
        let mut bytes = value.into_bytes();
        for i in 0..bytes.len().saturating_sub(1) {
            if matches!(bytes[i], b'O' | b'Q' | b'@')
                && bytes[i + 1] == b'x'
                && (i == 0 || bytes[i - 1].is_ascii_whitespace())
                && (4..=16).contains(
                    &bytes[i + 2..]
                        .iter()
                        .take_while(|x| x.is_ascii_hexdigit())
                        .count(),
                )
            {
                bytes[i] = b'0';
            }
        }
        String::from_utf8(bytes).map_err(|_| 4)
    }
}

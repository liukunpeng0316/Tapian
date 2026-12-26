//! Render to the screen and to a top-down DIB using the same pixel coordinates.
use crate::bitmap::Frame;
use std::{mem::zeroed, ptr::null_mut};
use windows_sys::core::w;
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    u32::from_le_bytes([r, g, b, 0])
}

pub unsafe fn font(height: i32, weight: u32) -> HFONT {
    CreateFontW(
        -height,
        0,
        0,
        0,
        weight as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET.into(),
        OUT_DEFAULT_PRECIS.into(),
        CLIP_DEFAULT_PRECIS.into(),
        ANTIALIASED_QUALITY.into(),
        DEFAULT_PITCH.into(),
        w!("Microsoft YaHei UI"),
    )
}

pub unsafe fn line(dc: HDC, points: &[(i32, i32)], color: COLORREF, width: i32) {
    let pen = CreatePen(PS_SOLID, width, color);
    let old = SelectObject(dc, pen);
    MoveToEx(dc, points[0].0, points[0].1, null_mut());
    for &(x, y) in &points[1..] {
        LineTo(dc, x, y);
    }
    SelectObject(dc, old);
    DeleteObject(pen);
}

pub unsafe fn fill(dc: HDC, rect: RECT, color: COLORREF) {
    SetDCBrushColor(dc, color);
    FillRect(dc, &rect, GetStockObject(DC_BRUSH));
}

pub unsafe fn text(dc: HDC, mut rect: RECT, s: &str, color: COLORREF, alignment: u32) {
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    DrawTextW(
        dc,
        wide(s).as_ptr(),
        -1,
        &mut rect,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | alignment,
    );
}

pub struct Surface {
    pub dc: HDC,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub(crate) len: usize,
    bmp: HBITMAP,
    bits: *mut u8,
    old: HGDIOBJ,
}
impl Surface {
    pub unsafe fn new(frame: &Frame) -> Result<Self, String> {
        let mut out = Self::blank(frame.width, frame.height)?;
        if frame.pixels.len() != out.len {
            return Err("图像长度无效".into());
        }
        out.x = frame.x;
        out.y = frame.y;
        std::ptr::copy_nonoverlapping(frame.pixels.as_ptr(), out.bits, frame.pixels.len());
        Ok(out)
    }

    pub unsafe fn blank(width: i32, height: i32) -> Result<Self, String> {
        // DIB sections have a DWORD size and a DWORD-aligned stride. Reject
        // impossible dimensions before negating the height or touching bits.
        let len = crate::bitmap::frame_size(width, height)
            .filter(|&n| n <= i32::MAX as usize)
            .ok_or("图像尺寸无效")?;
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return Err("无法创建绘图设备".into());
        }
        let mut out = Self {
            dc,
            x: 0,
            y: 0,
            width,
            height,
            len,
            bmp: null_mut(),
            bits: null_mut(),
            old: null_mut(),
        };
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        out.bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if out.bmp.is_null() || bits.is_null() {
            return Err("无法分配标注画布".into());
        }
        out.old = SelectObject(dc, out.bmp);
        if out.old.is_null() {
            return Err("无法打开标注画布".into());
        }
        out.bits = bits.cast();
        Ok(out)
    }
    // Only read from a completed buffer. The caller must have flushed all GDI
    // writes and must not mutate this DIB while the slice is live.
    pub unsafe fn pixels(&self) -> &[u8] {
        std::slice::from_raw_parts(self.bits, self.len)
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.old.is_null() {
                SelectObject(self.dc, self.old);
            }
            DeleteDC(self.dc);
            if !self.bmp.is_null() {
                DeleteObject(self.bmp);
            }
        }
    }
}

use std::io;
use std::mem::{size_of, zeroed};
use std::ptr::{self, null_mut};
use std::thread;
use std::time::Duration;

use snapcore::{snap_crop, PixelRect};
use windows_sys::Win32::Foundation::{
    GetLastError, GlobalFree, SetLastError, HGLOBAL, HWND, POINT,
};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    GetMonitorInfoW, MonitorFromPoint, ReleaseDC, SelectObject, StretchDIBits, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HBITMAP, HDC, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
};
use windows_sys::Win32::System::Ole::CF_DIB;
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

pub struct Frame {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>, // Opaque BGRA, tightly packed from the top row.
}

fn frame_size(width: i32, height: i32) -> Option<usize> {
    if width <= 0 || height <= 0 {
        return None;
    }
    (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)
}

fn pixel_buffer(width: i32, height: i32) -> Result<Vec<u8>, String> {
    let size = frame_size(width, height).ok_or("图像尺寸无效")?;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(size)
        .map_err(|_| "没有足够内存存放截图")?;
    pixels.resize(size, 0);
    Ok(pixels)
}

fn bitmap_info(width: i32, signed_height: i32) -> BITMAPINFO {
    let mut info: BITMAPINFO = unsafe { zeroed() };
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = width;
    info.bmiHeader.biHeight = signed_height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    info
}

fn win_error(action: &str) -> String {
    let reason = io::Error::last_os_error();
    if reason.raw_os_error() == Some(0) {
        action.to_owned()
    } else {
        format!("{action}：{reason}")
    }
}

impl Frame {
    pub fn crop(&self, rect: PixelRect) -> Result<Frame, String> {
        if frame_size(self.width, self.height) != Some(self.pixels.len())
            || rect.width == 0
            || rect.height == 0
            || rect.width > self.width as u32
            || rect.height > self.height as u32
            || rect.x > self.width as u32 - rect.width
            || rect.y > self.height as u32 - rect.height
        {
            return Err("截图选区无效".into());
        }
        let x = self
            .x
            .checked_add(rect.x as i32)
            .ok_or("截图坐标超出范围")?;
        let y = self
            .y
            .checked_add(rect.y as i32)
            .ok_or("截图坐标超出范围")?;
        let width = rect.width as i32;
        let height = rect.height as i32;
        let mut pixels = pixel_buffer(width, height)?;
        let copied = unsafe {
            snap_crop(
                self.pixels.as_ptr(),
                self.pixels.len(),
                self.width as usize * 4,
                self.width as u32,
                self.height as u32,
                rect,
                pixels.as_mut_ptr(),
                pixels.len(),
            )
        };
        if !copied {
            return Err("裁剪截图失败".into());
        }
        Ok(Frame {
            x,
            y,
            width,
            height,
            pixels,
        })
    }

    pub unsafe fn paint(&self, dc: HDC, x: i32, y: i32, width: i32, height: i32) {
        if width <= 0
            || height <= 0
            || frame_size(self.width, self.height) != Some(self.pixels.len())
        {
            return;
        }
        let info = bitmap_info(self.width, -self.height);
        StretchDIBits(
            dc,
            x,
            y,
            width,
            height,
            0,
            0,
            self.width,
            self.height,
            self.pixels.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }

    fn clipboard_size(&self) -> Option<usize> {
        let pixel_count = frame_size(self.width, self.height)?;
        if self.pixels.len() != pixel_count {
            return None;
        }
        size_of::<BITMAPINFOHEADER>().checked_add(pixel_count)
    }

    fn write_clipboard_dib(&self, destination: &mut [u8]) -> Result<(), String> {
        if self.clipboard_size() != Some(destination.len()) {
            return Err("剪贴板图像尺寸无效".into());
        }
        // CF_DIB starts with BITMAPINFOHEADER (no BITMAPFILEHEADER). A positive
        // height and bottom-up rows also work with older Windows applications.
        let (header, rows) = destination.split_at_mut(size_of::<BITMAPINFOHEADER>());
        let info = bitmap_info(self.width, self.height);
        unsafe { ptr::write_unaligned(header.as_mut_ptr().cast(), info.bmiHeader) };
        let stride = self.width as usize * 4;
        for (target, source) in rows
            .chunks_exact_mut(stride)
            .zip(self.pixels.rchunks_exact(stride))
        {
            target.copy_from_slice(source);
        }
        Ok(())
    }
}

struct CaptureSurface {
    screen: HDC,
    memory: HDC,
    bitmap: HBITMAP,
}

impl Drop for CaptureSurface {
    fn drop(&mut self) {
        unsafe {
            if !self.memory.is_null() {
                DeleteDC(self.memory);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.screen.is_null() {
                ReleaseDC(null_mut(), self.screen);
            }
        }
    }
}

pub unsafe fn capture_at_cursor() -> Result<Frame, String> {
    let mut cursor: POINT = zeroed();
    if GetCursorPos(&mut cursor) == 0 {
        return Err(win_error("无法读取鼠标位置"));
    }
    let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
        return Err(win_error("无法读取显示器范围"));
    }
    let bounds = info.rcMonitor;
    let width = bounds
        .right
        .checked_sub(bounds.left)
        .ok_or("显示器宽度无效")?;
    let height = bounds
        .bottom
        .checked_sub(bounds.top)
        .ok_or("显示器高度无效")?;
    let mut pixels = pixel_buffer(width, height)?;
    let mut surface = CaptureSurface {
        screen: GetDC(null_mut()),
        memory: null_mut(),
        bitmap: null_mut(),
    };
    if surface.screen.is_null() {
        return Err(win_error("无法打开桌面设备"));
    }
    surface.memory = CreateCompatibleDC(surface.screen);
    if surface.memory.is_null() {
        return Err(win_error("无法分配绘图设备"));
    }
    surface.bitmap = CreateCompatibleBitmap(surface.screen, width, height);
    if surface.bitmap.is_null() {
        return Err(win_error("无法分配桌面位图"));
    }
    let previous = SelectObject(surface.memory, surface.bitmap);
    if previous.is_null() {
        return Err(win_error("无法选择桌面位图"));
    }
    if BitBlt(
        surface.memory,
        0,
        0,
        width,
        height,
        surface.screen,
        bounds.left,
        bounds.top,
        SRCCOPY | CAPTUREBLT,
    ) == 0
    {
        return Err(win_error("无法截取桌面"));
    }
    // GetDIBits requires that the bitmap is no longer selected into a DC.
    if SelectObject(surface.memory, previous).is_null() {
        return Err(win_error("无法解除桌面位图绑定"));
    }
    let mut dib = bitmap_info(width, -height);
    if GetDIBits(
        surface.screen,
        surface.bitmap,
        0,
        height as u32,
        pixels.as_mut_ptr().cast(),
        &mut dib,
        DIB_RGB_COLORS,
    ) != height
    {
        return Err(win_error("无法读取桌面像素"));
    }
    // BI_RGB leaves the fourth channel unspecified; clipboard consumers may use it.
    for alpha in pixels[3..].iter_mut().step_by(4) {
        *alpha = 255;
    }
    Ok(Frame {
        x: bounds.left,
        y: bounds.top,
        width,
        height,
        pixels,
    })
}

struct ClipboardMemory(HGLOBAL);

impl Drop for ClipboardMemory {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                GlobalFree(self.0);
            }
        }
    }
}

pub unsafe fn copy_to_clipboard(owner: HWND, frame: &Frame) -> Result<(), String> {
    if owner.is_null() {
        return Err("缺少剪贴板所属窗口".into());
    }
    let size = frame.clipboard_size().ok_or("剪贴板图像尺寸无效")?;
    let mut memory = ClipboardMemory(GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, size));
    if memory.0.is_null() {
        return Err(win_error("无法分配剪贴板内存"));
    }
    let pointer = GlobalLock(memory.0);
    if pointer.is_null() {
        return Err(win_error("无法锁定剪贴板内存"));
    }
    let written = frame.write_clipboard_dib(std::slice::from_raw_parts_mut(pointer.cast(), size));
    SetLastError(0);
    if GlobalUnlock(memory.0) == 0 && GetLastError() != 0 {
        return Err(win_error("无法解锁剪贴板内存"));
    }
    written?;

    // Another application may hold the clipboard briefly. Prepare the complete
    // DIB before opening it so the lock and ownership change are both short.
    let mut attempts = 0;
    while OpenClipboard(owner) == 0 {
        attempts += 1;
        if attempts == 5 {
            return Err(win_error("无法打开剪贴板，请重试"));
        }
        thread::sleep(Duration::from_millis(10));
    }
    let result = if EmptyClipboard() == 0 {
        Err(win_error("无法清空剪贴板"))
    } else if SetClipboardData(u32::from(CF_DIB), memory.0).is_null() {
        Err(win_error("无法写入剪贴板图像"))
    } else {
        memory.0 = null_mut(); // Windows owns the HGLOBAL after SetClipboardData succeeds.
        Ok(())
    };
    if CloseClipboard() == 0 && result.is_ok() {
        return Err(win_error("无法完成剪贴板更新"));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_monitor_origin_crop_exports_bottom_up_dib() {
        let pixels = [
            [1, 2, 3, 255],
            [4, 5, 6, 255],
            [7, 8, 9, 255],
            [11, 12, 13, 255],
            [14, 15, 16, 255],
            [17, 18, 19, 255],
        ]
        .concat();
        let frame = Frame {
            x: -1920,
            y: -20,
            width: 3,
            height: 2,
            pixels,
        };
        let crop = frame
            .crop(PixelRect {
                x: 1,
                y: 0,
                width: 2,
                height: 2,
            })
            .unwrap();
        assert_eq!((crop.x, crop.y), (-1919, -20));
        assert_eq!(&crop.pixels[..8], &[4, 5, 6, 255, 7, 8, 9, 255]);
        let mut dib = vec![0; crop.clipboard_size().unwrap()];
        crop.write_clipboard_dib(&mut dib).unwrap();
        let header: BITMAPINFOHEADER = unsafe { ptr::read_unaligned(dib.as_ptr().cast()) };
        assert_eq!(
            (
                header.biSize,
                header.biWidth,
                header.biHeight,
                header.biBitCount
            ),
            (40, 2, 2, 32)
        );
        assert_eq!(&dib[40..48], &[14, 15, 16, 255, 17, 18, 19, 255]);
        assert_eq!(&dib[48..], &crop.pixels[..8]);
        assert!(frame
            .crop(PixelRect {
                x: 2,
                y: 0,
                width: 2,
                height: 2
            })
            .is_err());
    }
}

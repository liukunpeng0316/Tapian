//! Screen-independent image operations. Coordinates use a top-left pixel origin.
#[repr(C)]
#[derive(Default, Debug, PartialEq, Clone, Copy)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[no_mangle]
pub extern "C" fn snap_selection(w: u32, h: u32, x0: f64, y0: f64, x1: f64, y1: f64) -> PixelRect {
    if ![x0, y0, x1, y1].iter().all(|v| v.is_finite()) || x0 == x1 || y0 == y1 {
        return PixelRect::default();
    }
    let axis = |a: f64, b: f64, limit: u32| {
        let low = a.min(b).floor().clamp(0., limit as f64) as u32;
        let high = a.max(b).ceil().clamp(0., limit as f64) as u32;
        (low, high - low)
    };
    let (x, width) = axis(x0, x1, w);
    let (y, height) = axis(y0, y1, h);
    PixelRect { x, y, width, height }
}

/// Copies the selected region of a four-byte-per-pixel frame into packed rows.
///
/// # Safety
/// The input and output must be disjoint buffers valid for their specified lengths.
#[no_mangle]
pub unsafe extern "C" fn snap_crop(src: *const u8, len: usize, stride: usize, w: u32, h: u32,
                                  rect: PixelRect, dst: *mut u8, capacity: usize) -> bool {
    if src.is_null() || dst.is_null() || len > isize::MAX as usize || capacity > isize::MAX as usize
        || rect.width == 0 || rect.height == 0 || rect.width > w || rect.height > h
        || rect.x > w - rect.width || rect.y > h - rect.height { return false; }
    let row = rect.width as usize * 4;
    if stride < w as usize * 4 || stride.checked_mul(h as usize).map_or(true, |n| n > len)
        || row.checked_mul(rect.height as usize).map_or(true, |n| n > capacity) { return false; }
    for y in 0..rect.height as usize {
        let offset = (y + rect.y as usize) * stride + rect.x as usize * 4;
        std::ptr::copy_nonoverlapping(src.add(offset), dst.add(y * row), row);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reverse_fractional_selection_clips_to_frame() {
        assert_eq!(snap_selection(8, 6, 12., 4.2, 1.5, -2.), PixelRect { x: 1, y: 0, width: 7, height: 5 });
        assert_eq!(snap_selection(8, 6, 1.5, 0., 1.5, 2.), PixelRect::default());
    }
    #[test]
    fn crops_padded_rows() {
        let src: Vec<u8> = (0..24).collect();
        let mut out = [0; 8];
        let rect = snap_selection(2, 2, 1., 0., 2., 2.);
        unsafe {
            assert!(snap_crop(src.as_ptr(), 24, 12, 2, 2, rect, out.as_mut_ptr(), 8));
            assert!(!snap_crop(src.as_ptr(), 24, 12, 2, 2, rect, out.as_mut_ptr(), 7));
        }
        assert_eq!(out, [4, 5, 6, 7, 16, 17, 18, 19]);
    }
}

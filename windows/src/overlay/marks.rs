use super::*;
use crate::render::{font, line, rgb, text, Surface};

// Each block bounds 32 *segments*, including both end points. Adjacent
// blocks share a point, so a long jump across the dirty area is never lost.
const PEN_BLOCK: usize = 32;

#[cfg(test)]
thread_local! {static TILE_VISITS: Cell<usize> = const {Cell::new(0)};}

#[derive(Clone)]
pub(super) struct Mark {
    pub tool: Action,
    pub points: Vec<Point>,
    pen_bounds: Vec<Area>,
    pub clip: Area,
    pub color: COLORREF,
    pub value: String,
    pub scale: i32,
}

impl Mark {
    pub fn new(view: &Overlay, p: Point, value: String) -> Self {
        Self {
            tool: view.tool,
            points: vec![p],
            pen_bounds: Vec::new(),
            clip: view.selection,
            color: view.ink,
            value,
            scale: view.dpi,
        }
    }
    fn px(&self, n: i32) -> i32 {
        ((n * self.scale + 48) / 96).max(1)
    }
    fn rect(&self) -> Area {
        let a = self.points[0];
        let b = *self.points.last().unwrap();
        Area {
            left: a.x.min(b.x),
            top: a.y.min(b.y),
            right: a.x.max(b.x) + 1,
            bottom: a.y.max(b.y) + 1,
        }
    }
    pub fn extend(&mut self, p: Point) -> Area {
        let last = *self.points.last().unwrap();
        if p == last {
            return Area::default();
        }
        let old = self.rect();
        if self.tool != Action::Pen {
            self.points.truncate(1);
        }
        self.points.push(p);
        if self.tool == Action::Pen {
            let segment = Area {
                left: p.x.min(last.x),
                top: p.y.min(last.y),
                right: p.x.max(last.x) + 1,
                bottom: p.y.max(last.y) + 1,
            }
            .grow(self.px(4));
            let index = (self.points.len() - 2) / PEN_BLOCK;
            if let Some(bounds) = self.pen_bounds.get_mut(index) {
                *bounds = bounds.union(segment);
            } else {
                self.pen_bounds.push(segment);
            }
            segment
        } else {
            self.rect().union(old).grow(self.px(18))
        }
    }
    unsafe fn draw(&self, dc: HDC, source: &Surface, dirty: Area) -> bool {
        use Action::*;
        let p = self.points[0];
        let q = *self.points.last().unwrap();
        let r = self.rect();
        let c = self.color;
        let width = self.px(3);
        let damage = match self.tool {
            Pen | Text | Number => self.clip,
            _ => r.grow(self.px(18)),
        };
        if damage.intersection(dirty).empty() {
            return true;
        }
        let saved = SaveDC(dc);
        if saved == 0 {
            return false;
        }
        let clip = self.clip;
        let clipping = IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom);
        if clipping == 0 {
            RestoreDC(dc, saved);
            return false;
        }
        let mut ok = true;
        match self.tool {
            Redact => {
                ok = SetDCBrushColor(dc, c) != CLR_INVALID
                    && FillRect(dc, &r.rect(), GetStockObject(DC_BRUSH)) != 0;
            }
            Mosaic => {
                let step = self.px(13);
                let region = r.intersection(clip);
                // The mark's original clip may leave only one corner of an
                // expanded selection's eight handles. Use logical coordinates
                // after both clips (also works with the export viewport).
                let mut bounds: RECT = zeroed();
                let clipping = GetClipBox(dc, &mut bounds);
                if clipping == 0 {
                    RestoreDC(dc, saved);
                    return false;
                }
                let visible = region.intersection(dirty).intersection(Area {
                    left: bounds.left,
                    top: bounds.top,
                    right: bounds.right,
                    bottom: bounds.bottom,
                });
                // Keep the grid anchored to the mark, not to the paint rectangle.
                let start_x = region.left + (visible.left - region.left) / step * step;
                let start_y = region.top + (visible.top - region.top) / step * step;
                if !visible.empty()
                    && clipping != NULLREGION
                    && (clipping != COMPLEXREGION || RectVisible(dc, &visible.rect()) != 0)
                {
                    let pixels = source.pixels();
                    for y in (start_y..visible.bottom).step_by(step as usize) {
                        // A few disjoint handle rectangles can have a full-screen
                        // bounding box. Skip whole invisible rows and tile groups.
                        let row = Area::new(start_x, y, visible.right - start_x, step);
                        if clipping == COMPLEXREGION && RectVisible(dc, &row.rect()) == 0 {
                            continue;
                        }
                        for group in (start_x..visible.right).step_by(step as usize * 16) {
                            let block = Area::new(group, y, 16 * step, step).intersection(region);
                            if clipping == COMPLEXREGION && RectVisible(dc, &block.rect()) == 0 {
                                continue;
                            }
                            for x in (group..block.right.min(visible.right)).step_by(step as usize)
                            {
                                let tile = Area::new(x, y, step, step).intersection(region);
                                if clipping == COMPLEXREGION && RectVisible(dc, &tile.rect()) == 0 {
                                    continue;
                                }
                                let color = tile_color(pixels, source.width, tile);
                                ok &= SetDCBrushColor(dc, color) != CLR_INVALID
                                    && FillRect(dc, &tile.rect(), GetStockObject(DC_BRUSH)) != 0;
                            }
                        }
                    }
                }
            }
            Rect => line(
                dc,
                &[
                    (r.left, r.top),
                    (r.right - 1, r.top),
                    (r.right - 1, r.bottom - 1),
                    (r.left, r.bottom - 1),
                    (r.left, r.top),
                ],
                c,
                width,
            ),
            Arrow => {
                let dx = (q.x - p.x) as f64;
                let dy = (q.y - p.y) as f64;
                let len = (dx.hypot(dy) * 0.45).min(self.px(15) as f64);
                let wing = |d: f64| {
                    let angle = dy.atan2(dx) + d;
                    (
                        q.x - (len * angle.cos()).round() as i32,
                        q.y - (len * angle.sin()).round() as i32,
                    )
                };
                line(
                    dc,
                    &[(p.x, p.y), (q.x, q.y), wing(-0.5), (q.x, q.y), wing(0.5)],
                    c,
                    width,
                );
            }
            Pen => {
                let pen = CreatePen(PS_SOLID, width, c);
                let before = SelectObject(dc, pen);
                if self.points.len() == 1 {
                    MoveToEx(dc, p.x, p.y, null_mut());
                    LineTo(dc, p.x + 1, p.y);
                }
                for (index, bounds) in self.pen_bounds.iter().enumerate() {
                    if bounds.intersection(dirty).empty() || RectVisible(dc, &bounds.rect()) == 0 {
                        continue;
                    }
                    let start = index * PEN_BLOCK;
                    let first = self.points[start];
                    MoveToEx(dc, first.x, first.y, null_mut());
                    for pt in &self.points[start + 1..self.points.len().min(start + 1 + PEN_BLOCK)]
                    {
                        LineTo(dc, pt.x, pt.y);
                    }
                }
                SelectObject(dc, before);
                DeleteObject(pen);
            }
            Text | Number => {
                let number = self.tool == Number;
                let f = font(
                    self.px(if number { 14 } else { 18 }),
                    if number { FW_BOLD } else { FW_MEDIUM },
                );
                let prev = SelectObject(dc, f);
                if number {
                    let radius = self.px(11.max(5 * self.value.len() as i32 + 4));
                    let disc =
                        Area::new(p.x - radius, p.y - radius, 2 * radius + 1, 2 * radius + 1);
                    SelectObject(dc, GetStockObject(NULL_PEN));
                    SelectObject(dc, GetStockObject(DC_BRUSH));
                    SetDCBrushColor(dc, c);
                    Ellipse(dc, disc.left, disc.top, disc.right, disc.bottom);
                    text(dc, disc.rect(), &self.value, contrast(c), DT_CENTER);
                } else {
                    let height = self.px(30);
                    text(
                        dc,
                        Area::new(p.x, p.y, clip.right - p.x, height).rect(),
                        &self.value,
                        c,
                        DT_LEFT,
                    );
                }
                SelectObject(dc, prev);
                DeleteObject(f);
            }
            _ => {}
        }
        RestoreDC(dc, saved) != 0 && ok
    }
}

fn tile_color(pixels: &[u8], width: i32, tile: Area) -> COLORREF {
    #[cfg(test)]
    TILE_VISITS.with(|n| n.set(n.get() + 1));
    let mut sums = [0u32; 3];
    for row in tile.top..tile.bottom {
        let start = (row * width + tile.left) as usize * 4;
        for sample in pixels[start..start + tile.width() as usize * 4].chunks_exact(4) {
            for k in 0..3 {
                sums[k] += sample[k] as u32;
            }
        }
    }
    let [b, g, r] = sums.map(|sum| (sum / (tile.width() * tile.height()) as u32) as u8);
    rgb(r, g, b)
}

#[test]
fn expanded_selection_only_samples_tiles_in_the_remaining_handle_clip() {
    unsafe {
        let source = Surface::blank(3840, 2160).unwrap();
        let target = Surface::blank(3840, 2160).unwrap();
        let full = Area::new(0, 0, 3840, 2160);
        crate::render::fill(source.dc, full.rect(), 0x00777777);
        assert_ne!(GdiFlush(), 0);
        let mut mark = Mark {
            clip: Area::new(0, 0, 1800, 1000),
            scale: 96,
            points: vec![Point { x: 100, y: 100 }],
            pen_bounds: vec![],
            tool: Action::Mosaic,
            value: String::new(),
            color: 0,
        };
        mark.extend(Point { x: 1699, y: 899 });
        TILE_VISITS.with(|n| n.set(0));
        assert!(mark.draw(target.dc, &source, full));
        println!("full {}", TILE_VISITS.with(Cell::get));
        assert_eq!(TILE_VISITS.with(Cell::get), 7688);
        let clip = CreateRectRgn(0, 0, 0, 0);
        for (x, y) in full.handles() {
            let handle = CreateRectRgn(x - 5, y - 5, x + 6, y + 6);
            CombineRgn(clip, clip, handle, RGN_OR);
            DeleteObject(handle);
        }
        assert_eq!(SelectClipRgn(target.dc, clip), COMPLEXREGION);
        TILE_VISITS.with(|n| n.set(0));
        assert!(mark.draw(target.dc, &source, full));
        println!("eight handles {}", TILE_VISITS.with(Cell::get));
        assert_eq!(TILE_VISITS.with(Cell::get), 0);
        SetRectRgn(clip, 103, 104, 109, 110);
        SelectClipRgn(target.dc, clip);
        assert!(mark.draw(target.dc, &source, full));
        println!("one partial tile {}", TILE_VISITS.with(Cell::get));
        assert_eq!(TILE_VISITS.with(Cell::get), 1);
        assert_eq!(GetPixel(target.dc, 107, 108), 0x00777777);
        SelectClipRgn(target.dc, null_mut());
        IntersectClipRect(target.dc, 0, 0, 6, 6);
        TILE_VISITS.with(|n| n.set(0));
        assert!(mark.draw(target.dc, &source, full));
        println!("single corner {}", TILE_VISITS.with(Cell::get));
        assert_eq!(TILE_VISITS.with(Cell::get), 0);
        DeleteObject(clip);
    }
}

pub(super) fn contrast(c: COLORREF) -> COLORREF {
    let [r, g, b, _] = c.to_le_bytes();
    let linear = |n: u8| {
        let t = n as f64 / 255.;
        if t <= 0.04045 {
            t / 12.92
        } else {
            ((t + 0.055) / 1.055).powf(2.4)
        }
    };
    if 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b) <= 0.30 {
        0xffffff
    } else {
        0
    }
}
impl Overlay {
    pub(super) fn sample(&self, p: Point) -> Option<COLORREF> {
        if !self.bounds().contains(p) {
            return None;
        }
        let i = (p.y * self.frame.width + p.x) as usize * 4;
        let b = &unsafe { self.frame.pixels() }[i..];
        Some(rgb(b[2], b[1], b[0]))
    }
    pub(super) unsafe fn draw_marks(&self, dc: HDC, dirty: Area) -> bool {
        if self.marks.is_empty() {
            return true;
        }
        let saved = SaveDC(dc);
        if saved == 0 {
            return false;
        }
        let r = self.selection;
        let mut ok = IntersectClipRect(dc, r.left, r.top, r.right, r.bottom) != 0;
        // Never sample original pixels back onto an opaque redaction.
        for mosaic in [true, false] {
            for mark in &self.marks {
                if (mark.tool == Action::Mosaic) == mosaic {
                    ok = ok && mark.draw(dc, &self.frame, dirty);
                }
            }
        }
        RestoreDC(dc, saved) != 0 && ok
    }
    pub(super) unsafe fn export(&self) -> Result<Frame, String> {
        self.with_export(Surface::crop)
    }

    pub(super) unsafe fn with_export<T>(
        &self,
        finish: impl FnOnce(&Surface, PixelRect) -> Result<T, String>,
    ) -> Result<T, String> {
        let crop = self.crop_rect();
        if self.marks.is_empty() {
            return finish(&self.frame, crop);
        }
        let r = self.selection;
        let mut canvas = Surface::blank(r.width(), r.height())?;
        canvas.x = self.frame.x.checked_add(r.left).ok_or("选区坐标无效")?;
        canvas.y = self.frame.y.checked_add(r.top).ok_or("选区坐标无效")?;
        if BitBlt(
            canvas.dc,
            0,
            0,
            r.width(),
            r.height(),
            self.frame.dc,
            r.left,
            r.top,
            SRCCOPY,
        ) == 0
            || SetViewportOrgEx(canvas.dc, -r.left, -r.top, null_mut()) == 0
        {
            return Err("无法创建标注图像".into());
        }
        if !self.draw_marks(canvas.dc, r) {
            return Err("绘制标注失败，请重试。".into());
        }
        finish(&canvas, PixelRect { x: 0, y: 0, ..crop })
    }
}

use super::*;
use crate::render::{fill, font, line, rgb, text, Surface};

#[derive(Clone)]
pub(super) struct Mark {
    pub tool: Action,
    pub points: Vec<Point>,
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
            Area {
                left: p.x.min(last.x),
                top: p.y.min(last.y),
                right: p.x.max(last.x) + 1,
                bottom: p.y.max(last.y) + 1,
            }
            .grow(self.px(4))
        } else {
            self.rect().union(old).grow(self.px(18))
        }
    }
    unsafe fn draw(&self, dc: HDC, source: &Frame, dirty: Area) {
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
            return;
        }
        let saved = SaveDC(dc);
        let clip = self.clip;
        IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom);
        match self.tool {
            Redact => fill(dc, r.rect(), c),
            Mosaic => {
                let step = self.px(13);
                let region = r.intersection(clip);
                for y in (region.top..region.bottom).step_by(step as usize) {
                    for x in (region.left..region.right).step_by(step as usize) {
                        let tile = Area::new(x, y, step, step).intersection(region);
                        if tile.intersection(dirty).empty() {
                            continue;
                        }
                        let mut sums = [0u32; 3];
                        for row in tile.top..tile.bottom {
                            let start = (row * source.width + tile.left) as usize * 4;
                            for sample in source.pixels[start..start + tile.width() as usize * 4]
                                .chunks_exact(4)
                            {
                                for k in 0..3 {
                                    sums[k] += sample[k] as u32;
                                }
                            }
                        }
                        let [b, g, r] =
                            sums.map(|sum| (sum / (tile.width() * tile.height()) as u32) as u8);
                        fill(dc, tile.rect(), rgb(r, g, b));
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
                MoveToEx(dc, p.x, p.y, null_mut());
                if self.points.len() == 1 {
                    LineTo(dc, p.x + 1, p.y);
                }
                for pt in &self.points[1..] {
                    LineTo(dc, pt.x, pt.y);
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
        RestoreDC(dc, saved);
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
        let b = &self.frame.pixels[i..];
        Some(rgb(b[2], b[1], b[0]))
    }
    pub(super) unsafe fn draw_marks(&self, dc: HDC, dirty: Area) {
        if self.marks.is_empty() {
            return;
        }
        let saved = SaveDC(dc);
        let r = self.selection;
        IntersectClipRect(dc, r.left, r.top, r.right, r.bottom);
        // Never sample original pixels back onto an opaque redaction.
        for mosaic in [true, false] {
            for mark in &self.marks {
                if (mark.tool == Action::Mosaic) == mosaic {
                    mark.draw(dc, &self.frame, dirty);
                }
            }
        }
        RestoreDC(dc, saved);
    }
    pub(super) unsafe fn export(&self) -> Result<Frame, String> {
        let mut frame = self.frame.crop(self.crop_rect())?;
        if !self.marks.is_empty() {
            let canvas = Surface::new(&frame)?;
            SetViewportOrgEx(
                canvas.dc,
                -self.selection.left,
                -self.selection.top,
                null_mut(),
            );
            self.draw_marks(canvas.dc, self.selection);
            canvas.commit(&mut frame)?;
        }
        Ok(frame)
    }
}

//! The card replaces the strip while open. Paint it into the same composited surface.
use super::*;
use crate::render::{fill, font, rgb, text, wide};

pub(super) struct Review {
    source: String,
    target: Result<String, String>,
    pub area: Area,
    pub button: Area,
    pub pressed: bool,
    pub saved: Option<bool>,
    scroll: i32,
    overflow: i32,
}

impl Review {
    #[cfg(test)]
    pub(super) fn scrollable(&self) -> bool {
        self.overflow > 0
    }
    pub unsafe fn new(view: &Overlay, source: String, target: Result<String, String>) -> Self {
        let mut card = Self {
            source,
            target,
            area: Area::default(),
            button: Area::default(),
            pressed: false,
            saved: None,
            scroll: 0,
            overflow: 0,
        };
        card.layout(view);
        card
    }

    pub unsafe fn layout(&mut self, view: &Overlay) {
        let gap = view.px(10);
        let screen = view.bounds().grow(-gap);
        let r = view.selection.grow(gap);
        let w = view.px(540).min(screen.width()).max(1);
        let x = view
            .selection
            .left
            .clamp(screen.left, (screen.right - w).max(screen.left));
        let slots = [
            Area::new(x, r.bottom, w, screen.bottom - r.bottom),
            Area::new(x, screen.top, w, r.top - screen.top),
            Area::new(
                r.right,
                screen.top,
                (screen.right - r.right).min(w),
                screen.height(),
            ),
            Area::new(
                screen.left.max(r.left - w),
                screen.top,
                (r.left - screen.left).min(w),
                screen.height(),
            ),
        ];
        let mut best = 0;
        let mut place = |index: usize, slot: Area| {
            if slot.width() < view.px(316) || slot.height() < view.px(146) {
                return None;
            }
            self.area = slot;
            let content = self.body(view, view.buffer.dc, true);
            let desired = content + view.px(94);
            let h = desired.min(slot.height()).min(view.px(480));
            let score = (h - view.px(94)) * 100 / content.max(1);
            if score > best {
                best = score;
                let y = match index {
                    0 => slot.top,
                    1 => slot.bottom - h,
                    _ => view.selection.top.clamp(slot.top, slot.bottom - h),
                };
                Some((Area::new(slot.left, y, slot.width(), h), desired - h))
            } else {
                None
            }
        };
        let mut chosen = None;
        for (i, slot) in slots.into_iter().enumerate() {
            if let Some(candidate) = place(i, slot) {
                chosen = Some(candidate);
                if candidate.1 == 0 {
                    break;
                }
            }
        }
        (self.area, self.overflow) = chosen.unwrap_or_else(|| {
            // Full-screen selections have no outside space. Prefer the lower edge.
            self.area = Area::new(x, screen.top, w, screen.height());
            let desired = self.body(view, view.buffer.dc, true) + view.px(94);
            let h = desired.min(screen.height()).min(view.px(360));
            (Area::new(x, screen.bottom - h, w, h), desired - h)
        });
        self.scroll = self.scroll.min(self.overflow);
        let a = self.area;
        self.button = if self.target.is_ok() {
            Area::new(
                a.right - view.px(112),
                a.top + view.px(11),
                view.px(96),
                view.px(32),
            )
        } else {
            Area::default()
        };
    }

    unsafe fn body(&self, view: &Overlay, dc: HDC, measure: bool) -> i32 {
        let a = self.area;
        let margin = view.px(19);
        let y = a.top + view.px(54) - self.scroll;
        let mut top = y;
        let large = font(view.px(18), FW_MEDIUM);
        let old = SelectObject(dc, large);
        let paragraph = |s: &str, row: i32, color| {
            let value = wide(s);
            let mut rect =
                Area::new(a.left + margin, row, (a.width() - 2 * margin).max(1), 0).rect();
            let flags = DT_NOPREFIX | DT_WORDBREAK | DT_EDITCONTROL;
            DrawTextW(dc, value.as_ptr(), -1, &mut rect, flags | DT_CALCRECT);
            if !measure {
                SetTextColor(dc, color);
                DrawTextW(dc, value.as_ptr(), -1, &mut rect, flags);
            }
            rect.bottom - row
        };
        match &self.target {
            Ok(value) => top += paragraph(value, top, rgb(20, 38, 60)),
            Err(message) => top += paragraph(message, top, rgb(158, 62, 22)),
        }
        SelectObject(dc, view.font);
        DeleteObject(large);
        if !self.source.is_empty() {
            top += view.px(14);
            if !measure {
                fill(
                    dc,
                    Area::new(a.left + margin, top, a.width() - 2 * margin, 1).rect(),
                    rgb(224, 231, 239),
                );
                text(
                    dc,
                    Area::new(
                        a.left + margin,
                        top + view.px(4),
                        a.width() - 2 * margin,
                        view.px(28),
                    )
                    .rect(),
                    "英文原文",
                    rgb(45, 94, 152),
                    DT_LEFT,
                );
            }
            top += view.px(34);
            top += paragraph(&self.source, top, rgb(76, 91, 109));
        }
        SelectObject(dc, old);
        top - y
    }

    pub unsafe fn draw(&self, view: &Overlay, dc: HDC) {
        let a = self.area;
        let token = SaveDC(dc);
        SelectObject(dc, view.font);
        SetBkMode(dc, TRANSPARENT as i32);
        fill(dc, a.rect(), rgb(175, 193, 211));
        fill(dc, a.grow(-1).rect(), rgb(255, 255, 255));
        let label = Area::new(
            a.left + view.px(18),
            a.top,
            a.width() - view.px(140),
            view.px(54),
        );
        text(
            dc,
            label.rect(),
            "英语  →  简体中文",
            rgb(22, 93, 184),
            DT_LEFT,
        );
        if !self.button.empty() {
            let bg = if self.button.contains(view.mouse) {
                rgb(20, 80, 181)
            } else {
                rgb(32, 105, 212)
            };
            fill(dc, self.button.rect(), bg);
            text(dc, self.button.rect(), "复制译文", 0xffffff, DT_CENTER);
        }
        let foot = Area::new(
            a.left + view.px(18),
            a.bottom - view.px(36),
            a.width() - view.px(36),
            view.px(31),
        );
        let (message, color) = match self.saved {
            Some(true) => ("密钥已保存", rgb(24, 125, 94)),
            Some(false) => ("密钥保存失败", rgb(173, 61, 19)),
            None => ("DeepSeek", rgb(24, 125, 94)),
        };
        text(dc, foot.rect(), message, color, DT_LEFT);
        let help = if self.overflow > 0 {
            "滚轮查看   ·   Esc 返回"
        } else {
            "Esc 返回选区"
        };
        text(dc, foot.rect(), help, rgb(89, 103, 120), DT_RIGHT);
        let top = a.top + view.px(54);
        let bottom = a.bottom - view.px(40);
        if self.overflow > 0 {
            let h = bottom - top;
            let bar = (h * h / (h + self.overflow)).max(view.px(8));
            let pos = (h - bar) * self.scroll / self.overflow;
            fill(
                dc,
                Area::new(a.right - view.px(9), top + pos, view.px(3), bar).rect(),
                rgb(157, 179, 208),
            );
        }
        IntersectClipRect(dc, a.left, top, a.right, bottom);
        self.body(view, dc, false);
        RestoreDC(dc, token);
    }
}

impl Overlay {
    pub(super) unsafe fn scroll_review(&mut self, hwnd: HWND, step: i32) {
        let delta = self.px(42) * step;
        if let Some(card) = &mut self.review {
            card.scroll = (card.scroll + delta).clamp(0, card.overflow);
            InvalidateRect(hwnd, &card.area.rect(), 0);
        }
    }
}

pub(super) unsafe fn copy(hwnd: HWND, ptr: *mut Overlay) {
    let Some(Ok(value)) = (*ptr).review.as_ref().map(|card| &card.target) else {
        return;
    };
    match crate::bitmap::copy_text(hwnd, value) {
        Ok(()) => {
            DestroyWindow(hwnd);
        }
        Err(e) => warn(hwnd, &e),
    }
}

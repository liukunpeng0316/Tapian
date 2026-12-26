use super::*;
use crate::render::{fill, line, rgb, text};

pub(super) const COLORS: [(COLORREF, &str); 8] = [
    (0x303bff, "红色"),
    (0x0095ff, "橙色"),
    (0x0ad6ff, "黄色"),
    (0x59c734, "绿色"),
    (0xff7a00, "蓝色"),
    (0xde52af, "紫色"),
    (0xffffff, "白色"),
    (0, "黑色"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    Adjust,
    Full,
    Window,
    Rect,
    Arrow,
    Pen,
    Number,
    Redact,
    Mosaic,
    Text,
    Color,
    Undo,
    Ocr,
    Translate,
    Qr,
    Pin,
    Save,
    Cancel,
    Copy,
    Ink(usize),
    Picker,
}
use Action::*;
pub(super) const ACTIONS: &[Action] = &[
    Adjust, Full, Window, Rect, Arrow, Pen, Number, Redact, Mosaic, Text, Color, Undo, Ocr,
    Translate, Qr, Pin, Save, Cancel, Copy,
];

fn hex(c: COLORREF) -> String {
    let [r, g, b, _] = c.to_le_bytes();
    format!("#{r:02X}{g:02X}{b:02X}")
}
impl Action {
    fn help(self, ink: COLORREF) -> String {
        match self {
            Adjust => "调整选区 · 拖动移动，方向键微调，Shift + 方向键调整大小",
            Full => "选取整屏 · Ctrl + A",
            Window => "选取窗口 · 点击目标窗口，或指向窗口按空格",
            Rect => "矩形 · 在选区内拖出边框",
            Arrow => "箭头 · 拖到要指示的位置",
            Pen => "画笔 · 按住鼠标自由画线",
            Number => "连续编号 · 在选区内依次点击",
            Redact => "实色遮挡 · 用当前颜色覆盖原像素",
            Mosaic => "马赛克 · 拖动模糊区域，敏感内容请用实色遮挡",
            Text => "文字 · 点击输入或粘贴，回车确认，Esc 取消",
            Color => return format!("标注颜色 {} · 选择预设或滴管取色", hex(ink)),
            Undo => "撤销上一笔 · Ctrl + Z",
            Ocr => "识别并复制文字 · 本机识别中英文",
            Translate => "DeepSeek 翻译 · 本机识别，确认后发送文字",
            Qr => "读取二维码 · 复制内容，不打开链接",
            Pin => "贴图 · P",
            Save => "保存为 PNG · Ctrl + S",
            Cancel => "取消 · 右键或 Esc",
            Copy => "复制选区 · 回车或 Ctrl + C",
            Ink(i) => return format!("{} · {}", COLORS[i].1, hex(COLORS[i].0)),
            Picker => "滴管 · 点击原图取色，按 C 复制 HEX",
        }
        .into()
    }
}

impl Overlay {
    fn columns(&self) -> i32 {
        ((self.frame.width - self.px(16)) / self.px(36)).clamp(1, ACTIONS.len() as i32)
    }
    pub(super) fn strip(&self) -> Area {
        if self.picking || self.drag.is_some_and(|d| !matches!(d.hit, Hit::Button(_))) {
            return Area::default();
        }
        let (w, h) = (self.frame.width, self.frame.height);
        let gap = self.px(8);
        let r = self.selection;
        if r.empty() {
            return Area::new(
                gap,
                (h - self.px(46)).max(0),
                self.px(470).min((w - 2 * gap).max(1)),
                self.px(36),
            );
        }
        let cols = self.columns();
        let mut rows = (ACTIONS.len() as i32 + cols - 1) / cols;
        if self.palette {
            rows += (9 + cols - 1) / cols;
        }
        let width = (cols * self.px(36) + gap).min(w);
        let height = (rows * self.px(34) + gap).min(h);
        let x = (r.right - width).clamp(0, w - width);
        let y = if r.bottom + gap + height <= h {
            r.bottom + gap
        } else if r.top >= gap + height {
            r.top - gap - height
        } else {
            (r.bottom - height - gap).clamp(0, h - height)
        };
        Area::new(x, y, width, height)
    }
    pub(super) fn buttons(&self) -> impl Iterator<Item = (Action, Area)> + '_ {
        let cols = self.columns();
        let bar = self.strip();
        let extra = if self.palette { 9 } else { 0 };
        (0..ACTIONS.len() + extra).map(move |i| {
            let (action, index) = if i < ACTIONS.len() {
                (ACTIONS[i], i as i32)
            } else {
                let k = i - ACTIONS.len();
                (
                    if k == 8 { Picker } else { Ink(k) },
                    (ACTIONS.len() as i32 + cols - 1) / cols * cols + k as i32,
                )
            };
            let x = bar.left + self.px(4) + (index % cols) * self.px(36);
            let y = bar.top + self.px(4) + (index / cols) * self.px(34);
            (action, Area::new(x, y, self.px(36), self.px(34)))
        })
    }
    pub(super) fn button(&self, p: Point) -> Option<Action> {
        if self.selection.empty() || !self.strip().contains(p) {
            return None;
        }
        self.buttons().find(|(_, r)| r.contains(p)).map(|(a, _)| a)
    }
    pub(super) unsafe fn draw_bar(&self, dc: HDC) {
        let bar = self.strip();
        let bg = rgb(32, 37, 45);
        let old = SelectObject(dc, self.font);
        if !bar.empty() {
            fill(dc, bar.rect(), bg);
            if self.selection.empty() {
                text(
                    dc,
                    bar.rect(),
                    "拖动框选   ·   空格选窗口   ·   Ctrl+A 整屏   ·   Esc 取消",
                    0xffffff,
                    DT_CENTER,
                );
            } else {
                for (action, r) in self.buttons() {
                    let active = action == self.tool
                        || action == Color && self.palette
                        || matches!(action,Ink(i) if COLORS[i].0==self.ink);
                    if active || self.hover == Some(action) {
                        fill(
                            dc,
                            r.grow(-self.px(1)).rect(),
                            if active {
                                rgb(35, 101, 170)
                            } else {
                                rgb(66, 78, 94)
                            },
                        );
                    }
                    self.icon(dc, r, action);
                }
            }
        }
        if let Some((area, s)) = self.hint() {
            fill(dc, area.rect(), bg);
            text(dc, area.rect(), &s, 0xffffff, DT_CENTER);
        }
        SelectObject(dc, old);
    }

    // Dirty the actual old and new rectangles, including a picker hint
    // that jumps from below the pointer to above it at mid-screen.
    pub(super) fn hint(&self) -> Option<(Area, String)> {
        let bar = self.strip();
        let hint = if self.saving.is_some() {
            Some("正在保存 PNG…".into())
        } else if let Some(job) = &self.job {
            Some(
                match job.kind {
                    Kind::Qr => "正在读取二维码 · 点击或按 Esc 取消",
                    Kind::Ocr => "正在本机识别文字 · 点击或按 Esc 取消",
                    Kind::Translate => "本机识别中 · 尚未发送 · Esc 取消",
                    Kind::Request => "正在请求 DeepSeek · Esc 取消等待",
                }
                .into(),
            )
        } else if self.picking {
            Some(format!(
                "取色 {}   ·   点击选色   ·   C 复制   ·   Esc 返回",
                self.sample(self.mouse).map(hex).unwrap_or_default()
            ))
        } else if let Some(a) = self.hover.filter(|_| !bar.empty()) {
            Some(a.help(self.ink))
        } else if self.tool == Window {
            Some("点击想要选取的窗口".into())
        } else if self.tool == Text && !bar.empty() {
            Some("点击选区输入文字 · 回车确认 · Esc 取消输入".into())
        } else {
            None
        };
        if let Some(s) = hint {
            let width = self
                .px(20
                    + s.chars()
                        .map(|c| if c.is_ascii() { 9 } else { 15 })
                        .sum::<i32>())
                .min(self.frame.width);
            let height = self.px(32);
            let x = (if bar.empty() {
                self.mouse.x
            } else {
                bar.left + bar.width() / 2
            } - width / 2)
                .clamp(0, self.frame.width - width);
            let y = if bar.empty() {
                if self.mouse.y > self.frame.height / 2 {
                    self.px(8)
                } else {
                    self.frame.height - height - self.px(8)
                }
            } else if bar.top >= self.selection.bottom
                && bar.bottom + self.px(6) + height <= self.frame.height
            {
                bar.bottom + self.px(6)
            } else if bar.top > height + self.px(6) {
                bar.top - height - self.px(6)
            } else {
                bar.bottom + self.px(6)
            };
            Some((Area::new(x, y, width, height), s))
        } else {
            None
        }
    }

    unsafe fn icon(&self, dc: HDC, r: Area, a: Action) {
        let color = match a {
            Copy => rgb(91, 234, 162),
            Translate => rgb(128, 210, 255),
            Cancel => rgb(255, 135, 124),
            Undo if self.marks.is_empty() => rgb(119, 130, 144),
            _ => rgb(237, 242, 250),
        };
        let x = |u: i32| r.left + r.width() / 2 + u * r.width() / 36;
        let y = |v: i32| r.top + r.height() / 2 + v * r.height() / 34;
        let stroke = |pts: &[(i32, i32)]| {
            let path: Vec<_> = pts.iter().map(|&(u, v)| (x(u), y(v))).collect();
            line(dc, &path, color, self.px(2));
        };
        let box_at = |u, v, w, h| Area {
            left: x(u),
            top: y(v),
            right: x(u + w),
            bottom: y(v + h),
        };
        let square = |u, v, w, h| stroke(&[(u, v), (u + w, v), (u + w, v + h), (u, v + h), (u, v)]);
        let label = |s| text(dc, r.rect(), s, color, DT_CENTER);
        match a {
            Adjust => stroke(&[
                (-7, -10),
                (-6, 8),
                (-1, 4),
                (4, 10),
                (7, 7),
                (2, 1),
                (9, 0),
                (-7, -10),
            ]),
            Full => {
                square(-10, -7, 20, 14);
                fill(dc, box_at(-6, -3, 12, 6).rect(), color);
            }
            Window => {
                square(-10, -8, 20, 16);
                stroke(&[(-10, -3), (10, -3)]);
            }
            Rect => square(-9, -7, 18, 14),
            Arrow => stroke(&[(-8, 8), (8, -8), (-2, -8), (8, -8), (8, 2)]),
            Pen => stroke(&[(-9, 9), (-7, 3), (5, -9), (9, -5), (-3, 7), (-9, 9)]),
            Number => label("①"),
            Text => {
                stroke(&[(-8, -5), (-8, -8), (8, -8), (8, -5)]);
                stroke(&[(0, -8), (0, 8)]);
                stroke(&[(-4, 8), (4, 8)]);
            }
            Redact => fill(dc, box_at(-9, -7, 18, 14).rect(), color),
            Mosaic => {
                for i in 0..3 {
                    for j in 0..3 {
                        fill(
                            dc,
                            box_at(-9 + i * 6, -9 + j * 6, 6, 6).rect(),
                            if (i + j) % 2 == 0 {
                                color
                            } else {
                                rgb(106, 127, 156)
                            },
                        );
                    }
                }
            }
            Color | Ink(_) => {
                let value = if let Ink(i) = a {
                    COLORS[i].0
                } else {
                    self.ink
                };
                square(-9, -9, 18, 18);
                fill(dc, box_at(-8, -8, 16, 16).rect(), value);
            }
            Picker => {
                stroke(&[(-9, 9), (-7, 3), (5, -9), (9, -5), (-3, 7), (-9, 9)]);
                stroke(&[(-2, -7), (7, 2)]);
            }
            Undo => {
                stroke(&[(-3, -10), (-9, -4), (-3, 2)]);
                stroke(&[(-9, -4), (4, -4), (8, 0), (8, 5), (4, 8), (-2, 8)]);
            }
            Ocr => label("识"),
            Translate => label("翻译"),
            Qr => {
                square(-9, -9, 6, 6);
                square(3, -9, 6, 6);
                square(-9, 3, 6, 6);
                stroke(&[(3, 3), (9, 3), (9, 9), (6, 9)]);
            }
            Pin => {
                stroke(&[
                    (-6, -8),
                    (6, -8),
                    (4, -6),
                    (4, 0),
                    (8, 4),
                    (-8, 4),
                    (-4, 0),
                    (-4, -6),
                    (-6, -8),
                ]);
                stroke(&[(0, 4), (0, 10)]);
            }
            Save => {
                stroke(&[(0, -9), (0, 4), (-5, -1), (0, 4), (5, -1)]);
                stroke(&[(-9, 3), (-9, 9), (9, 9), (9, 3)]);
            }
            Cancel => {
                stroke(&[(-7, -7), (7, 7)]);
                stroke(&[(-7, 7), (7, -7)]);
            }
            Copy => stroke(&[(-9, 0), (-3, 6), (9, -7)]),
        }
    }
    pub(super) unsafe fn pick(&mut self, p: Point) -> Option<String> {
        let color = self.sample(p)?;
        self.ink = color;
        self.picking = false;
        Some(hex(color))
    }
}

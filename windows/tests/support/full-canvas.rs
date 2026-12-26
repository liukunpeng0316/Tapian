// Included only in throwaway test copies of overlay.rs, both revisions.
// GDI draws to a 3840 x 2160 DIB with no monitor clipping.
#[cfg(test)]
mod full_canvas {
    use super::*;
    use crate::render::Surface;
    use std::{io::Write, time::Instant};

    unsafe fn hash(canvas: &Surface) -> String {
        assert_ne!(GdiFlush(), 0);
        let bmp = GetCurrentObject(canvas.dc, OBJ_BITMAP as u32);
        let mut info: BITMAP = zeroed();
        assert_ne!(
            GetObjectW(
                bmp,
                size_of::<BITMAP>() as i32,
                (&mut info as *mut BITMAP).cast()
            ),
            0
        );
        assert_eq!(
            (info.bmWidth, info.bmHeight, info.bmWidthBytes),
            (3840, 2160, 3840 * 4)
        );
        assert!(!info.bmBits.is_null());
        let mut bytes =
            std::slice::from_raw_parts(info.bmBits.cast::<u8>(), 3840 * 2160 * 4).to_vec();
        // GDI does not define the alpha byte.
        for p in bytes.chunks_exact_mut(4) {
            p[3] = 255;
        }
        crate::update::probe_hash(&bytes).unwrap()
    }

    #[test]
    fn complete_monitor() {
        unsafe {
            let mut log = std::fs::File::create(std::env::var_os("CANVAS_CSV").unwrap()).unwrap();
            writeln!(log, "cycle,metric,ms,sha256").unwrap();
            let (w, h) = (3840, 2160);
            let bounds = Area::new(0, 0, w, h);
            let input = Surface::blank(w, h).unwrap();
            for i in 0..2160 {
                crate::render::fill(
                    input.dc,
                    Area::new(0, i, w, 1).rect(),
                    (i * 10753) as u32 & 0xffffff,
                );
            }
            let out = Surface::blank(w, h).unwrap();
            let reference = Surface::blank(w, h).unwrap();
            assert_ne!(GdiFlush(), 0);
            for i in 0..=5 {
                let t = Instant::now();
                let image = crate::bitmap::capture_dc(input.dc, bounds.rect()).unwrap();
                let copy = t.elapsed();
                let mut view =
                    Overlay::new(null_mut(), image, vec![], POINT { x: 100, y: 100 }).unwrap();
                view.dpi = 120;
                view.font = crate::render::font(view.px(14), FW_NORMAL);
                view.paint(out.dc, bounds.rect(), null_mut());
                assert_ne!(GdiFlush(), 0);
                let total = t.elapsed();
                writeln!(log, "{i},capture,{:.6},", copy.as_secs_f64() * 1000.).unwrap();
                writeln!(
                    log,
                    "{i},captureAndPaint,{:.6},{}",
                    total.as_secs_f64() * 1000.,
                    hash(&out)
                )
                .unwrap();
            }
            let image = crate::bitmap::capture_dc(input.dc, bounds.rect()).unwrap();
            let mut view =
                Overlay::new(null_mut(), image, vec![], POINT { x: 100, y: 100 }).unwrap();
            view.dpi = 120;
            view.font = crate::render::font(view.px(14), FW_NORMAL);
            view.selection = Area::new(60, 60, 3670, 1940);
            for (tool, x, y, u, v) in [
                (Action::Mosaic, 60, 60, 3729, 1999),
                (Action::Redact, 725, 400, 1900, 840),
                (Action::Pen, 132, 140, 1620, 900),
                (Action::Rect, 400, 320, 1930, 1340),
                (Action::Arrow, 882, 200, 270, 1200),
                (Action::Number, 940, 450, 940, 450),
            ] {
                view.tool = tool;
                let mut mark = Mark::new(&view, Point { x, y }, "1".into());
                mark.extend(Point { x: u, y: v });
                view.marks.push(mark);
            }
            view.tool = Action::Adjust;
            for mode in ["move", "handles"] {
                let r = view.selection;
                view.drag = (mode == "move").then_some(Drag {
                    hit: Hit::Move,
                    origin: Point { x: 400, y: 350 },
                    before: r,
                });
                view.paint(out.dc, bounds.rect(), null_mut());
                for i in 0..=20 {
                    let prev = view.selection;
                    let next = if i % 2 == 0 {
                        r
                    } else {
                        Area::new(65, 62, r.width(), r.height())
                    };
                    let clip = view.update_region;
                    SetRectRgn(clip, 0, 0, 0, 0);
                    let add = |area: Area| {
                        let a = CreateRectRgn(area.left, area.top, area.right, area.bottom);
                        CombineRgn(clip, clip, a, RGN_OR);
                        DeleteObject(a);
                    };
                    if mode == "move" {
                        view.selection = next;
                        prev.excluding(next, add);
                        next.excluding(prev, add);
                        let m = view.px(6);
                        for a in [prev, next] {
                            a.grow(m).excluding(a.grow(-m), add);
                        }
                    } else {
                        view.mouse = if i % 2 == 0 {
                            Point { x: 60, y: 60 }
                        } else {
                            Point { x: 100, y: 100 }
                        };
                        for x in [r.left, (r.left + r.right) / 2, r.right - 1] {
                            for y in [r.top, (r.top + r.bottom) / 2, r.bottom - 1] {
                                if x != (r.left + r.right) / 2 || y != (r.top + r.bottom) / 2 {
                                    add(Area::new(x, y, 1, 1).grow(view.px(5)));
                                }
                            }
                        }
                    }
                    let mut dirty: RECT = zeroed();
                    assert_eq!(GetRgnBox(clip, &mut dirty), COMPLEXREGION);
                    SelectClipRgn(out.dc, clip);
                    assert_ne!(GdiFlush(), 0);
                    let t = Instant::now();
                    view.paint(out.dc, dirty, clip);
                    assert_ne!(GdiFlush(), 0);
                    let ms = t.elapsed().as_secs_f64() * 1000.;
                    SelectClipRgn(out.dc, null_mut());
                    let digest = if i == 19 || i == 20 {
                        let value = hash(&out);
                        view.paint(reference.dc, bounds.rect(), null_mut());
                        assert_eq!(value, hash(&reference), "partial vs complete at {mode} {i}");
                        value
                    } else {
                        String::new()
                    };
                    writeln!(log, "{i},{mode},{ms:.6},{digest}").unwrap();
                }
            }
        }
    }
}

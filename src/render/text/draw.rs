// SPDX-License-Identifier: GPL-3.0-only
//! 文本绘制（EDT-4 / issue #221 / ADR 0066）：栅格化在 `renderer`，本模块负责把
//! 覆盖度混进目标像素图（可选描边膨胀一层，再画字形本身）。
//!
//! 从 `render::text` 拆出：量测 / 折行 / 光标查询留在父模块，这里只管把字形画进像素图。

use tiny_skia::{Pixmap, Transform};

use crate::editor::Point;

/// 栅格化文本并混合进 `pixmap`（`tr` 用于导出烘焙的坐标平移）。
/// `pos` 为文字左上角；`wrap` 为可用宽度（`None` = 不折行，issue #221）。
pub(crate) fn draw_wrapped(
    pixmap: &mut Pixmap,
    pos: Point,
    text: &str,
    spec: &super::FontSpec,
    color: [u8; 4],
    tr: Transform,
    wrap: Option<f32>,
) {
    draw_impl(pixmap, pos, text, spec, color, None, tr, wrap);
}

/// 带可选描边（ADR 0066）的 `draw_wrapped`：`stroke` 为描边色，`None` = 不描边。
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_wrapped_stroked(
    pixmap: &mut Pixmap,
    pos: Point,
    text: &str,
    spec: &super::FontSpec,
    color: [u8; 4],
    stroke: Option<[u8; 4]>,
    tr: Transform,
    wrap: Option<f32>,
) {
    draw_impl(pixmap, pos, text, spec, color, stroke, tr, wrap);
}

#[allow(clippy::too_many_arguments)]
fn draw_impl(
    pixmap: &mut Pixmap,
    pos: Point,
    text: &str,
    spec: &super::FontSpec,
    color: [u8; 4],
    stroke: Option<[u8; 4]>,
    tr: Transform,
    wrap: Option<f32>,
) {
    let Some(r) = super::renderer::rasterize(text, spec, wrap) else {
        return;
    };
    // 覆盖度图：先当描边底图（圆角向外膨胀）再当字形本身
    if let Some(sc) = stroke {
        let halo = super::outline::dilate(&r.cov, r.cw, r.ch, super::stroke_width(spec.size));
        crate::render::text_bitmap::blend_coverage(pixmap, tr, pos, r.pad, r.cw, r.ch, &halo, sc);
    }
    crate::render::text_bitmap::blend_coverage(pixmap, tr, pos, r.pad, r.cw, r.ch, &r.cov, color);
}

/// 不折行的 `draw_wrapped`（徽标、工具栏提示、尺寸提示等界面文字）。
pub(crate) fn draw(pixmap: &mut Pixmap, pos: Point, text: &str, spec: &super::FontSpec, color: [u8; 4], tr: Transform) {
    draw_wrapped(pixmap, pos, text, spec, color, tr, None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::Point;
    use crate::render::text::FontSpec;

    fn spec(size: f32) -> FontSpec {
        FontSpec::new(size)
    }

    #[test]
    fn bold_and_italic_render_differently() {
        // 中文粗体在部分字体下字宽略窄，故以「实际栅格化像素」为判据：
        // 粗体笔画更粗（着墨像素更多），斜体字形发生倾斜（像素图不同）
        let ink = |spec: &FontSpec| {
            let mut p = Pixmap::new(160, 60).unwrap();
            p.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
            draw(
                &mut p,
                Point::new(5.0, 5.0),
                "bold Wm 粗",
                spec,
                [255, 255, 255, 255],
                Transform::identity(),
            );
            p.data().chunks_exact(4).filter(|px| px[0] > 100).count()
        };
        let regular = FontSpec::new(24.0);
        let bold = FontSpec {
            bold: true,
            ..regular.clone()
        };
        let italic = FontSpec {
            italic: true,
            ..regular.clone()
        };
        let (r, b, i) = (ink(&regular), ink(&bold), ink(&italic));
        assert!(b > r, "粗体着墨应更多：regular={r} bold={b}");
        assert!(i != r, "斜体字形应与常规不同：regular={r} italic={i}");
    }

    #[test]
    fn draw_produces_white_pixels_on_black() {
        let mut p = Pixmap::new(120, 80).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        draw(
            &mut p,
            Point::new(10.0, 10.0),
            "测试",
            &spec(24.0),
            [255, 255, 255, 255],
            Transform::identity(),
        );
        let any = p.data().chunks_exact(4).any(|px| px[0] > 0);
        assert!(any, "黑底上应绘出白色字形");
    }

    #[test]
    fn draw_translates_with_transform() {
        let mut p = Pixmap::new(200, 100).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        let tr = Transform::from_translate(50.0, 20.0);
        draw(
            &mut p,
            Point::new(10.0, 10.0),
            "测试",
            &spec(24.0),
            [255, 255, 255, 255],
            tr,
        );
        // 平移后字形应出现在右侧区域（x ≥ 50），原位置（x < 50）应无像素
        let count = |keep: bool| {
            p.data()
                .chunks_exact(4)
                .enumerate()
                .filter(|(i, px)| {
                    let x = (i % 200) as i32;
                    (x >= 50) == keep && px[0] > 0
                })
                .count()
        };
        assert_eq!(count(false), 0, "平移后左侧不应有字形");
        assert!(count(true) > 0, "平移后右侧应有字形");
    }

    /// ADR 0066：带描边绘制时，白色文字外侧出现黑色描边像素；不描边则没有。
    #[test]
    fn stroke_draws_dark_halo_around_white_text() {
        let spec = FontSpec::new(32.0);
        let stroke = crate::render::text::stroke_color([255, 255, 255, 255]);
        let dark = |pm: &Pixmap| {
            pm.data()
                .chunks_exact(4)
                .filter(|px| px[0] < 40 && px[1] < 40 && px[2] < 40)
                .count()
        };
        let white = |pm: &Pixmap| pm.data().chunks_exact(4).filter(|px| px[0] > 200).count();
        let make = |stroked: bool| {
            let mut p = Pixmap::new(160, 80).unwrap();
            p.fill(tiny_skia::Color::from_rgba8(128, 128, 128, 255));
            draw_wrapped_stroked(
                &mut p,
                Point::new(10.0, 10.0),
                "测试",
                &spec,
                [255, 255, 255, 255],
                stroked.then_some(stroke),
                Transform::identity(),
                None,
            );
            p
        };
        let plain = make(false);
        let stroked = make(true);
        assert_eq!(dark(&plain), 0, "不描边时不应出现近黑像素");
        assert!(dark(&stroked) > 40, "描边应画出黑色外圈：{}", dark(&stroked));
        assert!(white(&stroked) > 40, "字形本身仍应为白色：{}", white(&stroked));
    }

    /// issue #221：带折行宽度绘制时，字形分布到多行（而不是溢出宽度继续向右）。
    #[test]
    fn draw_wrapped_puts_ink_on_multiple_lines() {
        let mut p = Pixmap::new(120, 160).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        draw_wrapped(
            &mut p,
            Point::new(5.0, 5.0),
            "一二三四五六七八",
            &spec(20.0),
            [255, 255, 255, 255],
            Transform::identity(),
            Some(62.0),
        );
        let ink_in =
            |y0: u32, y1: u32| (y0..y1).any(|y| (0..120).any(|x| p.pixel(x, y).is_some_and(|c| c.red() > 100)));
        assert!(ink_in(30, 55), "第二行应有字形（折行生效）");
        assert!(ink_in(60, 85), "第三行应有字形（折行生效）");
    }
}

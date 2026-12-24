// SPDX-License-Identifier: GPL-3.0-only
//! 选中对象的编辑手柄绘制（EDT-7）：箭头 / 直线为两端点方柄，其余对象为虚线包围框 + 八向手柄。
//! 仅屏幕显示，不进导出烘焙；手柄位置与命中判定共用 `super::handle_point` / `super::frame_of`。
//! 尺寸基准为 100% DPI，经 `Ui` 缩放（CAP-5）。

use tiny_skia::{FillRule, LineJoin, PathBuilder, Pixmap, Stroke, Transform};

use crate::editor::{Kind, Object, Point};

use super::super::geometry::SelRect;
use super::super::pick::dashed_line;
use super::super::shape::rounded_path;
use super::super::ui::Ui;
use super::{
    ObjHandle, WaterFrame, frame_of, handle_point, radius_handle_point, rotate_handle_point, water_frame,
    water_handle_points,
};

/// 手柄边长基准值（物理像素）。
const HANDLE_BASE: f32 = 7.0;
/// 圆角控制柄半径基准值（略小于方柄半边长，避免看起来像个缩放手柄）。
const ROUND_HANDLE_BASE: f32 = 3.5;
const ACCENT: [u8; 4] = [26, 115, 232, 255];

/// 画选中对象的编辑手柄。
/// 箭头（EDT-2/EDT-3）：不画包围框，只在头尾给两个方形端点手柄（拖动拉长 / 改向），
/// 曲率控制点由 `pick::draw_curve_handles` 的 1/3、2/3 圆点负责；
/// 直线（EDT-13）：同样只在头尾给两个方形端点手柄（拖动改向 / 拉伸），不画包围框；
/// 其余对象：虚线包围框 + 八向缩放手柄。
pub(in crate::overlay) fn draw_frame(pixmap: &mut Pixmap, obj: &Object, ui: Ui) {
    let handle = ui.f(HANDLE_BASE);
    if let Kind::Arrow { from, to, .. } = &obj.kind {
        for p in [*from, *to] {
            square_handle(pixmap, p, handle, ui);
        }
        return;
    }
    if let Kind::Line { from, to } = &obj.kind {
        for p in [*from, *to] {
            square_handle(pixmap, p, handle, ui);
        }
        return;
    }
    // 角落自动水印（issue #313）：只画虚线包围框，不提供任何拖拽 / 缩放手柄
    if let Kind::CornerWatermark { a, b, .. } = &obj.kind {
        let (x0, y0) = (a.x.min(b.x) + 0.5, a.y.min(b.y) + 0.5);
        let (x1, y1) = (a.x.max(b.x) - 0.5, a.y.max(b.y) - 0.5);
        let mut edge = PathBuilder::new();
        edge.move_to(x0, y0);
        edge.line_to(x1, y0);
        edge.line_to(x1, y1);
        edge.line_to(x0, y1);
        edge.close();
        if let Some(path) = edge.finish() {
            let stroke = Stroke {
                width: ui.f(1.0),
                ..Default::default()
            };
            pixmap.stroke_path(&path, &paint([0, 0, 0, 120]), &stroke, Transform::identity(), None);
        }
        for (a, b) in [
            (Point::new(x0, y0), Point::new(x1, y0)),
            (Point::new(x1, y0), Point::new(x1, y1)),
            (Point::new(x1, y1), Point::new(x0, y1)),
            (Point::new(x0, y1), Point::new(x0, y0)),
        ] {
            dashed_line(pixmap, a, b, ui);
        }
        return;
    }
    // EDT-23 水印：包围框与八向手柄跟着角度转，顶边外上方多一个旋转手柄
    if let Some(wf) = water_frame(obj) {
        draw_water_frame(pixmap, &wf, ui);
        return;
    }
    let f = frame_of(obj);
    let (x0, y0) = (f.x as f32 + 0.5, f.y as f32 + 0.5);
    let (x1, y1) = ((f.x + f.w) as f32 - 0.5, (f.y + f.h) as f32 - 0.5);
    // 包围框：半透明黑打底（浅色底图上可见）+ 白色虚线（深色底图上可见）
    let mut edge = PathBuilder::new();
    edge.move_to(x0, y0);
    edge.line_to(x1, y0);
    edge.line_to(x1, y1);
    edge.line_to(x0, y1);
    edge.close();
    if let Some(path) = edge.finish() {
        let stroke = Stroke {
            width: ui.f(1.0),
            ..Default::default()
        };
        pixmap.stroke_path(&path, &paint([0, 0, 0, 120]), &stroke, Transform::identity(), None);
    }
    for (a, b) in [
        ((x0, y0), (x1, y0)),
        ((x1, y0), (x1, y1)),
        ((x1, y1), (x0, y1)),
        ((x0, y1), (x0, y0)),
    ] {
        dashed_line(pixmap, Point::new(a.0, a.1), Point::new(b.0, b.1), ui);
    }
    // 八个控制柄（白底 + 主题蓝描边，与选区手柄区分）
    for h in [
        ObjHandle::NW,
        ObjHandle::N,
        ObjHandle::NE,
        ObjHandle::W,
        ObjHandle::E,
        ObjHandle::SW,
        ObjHandle::S,
        ObjHandle::SE,
    ] {
        let (hx, hy) = handle_point(f, h);
        square_handle(pixmap, Point::new(hx, hy), handle, ui);
    }
    // 圆角控制柄（EDT-1）：内侧右上角的小圆，与方形缩放手柄区分
    if let Some((hx, hy)) = radius_handle_point(obj, ui) {
        circle_handle(pixmap, Point::new(hx, hy), ui);
    }
}

/// 水印的选中框（EDT-23）：虚线框 + 八个缩放手柄，外加一个旋转手柄。
/// 单个水印：框与手柄都跟着对象角度转；平铺：**框保持水平**（区域），
/// 而旋转手柄随内容方向转（拖它改阵列方向）。
fn draw_water_frame(pixmap: &mut Pixmap, wf: &WaterFrame, ui: Ui) {
    use crate::editor::water;
    let b = wf.bounds;
    let corners = [(b.x0, b.y0), (b.x1, b.y0), (b.x1, b.y1), (b.x0, b.y1)]
        .map(|(x, y)| water::rotate_about(Point::new(x, y), wf.center, wf.angle));

    // 半透明黑打底 + 白色虚线（与普通对象的包围框同一套绘制）
    let mut edge = PathBuilder::new();
    edge.move_to(corners[0].x, corners[0].y);
    for p in &corners[1..] {
        edge.line_to(p.x, p.y);
    }
    edge.close();
    if let Some(path) = edge.finish() {
        let stroke = Stroke {
            width: ui.f(1.0),
            ..Default::default()
        };
        pixmap.stroke_path(&path, &paint([0, 0, 0, 120]), &stroke, Transform::identity(), None);
    }
    for i in 0..4 {
        dashed_line(pixmap, corners[i], corners[(i + 1) % 4], ui);
    }

    let handle_size = ui.f(HANDLE_BASE);
    for (_, (hx, hy)) in water_handle_points(wf) {
        square_handle(pixmap, Point::new(hx, hy), handle_size, ui);
    }

    // 旋转手柄：图形直接坐在框顶边上方，**不画引出线**（用户要求去掉那根竖线，
    // 靠 `ROTATE_GRIP_BASE` 把距离拉近到一眼看得出归属）。
    // 图形本身也按框角旋转：位置转了、图形不转的话，斜框上的手柄会像个歪掉的路标。
    let (hx, hy) = rotate_handle_point(wf, ui);
    rotate_glyph(pixmap, Point::new(hx, hy), wf.angle, ui);
}

/// 旋转手柄图形（EDT-23）：**只画顶部 100° 的圆弧**（从 220° 到 320°，屏幕坐标 y 向下，
/// 270° 为正上方）+ 弧两端各一个向外指的箭头 = 「可旋转」。
/// 画整圈圆环看着像另一个圆角控制柄，用户要求只留顶上一段。
/// 白色打底 + 主题蓝：深色与浅色截图上都看得清，与方柄的「白底蓝框」同一套观感。
/// `angle` 是**框的角度**：图形先在本地坐标（顶部圆弧朝框外）里画，再整体绕手柄中心旋转，
/// 否则框转到 45° 时手柄仍然固定朝上（用户反馈「框旋转时旋转柄的角度一直没变」）。
fn rotate_glyph(pixmap: &mut Pixmap, c: Point, angle: f32, ui: Ui) {
    use super::water::ROTATE_GRIP_RADIUS;
    let r = ui.f(ROTATE_GRIP_RADIUS);
    let origin = Point::new(0.0, 0.0);
    // 本地坐标 → 屏幕：先绕原点旋转框角，再平移到手柄中心
    let to_screen = |p: Point| {
        let q = crate::editor::water::rotate_about(p, origin, angle);
        Point::new(c.x + q.x, c.y + q.y)
    };
    // 只取顶部 100°：两端分别落在左上、右上，弧顶在正上方
    let (a0, a1) = (220f32.to_radians(), 320f32.to_radians());
    let at = |t: f32| to_screen(Point::new(r * t.cos(), r * t.sin()));
    let mut arc = PathBuilder::new();
    let steps = 14;
    for i in 0..=steps {
        let p = at(a0 + (a1 - a0) * (i as f32 / steps as f32));
        if i == 0 {
            arc.move_to(p.x, p.y);
        } else {
            arc.line_to(p.x, p.y);
        }
    }
    // 两端箭头：沿弧的切线**向外**（左端往下左、右端往下右）= 双向旋转
    // 方向向量只旋转、不平移
    let mut heads = PathBuilder::new();
    for (t, m) in [(a0, -1.0f32), (a1, 1.0f32)] {
        let p = at(t);
        let dir = crate::editor::water::rotate_about(Point::new(-t.sin() * m, t.cos() * m), origin, angle);
        let (len, half) = (r * 0.5, r * 0.28);
        let tip = Point::new(p.x + dir.x * len, p.y + dir.y * len);
        let base = Point::new(p.x - dir.x * len * 0.4, p.y - dir.y * len * 0.4);
        let perp = Point::new(-dir.y * half, dir.x * half);
        heads.move_to(tip.x, tip.y);
        heads.line_to(base.x + perp.x, base.y + perp.y);
        heads.line_to(base.x - perp.x, base.y - perp.y);
        heads.close();
    }
    let (Some(arc), Some(heads)) = (arc.finish(), heads.finish()) else {
        return;
    };
    let lw = ui.f(1.4);
    let halo = Stroke {
        width: lw + ui.f(1.3),
        line_join: LineJoin::Round,
        ..Default::default()
    };
    let white = [255, 255, 255, 255];
    pixmap.stroke_path(&arc, &paint(white), &halo, Transform::identity(), None);
    pixmap.stroke_path(&heads, &paint(white), &halo, Transform::identity(), None);
    let core = Stroke {
        width: lw,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    pixmap.stroke_path(&arc, &paint(ACCENT), &core, Transform::identity(), None);
    pixmap.fill_path(&heads, &paint(ACCENT), FillRule::Winding, Transform::identity(), None);
}

/// 白底蓝框的圆形手柄（圆角控制柄）。
fn circle_handle(pixmap: &mut Pixmap, p: Point, ui: Ui) {
    let mut pb = PathBuilder::new();
    pb.push_circle(p.x, p.y, ui.f(ROUND_HANDLE_BASE));
    let Some(path) = pb.finish() else {
        return;
    };
    pixmap.fill_path(
        &path,
        &paint([255, 255, 255, 255]),
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    let stroke = Stroke {
        width: ui.f(1.0),
        ..Default::default()
    };
    pixmap.stroke_path(&path, &paint(ACCENT), &stroke, Transform::identity(), None);
}

/// 白底蓝框的方形手柄（边长 `size`）。
fn square_handle(pixmap: &mut Pixmap, p: Point, size: f32, ui: Ui) {
    let r = SelRect {
        x: (p.x - size / 2.0).round() as i32,
        y: (p.y - size / 2.0).round() as i32,
        w: size.round() as i32,
        h: size.round() as i32,
    };
    let Some(path) = rounded_path(r, ui.f(1.5)) else {
        return;
    };
    pixmap.fill_path(
        &path,
        &paint([255, 255, 255, 255]),
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    let stroke = Stroke {
        width: ui.f(1.0),
        ..Default::default()
    };
    pixmap.stroke_path(&path, &paint(ACCENT), &stroke, Transform::identity(), None);
}

fn paint(color: [u8; 4]) -> tiny_skia::Paint<'static> {
    let mut p = tiny_skia::Paint::default();
    p.set_color_rgba8(color[0], color[1], color[2], color[3]);
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{Kind, Style, WaterContent};
    use std::sync::Arc;

    fn water(angle: f32, tile: bool) -> Object {
        Object {
            kind: Kind::Watermark {
                a: Point::new(80.0, 80.0),
                b: Point::new(220.0, 140.0),
                angle,
                alpha: 0.4,
                tile,
                content: Arc::new(WaterContent::Text {
                    text: Arc::from("内测版"),
                    font_family: Arc::from(crate::editor::DEFAULT_FONT_FAMILY),
                    bold: false,
                    italic: false,
                }),
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 0, 0, 255], 2.0),
        }
    }

    /// 旋转手柄的像素颜色（白 / 蓝 / 黑）。
    fn ink(pm: &Pixmap, x: i32, y: i32) -> Option<[u8; 4]> {
        let p = pm.pixel(x as u32, y as u32)?;
        Some([p.red(), p.green(), p.blue(), p.alpha()])
    }

    /// 旋转手柄**真的画出来了**，而且不是和圆角控制柄一样的实心圆点：
    /// 只有顶部一段圆弧 + 两端箭头（下方留白），中心是空的。
    #[test]
    fn rotate_grip_is_drawn_as_arc_not_dot() {
        let ui = Ui::from_dpi(96);
        for angle in [0.0, std::f32::consts::FRAC_PI_4] {
            let mut pm = Pixmap::new(300, 220).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
            let obj = water(angle, false);
            draw_frame(&mut pm, &obj, ui);
            let wf = water_frame(&obj).unwrap();
            let (hx, hy) = rotate_handle_point(&wf, ui);
            let (hx, hy) = (hx.round() as i32, hy.round() as i32);
            let r = ui.f(super::super::water::ROTATE_GRIP_RADIUS) as i32;
            let mut accent = 0;
            let mut white = 0;
            for dy in -r..=r {
                for dx in -r..=r {
                    if let Some([cr, cg, cb, _]) = ink(&pm, hx + dx, hy + dy) {
                        if cb > 180 && cr < 120 {
                            accent += 1;
                        }
                        if cr > 200 && cg > 200 && cb > 200 {
                            white += 1;
                        }
                    }
                }
            }
            assert!(accent > 8, "旋转手柄应有主题蓝笔画（angle={angle}）：{accent}");
            assert!(white > 8, "旋转手柄应有白色描边（angle={angle}）：{white}");
            // 只画顶部：手柄中心与**本地下方**都不应有主题蓝（否则又画成了整圈 / 实心圆点）。
            // 检查点要跟着框角转：图形本身已经按角旋转了。
            let rot = |dx: f32, dy: f32| {
                let p = crate::editor::water::rotate_about(Point::new(dx, dy), Point::new(0.0, 0.0), angle);
                (p.x.round() as i32, p.y.round() as i32)
            };
            let rf = r as f32;
            for (dx, dy) in [(0.0, 0.0), (0.0, rf), (-rf, rf), (rf, rf)] {
                let (rx, ry) = rot(dx, dy);
                let c = ink(&pm, hx + rx, hy + ry).unwrap_or([0, 0, 0, 255]);
                assert!(c[2] < 150 || c[0] > 120, "手柄下半部不应有圆弧：{c:?}")
            }
        }
    }

    /// 框转了，**手柄图形本身**也要跟着转（不是只转位置）：
    /// 0° 时圆弧朝上，顺时针 90° 后圆弧朝右。
    #[test]
    fn rotate_grip_glyph_follows_frame_angle() {
        let ui = Ui::from_dpi(96);
        // 主题蓝笔画的重心（相对手柄圆心）
        let centroid = |angle: f32| {
            let mut pm = Pixmap::new(320, 240).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
            let obj = water(angle, false);
            draw_frame(&mut pm, &obj, ui);
            let wf = water_frame(&obj).unwrap();
            let (hx, hy) = rotate_handle_point(&wf, ui);
            let (hx, hy) = (hx.round() as i32, hy.round() as i32);
            let r = ui.f(super::super::water::ROTATE_GRIP_RADIUS) as i32 + 2;
            let (mut n, mut sx, mut sy) = (0.0f32, 0.0f32, 0.0f32);
            for dy in -r..=r {
                for dx in -r..=r {
                    if let Some([cr, _, cb, _]) = ink(&pm, hx + dx, hy + dy)
                        && cb > 180
                        && cr < 120
                    {
                        n += 1.0;
                        sx += dx as f32;
                        sy += dy as f32;
                    }
                }
            }
            assert!(n > 8.0, "应有主题蓝笔画：{n}");
            (sx / n, sy / n)
        };
        let (ux, uy) = centroid(0.0);
        assert!(uy < -0.5 && ux.abs() < 1.5, "0° 时圆弧应在上方：({ux},{uy})");
        let (rx, ry) = centroid(std::f32::consts::FRAC_PI_2);
        assert!(rx > 0.5 && ry.abs() < 1.5, "90° 时圆弧应转到右侧：({rx},{ry})");
    }

    /// 人眼核对用（`#[ignore]`）：把选中框 + 八向手柄 + 旋转手柄画到 PNG，
    /// 跑 `cargo test -- --ignored watermark_frame_visual_dump` 后看临时目录里的图。
    /// 单测只能断言「有蓝色像素」，看不出「看着像不像旋转」。
    #[test]
    #[ignore]
    fn watermark_frame_visual_dump() {
        for (name, ui) in [("100", Ui::from_dpi(96)), ("200", Ui::from_dpi(192))] {
            let mut pm = Pixmap::new(560, 420).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(60, 64, 72, 255));
            for (obj, dx, dy) in [
                (water(0.0, false), 60.0, 60.0),
                (water(std::f32::consts::FRAC_PI_4, false), 320.0, 60.0),
                (water(0.0, true), 60.0, 250.0),
                (water(std::f32::consts::FRAC_PI_4, true), 320.0, 250.0),
            ] {
                let mut moved = obj.clone();
                moved.kind.translate(dx, dy);
                draw_frame(&mut pm, &moved, ui);
            }
            let out = std::env::temp_dir().join(format!("airsnip-watermark-frame-{name}.png"));
            std::fs::write(&out, pm.encode_png().unwrap()).unwrap();
            eprintln!("已输出 {out:?}");
        }
    }

    /// 平铺水印也有旋转手柄（改阵列方向）。
    #[test]
    fn tiled_watermark_also_draws_rotate_grip() {
        let ui = Ui::from_dpi(96);
        let mut pm = Pixmap::new(300, 220).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        let obj = water(0.0, true);
        draw_frame(&mut pm, &obj, ui);
        let wf = water_frame(&obj).unwrap();
        let (hx, hy) = rotate_handle_point(&wf, ui);
        let (hx, hy) = (hx.round() as i32, hy.round() as i32);
        let r = ui.f(super::super::water::ROTATE_GRIP_RADIUS) as i32;
        // 主题蓝：蓝通道明显高于红，且不是背景黑
        let accent = (-r..=r)
            .flat_map(|dy| (-r..=r).map(move |dx| (dx, dy)))
            .filter_map(|(dx, dy)| ink(&pm, hx + dx, hy + dy))
            .filter(|[cr, _, cb, _]| *cb > 100 && *cb as i32 > *cr as i32 + 40)
            .count();
        assert!(accent > 8, "平铺也应有旋转手柄：{accent}");
    }
}

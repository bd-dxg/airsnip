// SPDX-License-Identifier: GPL-3.0-only
//! `render::corner` 的单元测试（issue #313）：落位 / 字号 / 粗体 / 重新锚定 / 烘焙平移。

use super::*;

fn area() -> (f32, f32, f32, f32) {
    (100.0, 50.0, 1600.0, 1000.0)
}

fn obj(corner: WaterCorner, content: &str) -> Object {
    layout(
        area(),
        corner,
        content,
        &Arc::from("Microsoft YaHei UI"),
        [255, 255, 255, 255],
        0.6,
        crate::editor::water::CORNER_FONT_RATIO,
    )
}

#[test]
fn corners_sit_inside_selection_at_margin() {
    let (ax, ay, aw, ah) = area();
    let short = aw.min(ah);
    let margin = short * CORNER_MARGIN_RATIO;
    for c in WaterCorner::ALL {
        let o = obj(c, "L_Monkey");
        let Kind::CornerWatermark { a, b, .. } = &o.kind else {
            panic!("应产角落水印对象");
        };
        let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
        let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
        assert!(x0 >= ax && x1 <= ax + aw, "{c:?} 横向应在选区内");
        assert!(y0 >= ay && y1 <= ay + ah, "{c:?} 纵向应在选区内");
        if c.is_left() {
            assert!((x0 - (ax + margin)).abs() < 1.0, "{c:?} 应贴左边界距");
        } else {
            assert!((x1 - (ax + aw - margin)).abs() < 1.0, "{c:?} 应贴右边界距");
        }
        if c.is_top() {
            assert!((y0 - (ay + margin)).abs() < 1.0, "{c:?} 应贴上边界距");
        } else {
            assert!((y1 - (ay + ah - margin)).abs() < 1.0, "{c:?} 应贴下边界距");
        }
    }
}

#[test]
fn font_size_scales_with_short_side() {
    let o = obj(WaterCorner::BottomLeft, "L_Monkey");
    let Kind::CornerWatermark { size, .. } = o.kind else {
        panic!()
    };
    // 短边 1000 → 25px
    assert!((size - 25.0).abs() < 0.01, "size={size}");
    // 很小的图上最小字号兜底到 12px
    let tiny = layout(
        (0.0, 0.0, 100.0, 80.0),
        WaterCorner::BottomLeft,
        "L_Monkey",
        &Arc::from("Microsoft YaHei UI"),
        [255, 255, 255, 255],
        0.6,
        crate::editor::water::CORNER_FONT_RATIO,
    );
    let Kind::CornerWatermark { size, .. } = tiny.kind else {
        panic!()
    };
    assert!((size - CORNER_MIN_FONT).abs() < 0.01, "小图最小字号 12px：{size}");
}

/// 字体默认粗体（issue #313）：黑底框宽按粗体测量 + 两侧内边距（与细体不同）。
#[test]
fn corner_text_is_bold() {
    let o = obj(WaterCorner::BottomLeft, "L_Monkey");
    let Kind::CornerWatermark { a, b, size, .. } = &o.kind else {
        panic!()
    };
    let bold = FontSpec::from_parts(&Arc::from("Microsoft YaHei UI"), *size, true, false);
    let (tw, _) = text::measure("L_Monkey", &bold);
    let bw = (b.x.max(a.x) - a.x.min(b.x)).abs();
    assert!(
        (bw - (tw + size * CORNER_PAD_X * 2.0)).abs() < 0.5,
        "黑底框宽应按粗体测量：{bw} vs {}",
        tw + size * CORNER_PAD_X * 2.0
    );
}

/// 字号比例可调（issue #313）：按传入比例乘短边，小图仍兜底 12px。
#[test]
fn font_size_follows_ratio() {
    let o = layout(
        area(),
        WaterCorner::BottomLeft,
        "L_Monkey",
        &Arc::from("Microsoft YaHei UI"),
        [255, 255, 255, 255],
        0.6,
        0.05,
    );
    let Kind::CornerWatermark { size, .. } = o.kind else {
        panic!()
    };
    assert!((size - 50.0).abs() < 0.01, "短边 1000 × 5% = 50px：{size}");
}

/// 导出烘焙带裁剪原点平移，裁到裁剪图坐标后水印仍应画出来（不能当成与 clip 不相交跳过）。
#[test]
fn corner_draws_in_bake_with_origin_offset() {
    // 选区画布原点 (400, 300)，宽高 1600×1000 → 裁剪图 1600×1000
    let o = layout(
        (400.0, 300.0, 1600.0, 1000.0),
        WaterCorner::BottomRight,
        "L_Monkey",
        &Arc::from("Microsoft YaHei UI"),
        [255, 255, 255, 255],
        0.6,
        crate::editor::water::CORNER_FONT_RATIO,
    );
    let mut p = tiny_skia::Pixmap::new(1600, 1000).unwrap();
    p.fill(tiny_skia::Color::from_rgba8(200, 200, 200, 255));
    super::super::bake_objects(&mut p, &[o], (400, 300));
    // 右下角区域应出现黑底（明显暗于 200）
    let dark = (p.height() * 3 / 4..p.height())
        .any(|y| (p.width() / 2..p.width()).any(|x| p.pixel(x, y).is_some_and(|c| c.red() < 160)));
    assert!(dark, "烘焙后右下角应画出水印黑底");
}

#[test]
fn reanchor_tracks_selection_changes() {
    let mut o = obj(WaterCorner::BottomRight, "L_Monkey");
    let new_area = (300.0, 200.0, 800.0, 600.0);
    reanchor(&mut o, new_area);
    let Kind::CornerWatermark { a, b, .. } = &o.kind else {
        panic!()
    };
    let (x1, y1) = (a.x.max(b.x), a.y.max(b.y));
    let margin = 600.0 * CORNER_MARGIN_RATIO;
    assert!((x1 - (300.0 + 800.0 - margin)).abs() < 1.0);
    assert!((y1 - (200.0 + 600.0 - margin)).abs() < 1.0);
}

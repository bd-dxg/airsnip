// SPDX-License-Identifier: GPL-3.0-only
//! 文字描边参数与自动选色（ADR 0066）：宽度随字号 8%；描边色按文字区域下方
//! 背景像素的平均亮度选纯黑 / 纯白，区域内没有可用背景像素时退回按文字色反色。

use tiny_skia::{Pixmap, Transform};

use crate::editor::{Bounds, Point};

/// 描边宽度系数（字号 8%，圆角向外扩）。
pub const STROKE_RATIO: f32 = 0.08;

/// 描边宽度（物理像素）：字号 × 8%。
pub fn stroke_width(font_size: f32) -> f32 {
    (font_size * STROKE_RATIO).max(0.0)
}

/// 感知亮度（0..=255）：亮字 / 亮背景的判定口径（不含 alpha）。
fn perceived_luminance(color: [u8; 4]) -> f32 {
    0.299 * color[0] as f32 + 0.587 * color[1] as f32 + 0.114 * color[2] as f32
}

/// 亮度 ≥ 128 配纯黑描边，否则配纯白描边；α 恒 255（文字半透明时描边也不透明）。
fn ink_for(luminance: f32) -> [u8; 4] {
    if luminance >= 128.0 {
        [0, 0, 0, 255]
    } else {
        [255, 255, 255, 255]
    }
}

/// 按文字色反色选描边（没有背景可采样时的回退：亮字黑边、暗字白边）。
pub fn stroke_color(text_color: [u8; 4]) -> [u8; 4] {
    ink_for(perceived_luminance(text_color))
}

/// 采样 `pixmap` 中文字包围盒区域的平均感知亮度；只统计不透明像素（alpha ≥ 128），
/// 一个可用像素都没有时返回 `None`。`tr` 与绘制共用同一套画布 → 像素图映射。
/// 采样点数按面积自适应，最多约 1024 点，单次开销与文字大小无关。
fn sample_luminance(pixmap: &Pixmap, b: &Bounds, tr: Transform) -> Option<f32> {
    let (pw, ph) = (pixmap.width() as i32, pixmap.height() as i32);
    if pw <= 0 || ph <= 0 {
        return None;
    }
    // 包围盒四角映射到像素图坐标（导出烘焙用平移，屏幕用单位变换）
    let mut x0 = i32::MAX;
    let mut y0 = i32::MAX;
    let mut x1 = i32::MIN;
    let mut y1 = i32::MIN;
    for (x, y) in [(b.x0, b.y0), (b.x1, b.y0), (b.x0, b.y1), (b.x1, b.y1)] {
        let tx = (tr.sx * x + tr.kx * y + tr.tx).round() as i32;
        let ty = (tr.ky * x + tr.sy * y + tr.ty).round() as i32;
        x0 = x0.min(tx);
        y0 = y0.min(ty);
        x1 = x1.max(tx);
        y1 = y1.max(ty);
    }
    let (x0, y0) = (x0.clamp(0, pw), y0.clamp(0, ph));
    let (x1, y1) = (x1.clamp(0, pw), y1.clamp(0, ph));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    // 约 1024 个采样点：步长 = sqrt(面积 / 1024)，至少 1px
    let area = (x1 - x0) as f32 * (y1 - y0) as f32;
    let step = (area / 1024.0).sqrt().max(1.0).round() as i32;
    let data = pixmap.data();
    let (mut sum, mut n) = (0.0f32, 0u32);
    let mut y = y0;
    while y < y1 {
        let mut x = x0;
        while x < x1 {
            let off = (y as usize * pw as usize + x as usize) * 4;
            let px = &data[off..off + 4];
            if px[3] >= 128 {
                sum += 0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32;
                n += 1;
            }
            x += step;
        }
        y += step;
    }
    if n > 0 { Some(sum / n as f32) } else { None }
}

/// 自动选描边色：能采到背景就按背景亮度选（背景亮配黑边、背景暗配白边），
/// 否则退回按文字色反色。这样白底红字会拿到黑边（按文字色反色会配白边而不见）。
fn auto_stroke(text_color: [u8; 4], bg_luminance: Option<f32>) -> [u8; 4] {
    match bg_luminance {
        Some(l) => ink_for(l),
        None => stroke_color(text_color),
    }
}

/// 文字区域的自动描边色：按 `pos` / 测量尺寸 / 字号取包围盒，采样底图亮度。
pub fn stroke_for(
    pixmap: &Pixmap,
    pos: Point,
    size: (f32, f32),
    font_size: f32,
    text_color: [u8; 4],
    tr: Transform,
) -> [u8; 4] {
    let b = crate::editor::text::bounds(pos, size, font_size);
    auto_stroke(text_color, sample_luminance(pixmap, &b, tr))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixmap(color: [u8; 4]) -> Pixmap {
        let mut p = Pixmap::new(120, 60).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(color[0], color[1], color[2], color[3]));
        p
    }

    #[test]
    fn stroke_width_scales_with_font() {
        assert!((stroke_width(24.0) - 1.92).abs() < 1e-5);
        assert_eq!(stroke_width(0.0), 0.0);
    }

    /// 无背景兜底：亮字配黑边、暗字配白边，不透明。
    #[test]
    fn stroke_color_falls_back_to_text_inverse() {
        assert_eq!(stroke_color([255, 255, 255, 255]), [0, 0, 0, 255], "白字配黑边");
        assert_eq!(stroke_color([0, 0, 0, 255]), [255, 255, 255, 255], "黑字配白边");
        assert_eq!(
            stroke_color([255, 0, 0, 255]),
            [255, 255, 255, 255],
            "纯红感知亮度低（~76），兜底配白边"
        );
        assert_eq!(
            stroke_color([255, 255, 255, 128]),
            [0, 0, 0, 255],
            "半透明文字描边也不透明"
        );
    }

    /// 白底红字是用户实测反馈的场景：按背景选色应得黑边（按文字色会配白边而不见）。
    #[test]
    fn auto_stroke_follows_background_over_text() {
        let red = [229, 57, 53, 255];
        assert_eq!(auto_stroke(red, Some(255.0)), [0, 0, 0, 255], "亮背景配黑边");
        assert_eq!(
            auto_stroke([255, 255, 255, 255], Some(0.0)),
            [255, 255, 255, 255],
            "暗背景配白边"
        );
    }

    #[test]
    fn stroke_for_samples_pixels_under_text() {
        let pos = Point::new(10.0, 10.0);
        let sz = (80.0, 24.0);
        let white = pixmap([255, 255, 255, 255]);
        let black = pixmap([0, 0, 0, 255]);
        let red = [229, 57, 53, 255];
        let tr = Transform::identity();
        assert_eq!(stroke_for(&white, pos, sz, 24.0, red, tr), [0, 0, 0, 255]);
        assert_eq!(stroke_for(&black, pos, sz, 24.0, red, tr), [255, 255, 255, 255]);
        // 全透明底没有可采样像素 → 退回按文字色反色（红字配白边）
        let clear = pixmap([0, 0, 0, 0]);
        assert_eq!(stroke_for(&clear, pos, sz, 24.0, red, tr), [255, 255, 255, 255]);
        // 坐标平移：画布 (200,200) 处文字对应该 pixmap 的 (10,10) 区域
        let tr = Transform::from_translate(-190.0, -190.0);
        assert_eq!(
            stroke_for(&white, Point::new(200.0, 200.0), sz, 24.0, red, tr),
            [0, 0, 0, 255]
        );
    }
}

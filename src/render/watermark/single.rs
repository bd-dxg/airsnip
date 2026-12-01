// SPDX-License-Identifier: GPL-3.0-only
//! 单个水印与公共绘制小工具（EDT-23）：从 `render::watermark` 拆出，守单文件 300 行。
//! 单个水印的图层**不按脏区裁剪**（合成带旋转，裁了会在边界留下一圈重采样偏差）。

use std::sync::Arc;

use tiny_skia::{Pixmap, PixmapPaint, Transform};

use crate::editor::Point;
use crate::editor::water::TUNE_RANGE;
use crate::render::text::{self, FontSpec};

use super::Map;
/// 单个文字：字号按框高定（`TEXT_BOX_RATIO` × 字号系数 `tune`），
/// 超宽按比例缩到放得下，居中绘制。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_text_single(
    layer: &mut Pixmap,
    m: Map,
    c: Point,
    (bw, bh): (f32, f32),
    body: &str,
    family: &Arc<str>,
    bold: bool,
    italic: bool,
    color: [u8; 4],
    tune: f32,
) {
    let size0 = m.len(super::single_text_size(bh, tune));
    let limit = m.len(bw);
    let (tw0, _) = text::measure(body, &FontSpec::from_parts(family, size0, bold, italic));
    let size = if tw0 > limit && tw0 > 0.0 {
        (size0 * limit / tw0).max(1.0)
    } else {
        size0
    };
    let spec = FontSpec::from_parts(family, size, bold, italic);
    let (tw, th) = text::measure(body, &spec);
    let (mx, my) = m.at(c);
    let pos = Point::new(mx - tw * 0.5, my - th * 0.5);
    draw_text_at(layer, body, &spec, pos, color);
}

pub(super) fn draw_text_at(layer: &mut Pixmap, body: &str, spec: &FontSpec, pos: Point, color: [u8; 4]) {
    text::draw_wrapped(layer, pos, body, spec, color, Transform::identity(), None);
}

/// 单个图片：保持原图宽高比，整张放进框里居中（不拉伸变形）。
/// 字号系数 `tune` 同样作用于图片大小（>1 会超出框，这是用户主动放大的结果）。
pub(super) fn draw_image_single(layer: &mut Pixmap, m: Map, c: Point, (bw, bh): (f32, f32), img: &Pixmap, tune: f32) {
    let k = tune.clamp(TUNE_RANGE.0, TUNE_RANGE.1);
    let (dw, dh) = fit_inside(img.width() as f32, img.height() as f32, bw * k, bh * k);
    let (mx, my) = m.at(c);
    let (lw, lh) = (m.len(dw), m.len(dh));
    blend(layer, img, mx - lw * 0.5, my - lh * 0.5, lw, lh);
}

/// 把图片缩放到 (dw, dh) 贴到 (dx, dy)：用 `draw_pixmap` 的变换做缩放。
pub(super) fn blend(layer: &mut Pixmap, img: &Pixmap, dx: f32, dy: f32, dw: f32, dh: f32) {
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    if iw <= 0.0 || ih <= 0.0 || dw <= 0.0 || dh <= 0.0 {
        return;
    }
    let tr = Transform::from_scale(dw / iw, dh / ih);
    layer.draw_pixmap(
        dx.round() as i32,
        dy.round() as i32,
        img.as_ref(),
        &PixmapPaint {
            quality: tiny_skia::FilterQuality::Bilinear,
            ..Default::default()
        },
        tr,
        None,
    );
}

/// 等比放进 `(bw, bh)`：返回目标宽高（至少 1px）。
pub(super) fn fit_inside(iw: f32, ih: f32, bw: f32, bh: f32) -> (f32, f32) {
    if iw <= 0.0 || ih <= 0.0 {
        return (bw, bh);
    }
    let k = (bw / iw).min(bh / ih);
    ((iw * k).max(1.0), (ih * k).max(1.0))
}

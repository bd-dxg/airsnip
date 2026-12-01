// SPDX-License-Identifier: GPL-3.0-only
//! 单个水印与公共绘制小工具（EDT-23）：从 `render::watermark` 拆出，守单文件 300 行。
//!
//! 单个与平铺共用 `tile` 的「预旋转内容块」缓存：单个只是阵列里的一块，落位即框中心，
//! 合成与平铺一样是**纯平移**——所以图层可以按脏区裁剪，脏区小的时候只画那一块。

use std::sync::Arc;

use tiny_skia::{Pixmap, PixmapPaint, Transform};

use crate::editor::Point;
use crate::editor::water::TUNE_RANGE;
use crate::render::text::{self, FontSpec};

use super::Map;
use super::tile::{Tile, TileKey, cached_tile, image_tile, text_tile};

/// 单个文字：字号按框高定（`TEXT_BOX_RATIO` × 字号系数 `tune`），超宽按比例缩到放得下，
/// 居中绘制。内容块按 `angle` 预旋转后缓存，每帧只剩一次平移合成。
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
    angle: f32,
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
    let key = TileKey::Text {
        text: body.to_string(),
        family: family.to_string(),
        size_q: (size * 16.0).round().max(1.0) as u32,
        bold,
        italic,
        color,
    };
    let spec = FontSpec::from_parts(family, size, bold, italic);
    let Some(t) = cached_tile(key, angle, || text_tile(body, &spec, color)) else {
        return;
    };
    place_centered(layer, m, c, &t);
}

/// 单个图片：保持原图宽高比，整张放进框里居中（不拉伸变形）。
/// 字号系数 `tune` 同样作用于图片大小（>1 会超出框，这是用户主动放大的结果）。
///
/// **缩放与旋转都走缓存**：早先每帧都把整张源图重采样一遍（2400×1600 缩到 1500×1000
/// 实测 release 400ms），再交给 tiny-skia 的 pattern 管线做旋转合成（同尺寸另 200ms）——
/// 单个图片水印因此一重绘就卡（用户反馈「图片水印一做就卡死」）。
pub(super) fn draw_image_single(
    layer: &mut Pixmap,
    m: Map,
    c: Point,
    (bw, bh): (f32, f32),
    path: &str,
    img: &Pixmap,
    angle: f32,
    tune: f32,
) {
    let k = tune.clamp(TUNE_RANGE.0, TUNE_RANGE.1);
    let (dw, dh) = fit_inside(img.width() as f32, img.height() as f32, bw * k, bh * k);
    let (lw, lh) = (m.len(dw).ceil().max(1.0), m.len(dh).ceil().max(1.0));
    let key = TileKey::Image {
        path: path.to_string(),
        w: lw as u32,
        h: lh as u32,
    };
    let Some(t) = cached_tile(key, angle, || image_tile(img, lw, lh)) else {
        return;
    };
    place_centered(layer, m, c, &t);
}

/// 把内容块贴到框中心：内容块已按角度预旋转，落位是纯整数平移（`Nearest` 原样复制）。
/// 落位先在**画布坐标**里取整一次再换算回图层：图层坐标分别取整时，
/// `round(-103.5)` 与 `round(39.5)` 都朝远离零的方向偏，整张与分块会差 1px（块边界露缝）。
fn place_centered(layer: &mut Pixmap, m: Map, c: Point, t: &Tile) {
    let (sw, sh) = (t.pixmap.width() as f32 / m.k, t.pixmap.height() as f32 / m.k);
    let (ax, ay) = ((c.x - sw * 0.5).round(), (c.y - sh * 0.5).round());
    let x = ((ax - m.ox) * m.k).round() as i32;
    let y = ((ay - m.oy) * m.k).round() as i32;
    super::blend::blend_sprite(layer, &t.pixmap, x, y, 1.0, Some(&t.mask));
}

pub(super) fn draw_text_at(layer: &mut Pixmap, body: &str, spec: &FontSpec, pos: Point, color: [u8; 4]) {
    text::draw_wrapped(layer, pos, body, spec, color, Transform::identity(), None);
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

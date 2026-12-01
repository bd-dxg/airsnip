// SPDX-License-Identifier: GPL-3.0-only
//! 平铺阵列与内容块缓存（EDT-23 / ADR 0051 §11）：从 `render::watermark` 拆出，守单文件 300 行。
//!
//! 平铺的合成是**纯平移**（框恒水平，只有内容斜放），所以可以把「已按角度旋转好的内容块」
//! 缓存起来重复贴——这一步同时消掉了每帧重新跑 DirectWrite 栅格化与逐块双线性重采样。

use std::rc::Rc;
use std::sync::Arc;

use tiny_skia::{Pixmap, PixmapPaint, Transform};

use crate::editor::Point;
use crate::editor::water::{TILE_MIN_SIZE, TILE_ROWS, TUNE_RANGE, clamp_gap};
use crate::render::text::{self, FontSpec};

use super::single::{blend, draw_text_at};
use super::{Map, tile_text_size};
/// 平铺内容缓存键（EDT-23 性能）：同一块内容 + 同一角度只栅格化 / 旋转一次。
/// 不缓存的话每次重绘（拖标注、鼠标移动）都要重新跑一遍 DirectWrite 栅格化
/// 和逐块双线性旋转（4K 全屏、大字号时 debug 下单次 > 100ms，用户反馈「铺几层就卡死」）。
#[derive(Clone, PartialEq)]
pub(super) enum TileKey {
    Text {
        text: String,
        family: String,
        /// 字号量化到 1/16 px，避免浮点噪声频繁失配
        size_q: u32,
        bold: bool,
        italic: bool,
        color: [u8; 4],
    },
    Image {
        path: String,
        /// 目标尺寸（图层像素，量化到整数）
        w: u32,
        h: u32,
    },
}

/// 已旋转好的一块内容：画到图层里只需整数平移 + 原样复制（无重采样、无锯齿）。
pub(super) struct Tile {
    /// 未旋转尺寸（图层像素）：阵列步距 / 相位用它
    pub(super) item: (f32, f32),
    pub(super) pixmap: Pixmap,
    /// 哪些 16×16 块有像素：合成时跳过斜排文字块里的大片空白
    pub(super) mask: super::blend::BlockMask,
}

/// 缓存条目上限：同屏可能有几个不同字号的水印 + 平铺，4 条会互相淘汰导致每帧重建。
const TILE_CACHE_ENTRIES: usize = 8;
/// 平铺文字的最终字号下限（画布像素）：`tile_text_size` 的 14px 是「未乘字号系数」的，
/// 系数 0.1 + 小框会算出 1~2px，旋转后只剩一团灰点。6px 是「斜排 + 半透明」下还认得出是字的下限。
const TILE_TEXT_FLOOR: f32 = 6.0;

thread_local! {
    static TILES: std::cell::RefCell<Vec<(TileKey, u32, Rc<Tile>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// 取（或生成并缓存）已按 `angle` 旋转好的平铺内容块。
pub(super) fn cached_tile(
    key: TileKey,
    angle: f32,
    build: impl FnOnce() -> Option<(Pixmap, (f32, f32))>,
) -> Option<Rc<Tile>> {
    let angle_bits = angle.to_bits();
    let hit = TILES.with(|c| {
        c.borrow()
            .iter()
            .find(|(k, a, _)| *k == key && *a == angle_bits)
            .map(|(_, _, t)| t.clone())
    });
    if let Some(t) = hit {
        return Some(t);
    }
    let (raw, item) = build()?;
    let rotated = rotate_pixmap(&raw, angle)?;
    let mask = super::blend::BlockMask::new(&rotated);
    let tile = Rc::new(Tile {
        item,
        pixmap: rotated,
        mask,
    });
    TILES.with(|c| {
        let mut v = c.borrow_mut();
        if v.len() >= TILE_CACHE_ENTRIES {
            v.remove(0);
        }
        v.push((key, angle_bits, tile.clone()));
    });
    Some(tile)
}

/// 文字内容块（未旋转）：单个与平铺共用，栅格化一次。
/// 尺寸恰好是量测的 `(tw, th)`：阵列步距 / 相位与剔除余量都按这个尺寸算，
/// 加内边距会让平铺分块与整张绘制不一致（`clipped_draw_matches_full_draw` 会报差异）。
pub(super) fn text_tile(body: &str, spec: &FontSpec, color: [u8; 4]) -> Option<(Pixmap, (f32, f32))> {
    let (tw, th) = text::measure(body, spec);
    if tw <= 0.0 || th <= 0.0 {
        return None;
    }
    let mut raw = Pixmap::new(tw.ceil().max(1.0) as u32, th.ceil().max(1.0) as u32)?;
    draw_text_at(&mut raw, body, spec, Point::new(0.0, 0.0), color);
    Some((raw, (tw, th)))
}

/// 图片内容块（未旋转）：把源图缩放到目标尺寸（单个与平铺共用）。
pub(super) fn image_tile(img: &Pixmap, lw: f32, lh: f32) -> Option<(Pixmap, (f32, f32))> {
    let mut raw = Pixmap::new(lw.ceil().max(1.0) as u32, lh.ceil().max(1.0) as u32)?;
    blend(&mut raw, img, 0.0, 0.0, lw, lh);
    Some((raw, (lw, lh)))
}

/// 把内容块旋转 `angle` 到一张刚好包住它的新图上（一次性的高成本工作）。
fn rotate_pixmap(raw: &Pixmap, angle: f32) -> Option<Pixmap> {
    let (w, h) = (raw.width() as f32, raw.height() as f32);
    let (s, c) = angle.sin_cos();
    let bw = (w * c.abs() + h * s.abs()).ceil() as u32 + 2;
    let bh = (w * s.abs() + h * c.abs()).ceil() as u32 + 2;
    let mut out = Pixmap::new(bw, bh)?;
    let (cx, cy) = (bw as f32 * 0.5, bh as f32 * 0.5);
    out.draw_pixmap(
        (cx - w * 0.5).round() as i32,
        (cy - h * 0.5).round() as i32,
        raw.as_ref(),
        &PixmapPaint {
            quality: tiny_skia::FilterQuality::Bilinear,
            ..Default::default()
        },
        Transform::from_rotate_at(angle.to_degrees(), cx, cy),
        None,
    );
    Some(out)
}

/// 平铺文字：沿 `angle` 方向展开阵列（tile 自身也按 `angle` 斜放），全部裁在图层（框）内。
/// 内容块由 `cached_tile` 直接给出**已旋转**的图，落位只是整数平移（`Nearest` 复制）。
/// `shift` 是图案相位（相对框中心）：拖动平铺时改它，框不动、阵列起点跟着鼠标走。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_text_tiled(
    layer: &mut Pixmap,
    m: Map,
    origin: Point,
    (bw, bh): (f32, f32),
    body: &str,
    family: &Arc<str>,
    bold: bool,
    italic: bool,
    color: [u8; 4],
    angle: f32,
    (tune, gap): (f32, f32),
    shift: Point,
) {
    // 字号按**框**高算（画布像素）再乘字号系数、换算到图层；tile 尺寸与阵列步距都随它走。
    // 最终字号还要再夹一个下限：`tile_text_size` 的 14px 是「未乘系数」的，
    // 系数调到 0.1 时小框会算出 1~2px，旋转后只剩一团灰点（用户反馈「字缩小就虚化」）。
    let size = m.len((tile_text_size(bh) * tune.clamp(TUNE_RANGE.0, TUNE_RANGE.1)).max(TILE_TEXT_FLOOR));
    let key = TileKey::Text {
        text: body.to_string(),
        family: family.to_string(),
        size_q: (size * 16.0).round().max(1.0) as u32,
        bold,
        italic,
        color,
    };
    let Some(t) = cached_tile(key, angle, || {
        let spec = FontSpec::from_parts(family, size, bold, italic);
        text_tile(body, &spec, color)
    }) else {
        return;
    };
    let item = (t.item.0 / m.k, t.item.1 / m.k); // 画布像素：阵列相位与步距都在画布坐标里算
    let (tw, th) = (t.pixmap.width() as f32, t.pixmap.height() as f32);
    let anchor = Point::new(origin.x + bw * 0.5 + shift.x, origin.y + bh * 0.5 + shift.y);
    let crop = (
        m.ox,
        m.oy,
        m.ox + layer.width() as f32 / m.k,
        m.oy + layer.height() as f32 / m.k,
    );
    // 已旋转好，落位是纯平移 → 用 Nearest 做不到重采样，等于原样复制（不会起锯齿）

    for_each_tile(anchor, crop, item, angle, clamp_gap(gap), |cx, cy| {
        let (mx, my) = m.at(Point::new(cx, cy));
        let x = (mx - tw * 0.5).round() as i32;
        let y = (my - th * 0.5).round() as i32;
        super::blend::blend_sprite(layer, &t.pixmap, x, y, 1.0, Some(&t.mask));
    });
}

/// 平铺阵列：以 `anchor`（框中心）为相位原点沿 `angle` 铺 `item` 尺寸的内容，奇数行错半格。
/// 回调收到每块内容的**中心**（画布坐标）；只枚举与 `crop` 相交的块——
/// 铺满整个选区的平铺水印有上百块，不剔除的话每帧都要合成一大片全屏量级的像素。
fn for_each_tile(
    anchor: Point,
    crop: (f32, f32, f32, f32),
    (item_w, item_h): (f32, f32),
    angle: f32,
    gap: f32,
    mut f: impl FnMut(f32, f32),
) {
    let (s, c) = angle.sin_cos();
    let step_u = (item_w * gap).max(1.0);
    let step_v = (item_h * gap).max(1.0);
    // 把候选区投影到阵列的 u / v 轴上，得到需要枚举的下标范围（再多一圈余量）
    let (mut u0, mut u1, mut v0, mut v1) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
    for (x, y) in [(crop.0, crop.1), (crop.2, crop.1), (crop.2, crop.3), (crop.0, crop.3)] {
        let (dx, dy) = (x - anchor.x, y - anchor.y);
        let (u, v) = (dx * c + dy * s, -dx * s + dy * c);
        (u0, u1) = (u0.min(u), u1.max(u));
        (v0, v1) = (v0.min(v), v1.max(v));
    }
    let (i0, i1) = ((u0 / step_u).floor() as i32 - 1, (u1 / step_u).ceil() as i32 + 1);
    let (j0, j1) = ((v0 / step_v).floor() as i32 - 1, (v1 / step_v).ceil() as i32 + 1);
    // 斜放后每块内容的半宽半高（AABB），用于精确剔除。
    // 多给 3px：tile 落位会 `round()`，双线性采样会往外扇一像素，
    // 超采样预览还要经过一次缩小（尺寸与 `item` 会有 ±1~2px 出入）。
    // 卡得太死会把「只在脏区边上露一点」的块剔掉（分块绘制与整张绘制的逐像素对比会报错）。
    let (hw, hh) = (
        (item_w * c.abs() + item_h * s.abs()) * 0.5 + 3.0,
        (item_w * s.abs() + item_h * c.abs()) * 0.5 + 3.0,
    );
    for j in j0..=j1 {
        let off = if j % 2 != 0 { step_u * 0.5 } else { 0.0 };
        for i in i0..=i1 {
            let du = i as f32 * step_u + off;
            let dv = j as f32 * step_v;
            let cx = anchor.x + du * c - dv * s;
            let cy = anchor.y + du * s + dv * c;
            if cx + hw < crop.0 || cx - hw > crop.2 || cy + hh < crop.1 || cy - hh > crop.3 {
                continue;
            }
            f(cx, cy);
        }
    }
}
/// 平铺图片：行高 = 框高 / `TILE_ROWS`（不小于 `TILE_MIN_SIZE`），宽度按原图比例。
/// 同文字：内容块由 `cached_tile` 给出已旋转的图，落位只是整数平移。
/// `shift` 同上：平铺图案的相位偏移（相对框中心）。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_image_tiled(
    layer: &mut Pixmap,
    m: Map,
    origin: Point,
    (bw, bh): (f32, f32),
    path: &str,
    img: &Pixmap,
    angle: f32,
    (tune, gap): (f32, f32),
    shift: Point,
) {
    let ih = (bh / TILE_ROWS * tune.clamp(TUNE_RANGE.0, TUNE_RANGE.1)).max(TILE_MIN_SIZE);
    let iw = (ih * img.width() as f32 / img.height().max(1) as f32).max(1.0);
    let (lw, lh) = (m.len(iw).ceil().max(1.0), m.len(ih).ceil().max(1.0));
    let key = TileKey::Image {
        path: path.to_string(),
        w: lw as u32,
        h: lh as u32,
    };
    let Some(t) = cached_tile(key, angle, || image_tile(img, lw, lh)) else {
        return;
    };
    let item = (t.item.0 / m.k, t.item.1 / m.k);
    let (tw, th) = (t.pixmap.width() as f32, t.pixmap.height() as f32);
    let anchor = Point::new(origin.x + bw * 0.5 + shift.x, origin.y + bh * 0.5 + shift.y);
    let crop = (
        m.ox,
        m.oy,
        m.ox + layer.width() as f32 / m.k,
        m.oy + layer.height() as f32 / m.k,
    );

    for_each_tile(anchor, crop, item, angle, clamp_gap(gap), |cx, cy| {
        let (mx, my) = m.at(Point::new(cx, cy));
        let x = (mx - tw * 0.5).round() as i32;
        let y = (my - th * 0.5).round() as i32;
        super::blend::blend_sprite(layer, &t.pixmap, x, y, 1.0, Some(&t.mask));
    });
}

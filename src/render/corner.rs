// SPDX-License-Identifier: GPL-3.0-only
//! 角落自动水印（issue #313）：半透明黑色圆角底 + 文字。
//! 几何口径在 `editor::water_corner`（经 `editor::water` 再导出）：
//! 字号 = 图幅短边 × 设置比例（默认 2.5%，最小 12px），
//! 边距 = 短边 1.5%，文字过长先缩字号到 12px，仍放不下再自动换行。`layout` 产出的 `a`/`b`
//! 黑底框同时供命中与包围盒使用；选区平移 / 缩放时由覆盖层重新调 `layout`。
//! 单元测试在 `corner/tests.rs`。

use std::sync::Arc;

use tiny_skia::{FillRule, Transform};

use crate::editor::water::{
    CORNER_MARGIN_RATIO, CORNER_MIN_FONT, CORNER_PAD_X, CORNER_PAD_Y, CORNER_RADIUS, WaterCorner,
};
use crate::editor::{Kind, Object, Point, Style};
use crate::render::text::{self, FontSpec};

/// 按选区矩形（画布坐标 `x, y, w, h`）与预设样式算出角落水印对象。
/// 文字已在调用方完成 `{datetime}` 求值；长文本的缩字号 / 换行在这里定。
pub(crate) fn layout(
    area: (f32, f32, f32, f32),
    corner: WaterCorner,
    content: &str,
    family: &Arc<str>,
    color: [u8; 4],
    bg_alpha: f32,
    font_ratio: f32,
) -> Object {
    let (ax, ay, aw, ah) = area;
    let short = aw.min(ah).max(1.0);
    let margin = short * CORNER_MARGIN_RATIO;
    let base = (short * font_ratio).max(CORNER_MIN_FONT);
    // 角落水印固定粗体（默认样式）：测宽与绘制用同一套 FontSpec。
    // 先按基准字号测宽：放不下就缩到 12px（不折行）
    let spec0 = FontSpec::from_parts(family, base, true, false);
    let (w0, _) = text::measure(content, &spec0);
    let avail0 = (aw - 2.0 * margin - base * CORNER_PAD_X * 2.0).max(CORNER_MIN_FONT);
    let mut size = if w0 > avail0 && w0 > 0.0 {
        (base * avail0 / w0).max(CORNER_MIN_FONT)
    } else {
        base
    };
    let pad_x = size * CORNER_PAD_X;
    let pad_y = size * CORNER_PAD_Y;
    let avail = (aw - 2.0 * margin - 2.0 * pad_x).max(1.0);
    // 12px 仍放不下 → 在可用宽内自动换行
    let spec = FontSpec::from_parts(family, size, true, false);
    let (w1, _) = text::measure(content, &spec);
    let wrap = if w1 > avail { Some(avail) } else { None };
    let (tw, th) = text::measure_wrapped(content, &spec, wrap);
    let bw = tw + pad_x * 2.0;
    let bh = th + pad_y * 2.0;
    // 贴着所选角落与边距落位
    let x = if corner.is_left() {
        ax + margin
    } else {
        ax + aw - margin - bw
    };
    let y = if corner.is_top() {
        ay + margin
    } else {
        ay + ah - margin - bh
    };
    size = size.max(CORNER_MIN_FONT);
    Object {
        kind: Kind::CornerWatermark {
            corner,
            a: Point::new(x, y),
            b: Point::new(x + bw, y + bh),
            text: Arc::from(content),
            font_family: family.clone(),
            size,
            font_ratio,
            wrap,
            bg_alpha: bg_alpha.clamp(0.0, 1.0),
        },
        style: Style::new([color[0], color[1], color[2], 255], 1.0),
    }
}

/// 按已有对象的字段重新算黑底框（选区平移 / 缩放后重新锚定角落）。
/// 文字 / 字体 / 字号口径不变：等价于用同一份内容对 `area` 重新跑一遍 `layout`。
pub(crate) fn reanchor(obj: &mut Object, area: (f32, f32, f32, f32)) {
    let Kind::CornerWatermark {
        corner,
        text,
        font_family,
        bg_alpha,
        font_ratio,
        ..
    } = &obj.kind
    else {
        return;
    };
    let (corner, text, family, bg_alpha, ratio) = (*corner, text.clone(), font_family.clone(), *bg_alpha, *font_ratio);
    let fresh = layout(area, corner, &text, &family, obj.style.color, bg_alpha, ratio);
    obj.kind = fresh.kind;
}

/// 绘制角落水印：黑底圆角矩形（alpha = `bg_alpha`）+ 文字（`style.color`）。
pub(super) fn draw(pixmap: &mut tiny_skia::Pixmap, obj: &Object, transform: Transform, clip: super::Clip) {
    let Kind::CornerWatermark {
        a,
        b,
        text,
        font_family,
        size,
        wrap,
        bg_alpha,
        ..
    } = &obj.kind
    else {
        return;
    };
    // 导出烘焙带一个平移（裁剪原点），而 `obj.bounds()` 是画布坐标：
    // 先把脏区（像素图坐标）转回画布坐标再判相交，否则偏移选区的水印会整块被跳过。
    // 与 `watermark::draw` 同口径：只支持平移（屏幕 identity / 烘焙 translate）。
    debug_assert!(
        transform.sx == 1.0 && transform.sy == 1.0 && transform.kx == 0.0 && transform.ky == 0.0,
        "corner watermark paint only supports translation"
    );
    let clip = (
        (clip.0 as f32 - transform.tx).floor() as i32,
        (clip.1 as f32 - transform.ty).floor() as i32,
        (clip.2 as f32 - transform.tx).ceil() as i32,
        (clip.3 as f32 - transform.ty).ceil() as i32,
    );
    if !super::intersects(&obj.bounds(), clip) {
        return;
    }
    let (x0, y0) = (a.x.min(b.x), a.y.min(b.y));
    let (x1, y1) = (a.x.max(b.x), a.y.max(b.y));
    if *bg_alpha > 0.0 {
        let alpha = (bg_alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        if let Some(path) = super::rounded_rect_path(x0, y0, x1, y1, size * CORNER_RADIUS) {
            pixmap.fill_path(
                &path,
                &super::solid_paint([0, 0, 0, alpha]),
                FillRule::Winding,
                transform,
                None,
            );
        }
    }
    if text.is_empty() {
        return;
    }
    let pos = Point::new(x0 + size * CORNER_PAD_X, y0 + size * CORNER_PAD_Y);
    text::draw_wrapped(
        pixmap,
        pos,
        text,
        &FontSpec::from_parts(font_family, *size, true, false),
        obj.style.color,
        transform,
        *wrap,
    );
}

#[cfg(test)]
mod tests;

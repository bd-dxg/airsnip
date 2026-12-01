// SPDX-License-Identifier: GPL-3.0-only
//! 手写 sprite 合成（EDT-23 / ADR 0051 §11）：把预旋转好的内容块贴到图层上。
//!
//! **为什么不用 `Pixmap::draw_pixmap`**：它把源图变成 pattern shader，对落位矩形里的
//! **每一个像素**都走一遍采样管线（包括大片全透明像素）。4K 全屏平铺时单个文字块的旋转
//! bbox 是 2500×2500，几十块叠下来要合成上亿像素——实测（release）整屏重绘 1.8s。
//! 这里改手写预乘 source-over，并按 **16×16 块掩码 + 行段** 跳过空白：
//! 斜排文字块的 bbox 里只有约 1/4 真的落墨，跳过空块后成本与「真正落墨的面积」成正比。

use tiny_skia::Pixmap;

/// 块掩码的块边长（像素）。16 是「跳得掉空白」与「掩码本身够小」的折中。
const BLOCK: u32 = 16;

/// 内容块的「哪些 16×16 块里有像素」掩码。
/// 由 `BlockMask::new` 算一次并存进缓存的内容块里，后续每帧合成直接查表。
pub(super) struct BlockMask {
    cols: u32,
    blocks: Vec<bool>,
}

impl BlockMask {
    pub(super) fn new(pm: &Pixmap) -> Self {
        let (w, h) = (pm.width(), pm.height());
        let cols = w.div_ceil(BLOCK);
        let rows = h.div_ceil(BLOCK);
        let mut blocks = vec![false; (cols * rows) as usize];
        for (i, p) in pm.pixels().iter().enumerate() {
            if p.alpha() == 0 {
                continue;
            }
            let (x, y) = (i as u32 % w, i as u32 / w);
            blocks[((y / BLOCK) * cols + x / BLOCK) as usize] = true;
        }
        Self { cols, blocks }
    }

    fn has_content(&self, bx: u32, by: u32) -> bool {
        bx < self.cols
            && self
                .blocks
                .get((by * self.cols + bx) as usize)
                .copied()
                .unwrap_or(false)
    }
}

/// 快速除以 255（`x <= 65025`）：比 `x / 255` 快一个量级的等价写法。
/// 整片 8.3M 像素的合成里这个除法会被执行 3 千万次，差的就是十几帧。
#[inline(always)]
fn div255(x: u32) -> u32 {
    (x + 1 + (x >> 8)) >> 8
}

/// 把 `src` 贴到 `dst` 的 `(x, y)`，`opacity` 乘到源 alpha 上（预乘 RGBA 的 source-over）。
/// `mask` 给定时按块跳过空白区域（内容块都带这个；整层贴图可以传 `None`）。
pub(super) fn blend_sprite(dst: &mut Pixmap, src: &Pixmap, x: i32, y: i32, opacity: f32, mask: Option<&BlockMask>) {
    let op = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    if op == 0 {
        return;
    }
    let (dw, dh) = (dst.width() as i32, dst.height() as i32);
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    // 目标行范围：源行 sy 对应目标行 y + sy
    let sy0 = (-y).max(0);
    let sy1 = (dh - y).min(sh);
    if sy1 <= sy0 {
        return;
    }
    // 源与目标是两张不同的图（调用点保证），直接借用，**不要拷贝**：
    // 4K 下的内容块有 2500×2500，每帧每块拷一次就是几十 MB 的纯内存搬运。
    let src_px = src.pixels();
    let dst_px = dst.pixels_mut();
    let span0 = (-x).max(0);
    let span1 = (dw - x).min(sw);
    if span1 <= span0 {
        return;
    }
    for sy in sy0..sy1 {
        let drow = (y + sy) as usize * dw as usize;
        let srow = sy as usize * sw as usize;
        let by = sy as u32 / BLOCK;
        let mut sx = span0;
        while sx < span1 {
            let bx = sx as u32 / BLOCK;
            let block_end = ((bx + 1) * BLOCK) as i32;
            let hi = span1.min(block_end);
            if mask.is_some_and(|m| !m.has_content(bx, by)) {
                sx = block_end;
                continue;
            }
            for cx in sx..hi {
                let s = src_px[srow + cx as usize];
                let a = s.alpha() as u32 * op / 255;
                if a == 0 {
                    continue;
                }
                let d = &mut dst_px[drow + (x + cx) as usize];
                if a == 255 {
                    *d = s;
                    continue;
                }
                let inv = 255 - a;
                let (sr, sg, sb, sa) = (s.red() as u32, s.green() as u32, s.blue() as u32, s.alpha() as u32);
                let (dr, dg, db, da) = (d.red() as u32, d.green() as u32, d.blue() as u32, d.alpha() as u32);
                *d = tiny_skia::PremultipliedColorU8::from_rgba(
                    div255(sr * a + dr * inv) as u8,
                    div255(sg * a + dg * inv) as u8,
                    div255(sb * a + db * inv) as u8,
                    div255(sa * a + da * inv) as u8,
                )
                .unwrap_or(*d);
            }
            sx = block_end;
        }
    }
}

/// 把 `src` 按目标尺寸 `(dw, dh)` **最近邻放大**贴到 `dst` 的 `(x, y)`。
///
/// 用于两种降分辨率路径：低分辨率拖动预览（`PREVIEW_SCALE`）与超过 `MAX_LAYER_SIDE` 的超大水印框。
/// 图层是按缩放系数画小的，回贴时必须放大回去——早先直接 `blend_sprite`，画面会缩成左上角一小块。
/// 最近邻而非双线性：预览的重点是“每帧都跟得上”，而放大倍数又是固定的整数倍附近，块状不刺眼。
#[allow(clippy::too_many_arguments)]
pub(super) fn blend_sprite_scaled(
    dst: &mut Pixmap,
    src: &Pixmap,
    x: i32,
    y: i32,
    dw: i32,
    dh: i32,
    opacity: f32,
    mask: Option<&BlockMask>,
) {
    let op = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    if op == 0 || dw <= 0 || dh <= 0 {
        return;
    }
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    if sw <= 0 || sh <= 0 {
        return;
    }
    let (w, h) = (dst.width() as i32, dst.height() as i32);
    // 目标矩形裁到画布
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + dw).min(w);
    let y1 = (y + dh).min(h);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    // 目标像素 → 源像素的映射表：每帧 O(dw + dh)，内层只查表
    let cols: Vec<u32> = (0..dw).map(|i| (i as i64 * sw as i64 / dw as i64) as u32).collect();
    let rows: Vec<u32> = (0..dh).map(|i| (i as i64 * sh as i64 / dh as i64) as u32).collect();
    let src_px = src.pixels();
    let dst_px = dst.pixels_mut();
    for ty in y0..y1 {
        let sy = rows[(ty - y) as usize];
        let srow = sy as usize * sw as usize;
        let drow = ty as usize * w as usize;
        let by = sy / BLOCK;
        for tx in x0..x1 {
            let sx = cols[(tx - x) as usize];
            if mask.is_some_and(|m| !m.has_content(sx / BLOCK, by)) {
                continue;
            }
            let s = src_px[srow + sx as usize];
            let a = s.alpha() as u32 * op / 255;
            if a == 0 {
                continue;
            }
            let d = &mut dst_px[drow + tx as usize];
            if a == 255 {
                *d = s;
                continue;
            }
            let inv = 255 - a;
            let (sr, sg, sb, sa) = (s.red() as u32, s.green() as u32, s.blue() as u32, s.alpha() as u32);
            let (dr, dg, db, da) = (d.red() as u32, d.green() as u32, d.blue() as u32, d.alpha() as u32);
            *d = tiny_skia::PremultipliedColorU8::from_rgba(
                div255(sr * a + dr * inv) as u8,
                div255(sg * a + dg * inv) as u8,
                div255(sb * a + db * inv) as u8,
                div255(sa * a + da * inv) as u8,
            )
            .unwrap_or(*d);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::{Color, Pixmap};

    fn pm(w: u32, h: u32, c: Color) -> Pixmap {
        let mut p = Pixmap::new(w, h).unwrap();
        p.fill(c);
        p
    }

    /// 块掩码只覆盖有内容的块。
    #[test]
    fn block_mask_marks_only_painted_blocks() {
        let mut src = Pixmap::new(64, 32).unwrap();
        src.fill_rect(
            tiny_skia::Rect::from_xywh(20.0, 4.0, 8.0, 8.0).unwrap(),
            &tiny_skia::Paint {
                shader: tiny_skia::Shader::SolidColor(Color::from_rgba8(255, 255, 255, 255)),
                ..Default::default()
            },
            tiny_skia::Transform::identity(),
            None,
        );
        let m = BlockMask::new(&src);
        assert!(m.has_content(1, 0), "内容在 (20..28, 4..12) → 块 (1,0)");
        assert!(!m.has_content(0, 0), "左侧空白块不应标记");
        assert!(!m.has_content(3, 1), "右下空白块不应标记");
    }

    /// 半透明贴图与 tiny-skia 的 `draw_pixmap` 一致（手写合成必须是同一套预乘 source-over）。
    #[test]
    fn blend_sprite_matches_draw_pixmap() {
        let mut src = Pixmap::new(40, 40).unwrap();
        src.fill_rect(
            tiny_skia::Rect::from_xywh(1.0, 1.0, 30.0, 30.0).unwrap(),
            &tiny_skia::Paint {
                shader: tiny_skia::Shader::SolidColor(Color::from_rgba8(220, 40, 40, 255)),
                ..Default::default()
            },
            tiny_skia::Transform::identity(),
            None,
        );
        let mask = BlockMask::new(&src);
        for op in [1.0f32, 0.4] {
            let mut a = pm(60, 60, Color::from_rgba8(20, 30, 40, 255));
            let mut b = pm(60, 60, Color::from_rgba8(20, 30, 40, 255));
            blend_sprite(&mut a, &src, 5, 6, op, Some(&mask));
            blend_sprite(&mut b, &src, 5, 6, op, None);
            let diff = a
                .pixels()
                .iter()
                .zip(b.pixels())
                .filter(|(x, y)| {
                    let d = |p: u8, q: u8| (p as i32 - q as i32).abs();
                    d(x.red(), y.red()) > 1 || d(x.alpha(), y.alpha()) > 1
                })
                .count();
            assert_eq!(diff, 0, "块掩码不应改变结果（opacity={op}）");

            let mut c = pm(60, 60, Color::from_rgba8(20, 30, 40, 255));
            c.draw_pixmap(
                5,
                6,
                src.as_ref(),
                &tiny_skia::PixmapPaint {
                    opacity: op,
                    quality: tiny_skia::FilterQuality::Nearest,
                    ..Default::default()
                },
                tiny_skia::Transform::identity(),
                None,
            );
            let diff = a
                .pixels()
                .iter()
                .zip(c.pixels())
                .filter(|(x, y)| {
                    let d = |p: u8, q: u8| (p as i32 - q as i32).abs();
                    d(x.red(), y.red()) > 1 || d(x.alpha(), y.alpha()) > 1
                })
                .count();
            assert_eq!(diff, 0, "手写合成应与 draw_pixmap 一致（opacity={op}）");
        }
    }

    /// 贴在画布外的部分裁掉，不越界、不 panic。
    #[test]
    fn blend_sprite_clips_at_edges() {
        let src = pm(40, 40, Color::from_rgba8(255, 255, 255, 255));
        let mut dst = pm(20, 20, Color::from_rgba8(0, 0, 0, 255));
        blend_sprite(&mut dst, &src, -9, -9, 1.0, Some(&BlockMask::new(&src)));
        blend_sprite(&mut dst, &src, 15, 15, 1.0, Some(&BlockMask::new(&src)));
        assert_eq!(dst.pixel(0, 0).unwrap().red(), 255);
    }
}

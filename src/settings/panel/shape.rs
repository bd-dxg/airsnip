// SPDX-License-Identifier: GPL-3.0-only
//! 设置面板的通用绘制原语（UI 重设计）：圆角路径、可指定线宽的圆角描边、遮罩裁剪填充。
//!
//! `overlay::shape` 里的同名工具只画 1px 描边、且直接出像素；主题卡片需要
//! 2px 选中框与路径参与遮罩相交，所以在面板这一层补三个小工具，
//! 不去改覆盖层那份公共实现（改它会波及所有标注绘制）。

use tiny_skia::{Pixmap, Transform};

use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect_outline;

/// 圆角矩形的 `Path`（与 `overlay::shape::rounded_rect` 同几何，但那边直接画像素，
/// 这里需要路径来做遮罩相交）。半径自动夹到短边一半以内，避免退化。
///
/// 返回 `None` 表示路径为空（宽高不足以成矩形）。调用方跳过绘制即可——
/// **绘制路径上不能 panic**：一次 panic 就是整个面板白屏或崩溃。
pub(super) fn round_rect_path(rect: SelRect, radius: f32) -> Option<tiny_skia::Path> {
    if rect.w <= 0 || rect.h <= 0 {
        return None;
    }
    let r = radius.min(rect.w as f32 / 2.0).min(rect.h as f32 / 2.0).max(0.0);
    let (x, y) = (rect.x as f32, rect.y as f32);
    let (w, h) = (rect.w as f32, rect.h as f32);
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

/// 圆角矩形描边，支持指定线宽（`overlay::shape::rounded_rect_outline` 固定 1px）。
///
/// 宽线用「同心多圈」叠加：第 `k` 圈外扩 `k` 像素、圆角半径同步 `+k`，
/// 两圈才能同心。**偏移与半径必须同向步进**——上一版偏移用 `- (w-1) + i`
/// 而半径用 `+ (w-1-i)`，一个递增一个递减，2px 时靠巧合看着还行、
/// 实际两圈不同心（审查 P2-5）。
///
/// 注意这是**近似**而非常精确的描边：每圈都带抗锯齿，2px 由两圈 1px 叠加而成，
/// 重叠处可能比纯色略深。视觉上看不出来，但不要去对比色卡「校对」颜色。
pub(super) fn stroke_rounded(pixmap: &mut Pixmap, rect: SelRect, radius: f32, color: [u8; 4], width: f32) {
    // 先把线宽取整再判断：`width = 1.4` 走多圈分支却只 round 出 1 圈，
    // `width = 0.6` 又走单圈分支，两者行为不一致（审查 P2-5）
    let w = width.round().max(1.0) as i32;
    if w <= 1 {
        rounded_rect_outline(pixmap, rect, radius, color);
        return;
    }
    // 从最外圈往内逐圈画
    for k in (0..w).rev() {
        let grown = SelRect {
            x: rect.x - k,
            y: rect.y - k,
            w: rect.w + 2 * k,
            h: rect.h + 2 * k,
        };
        if grown.w > 0 && grown.h > 0 {
            rounded_rect_outline(pixmap, grown, radius + k as f32, color);
        }
    }
}

/// 用「圆角矩形 ∩ 任意路径」的遮罩填充 `path`。
///
/// 主题卡片的「跟随系统」斜切靠它实现：深色多边形被卡片圆角裁一刀，
/// 于是斜切区也带圆角。逐列 `fill_rect` 的画法会把圆角盖成方角（用户实测「上圆下方」）。
///
/// **Mask 必须与 `Pixmap` 同尺寸、无偏移**：tiny-skia 的 `fill_path` 会按目标 tile 的
/// 屏幕坐标去 `mask.submask(...)` 取区域，局部大小的 Mask 永远取不到（`apply_mask` 的
/// 文档也写明「No transform or offset are allowed」）。曾试图按卡片包围盒分配小 Mask
/// 来省内存，结果遮罩全在画布外、深色整个消失。
///
/// 这里**每次现分配 Mask**（不做跨调用的全局缓存）：面板重绘由用户交互驱动
/// （悬停 / 点击），不是每帧 60 次；一次 460KB 的分配对分配器几乎无感。
/// 而进程级单例缓存会持锁跨越整段光栅化、并在 panic 后留下半写的销毁状态，
/// 污染会持续到重启——代价远高于它省下的那一次分配。
pub(super) fn fill_path_clipped_to_round(
    pixmap: &mut Pixmap,
    path: &tiny_skia::Path,
    card: SelRect,
    radius: f32,
    color: [u8; 4],
) {
    let Some(mut mask) = tiny_skia::Mask::new(pixmap.width(), pixmap.height()) else {
        return;
    };
    let Some(clip) = round_rect_path(card, radius) else {
        return;
    };
    mask.fill_path(&clip, tiny_skia::FillRule::Winding, true, Transform::identity());
    mask.intersect_path(path, tiny_skia::FillRule::Winding, true, Transform::identity());
    pixmap.fill_path(
        path,
        &tiny_skia::Paint {
            shader: tiny_skia::Shader::SolidColor(tiny_skia::Color::from_rgba8(color[0], color[1], color[2], color[3])),
            ..Default::default()
        },
        tiny_skia::FillRule::Winding,
        Transform::identity(),
        Some(&mask),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 半径超过短边一半时必须被夹住，否则路径退化（二次贝塞尔控制点会跑到矩形外）。
    #[test]
    fn radius_is_clamped_to_half_short_side() {
        let rect = SelRect {
            x: 0,
            y: 0,
            w: 40,
            h: 20,
        };
        // 半径 100 远超 20/2，不应 panic，且路径仍落在矩形内
        let p = round_rect_path(rect, 100.0).expect("应能构建路径");
        let b = p.bounds();
        assert!(b.left() >= -0.01 && b.right() <= 40.01, "路径越出矩形：{b:?}");
        assert!(b.top() >= -0.01 && b.bottom() <= 20.01, "路径越出矩形：{b:?}");
    }

    /// 零尺寸矩形返回 `None` 而不是 panic（绘制路径上 panic 会让面板白屏）。
    #[test]
    fn zero_sized_rect_yields_no_path() {
        let rect = SelRect {
            x: 0,
            y: 0,
            w: 0,
            h: 20,
        };
        assert!(round_rect_path(rect, 8.0).is_none());
        let rect = SelRect {
            x: 0,
            y: 0,
            w: 40,
            h: 0,
        };
        assert!(round_rect_path(rect, 8.0).is_none());
    }

    /// 1px 走原实现，不应 panic；2px / 3px 走同心多圈，也不应 panic。
    #[test]
    fn stroke_rounds_do_not_panic() {
        for width in [0.6f32, 1.0, 1.4, 2.0, 3.0] {
            let mut pm = tiny_skia::Pixmap::new(60, 60).expect("pm");
            let rect = SelRect {
                x: 10,
                y: 10,
                w: 40,
                h: 40,
            };
            stroke_rounded(&mut pm, rect, 8.0, [0, 0, 0, 255], width);
        }
    }
}

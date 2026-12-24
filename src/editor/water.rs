// SPDX-License-Identifier: GPL-3.0-only
//! 水印几何（EDT-23）：本地框、绕中心旋转、45° 平铺阵列的尺寸与间距。
//! 纯几何运算，不依赖渲染层；文字量测与栅格化在 `render::watermark`。
//!
//! 坐标约定：`a` / `b` 是**未旋转**的本地对角点，`angle` 为绕框中心的顺时针弧度。
//! 选中框、八向手柄、命中测试都在本地坐标里做（逆旋转鼠标点），
//! 只有脏区与绘制裁剪需要旋转后的 AABB（`rotated_bounds`）。

use super::{Bounds, Point};
use std::sync::Arc;

/// 水印内容（EDT-23）：文字或图片。**用 `Arc` 包住**，撤销快照克隆列表时不深拷贝内容。
#[derive(Clone, Debug, PartialEq)]
pub enum WaterContent {
    /// 文字水印：内容 + 字体族（粗斜体跟文本工具共用一套语义）。
    /// 字号**不存**——由框高决定（`TEXT_BOX_RATIO`），超宽再按比例缩。
    Text {
        text: Arc<str>,
        font_family: Arc<str>,
        bold: bool,
        italic: bool,
    },
    /// 图片水印：**只记路径**，像素由 `render::image_asset` 按需解码并进程内缓存。
    /// 文件被移走 / 删掉时静默不画（对象保留，可重新选图）。
    Image { path: Arc<str> },
}

/// 默认透明度（40%）：能看出是水印、又不抢主体。
pub const DEFAULT_ALPHA: f32 = 0.4;
/// 透明度范围（5% ~ 100%）：再低就完全看不见了，不如删掉对象。
pub const ALPHA_RANGE: (f32, f32) = (0.05, 1.0);
/// 滚轮每格变化量。
pub const ALPHA_STEP: f32 = 0.05;
/// 平铺固定角度（45°）：平铺忽略对象自身角度（ADR 0051）。
pub const TILE_ANGLE: f32 = std::f32::consts::FRAC_PI_4;
/// 平铺间距系数（默认）：相邻内容中心之间的距离 = 内容尺寸 × 它。
/// 1.25 = 块与块之间留 1/4 块的呼吸位；再大就从「铺满」变成「零星几块」（用户反馈）。
/// 实际用值存在对象上（`Kind::Watermark::gap`），这里只是默认值与取值范围。
pub const TILE_GAP: f32 = 1.25;
/// 间距可调范围：1.0 会紧贴在一起（斜排文字会粘成一片），3.0 已经很疏。
pub const TILE_GAP_RANGE: (f32, f32) = (1.0, 3.0);
/// 平铺行数：框高被均分成这么多行，内容高度 = 框高 / 它。**这是 1.0 字号系数的基准**。
pub const TILE_ROWS: f32 = 5.0;
/// 字号系数默认值（= 每片 5 行）。
pub const DEFAULT_TUNE: f32 = 1.0;
/// 字号系数可调范围：低于 0.1 字已经小到看不清、高于 2.5 一个块就盖满整个框。
/// 下限从 0.4 降到 0.1 是用户反馈「最小字号还是很大」：平铺字号 = 框高/5×0.8×系数，
/// 4K 全屏框在 0.4 时是 138px，根本没法当「底纹」用。
pub const TUNE_RANGE: (f32, f32) = (0.1, 2.5);
/// 滚轮的字号步进（相对值，单个与平铺共用）：用户要求**无级**，不再按「一片排几行」跳档。
pub const TUNE_STEP: f32 = 0.05;
/// 平铺内容的**最小字号 / 最小图片高度**（物理像素）：框很小时按比例算出来只有几像素，
/// 会糊成一团黑，宁可少铺几行也要看得清。
pub const TILE_MIN_SIZE: f32 = 14.0;
/// 单个水印的文字字号相对框高的比例（框即尺寸：拖高框字就变大）。
pub const TEXT_BOX_RATIO: f32 = 0.8;
/// 旋转手柄**中心**离框顶边的距离（基准像素，绘制侧按 `Ui` 缩放）。
/// 不画引出线，所以这个值要小到一眼看得出「它属于这个框」（手柄半径 `ROTATE_GRIP_RADIUS`）。
pub const ROTATE_GRIP_BASE: f32 = 14.0;
/// 角度吸附粒度（`Shift`）：15° 的整数倍。
pub const ANGLE_SNAP: f32 = std::f32::consts::PI / 12.0;

/// 自动水印预设的四角、常量与滚轮步进在 `super::water_corner`（issue #313），这里保持原路径导出。
pub use super::water_corner::{
    CORNER_FONT_RATIO, CORNER_FONT_RATIO_MAX, CORNER_FONT_RATIO_MIN, CORNER_MARGIN_RATIO, CORNER_MIN_FONT,
    CORNER_PAD_X, CORNER_PAD_Y, CORNER_RADIUS, WaterCorner, step_corner_ratio,
};

/// 水印内容类型（EDT-23）：工具栏第二行两个切换格子。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum WaterKind {
    /// 文字水印（默认）：截图时直接打字，框即尺寸。
    #[default]
    Text,
    /// 图片水印：选本地 PNG / JPG / WebP 文件。
    Image,
}

/// 本地矩形（`a` / `b` 顺序无关）。
pub fn local_rect(a: Point, b: Point) -> (f32, f32, f32, f32) {
    (a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
}

/// 框中心（旋转中心）。
pub fn center(a: Point, b: Point) -> Point {
    Point::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5)
}

/// 新建水印时的默认内容角度：单个水平（0°），平铺斜排（45°）。
/// 之后由旋转手柄改（平铺也支持，见 ADR 0051 修订）。
pub fn default_angle(tile: bool) -> f32 {
    if tile { TILE_ANGLE } else { 0.0 }
}

/// **框**（命中 / 手柄 / 缩放 / 脏区）的角度。
/// 平铺时框始终水平——它是「铺一片的区域」，不是斜放的矩形；
/// 把 45° 也施加到框上会让用户拖出一个斜框、手柄也跟着转，而平铺根本不提供旋转。
pub fn frame_angle(angle: f32, tile: bool) -> f32 {
    if tile { 0.0 } else { angle }
}

/// 水印滚轮（单个与平铺同一套）：按比例步进并夹在 `TUNE_RANGE` 内。
/// **平铺也不再跳档**：用户反馈「一片排几行」的档位太粗，要求字号无级可调。
pub fn step_tune(tune: f32, up: bool, ctrl: bool) -> f32 {
    let step = TUNE_STEP * if ctrl { 3.0 } else { 1.0 };
    let k = if up { 1.0 + step } else { 1.0 / (1.0 + step) };
    (tune * k).clamp(TUNE_RANGE.0, TUNE_RANGE.1)
}

/// 间距的夹紧。
pub fn clamp_gap(gap: f32) -> f32 {
    gap.clamp(TILE_GAP_RANGE.0, TILE_GAP_RANGE.1)
}

/// 把框整体平移回 `area`（x, y, w, h）内，只平移不缩放。
/// 放大字号的框很容易顶出选区、跑到暗化区里，文字跟着走就更难认了。
pub fn clamp_box(a: Point, b: Point, area: (f32, f32, f32, f32)) -> (Point, Point) {
    let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
    let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
    let (ax, ay, aw, ah) = area;
    let (ar, ab) = (ax + aw, ay + ah);
    let dx = if x0 < ax {
        ax - x0
    } else if x1 > ar {
        ar - x1
    } else {
        0.0
    };
    let dy = if y0 < ay {
        ay - y0
    } else if y1 > ab {
        ab - y1
    } else {
        0.0
    };
    (Point::new(a.x + dx, a.y + dy), Point::new(b.x + dx, b.y + dy))
}

/// 单个水印框绕中心等比缩放 10%（滚轮与第二行字号 −/+ 共用）。
/// 小于 12px 边长时返回 `None`（再缩就只剩一个点）。
pub fn scale_box(a: Point, b: Point, up: bool) -> Option<(Point, Point)> {
    let k = if up { 1.1 } else { 1.0 / 1.1 };
    let c = center(a, b);
    let s = |p: Point| Point::new(c.x + (p.x - c.x) * k, c.y + (p.y - c.y) * k);
    let (na, nb) = (s(a), s(b));
    if (nb.x - na.x).abs() < 12.0 || (nb.y - na.y).abs() < 12.0 {
        return None;
    }
    Some((na, nb))
}

/// 绕 `c` 旋转 `angle` 弧度（顺时针，y 轴向下）。
pub fn rotate_about(p: Point, c: Point, angle: f32) -> Point {
    let (s, k) = angle.sin_cos();
    let (dx, dy) = (p.x - c.x, p.y - c.y);
    Point::new(c.x + dx * k - dy * s, c.y + dx * s + dy * k)
}

/// 逆旋转（世界坐标 → 本地坐标）。
pub fn unrotate_about(p: Point, c: Point, angle: f32) -> Point {
    rotate_about(p, c, -angle)
}

/// 旋转后矩形的四个角（顺序：左上、右上、右下、左下，均在本地角上再旋转）。
pub fn corner_points(a: Point, b: Point, angle: f32) -> [Point; 4] {
    let (x0, y0, x1, y1) = local_rect(a, b);
    let c = center(a, b);
    [
        rotate_about(Point::new(x0, y0), c, angle),
        rotate_about(Point::new(x1, y0), c, angle),
        rotate_about(Point::new(x1, y1), c, angle),
        rotate_about(Point::new(x0, y1), c, angle),
    ]
}

/// 旋转后的轴对齐包围盒（脏区与绘制裁剪用），外扩 1px 保证包含描边。
pub fn rotated_bounds(a: Point, b: Point, angle: f32) -> Bounds {
    let pts = corner_points(a, b, angle);
    let mut x0 = f32::INFINITY;
    let mut y0 = f32::INFINITY;
    let mut x1 = f32::NEG_INFINITY;
    let mut y1 = f32::NEG_INFINITY;
    for p in pts {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    Bounds {
        x0: x0 - 1.0,
        y0: y0 - 1.0,
        x1: x1 + 1.0,
        y1: y1 + 1.0,
    }
}

/// 角度归一到 `[0, 2π)`。
pub fn normalize_angle(angle: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let mut a = angle % tau;
    if a < 0.0 {
        a += tau;
    }
    a
}

/// `Shift` 角度吸附：最近的 15° 整数倍。
pub fn snap_angle(angle: f32) -> f32 {
    let a = normalize_angle(angle);
    normalize_angle((a / ANGLE_SNAP).round() * ANGLE_SNAP)
}

/// 拖框时图片水印保持原图宽高比：把鼠标对角点 `end` 收成与 `a` 构成 `aspect`（宽 / 高）的矩形。
/// `aspect` 为 `None`（图片不可用）时原样返回，退回自由拉伸。
pub fn fit_aspect(a: Point, end: Point, aspect: Option<f32>) -> Point {
    let Some(aspect) = aspect.filter(|a| *a > 1e-3) else {
        return end;
    };
    let (dx, dy) = (end.x - a.x, end.y - a.y);
    if dx.abs() < 1e-3 || dy.abs() < 1e-3 {
        return end;
    }
    // 取「能完整放下该比例」的那条边：宽 / 高谁先到界就用谁
    let (w, h) = (dx.abs(), dy.abs());
    let (fw, fh) = if w / h > aspect {
        (h * aspect, h)
    } else {
        (w, w / aspect)
    };
    Point::new(a.x + fw * dx.signum(), a.y + fh * dy.signum())
}

/// 平铺水印的框：**直接取整个截图选区**（用户反馈：既然选了平铺，就该铺满框选区域）。
/// 之后仍可拖手柄改小 / 平移，行为与单个水印完全一致。
pub fn tile_box(sel: Option<(i32, i32, i32, i32)>) -> (Point, Point) {
    match sel {
        Some((x, y, w, h)) => (
            Point::new(x as f32, y as f32),
            Point::new((x + w) as f32, (y + h) as f32),
        ),
        // 没有选区（理论上进不来）时给一个能看见的兜底框
        None => (Point::new(0.0, 0.0), Point::new(320.0, 160.0)),
    }
}

/// 单击（未拖动）时的默认水印框：选区宽度的 1/4、按比例居中在按下点附近。
/// 没有选区时给一个 120 × 60 的兜底框。
pub fn default_box(dir: Point, sel: Option<(i32, i32, i32, i32)>) -> (Point, Point) {
    let (w, h) = match sel {
        Some((_, _, sw, sh)) => {
            let w = (sw as f32 * 0.25).max(40.0);
            (w, (sh as f32 * 0.12).clamp(24.0, 120.0))
        }
        None => (120.0, 60.0),
    };
    // 以按下点为中心，并把整框夹回选区内
    let (mut x0, mut y0) = (dir.x - w * 0.5, dir.y - h * 0.5);
    let (mut x1, mut y1) = (x0 + w, y0 + h);
    if let Some((sx, sy, sw, sh)) = sel {
        let (rx1, ry1) = (sx as f32 + sw as f32, sy as f32 + sh as f32);
        let dx = if x0 < sx as f32 {
            sx as f32 - x0
        } else if x1 > rx1 {
            rx1 - x1
        } else {
            0.0
        };
        let dy = if y0 < sy as f32 {
            sy as f32 - y0
        } else if y1 > ry1 {
            ry1 - y1
        } else {
            0.0
        };
        x0 += dx;
        x1 += dx;
        y0 += dy;
        y1 += dy;
    }
    (Point::new(x0, y0), Point::new(x1, y1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    /// 单个水印框绕中心等比缩放 10%（滚轮与字号 −/+ 共用）：12px 边长是下限。
    #[test]
    fn scale_box_keeps_center_and_stops_at_minimum() {
        let (a, b) = (Point::new(100.0, 100.0), Point::new(300.0, 200.0));
        let (na, nb) = scale_box(a, b, true).expect("应能放大");
        assert!((nb.x - na.x - 220.0).abs() < 0.1, "宽度 ×1.1：{na:?} {nb:?}");
        assert!((nb.y - na.y - 110.0).abs() < 0.1, "高度 ×1.1");
        assert!(((na.x + nb.x) * 0.5 - 200.0).abs() < 0.1, "中心不应变");
        assert!(((na.y + nb.y) * 0.5 - 150.0).abs() < 0.1, "中心不应变");
        assert!(
            scale_box(Point::new(0.0, 0.0), Point::new(20.0, 10.0), false).is_none(),
            "已到最小尺寸应拒绝"
        );
    }

    /// 把框整体平移回 `area`（x, y, w, h）内，只平移不缩放：放大字号时容易顶出选区。
    #[test]
    fn clamp_box_keeps_the_box_inside_area() {
        let (a, b) = clamp_box(
            Point::new(-50.0, 10.0),
            Point::new(50.0, 90.0),
            (0.0, 0.0, 200.0, 100.0),
        );
        assert!(a.x >= 0.0 && a.x < b.x, "应右移到选区左边：{a:?} {b:?}");
        // 本来就在里面：不动
        let p = Point::new(10.0, 10.0);
        let q = Point::new(30.0, 30.0);
        let (na, nb) = clamp_box(p, q, (0.0, 0.0, 200.0, 100.0));
        assert!(na == p && nb == q);
    }

    /// 旋转 90° 后包围盒应交换宽高（旋转后 AABB 供脏区使用）。
    #[test]
    fn rotated_bounds_swaps_extent_at_right_angle() {
        let (a, b) = (Point::new(0.0, 0.0), Point::new(100.0, 20.0));
        let b0 = rotated_bounds(a, b, 0.0);
        assert!(close(b0.x1 - b0.x0, 102.0) && close(b0.y1 - b0.y0, 22.0), "{b0:?}");
        let b90 = rotated_bounds(a, b, std::f32::consts::FRAC_PI_2);
        assert!(close(b90.x1 - b90.x0, 22.0) && close(b90.y1 - b90.y0, 102.0), "{b90:?}");
    }

    /// 逆旋转是旋转的逆运算：命中测试靠它把鼠标点转回本地坐标。
    #[test]
    fn unrotate_recovers_local_point() {
        let c = Point::new(50.0, 50.0);
        let p = Point::new(90.0, 50.0);
        let r = rotate_about(p, c, 0.7);
        let back = unrotate_about(r, c, 0.7);
        assert!(close(back.x, p.x) && close(back.y, p.y), "{back:?}");
    }

    /// Shift 吸附到 15° 整数倍，且归一化到 [0, 2π)。
    #[test]
    fn snap_angle_rounds_to_fifteen_degrees() {
        assert!(close(snap_angle(0.05), 0.0));
        assert!(close(snap_angle(0.3), ANGLE_SNAP));
        assert!(close(snap_angle(-0.2), std::f32::consts::TAU - ANGLE_SNAP));
        // 平铺固定 45°，与对象角度无关
        assert!(close(default_angle(true), TILE_ANGLE));
        assert!(close(default_angle(false), 0.0));
    }

    /// 图片保比例：拖成宽扁形状时按高算宽，不允许压扁。
    #[test]
    fn fit_aspect_keeps_wide_image_proportion() {
        let a = Point::new(0.0, 0.0);
        // 原图 2:1，拖到 100×100 → 应得 100×50
        let end = fit_aspect(a, Point::new(100.0, 100.0), Some(2.0));
        assert!(close(end.x, 100.0) && close(end.y, 50.0), "{end:?}");
        // 拖到 100×20（比原图更扁）→ 应得 40×20
        let end = fit_aspect(a, Point::new(100.0, 20.0), Some(2.0));
        assert!(close(end.x, 40.0) && close(end.y, 20.0), "{end:?}");
        // 没有图片可用时退回自由拉伸
        let free = fit_aspect(a, Point::new(100.0, 20.0), None);
        assert!(close(free.x, 100.0) && close(free.y, 20.0));
    }

    /// 平铺的框就是整个选区：拖不拖都一样，且正好贴着选区四条边。
    #[test]
    fn tile_box_covers_whole_selection() {
        let (a, b) = tile_box(Some((120, 80, 900, 500)));
        assert!(close(a.x, 120.0) && close(a.y, 80.0), "{a:?}");
        assert!(close(b.x, 1020.0) && close(b.y, 580.0), "{b:?}");
        // 无选区时给兜底尺寸，不 panic
        let (a3, b3) = tile_box(None);
        assert!(close(b3.x - a3.x, 320.0) && close(b3.y - a3.y, 160.0));
    }

    /// 单击默认框：宽约选区 1/4，且整框夹在选区内。
    #[test]
    fn default_box_fits_inside_selection() {
        let (a, b) = default_box(Point::new(100.0, 100.0), Some((0, 0, 400, 300)));
        assert!(close(b.x - a.x, 100.0), "默认宽度应为选区 1/4：{a:?} {b:?}");
        assert!(a.x >= 0.0 && a.y >= 0.0 && b.x <= 400.0 && b.y <= 300.0);
        // 贴边按下时整框被推回选区内，尺寸不变
        let (a2, b2) = default_box(Point::new(2.0, 2.0), Some((0, 0, 400, 300)));
        assert!(close(b2.x - a2.x, 100.0) && a2.x >= 0.0 && a2.y >= 0.0, "{a2:?} {b2:?}");
        // 没有选区时给兜底尺寸，不应 panic
        let (a3, b3) = default_box(Point::new(0.0, 0.0), None);
        assert!(close(b3.x - a3.x, 120.0));
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! 角落自动水印（issue #313）的常量、四角枚举与滚轮步进：
//! 从 `water` 拆出（那边是 EDT-23 水印工具模型），控制单文件 300 行上限。

/// 自动水印预设的四个角落（issue #313）：决定水印贴在哪一角、往哪边对齐。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WaterCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl WaterCorner {
    /// 四角固定顺序（设置页输入框与创建顺序共用）。
    pub const ALL: [WaterCorner; 4] = [
        WaterCorner::TopLeft,
        WaterCorner::TopRight,
        WaterCorner::BottomLeft,
        WaterCorner::BottomRight,
    ];

    pub fn is_left(self) -> bool {
        matches!(self, WaterCorner::TopLeft | WaterCorner::BottomLeft)
    }

    pub fn is_top(self) -> bool {
        matches!(self, WaterCorner::TopLeft | WaterCorner::TopRight)
    }
}

/// 角落水印的字号按图幅短边比例算（issue #313）：默认短边 2.5%，最小 12px。
pub const CORNER_FONT_RATIO: f32 = 0.025;
/// 字号比例可调范围（鼠标悬停在自动水印上滚轮）：1%–6%，越界夹取。
pub const CORNER_FONT_RATIO_MIN: f32 = 0.010;
pub const CORNER_FONT_RATIO_MAX: f32 = 0.060;
/// 滚轮每格调整的字号比例（Ctrl 3 倍）：0.25%。
pub const CORNER_FONT_RATIO_STEP: f32 = 0.0025;
/// 角落水印距图边的边距：短边 1.5%。
pub const CORNER_MARGIN_RATIO: f32 = 0.015;
/// 角落水印的最小字号（物理像素）：再小就糊成一团，过长时先缩到这里再换行。
pub const CORNER_MIN_FONT: f32 = 12.0;
/// 文字与黑底之间的内边距（相对字号）：左右 0.4em、上下 0.25em。
pub const CORNER_PAD_X: f32 = 0.4;
pub const CORNER_PAD_Y: f32 = 0.25;
/// 黑底圆角半径（相对字号）。
pub const CORNER_RADIUS: f32 = 0.3;

/// 角落水印字号比例的滚轮步进（向上放大 / 向下缩小，`Ctrl` 3 倍），夹在 1%–6%。
pub fn step_corner_ratio(cur: f32, up: bool, ctrl: bool) -> f32 {
    let d = CORNER_FONT_RATIO_STEP * if ctrl { 3.0 } else { 1.0 } * if up { 1.0 } else { -1.0 };
    (cur + d).clamp(CORNER_FONT_RATIO_MIN, CORNER_FONT_RATIO_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_clamps_to_ratio_range() {
        assert!((step_corner_ratio(0.025, true, false) - 0.0275).abs() < 1e-6);
        assert!((step_corner_ratio(0.025, true, true) - 0.0325).abs() < 1e-6);
        assert_eq!(
            step_corner_ratio(CORNER_FONT_RATIO_MAX, true, true),
            CORNER_FONT_RATIO_MAX
        );
        assert_eq!(
            step_corner_ratio(CORNER_FONT_RATIO_MIN, false, true),
            CORNER_FONT_RATIO_MIN
        );
    }
}

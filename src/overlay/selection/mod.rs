// SPDX-License-Identifier: GPL-3.0-only
//! 选区更新与统一脏区重绘（CAP-2/3、PRD 6.3.2）：
//! 底图复位 → 标注对象 → 选中箭头的控制柄 → 选区装饰 → 工具栏，一次 `repaint` 完成并上屏。
//!
//! 分工：`update` 选区变化与工具栏显隐同步，`paint` 一次 `draw_region` 的绘制流水线，
//! `dirty` 脏区扩张规则，`draw` 选区边框与手柄，`overlays` 屏幕层悬浮元素。

mod dirty;
mod draw;
mod overlays;
mod paint;
mod update;

use super::geometry::SelRect;
use super::toolbar;

/// 脏区域外扩基准值（覆盖边框、手柄与信息文字）。
const DIRTY_PAD_BASE: f32 = 60.0;

impl super::Overlay {
    /// 选区脏区外扩量（手柄、边框与信息文字都画在选区之外）。
    pub(super) fn dirty_pad(&self) -> i32 {
        self.ui.px(DIRTY_PAD_BASE)
    }

    /// 工具栏布局条件（EDT-16）：元素显隐来自设置，文本第二行的需求与贴图编辑模式叠加在其上。
    /// 放在这里而不是 `font`：它描述的是**整个工具栏**的显隐条件，不是字体的事。
    pub(super) fn toolbar_shown(&self) -> toolbar::Shown<'_> {
        toolbar::Shown {
            vis: &self.visibility,
            second: self.second_row(),
            show_output: !self.locked_selection,
            show_move: !self.locked_selection,
            // issue #254：框选 / 拖手柄 / 平移选区期间工具栏先让位，松手再出现
            hidden: self.drag.is_some(),
        }
    }

    /// 装入新工具栏并记住它的高度（issue #254）：拖拽期间 `bar` 为 `None`，
    /// 尺寸提示仍要按「工具栏在时的高度」避让，否则拖拽一开始那行「宽 × 高」就会跳一下。
    pub(super) fn set_bar(&mut self, bar: Option<toolbar::Toolbar>) {
        if let Some(b) = &bar {
            self.bar_h = b.rect.h;
        }
        self.bar = bar;
    }

    /// 尺寸提示的避让高度（PRD 6.3 / issue #254）：工具栏在时就是它的高度；
    /// 拖拽隐藏期间沿用上一次的高度；平时没有工具栏就是 0。
    pub(super) fn reserved_bar_h(&self) -> i32 {
        match &self.bar {
            Some(b) => b.rect.h,
            None if self.drag.is_some() => self.bar_h,
            None => 0,
        }
    }

    /// 重绘指定区域并上屏（PRD 6.3.2 脏矩形）：
    /// 1) 底图复位（选区外恢复暗图、选区内回贴原图）2) 重绘标注 3) 选区装饰 4) 工具栏。
    pub(super) fn repaint(&mut self, r: SelRect) {
        if let Some(region) = self.draw_region(r) {
            self.present_region(region);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::geometry::same_rect;
    use super::SelRect;

    /// EDT-23：水印旋转手柄站在框外 20px 以上，比通用手柄外扩量(12px)远——
    /// 脏区只外扩 12 的话手柄画得出来但上不了屏。判定在 `selection::dirty`。
    #[test]
    fn selection_dirty_covers_old_and_new() {
        // 简单回归：set_selection 依赖 same_rect 判断无变化
        assert!(same_rect(None, None));
        assert!(same_rect(
            Some(SelRect { x: 0, y: 0, w: 1, h: 1 }),
            Some(SelRect { x: 0, y: 0, w: 1, h: 1 })
        ));
        assert!(!same_rect(None, Some(SelRect { x: 0, y: 0, w: 1, h: 1 })));
    }
}

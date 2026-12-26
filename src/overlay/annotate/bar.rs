// SPDX-License-Identifier: GPL-3.0-only
//! 工具栏状态快照（EDT-7 / EDT-16 / EDT-19 / EDT-20 / EDT-23）：把 `Overlay` 的运行时状态
//! 折算成 `toolbar::State`，绘制与动作副作用共用同一套可用性判据。
//! 从 `annotate` 拆出，让该文件守在单文件 300 行硬限内。

use super::super::toolbar;
use super::style::{fill_enabled_for, gradient_enabled_for, line_enabled_for};

impl super::super::Overlay {
    pub(in crate::overlay) fn bar_state(&self) -> toolbar::State {
        let (font_family, font_size, bold, italic, stroke) = self.font_state();
        let tool = self.mode.tool();
        // EDT-23：水印滑杆 / 分段按钮显示的是**目标对象**的值（选中水印时以它为准）
        let (water_kind, water_tile, water_alpha, water_gap) = self.water_row();
        toolbar::State {
            tool,
            color: self.color_index,
            colors: self.colors,
            gradient: self.gradient,
            gradient_enabled: gradient_enabled_for(tool, self.selected_object()),
            filled: self.filled,
            fill_enabled: fill_enabled_for(tool, self.selected_object()),
            line_style: self.line_style,
            line_enabled: line_enabled_for(tool, self.selected_object(), self.filled),
            line_open: self.line_menu.is_some(),
            can_undo: self.doc.can_undo(),
            can_redo: self.doc.can_redo(),
            font_family,
            bold,
            italic,
            stroke,
            font_size,
            font_open: self.font_list.is_some(),
            hover: self.tip.hover_button(),
            badge_mark: self.badge_mark,
            badge_open: self.badge_menu.is_some(),
            // EDT-23：第二行行型与水印状态（第二行绘制 / 高亮都读它）
            second: self.second_row(),
            water_kind,
            water_tile,
            water_alpha,
            water_gap,
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! 当前颜色 / 样式 / 渐变推进（EDT-7 / EDT-18 / EDT-19）：工具栏动作与草稿提交共用。
//! 从 `annotate` 拆出，让该文件守在单文件 300 行硬限内。

use crate::editor::Style;

impl super::super::Overlay {
    /// 推进到下一套渐变（EDT-19）：**落笔成对象**与**切换工具**都调用它。
    /// 用「基准 + 计数」生成，不拿上一套终点当起点（否则经 u8 往返逐套漂、步长越走越小）。
    pub(in crate::overlay) fn advance_gradient(&mut self) {
        self.gradient_count = self.gradient_count.wrapping_add(1);
        self.gradient = crate::editor::Gradient::nth(self.gradient_base, self.gradient_count);
    }

    /// 当前标注色（EDT-7）：渐变色块时用渐变中点作代表色（取色面板 / 提示 / 徽标对比度）。
    pub(in crate::overlay) fn current_color(&self) -> [u8; 4] {
        if self.color_index >= crate::editor::GRADIENT_SWATCH {
            self.gradient.representative()
        } else {
            self.colors[self.color_index]
        }
    }

    /// 当前样式（EDT-7：颜色 + 连续线宽；EDT-18：线型；EDT-19：渐变）。
    /// 渐变的**推进不在这里**：只在草稿真的提交成对象时推进（见 `commit_draft`），
    /// 否则「点一下只选中对象」也会白吐一套（ADR 0023 的退化丢弃）。
    pub(in crate::overlay) fn current_style(&self) -> Style {
        let style = Style::new(self.current_color(), self.line_width).with_line(self.line_style);
        if self.color_index >= crate::editor::GRADIENT_SWATCH {
            style.with_gradient(self.gradient)
        } else {
            style
        }
    }
}

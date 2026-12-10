// SPDX-License-Identifier: GPL-3.0-only
//! 工具 / 模式切换（M3、ADR 0036、ADR 0040、ADR 0019）：按键映射与模式切换入口。

use crate::overlay::toolbar;

impl crate::overlay::Overlay {
    /// 按下键对应的标注工具（工具切换键配置，M3）。
    pub(in crate::overlay) fn tool_by_key(&self, vk: u32) -> Option<crate::editor::Tool> {
        let k = &self.tool_keys;
        if vk == k.rect {
            Some(crate::editor::Tool::Rect)
        } else if vk == k.arrow {
            Some(crate::editor::Tool::Arrow)
        } else if vk == k.text {
            Some(crate::editor::Tool::Text)
        } else if vk == k.blur {
            Some(crate::editor::Tool::Blur)
        } else if vk == k.highlight {
            Some(crate::editor::Tool::Highlight)
        } else if vk == k.glow {
            Some(crate::editor::Tool::Glow)
        } else if vk == k.number {
            Some(crate::editor::Tool::Number)
        } else if vk == k.line {
            Some(crate::editor::Tool::Line)
        } else if vk == k.ellipse {
            Some(crate::editor::Tool::Ellipse)
        } else if vk == k.freehand {
            Some(crate::editor::Tool::Freehand)
        } else if vk == k.watermark {
            Some(crate::editor::Tool::Watermark)
        } else {
            None
        }
    }

    /// 鼠标键 / 仅在松键才发现的功能键（ADR 0019、#67）：落到长截图键或工具切换键时执行。
    /// 覆盖层的 PrtScn（只有 WM_KEYUP）与中键/侧键（只有鼠标消息）共用。
    pub(in crate::overlay) fn on_aux_key(&mut self, vk: u32) {
        // 贴图编辑模式（ADR 0028）：输出组（贴图 / 长截图）不适用；工具切换仍生效
        let outputs = !self.locked_selection;
        if outputs && vk == self.pin_key {
            self.on_pin(); // PIN-1：贴选区
        } else if outputs && vk == self.longshot_key {
            self.on_longshot();
        } else if outputs && vk == self.fullscreen_key {
            // ADR 0040：F 全屏（鼠标键 / PrtScn 绑上去时也走这里）
            self.on_select_fullscreen();
        } else if outputs && vk == self.last_area_key {
            self.on_select_last_area();
        } else if let Some(m) = self.mode_by_key(vk) {
            self.switch_mode(m);
        }
    }

    /// 切换交互模式（工具栏动作统一入口，使其重绘）。
    pub(in crate::overlay) fn switch_mode(&mut self, m: crate::editor::Mode) {
        let action = match m {
            crate::editor::Mode::Move => toolbar::Action::Move,
            crate::editor::Mode::Draw(t) => toolbar::Action::Tool(t),
        };
        self.apply_action(action);
    }

    /// 按下键对应的交互模式（移动键 / 工具切换键，ADR 0036）。
    /// 移动键优先匹配：它是「回到指针」，不应被工具键抢走。
    pub(in crate::overlay) fn mode_by_key(&self, vk: u32) -> Option<crate::editor::Mode> {
        if vk == self.tool_keys.move_key {
            return Some(crate::editor::Mode::Move);
        }
        self.tool_by_key(vk).map(crate::editor::Mode::Draw)
    }
}

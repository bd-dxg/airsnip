// SPDX-License-Identifier: GPL-3.0-only
//! 左键松开与双击（EDT-3/4、M3、CAP-6、ADR 0036）：结束拖动 / 提交草稿 / 确认选区，
//! 以及双击对象编辑、双击色块改色、双击选区空白完成截图。

use crate::overlay::interaction::Phase;

impl crate::overlay::Overlay {
    pub(in crate::overlay) fn on_lbutton_up(&mut self) {
        // 取色面板取样结束（EDT-7，issue #73）：提交并消费
        if self.on_color_panel_up() {
            return;
        }
        // 水印滑杆松手（EDT-23）：归档为一步撤销
        if self.end_water_slider() {
            return;
        }
        // 窗口吸附（CAP-6 / ADR 0037）：无位移松手 → 整窗作选区，直接进标注流程。
        // `down_started_draw` 一并置位：双击窗口就等于「双击选区空白」的完成动作（默认复制）。
        if let Some(p) = self.snap.pending.take() {
            // 候选本身不单独重绘：随后 `set_selection` 会把候选矩形整块重画成选区。
            let (_, window) = self.snap.clear();
            self.down_started_draw = true;
            self.set_selected(None);
            self.phase = Phase::Adjusting;
            // 窗口吸附单击是用户自己确定的选区：计入「上次区域」（ADR 0040）
            self.remember_selection(p.rect);
            self.set_selection(Some(p.rect));
            // 窗口吸附单击 = 选区确认：贴自动水印（issue #313）
            self.seed_corner_watermarks();
            // 但**窗口**那一块（半亮区）没有装饰、也不在选区脏区里（ADR 0039 三档亮度）：
            // 选区内已回贴原图，选区外要回到暗图，否则标题栏 / 状态栏会一直是半亮。
            self.repaint_snap(None, None, [window, None], true);
            return;
        }
        // 对象内部「单击」（未拖出阈值）：退化为选中，不画任何东西（ADR 0023 §3）
        if let Some(p) = self.pending_click.take() {
            self.set_selected(Some(p.index));
            return;
        }
        // Ctrl 按下后没拖出阈值就松手：普通单击选中原对象，不产生副本（ADR 0062）
        if let Some(p) = self.pending_copy.take() {
            self.set_selected(Some(p.index));
            return;
        }
        // 结束对象拖动（EDT-7）：无位移视为单击（仅选中），不进撤销栈
        if self.obj_drag.is_some() {
            self.end_obj_drag();
            return;
        }
        // 结束控制柄拖动（EDT-3）
        if self.ctrl_drag.is_some() {
            self.end_control_drag();
            return;
        }
        // 结束绘制：过短视为误触，丢弃；提交后进入撤销栈
        if self.draft.is_some() {
            self.commit_draft();
            return;
        }
        self.drag = None;
        let new = match self.selection {
            Some(sel) if sel.w < 2 || sel.h < 2 => None, // 误触，放弃
            other => {
                if let Some(sel) = other {
                    self.phase = Phase::Adjusting;
                    // 手框 / 移动 / 手柄缩放松手：用户自己确定的选区，计入「上次区域」（ADR 0040）
                    self.remember_selection(sel);
                }
                other
            }
        };
        // issue #254：松手要把工具栏收回来。选区矩形常常与拖拽中最后一帧相同，
        // `set_selection` 会因 `same_rect` 早退，所以这一路必须显式重算一次。
        let unchanged = crate::overlay::geometry::same_rect(self.selection, new);
        self.set_selection(new);
        if unchanged {
            self.sync_toolbar_visibility();
        }
        // 手框松手 = 选区确认：贴自动水印（issue #313）
        self.seed_corner_watermarks();
    }

    /// 双击（EDT-3 / EDT-4 / M3 / ADR 0036）：命中对象 → 编辑文本 / 恢复直线；命中色块 → 改色面板；
    /// 否则选区空白内双击 = 按设置的动作完成（默认复制，可改为贴图）。
    pub(in crate::overlay) fn on_lbutton_dblclick(&mut self, x: i32, y: i32) {
        // 双击也是用户新动作，解除取消待命（OUT-3 / issue #120）
        self.clear_cancel_arm();
        // 双击色块：展开取色面板改写该色块（EDT-7，issue #73 后续）；第一击已选用该色
        if self.on_swatch_dblclick(x, y) {
            return;
        }
        let edited = self
            .hit_object(x, y)
            .map(|i| self.begin_edit_object(i))
            .unwrap_or(false);
        let handled = if edited { true } else { self.reset_curve_at(x, y) };
        if handled {
            return;
        }
        // 双击第一击按在选区内空白处（绘制态起笔 / 移动态开始平移）：
        // 作废可能产生的草稿，并按设置执行双击动作（ADR 0036）。
        if let Some(sel) = self.selection
            && sel.contains(x, y)
            && self.down_started_draw
        {
            self.draft = None;
            match self.double_click {
                // 贴图编辑模式（issue #302）：双击恒为完成（写回贴图），
                // 不跟随「双击动作」设置——那套只对普通截图的复制 / 贴图有意义
                _ if self.locked_selection => self.finish_output(),
                crate::settings::DoubleClickAction::Copy => self.finish_output(),
                crate::settings::DoubleClickAction::Pin => self.on_pin(),
            }
        }
    }
}

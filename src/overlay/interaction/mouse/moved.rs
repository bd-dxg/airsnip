// SPDX-License-Identifier: GPL-3.0-only
//! 鼠标移动（CAP-2、EDT-1/2/3/7）：面板拖动优先，然后是对象拖动 / 草稿 / 选区拉伸。

use crate::overlay::geometry::SelRect;
use crate::overlay::interaction::{Phase, beyond_slop};
use crate::overlay::pick::Handle;

impl crate::overlay::Overlay {
    pub(in crate::overlay) fn on_mouse_move(&mut self, x: i32, y: i32) {
        // 取色面板拖动 / 悬停（EDT-7，issue #73）：覆盖面板期间不改动选区与草稿
        if self.on_color_panel_move(x, y) {
            return;
        }
        // 水印滑杆拖动 / 悬停（EDT-23）：覆盖期间不改动选区与草稿
        if self.drag_water_slider(x) {
            return;
        }
        // 窗口吸附的「候选待定」（CAP-6 / ADR 0037）：拖出阈值就作废候选、
        // 从按下点开始自由框选，然后继续走下面的拖动分支
        self.take_snap_drag(x, y);
        // Shift 约束（EDT-1/EDT-2/EDT-7）：新建与二次编辑共用同一状态
        let shift = crate::overlay::wndproc::shift_down();
        // Ctrl 按下后拖出阈值：克隆副本并跟着鼠标走（ADR 0062）
        if let Some(p) = self.pending_copy {
            if beyond_slop((p.x, p.y), (x, y)) {
                self.pending_copy = None;
                self.begin_copy_drag(p, x, y, shift);
            }
            return;
        }
        // 对象内部按下后拖出阈值：转为绘制新标注（ADR 0023）
        if let Some(p) = self.pending_click {
            if beyond_slop((p.x, p.y), (x, y)) {
                self.pending_click = None;
                self.begin_pending_draw(p, x, y);
            }
            return;
        }
        // 拖动选中对象（EDT-7）
        if self.obj_drag.is_some() {
            self.drag_obj(x, y, shift);
            return;
        }
        // 拖动曲线控制柄（EDT-3）
        if self.ctrl_drag.is_some() {
            self.drag_control(x, y);
            return;
        }
        // 绘制中：草稿终点跟随鼠标（限制在选区内）；Shift 施加正方形/方向约束（EDT-1/EDT-2）
        if self.draft.is_some() {
            self.update_draft(x, y, shift);
            return;
        }
        let Some(drag) = &self.drag else {
            return;
        };
        let (dx, dy) = (x - drag.px, y - drag.py);
        let handle = drag.handle;
        let orig = drag.orig;
        let phase = self.phase;
        let (vw, vh) = (self.display.width() as i32, self.display.height() as i32);
        let max_x = vw.saturating_sub(1);
        let max_y = vh.saturating_sub(1);
        let x = x.clamp(0, max_x);
        let y = y.clamp(0, max_y);

        let new = if phase == Phase::Selecting {
            // 框选阶段：以按下点为锚点拉伸矩形
            SelRect::normalized(orig.x, orig.y, x, y)
        } else {
            match handle {
                Handle::Move => {
                    let lim_x = (max_x - orig.w).max(0);
                    let lim_y = (max_y - orig.h).max(0);
                    SelRect {
                        x: (orig.x + dx).clamp(0, lim_x),
                        y: (orig.y + dy).clamp(0, lim_y),
                        w: orig.w,
                        h: orig.h,
                    }
                }
                // 八向缩放：纯几何换算见 `interaction::resize_selection`（issue #257：角手柄两轴一起动）
                h => super::super::resize_selection(orig, h, x, y),
            }
        };
        // ADR 0036：平移选区时标注跟着一起走（缩放 / 拖动框角不跟随）。
        // 增量取「当前选区 → 新选区」：每帧从按下时的几何重算，不能用 `orig`（否则累加）。
        if phase != Phase::Selecting
            && handle == Handle::Move
            && let Some(cur) = self.selection
        {
            self.doc.translate(new.x - cur.x, new.y - cur.y);
        }
        self.set_selection(Some(new));
    }
}

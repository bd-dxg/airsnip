// SPDX-License-Identifier: GPL-3.0-only
//! 左键按下（CAP-2、EDT-1/2/3/7）：工具栏与各面板优先，然后是命中分发。
//! 窗口吸附（CAP-6 / ADR 0037）的「候选待定」也在本文件。

use crate::overlay::interaction::{Drag, PendingClick, PendingCopy, Phase, beyond_slop};
use crate::overlay::objedit::ObjHandle;
use crate::overlay::pick::{Handle, PickTarget};

impl crate::overlay::Overlay {
    pub(in crate::overlay) fn on_lbutton_down(&mut self, x: i32, y: i32) {
        // 工具栏优先（EDT-7）：点在工具栏上只切换状态，不开始绘制
        let bar = self.bar.clone();
        if let Some(bar) = &bar {
            if crate::overlay::geometry::in_rect(bar.rect, x, y) {
                if let Some(action) = bar.hit(x, y) {
                    // EDT-23：水印滑杆按下即开拖（按当前 x 跳值），不走「点一下生效」的动作分发
                    match Self::slider_of(action) {
                        Some(slider) => self.begin_water_slider(slider, x),
                        None => self.apply_action(action),
                    }
                }
                return;
            }
        }
        // 取色面板（EDT-7，issue #73）：不覆盖工具栏，排在工具栏之后；
        // 命中即取样，点面板之外则收起并退回常规流程
        if self.on_color_panel_down(x, y) {
            return;
        }
        // 线型下拉（EDT-18）：同样不覆盖工具栏；命中项换线型，点面板之外收起并退回常规流程
        if self.on_line_menu_down(x, y) {
            return;
        }
        // 徽标形态下拉（EDT-20）：同上
        if self.on_badge_menu_down(x, y) {
            return;
        }
        // 字体面板（EDT-4）：不覆盖工具栏，故排在工具栏之后；命中行选字体，
        // 点面板之外则收起面板并退回常规流程
        if self.on_font_list_down(x, y) {
            return;
        }
        // 文本输入中：任何左键先提交当前输入（EDT-4），再按常规流程（Text 工具点击空白会开启新输入）
        if self.text_edit.is_some() {
            self.commit_text();
        }
        self.down_started_draw = false;
        let target = self.pick_target(x, y, crate::overlay::wndproc::ctrl_down());
        match target {
            PickTarget::ObjHandle(i, h) => self.begin_obj_drag(i, h, x, y),
            PickTarget::CurveCtrl(index) => self.begin_control_drag(index),
            PickTarget::SelHandle(h) => {
                self.drag = Some(Drag {
                    handle: h,
                    orig: super::sel_of(self.selection),
                    px: x,
                    py: y,
                });
                self.phase = Phase::Adjusting;
                // issue #254：拖手柄期间工具栏让位（按下就隐藏，不等第一帧移动）
                self.sync_toolbar_visibility();
            }
            // 平移整个选区：按住空格拖（CAP-2），或移动态下直接拖选区内空白（ADR 0036）。
            // `down_started_draw` 也在这里置位：双击空白的动作（复制 / 贴图）靠它区分
            // 「双击空白」与「双击对象」，与绘制态的行为一致。
            PickTarget::MoveSelection => {
                self.down_started_draw = true;
                self.drag = Some(Drag {
                    handle: Handle::Move,
                    orig: super::sel_of(self.selection),
                    px: x,
                    py: y,
                });
                self.phase = Phase::Adjusting;
                // issue #254：平移选区期间工具栏让位
                self.sync_toolbar_visibility();
            }
            // Ctrl + 可复制对象（ADR 0062）：先待定，拖出阈值才克隆副本；
            // 无位移松手退化为单击选中原对象，不产生副本。
            PickTarget::ObjCopy(i) => {
                self.pending_copy = Some(PendingCopy { x, y, index: i });
            }
            // 移动对象：无位移的松手退化为单击选中（不进撤销栈）
            PickTarget::ObjBody(i) => self.begin_obj_drag(i, ObjHandle::Move, x, y),
            // 绘制优先（ADR 0023）：对象内部按下不立即建草稿——
            // 聚光灯按下即暗化全选区，按下就建草稿会闪一下；也不在此改选中，
            // 否则按下瞬间旧手柄会跳一下。改选中与起笔都推到“确实要画”之后。
            PickTarget::Inside(i) => {
                // 文本工具是「点击即放置」（EDT-4），不能延迟：否则对象内部永远放不下文字。
                // 序号标记（EDT-12）不在此列：对象内部按下走常规「绘制优先」（ADR 0023），
                // 否则双击改编号时第一次按下会先落下一个多余徽标。
                if self.mode.tool() == Some(crate::editor::Tool::Text) {
                    self.set_selected(None);
                    self.start_draw(x, y);
                } else {
                    self.pending_click = Some(PendingClick { x, y, index: i });
                }
            }
            // 空白处按下就是绘制（含文本工具点击放置）：立即置位，
            // `down_started_draw` 兼作「双击完成截图」的判据（M3）
            PickTarget::InsideEmpty => {
                self.down_started_draw = true;
                self.set_selected(None);
                self.start_draw(x, y);
            }
            // 贴图编辑模式（ADR 0028）：选区锁定，点选区外不改选区
            PickTarget::None if self.locked_selection => {}
            PickTarget::None => {
                // 窗口吸附（CAP-6 / ADR 0037）：光标下已有候选 → 先不建选区，
                // 无位移松手就选中整窗，拖出 `CLICK_SLOP` 再退回自由框选（见 `moved`）
                if self.begin_snap_pending(x, y) {
                    return;
                }
                self.set_selected(None);
                let sel = self.begin_select(x, y);
                self.set_selection(Some(sel));
            }
        }
    }

    /// 窗口吸附（CAP-6 / ADR 0037）：左键按在候选窗口上 → 只记下待定，不立即建选区。
    /// 直接在按下时确认会让「按下即拖」的自由框选无法开始（每按一下就跳成整窗）。
    fn begin_snap_pending(&mut self, x: i32, y: i32) -> bool {
        // 过渡中的候选是插值矩形，必须先落到终点，否则会选中一个中间尺寸（ADR 0039）
        self.snap.finish_anim();
        let Some(rect) = self.snap.candidate else {
            return false;
        };
        if !rect.contains(x, y) {
            return false;
        }
        self.snap.pending = Some(crate::overlay::snap::Pending { x, y, rect });
        true
    }

    /// 开始新的框选（返回初始 1px 选区）。
    pub(super) fn begin_select(&mut self, x: i32, y: i32) -> crate::overlay::geometry::SelRect {
        let sel = crate::overlay::geometry::SelRect { x, y, w: 1, h: 1 };
        self.phase = Phase::Selecting;
        self.drag = Some(Drag {
            handle: Handle::Move,
            orig: sel,
            px: x,
            py: y,
        });
        sel
    }

    /// 对象内部按下后拖出阈值：在按下点起笔，再按当前鼠标位置走一帧草稿（ADR 0023）。
    /// 注意不能设 `down_started_draw`：它兼作「双击选区空白完成截图」的判据，
    /// 在这里置位会让“双击对象”误触发完成截图。
    pub(super) fn begin_pending_draw(&mut self, p: PendingClick, x: i32, y: i32) {
        self.set_selected(None);
        self.start_draw(p.x, p.y);
        self.on_mouse_move(x, y);
    }

    /// 候选待定后拖出阈值：作废候选、从按下点开始自由框选（CAP-6 / ADR 0037）。
    /// 返回是否发生了转换（调用方随后按常规拖动逻辑继续）。
    pub(super) fn take_snap_drag(&mut self, x: i32, y: i32) {
        let Some(p) = self.snap.pending else {
            return;
        };
        if !beyond_slop((p.x, p.y), (x, y)) {
            return;
        }
        self.snap.pending = None;
        // 候选框作废，回贴暗图；随后 1px 选区开始拉伸（与直接按空白处一致）
        self.drop_snap();
        self.set_selected(None);
        let sel = self.begin_select(p.x, p.y);
        self.set_selection(Some(sel));
    }
}

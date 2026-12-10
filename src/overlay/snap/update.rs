// SPDX-License-Identifier: GPL-3.0-only
//! 候选推进（CAP-6 / ADR 0037 / ADR 0039）：鼠标移动时更新候选窗口、脏区计算与清空。

use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::overlay::geometry::{SelRect, expand_rect, text_rect, union_rect};
use crate::overlay::ui::Ui;

use super::hit;

/// 候选的尺寸提示矩形：与选区用同一套避让（`text_rect`），再夹回屏幕内。
/// 最大化窗口的候选贴着屏幕底边，不夹的话提示会画到屏幕外，等于没画。
/// `limit` 为候选所在显示器的工作区（ADR 0056）；`None` 退回整个虚拟屏。
pub(in crate::overlay) fn candidate_text_rect(
    rect: SelRect,
    vw: i32,
    vh: i32,
    ui: Ui,
    limit: Option<SelRect>,
) -> SelRect {
    let mut r = text_rect(rect, vw, vh, 0, ui, limit);
    // 上下各留 2px；屏太小放不下时宁可贴顶（不能给 `clamp` 传反了的上下界）
    let lo = limit.map_or(2, |l| l.y + 2);
    let hi = (limit.map_or(vh, |l| l.y + l.h) - r.h - 2).max(lo);
    r.y = r.y.clamp(lo, hi);
    r
}

impl crate::overlay::Overlay {
    /// 吸附是否生效：开关打开、没有选区（贴图编辑模式的选区从第一帧就锁定）、没在拖框。
    /// `snap` 子模块的几个入口（`update` / `control`）共用这一道门。
    pub(super) fn snap_enabled(&self) -> bool {
        self.window_snap && !self.locked_selection && self.selection.is_none() && self.drag.is_none()
    }

    /// 鼠标移动时更新候选窗口（CAP-6 / ADR 0037）。
    /// 只有候选真的变了才重绘——每次移动都重绘会让 4K 屏掉帧；也不做时间节流，
    /// 免得出现「移过去要等一下才亮」的迟滞。
    pub(in crate::overlay) fn update_snap(&mut self, x: i32, y: i32) {
        self.apply_snap(x, y, true);
    }

    /// 覆盖层**显示前**先把光标下的候选画进 `display`（不上屏，ADR 0037）。
    /// 这样 `UpdateWindow` 的首帧就是「暗化 + 半亮候选」，不会先闪一帧全暗。
    pub(crate) fn prime_snap_at_cursor(&mut self) {
        let mut p = POINT::default();
        if unsafe { GetCursorPos(&mut p) }.is_err() {
            return;
        }
        let (ox, oy) = (self.capture.origin_x, self.capture.origin_y);
        self.apply_snap(p.x - ox, p.y - oy, false);
    }

    /// `present` 为假时只改 `display`、不上屏（供显示前的首帧准备用）。
    fn apply_snap(&mut self, x: i32, y: i32, present: bool) {
        if !self.snap_enabled() {
            if present {
                self.drop_snap();
            }
            return;
        }
        // 候选待定（按下了但还没决定）：保持原候选，阈值判定在 `interaction::mouse`。
        // 若左键已经松开（异常丢了 `WM_LBUTTONUP`，如 Alt+Tab 掉焦点），就丢掉待定，
        // 否则候选会死在那里、后续再也不会更新。
        if self.snap.pending.is_some() {
            if crate::overlay::wndproc::lbutton_down() {
                return;
            }
            self.snap.pending = None;
        }
        let (ox, oy) = (self.capture.origin_x, self.capture.origin_y);
        let size = (self.display.width() as i32, self.display.height() as i32);
        match hit::window_at(self.hwnd, x + ox, y + oy, (ox, oy), size) {
            Some((hwnd, rect)) => {
                // 同一个窗口原地移动：矩形也必然相同，不重绘
                if self.snap.hwnd() != hwnd || self.snap.window() != Some(rect) {
                    self.snap.set_window(hwnd, rect);
                    self.snap_to(rect, present);
                }
                // 控件级：跟光标走。一个在途请求就够（回包后 `pending` 清掉才会再发），
                // 光标没离开当前控件时不重查——这样从 A 控件移到 B 控件会立即重查，
                // 而在同一个控件内部移动不会刷请求。
                if self.control_snap && present && !self.uia.busy() && self.snap.needs_query(x, y) {
                    self.snap.mark_queried(x, y);
                    self.request_controls(hwnd, x + ox, y + oy, rect);
                }
            }
            None if present => self.drop_snap(),
            None => {}
        }
    }

    /// 清空候选（连同旧候选与窗口半亮区的重绘）。
    pub(in crate::overlay) fn drop_snap(&mut self) {
        let (old, window) = self.snap.clear();
        self.repaint_snap(old, None, [window, None], true);
    }

    /// 重绘脏区：`old` / `new` 是候选矩形（各自含边框与尺寸提示），
    /// `windows` 是「换窗口」时要整块重绘的窗口矩形（半亮 ↔ 暗，没有任何装饰）。
    pub(in crate::overlay) fn repaint_snap(
        &mut self,
        old: Option<SelRect>,
        new: Option<SelRect>,
        windows: [Option<SelRect>; 2],
        present: bool,
    ) {
        let (vw, vh) = (self.display.width() as i32, self.display.height() as i32);
        let mut dirty = None;
        for r in [old, new].into_iter().flatten() {
            let a = expand_rect(r, 2);
            let b = candidate_text_rect(r, vw, vh, self.ui, self.bar_limit(r));
            dirty = union_rect(union_rect(dirty, Some(a)), Some(b));
        }
        // 窗口没有尺寸提示，外扩 2px 只为了盖住候选边框可能的溢出
        for r in windows.into_iter().flatten() {
            dirty = union_rect(dirty, Some(expand_rect(r, 2)));
        }
        if let Some(d) = dirty {
            if present {
                self.repaint(d);
            } else {
                self.draw_region(d);
            }
        }
    }
}

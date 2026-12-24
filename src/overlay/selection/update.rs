// SPDX-License-Identifier: GPL-3.0-only
//! 选区变化与工具栏显隐同步（EDT-16 / issue #254 / EDT-10）。

use crate::overlay::geometry::{SelRect, expand_rect, same_rect, text_rect, union_rect};
use crate::overlay::toolbar;

impl crate::overlay::Overlay {
    /// 工具栏位置的边界：选区所在显示器的工作区（见 `overlay::monitors`）。
    ///
    /// 贴图编辑（ADR 0028）例外——那里的选区是**小窗口的客户区坐标**，
    /// 拿去查显示器会落到隔壁屏上，所以退回整个虚拟桌面的旧行为。
    pub(in crate::overlay) fn bar_limit(&self, sel: SelRect) -> Option<SelRect> {
        if self.locked_selection {
            None
        } else {
            crate::overlay::monitors::work_area_for(sel)
        }
    }

    /// 尺寸提示矩形：与工具栏共用同一份边界（`bar_limit`，ADR 0059）。
    ///
    /// 工具栏躲开任务栏、文字却压在任务栏上就会出现「一半看得见」——两处必须同一口径。
    /// 贴图编辑模式没有提示（`bar_limit` 返回 `None`，提示也不会被画）。
    pub(in crate::overlay) fn info_text_rect(&self, sel: SelRect, vw: i32, vh: i32, bar_h: i32) -> SelRect {
        text_rect(sel, vw, vh, bar_h, self.ui, self.bar_limit(sel))
    }

    /// 拖拽开始 / 结束时重算工具栏（issue #254）：拖拽中整条不画，松手立刻回来。
    /// **不能只靠 `set_selection`**：松手时选区矩形往往与拖拽中的最后一帧相同，`same_rect` 会早退。
    pub(in crate::overlay) fn sync_toolbar_visibility(&mut self) {
        // issue #255 / ADR 0055：拖拽期间取色浮层也要收起来（与工具栏同一判据），
        // 否则拖手柄时色值框会跟着抖、还挡视线。
        self.sync_picker_visibility();
        // ADR 0057：首屏快捷键提示同理——拖拽中让位、松手回来。按下 / 松手时选区矩形
        // 往往与上一帧相同（`set_selection` 会 `same_rect` 早退），这条路径不能漏。
        self.sync_hints();
        let Some(sel) = self.selection else {
            return;
        };
        let before = self.bar.as_ref().map(|b| b.rect);
        let (vw, vh) = (self.display.width() as i32, self.display.height() as i32);
        let new = toolbar::layout_ex(sel, vw, vh, &self.toolbar_shown(), self.ui, self.bar_limit(sel));
        let after = new.as_ref().map(|b| b.rect);
        self.set_bar(new);
        if before == after {
            return;
        }
        // 工具栏整块绘制（issue #222）：相交就得整块上屏；尺寸提示的位置随避让高度算，一并纳入
        let old_tip = self.reset_tip().map(|r| expand_rect(r, 2));
        let dirty = union_rect(
            union_rect(before.map(|r| expand_rect(r, 2)), after.map(|r| expand_rect(r, 2))),
            old_tip,
        );
        let dirty = union_rect(dirty, Some(self.info_text_rect(sel, vw, vh, self.reserved_bar_h())));
        if let Some(d) = dirty {
            self.repaint(d);
        }
    }

    /// 更新选区并做脏矩形增量重绘（PRD 6.3.2）：
    /// 只处理旧/新选区的装饰与工具栏区域，避免每次鼠标移动全屏重绘。
    pub(in crate::overlay) fn set_selection(&mut self, new: Option<SelRect>) {
        if same_rect(self.selection, new) {
            return;
        }
        let (vw, vh) = (self.display.width() as i32, self.display.height() as i32);
        let old = self.selection;
        self.selection = new;
        // 工具栏随选区重建：悬停目标与气泡作废（EDT-10）
        let old_tip = self.reset_tip().map(|r| expand_rect(r, 2));
        // 选区变化后字体面板的位置失效（EDT-4）：收起并连旧区域一起重绘
        let old_chrome = self.chrome_rect();
        self.font_list = None;
        self.color_panel = None;
        self.line_menu = None;
        self.badge_menu = None;
        let bar = new.and_then(|s| toolbar::layout_ex(s, vw, vh, &self.toolbar_shown(), self.ui, self.bar_limit(s)));
        self.set_bar(bar);
        let new_chrome = self.chrome_rect();

        let mut dirty: Option<SelRect> = None;
        let bar_h = self.reserved_bar_h();
        let pad = self.dirty_pad();
        // 尺寸提示：新旧位置都按各自选区的工作区算，否则跨屏 / 贴任务栏时旧的残影不会被擦掉
        let old_text = old.map(|o| self.info_text_rect(o, vw, vh, bar_h));
        let new_text = new.map(|n| self.info_text_rect(n, vw, vh, bar_h));
        for r in [
            old.map(|o| expand_rect(o, pad)),
            new.map(|n| expand_rect(n, pad)),
            old_text,
            new_text,
            old_chrome.map(|b| expand_rect(b, 2)),
            new_chrome.map(|b| expand_rect(b, 2)),
            old_tip,
        ]
        .into_iter()
        .flatten()
        {
            dirty = union_rect(dirty, Some(r));
        }
        if let Some(d) = dirty {
            self.repaint(d);
        }
        // 首屏快捷键提示（ADR 0057 / issue #271）：有选区就不该再占屏，取消选区则重新出现
        self.sync_hints();
        // 选区平移 / 缩放后重新锚定角落水印（issue #313）
        self.reanchor_corner_watermarks();
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! 撤销 / 重做（EDT-7）与撤销后的整屏重绘。

use crate::overlay::geometry::SelRect;

impl crate::overlay::Overlay {
    /// 撤销（Ctrl+Z）。
    pub(in crate::overlay) fn on_undo(&mut self) {
        if self.doc.undo() {
            self.selected = None; // 索引已变，控制柄不再对应
            self.refresh_toolbar(); // 选中文本对象消失时第二行随之收起（EDT-4）
            self.reanchor_corner_watermarks();
            self.sync_corner_ratio_store();
            self.repaint_after_history();
        }
    }

    /// 重做（Ctrl+Y / Ctrl+Shift+Z）。
    pub(in crate::overlay) fn on_redo(&mut self) {
        if self.doc.redo() {
            self.selected = None;
            self.refresh_toolbar();
            self.reanchor_corner_watermarks();
            self.sync_corner_ratio_store();
            self.repaint_after_history();
        }
    }

    /// 撤销 / 重做后角落水印的字号比例可能回到旧值：同步回预设存储（`font_ratio_store`），
    /// 否则下次截图仍沿用被撤销掉的那个比例。
    fn sync_corner_ratio_store(&self) {
        if let Some(r) = self.doc.objects().iter().find_map(|o| match &o.kind {
            crate::editor::Kind::CornerWatermark { font_ratio, .. } => Some(*font_ratio),
            _ => None,
        }) {
            crate::settings::watermark::font_ratio_store(r);
        }
    }

    /// 撤销/重做后重绘：被撤销的对象可能位于选区之外，而另一份历史快照里的
    /// 对象包围盒不可得，故整屏重绘（仅按键/按钮触发，不在拖拽路径上）。
    fn repaint_after_history(&mut self) {
        let (vw, vh) = (self.display.width() as i32, self.display.height() as i32);
        self.repaint(SelRect {
            x: 0,
            y: 0,
            w: vw,
            h: vh,
        });
    }
}

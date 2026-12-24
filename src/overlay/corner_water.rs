// SPDX-License-Identifier: GPL-3.0-only
//! 自动水印预设（issue #313）：普通矩形选区截图确认后，按设置的四角文本
//! 自动贴上角落水印（`{datetime}` 在此时求值为静态文字）。
//!
//! 只在普通截图（未锁定选区）生效：长截图、贴图、剪贴板贴图、贴图二次编辑
//! （`locked_selection`）都不走这里。每次覆盖层会话只贴一次；**初始水印不进撤销栈**，
//! 但删掉它走通用删除路径（可 `Ctrl+Z` 恢复）。选区平移 / 缩放后重新锚定到新角落。

use std::sync::Arc;

use crate::editor::water::WaterCorner;
use crate::settings::watermark::{expand_datetime, local_stamp};

impl super::Overlay {
    /// 选区确认后贴自动水印（每次覆盖层会话只贴一次；四角全空不贴）。
    pub(in crate::overlay) fn seed_corner_watermarks(&mut self) {
        if self.locked_selection || self.corner_seeded {
            return;
        }
        let Some(sel) = self.selection else {
            return;
        };
        if sel.w < 2 || sel.h < 2 {
            return;
        }
        self.corner_seeded = true;
        let preset = self.watermark.clone();
        if preset.is_empty() {
            return;
        }
        let stamp = local_stamp();
        let family: Arc<str> = Arc::from(preset.font_family());
        let color = preset.text_color();
        let bg_alpha = preset.bg_alpha_clamped();
        let font_ratio = preset.font_ratio_clamped();
        let area = (sel.x as f32, sel.y as f32, sel.w as f32, sel.h as f32);
        let mut added = false;
        for corner in WaterCorner::ALL {
            let text = expand_datetime(preset.corner(corner), &stamp);
            if text.trim().is_empty() {
                continue;
            }
            let obj = crate::render::corner::layout(area, corner, &text, &family, color, bg_alpha, font_ratio);
            // 直接入文档，不调用 `doc.begin/commit`：初始水印不占撤销栈
            self.doc.push(obj);
            added = true;
        }
        if added {
            let pad = self.dirty_pad();
            self.repaint(super::geometry::expand_rect(sel, pad));
        }
    }

    /// 选区平移 / 缩放后重新锚定已有的角落水印（已删掉的不复活）。
    pub(in crate::overlay) fn reanchor_corner_watermarks(&mut self) {
        if !self.corner_seeded || self.locked_selection || self.phase != super::interaction::Phase::Adjusting {
            return;
        }
        let Some(sel) = self.selection else {
            return;
        };
        if sel.w < 2 || sel.h < 2 {
            return;
        }
        let area = (sel.x as f32, sel.y as f32, sel.w as f32, sel.h as f32);
        for obj in self.doc.objects_mut() {
            if matches!(obj.kind, crate::editor::Kind::CornerWatermark { .. }) {
                crate::render::corner::reanchor(obj, area);
            }
        }
    }
}

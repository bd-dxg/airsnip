// SPDX-License-Identifier: GPL-3.0-only
//! 方向键微调选中对象（EDT-7）：从 `objedit::drag` 拆出，让该文件守在单文件 300 行硬限内。
//!
//! 与拖动同一套约束：移动量夹在选区内（标注不出选区，CAP-2），每次按键 = 一步撤销。
//! 平铺水印例外——它的框恒等于选区、动不了，微调改的是**图案相位**（EDT-23）。

use super::drag::shifted_frame;

impl super::super::Overlay {
    /// 方向键微调选中对象（EDT-7）：`dx`/`dy` 为像素增量（1px，Shift 5px）。
    pub(in crate::overlay) fn nudge_object(&mut self, dx: i32, dy: i32) {
        let Some(i) = self.selected else {
            return;
        };
        let Some(sel) = self.selection else {
            return;
        };
        // 角落自动水印（issue #313）：位置固定在选区角落，方向键不移它
        if matches!(
            self.doc.objects().get(i).map(|o| &o.kind),
            Some(crate::editor::Kind::CornerWatermark { .. })
        ) {
            return;
        }
        let before = self.selected_clip();
        self.doc.begin();
        let changed = {
            let obj = &mut self.doc.objects_mut()[i];
            // EDT-23：平铺水印的框动不了，方向键改图案相位（与拖动本体同一口径）
            if super::drag_water::shift_phase(obj, dx as f32, dy as f32) {
                true
            } else {
                let frame = obj.bounds();
                let target = shifted_frame(frame, sel, dx, dy);
                let (mx, my) = (target.x0 - frame.x0, target.y0 - frame.y0);
                let moved = mx.abs() > 0.01 || my.abs() > 0.01;
                if moved {
                    obj.kind.translate(mx, my);
                }
                moved
            }
        };
        self.doc.commit(changed);
        if changed {
            self.repaint_selected(before);
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! 松手提交草稿：退化丢弃、入撤销栈、选中新对象、径向与工具栏脏区。

use crate::overlay::geometry::{SelRect, expand_rect, union_rect};
use crate::overlay::pick::is_degenerate;
use crate::render;

impl crate::overlay::Overlay {
    /// 放开：过短视为误触丢弃；保存并选中，入撤销栈。
    pub(in crate::overlay) fn commit_draft(&mut self) {
        let Some(mut draft) = self.draft.take() else {
            return;
        };
        // EDT-23 水印：只点一下不拖时给一个默认尺寸的框（ADR 0051），而不是当误触丢弃。
        // 「点一下就有」对水印特别重要——用户接下来还要打字 / 选图。
        super::super::draft_water::expand_point(&mut draft, self.selection);
        // 提交后是否需要立刻进文字输入（文字水印总是进：预填上次内容并全选）
        let wants_text = super::super::draft_water::wants_text_input(&draft);
        // 先取几何（对象非 Copy，push 会移动），再决定是否保留
        let draft_bounds = render::bounds_to_clip(&draft.bounds());
        let kept = !is_degenerate(&draft);
        if kept {
            self.doc.push(draft);
            // 新建的箭头随即选中，控制柄落在 1/3、2/3 处（EDT-3）
            self.selected = Some(self.doc.objects().len() - 1);
            // EDT-19：渐变色块下“真的多了一个对象”才推进一套（退化丢弃不算）
            if self.color_index >= crate::editor::GRADIENT_SWATCH {
                self.advance_gradient();
            }
        }
        self.doc.commit(kept);
        // EDT-23：文字水印拖完框就直接进输入态（IME / 粘贴照旧可用），Enter 确认。
        // `begin_water_text` 自己会重绘整个选区（输入框 + 刚提交的水印）。
        let full_painted = kept && wants_text;
        if full_painted && let Some(i) = self.selected {
            self.begin_water_text(i, true);
        }
        let c = draft_bounds;
        let mut region = SelRect {
            x: c.0,
            y: c.1,
            w: c.2 - c.0,
            h: c.3 - c.1,
        };
        if let Some(bar) = self.bar.as_ref() {
            // 撤销/重做按钮的可用性随之变化
            region = union_rect(Some(region), Some(expand_rect(bar.rect, 2))).unwrap_or(region);
        }
        if full_painted {
            // 已经整屏重绘过了，再画一遍只会让用户看到「水印→输入框」的两次刷新
            // （平铺铺满选区时每次都是一整屏）。只补工具栏与对象自身（框可能贴到选区边界）。
            if let Some(bar) = self.bar.as_ref() {
                let r = expand_rect(bar.rect, 2);
                self.repaint(r);
            }
            if let Some(d) = self.selected_clip() {
                self.repaint(expand_rect(d, 8));
            }
        } else {
            self.repaint(expand_rect(region, 2));
        }
    }
}

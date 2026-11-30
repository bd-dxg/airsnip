// SPDX-License-Identifier: GPL-3.0-only
//! 水印文字输入（EDT-23 / ADR 0051）：拖框松手 / 双击水印进入，复用 `TextEdit` 状态机。
//!
//! 与文本工具的区别只有两处：提交目标写成 `WaterContent::Text`（而不是新建 `Kind::Text`），
//! 字号由**水印框高度**决定（框即尺寸），所以输入框的位置按框内居中算。
//! 输入期间不折行（水印通常是一行字），提交后渲染侧再按「超宽自动缩字号」处理。

use std::sync::Arc;

use crate::editor::{Kind, Point, WaterContent, water};
use crate::render;

use super::text_edit_state::TextEdit;

impl super::Overlay {
    /// 进入水印文字输入（`i` 为水印对象索引）。非水印 / 图片水印时什么都不做。
    pub(super) fn begin_water_text(&mut self, i: usize) {
        let Some(obj) = self.doc.objects().get(i).cloned() else {
            return;
        };
        let Kind::Watermark { a, b, content, .. } = obj.kind else {
            return;
        };
        let WaterContent::Text {
            text,
            font_family,
            bold,
            italic,
        } = content.as_ref()
        else {
            return;
        };
        let (_, y0, _, y1) = water::local_rect(a, b);
        let size = ((y1 - y0) * water::TEXT_BOX_RATIO).max(10.0);
        let spec = render::text::FontSpec::from_parts(font_family, size, *bold, *italic);
        let (tw, th) = render::text::measure(text, &spec);
        let pos = centered_pos(a, b, tw, th);
        self.selected = Some(i);
        self.text_edit = Some(TextEdit {
            pos,
            obj_index: Some(i),
            chars: text.chars().collect(),
            comp: Vec::new(),
            caret: text.chars().count(),
            pending_high: None,
            font_size: size,
            font_family: font_family.clone(),
            bold: *bold,
            italic: *italic,
            number: false,
            water: true,
            select_all: false,
            hint: None,
            wrap: None,
        });
        self.set_ime_enabled(true);
        self.sync_ime_window_pos(); // 候选框锚到水印框里的光标（issue #139）
        self.repaint_text_edit();
    }

    /// 提交水印文字：写回内容并记忆；**空内容 = 删除这个水印**（与文本对象同语义）。
    pub(super) fn finish_water_text(&mut self, edit: TextEdit) {
        let Some(i) = edit.obj_index else {
            return;
        };
        let body: String = edit.chars.iter().collect();
        // 跨截图记忆：不管这次写没写进对象，下次都沿用这串字
        self.water.text = body.clone();
        if body.is_empty() {
            self.doc.begin();
            self.doc.remove(i);
            self.doc.commit(true);
            self.selected = None;
            self.repaint_whole_selection();
            return;
        }
        self.doc.begin();
        let changed = {
            let Some(obj) = self.doc.objects_mut().get_mut(i) else {
                self.doc.commit(false);
                return;
            };
            let Kind::Watermark { content, .. } = &mut obj.kind else {
                self.doc.commit(false);
                return;
            };
            let (family, bold, italic) = match content.as_ref() {
                WaterContent::Text {
                    font_family,
                    bold,
                    italic,
                    ..
                } => (font_family.clone(), *bold, *italic),
                WaterContent::Image { .. } => (self.font_family.clone(), self.bold, self.italic),
            };
            let next = WaterContent::Text {
                text: Arc::from(body.as_str()),
                font_family: family,
                bold,
                italic,
            };
            if **content == next {
                false
            } else {
                *content = Arc::new(next);
                true
            }
        };
        self.doc.commit(changed);
        self.repaint_whole_selection();
    }
}

/// 文字在框内居中的左上角（与 `render::watermark::draw_text_single` 的排布一致）。
fn centered_pos(a: Point, b: Point, tw: f32, th: f32) -> Point {
    let (x0, y0, x1, y1) = water::local_rect(a, b);
    Point::new(
        x0 + ((x1 - x0) - tw).max(0.0) * 0.5,
        y0 + ((y1 - y0) - th).max(0.0) * 0.5,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 居中位置与渲染侧同一算式：框 100×50、文字 40×20 → 左上角在 (30, 15)。
    #[test]
    fn centered_position_matches_render_layout() {
        let p = centered_pos(Point::new(0.0, 0.0), Point::new(100.0, 50.0), 40.0, 20.0);
        assert!((p.x - 30.0).abs() < 0.01 && (p.y - 15.0).abs() < 0.01);
        // 文字比框还大时贴左上角，不出现负偏移
        let q = centered_pos(Point::new(0.0, 0.0), Point::new(10.0, 10.0), 40.0, 20.0);
        assert!(q.x.abs() < 0.01 && q.y.abs() < 0.01);
    }
}

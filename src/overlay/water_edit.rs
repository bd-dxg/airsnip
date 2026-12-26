// SPDX-License-Identifier: GPL-3.0-only
//! 水印文字输入（EDT-23 / ADR 0051）：拖框松手 / 双击水印进入，复用 `TextEdit` 状态机。
//!
//! 与文本工具的区别只有两处：提交目标写成 `WaterContent::Text`（而不是新建 `Kind::Text`），
//! 字号由**水印框高度**决定（框即尺寸），所以输入框的位置按框内居中算。
//! 输入期间不折行（水印通常是一行字），提交后渲染侧再按「超宽自动缩字号」处理。

use std::sync::Arc;

use crate::editor::{Kind, Point, WaterContent, water};
use crate::render;

use super::geometry::{expand_rect, union_rect};
use super::text_edit_state::TextEdit;

/// 输入框的字号与左上角（与渲染侧同一口径）：单个按框高 × `TEXT_BOX_RATIO`，
/// 平铺走阵列字号（框高 / 行数），两者都乘字号系数 `tune`。
#[allow(clippy::too_many_arguments)]
fn edit_frame(
    a: Point,
    b: Point,
    tile: bool,
    tune: f32,
    body: &str,
    family: &Arc<str>,
    bold: bool,
    italic: bool,
) -> (f32, Point) {
    let (_, y0, _, y1) = water::local_rect(a, b);
    // 与渲染侧**共用同一个字号口径**（单个用 `single_text_size`、平铺用 `tile_text_size`），
    // 否则输入时一个字号、提交后另一个字号（P1 审查项）。
    let size = if tile {
        render::tile_text_size(y1 - y0) * tune
    } else {
        render::single_text_size(y1 - y0, tune)
    }
    .clamp(10.0, 4096.0);
    let spec = render::text::FontSpec::from_parts(family, size, bold, italic);
    let (tw, th) = render::text::measure(body, &spec);
    (size, centered_pos(a, b, tw, th))
}

/// 提交时的内容：**字形属性一律取输入态**（`TextEdit`）。
///
/// 回归守门：早先这里读的是**对象旧值**，于是编辑时点第二行的 B / I 只影响输入框，
/// 提交后水印还是常规（用户反馈）。字体族同理。
fn content_from_edit(edit: &TextEdit, body: &str) -> WaterContent {
    WaterContent::Text {
        text: Arc::from(body),
        font_family: edit.font_family.clone(),
        bold: edit.bold,
        italic: edit.italic,
    }
}

/// 单个水印框绕中心等比缩放 10%；小于 12px 边长时返回 `None`（再缩就只剩一个点）。
/// （实现与纯函数测试都在 `editor::water::scale_box`，滚轮与字号 −/+ 共用。）
/// 把框整体平移回选区内（只平移不缩放）：放大字号时框很容易顶出去。
fn clamp_box(a: Point, b: Point, sel: Option<super::geometry::SelRect>) -> (Point, Point) {
    let Some(s) = sel else {
        return (a, b);
    };
    water::clamp_box(a, b, (s.x as f32, s.y as f32, s.w as f32, s.h as f32))
}

impl super::Overlay {
    /// 水印输入态点字号 − / +：**缩放水印框**（框即尺寸，字与框一起变），
    /// 或（平铺）调字号系数——因为平铺的框是整个选区，缩放它没意义。
    ///
    /// 不能只改 `TextEdit::font_size`：提交时字号按框重算，改了会被丢掉；
    /// 而且正文字号区间 10~96 根本装不下水印常见的上百像素字号
    /// （用户反馈「连点加号一点反应都没有」）。
    pub(super) fn scale_water_text(&mut self, up: bool) {
        if !self.text_edit.as_ref().is_some_and(|e| e.water) {
            return;
        }
        let Some(i) = self.text_edit.as_ref().and_then(|e| e.obj_index) else {
            return;
        };
        let Some(Kind::Watermark { .. }) = self.doc.objects().get(i).map(|o| &o.kind) else {
            return;
        };
        let before = self.selected_clip();
        self.doc.begin();
        let changed = {
            let Some(obj) = self.doc.objects_mut().get_mut(i) else {
                self.doc.commit(false);
                return;
            };
            let Kind::Watermark { a, b, tile, tune, .. } = &mut obj.kind else {
                self.doc.commit(false);
                return;
            };
            if *tile {
                // 平铺：字号 = 阵列字号 × tune，直接调系数（与滚轮同一口径）
                let next = crate::editor::water::step_tune(*tune, up, false);
                let changed = (next - *tune).abs() > 1e-4;
                if changed {
                    *tune = next;
                }
                changed
            } else {
                // 单个：绕框中心等比缩放 10%，最小边长 12px（再小就只剩一个点）
                match water::scale_box(*a, *b, up) {
                    Some((na, nb)) => {
                        // 夹回选区：否则框会跑到选区外的暗化区，文字跟着跑到那儿
                        let (na, nb) = clamp_box(na, nb, self.selection);
                        *a = na;
                        *b = nb;
                        true
                    }
                    None => false,
                }
            }
        };
        self.doc.commit(changed);
        if !changed {
            return;
        }
        // 平铺调系数时同步运行时默认值（与滚轮同一套：下次绘制沿用）
        if let Some(Kind::Watermark { tune, .. }) = self.doc.objects().get(i).map(|o| &o.kind) {
            self.water.tune = *tune;
        }
        self.sync_water_edit_frame();
        if let Some(d) = union_rect(before, self.selected_clip()) {
            self.repaint(expand_rect(d, 8));
        }
        self.repaint_text_edit();
    }

    /// 框 / 字号系数改了之后，把输入框的字号与位置重新对齐。
    /// **用输入框当前的内容算**（不是对象里的旧文字）：新建时内容为空，
    /// 按「居中」排版就会从框中心往右长、左边一片空白（用户反馈）。
    pub(super) fn sync_water_edit_frame(&mut self) {
        let Some(i) = self.text_edit.as_ref().and_then(|e| e.obj_index) else {
            return;
        };
        // 只取需要的四个字段，不 clone 整个对象（输入时每次按键都会走到这里）
        let (a, b, tile, tune) = {
            let Some(obj) = self.doc.objects().get(i) else {
                return;
            };
            let Kind::Watermark { a, b, tile, tune, .. } = &obj.kind else {
                return;
            };
            (*a, *b, *tile, *tune)
        };
        let Some(edit) = self.text_edit.as_mut() else {
            return;
        };
        let body: String = edit.chars.iter().collect();
        let (size, pos) = edit_frame(a, b, tile, tune, &body, &edit.font_family, edit.bold, edit.italic);
        edit.font_size = size;
        edit.pos = pos;
    }

    /// 进入水印文字输入（`i` 为水印对象索引）。非水印 / 图片水印时什么都不做。
    /// `select_all`：新建时 `true`——预填上次内容并**全选**，直接打字即整体替换；
    /// 双击再编辑时 `false`（光标在末尾，方便改一两个字）。
    pub(super) fn begin_water_text(&mut self, i: usize, select_all: bool) {
        let Some(obj) = self.doc.objects().get(i).cloned() else {
            return;
        };
        let Kind::Watermark {
            a,
            b,
            tile,
            tune,
            content,
            ..
        } = obj.kind
        else {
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
        // 新建时**不预填上次的内容**（用户要求：水印不记忆上次状态）——
        // 只有双击再编辑才带入对象里的文字。
        let body: &str = if select_all { "" } else { text.as_ref() };
        // 字号与成品一致：单个按框高 × `TEXT_BOX_RATIO`，平铺走阵列字号（框高 / 行数），
        // 两者都乘字号系数 `tune`。平铺的框铺满整个选区，沿用 0.8 × 框高会让输入框里的字大出好几倍。
        let (size, pos) = edit_frame(a, b, tile, tune, body, font_family, *bold, *italic);
        self.selected = Some(i);
        self.text_edit = Some(TextEdit {
            pos,
            obj_index: Some(i),
            chars: body.chars().collect(),
            comp: Vec::new(),
            caret: body.chars().count(),
            pending_high: None,
            font_size: size,
            font_family: font_family.clone(),
            bold: *bold,
            italic: *italic,
            stroke: false,
            number: false,
            water: true,
            select_all,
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
            // 字形属性取输入态（见 `content_from_edit`）
            let next = content_from_edit(&edit, &body);
            if **content == next {
                false
            } else {
                *content = Arc::new(next);
                true
            }
        };
        self.doc.commit(changed);
        // 重绘「选区 ∪ 输入框 ∪ 对象自身」：框可能贴到选区边界，只重绘选区会留下框外残影
        self.repaint_whole_selection();
        if let Some(d) = self.selected_clip() {
            self.repaint(expand_rect(d, 8));
        }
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

    fn text_edit() -> TextEdit {
        TextEdit {
            pos: Point::new(0.0, 0.0),
            obj_index: Some(0),
            chars: Vec::new(),
            comp: Vec::new(),
            caret: 0,
            pending_high: None,
            font_size: 96.0,
            font_family: Arc::from("Microsoft YaHei UI"),
            bold: false,
            italic: false,
            stroke: false,
            number: false,
            water: true,
            select_all: false,
            hint: None,
            wrap: None,
        }
    }

    /// 提交内容取**输入态**的粗体 / 斜体（回归）：对象上是常规、输入时开了粗体 → 提交后应变粗。
    #[test]
    fn submitted_content_takes_glyphs_from_the_edit() {
        let mut edit = text_edit();
        edit.bold = true;
        edit.italic = true;
        edit.font_family = Arc::from("SimSun");
        let c = content_from_edit(&edit, "内测版");
        match c {
            WaterContent::Text {
                text,
                font_family,
                bold,
                italic,
            } => {
                assert_eq!(&*text, "内测版");
                assert!(bold && italic, "字形必须跟输入态走，不能读对象旧值");
                assert_eq!(&*font_family, "SimSun");
            }
            _ => panic!("应是文字内容"),
        }
    }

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

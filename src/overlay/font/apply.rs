// SPDX-License-Identifier: GPL-3.0-only
//! 字体变更的应用与分发（EDT-4 / ADR 0066）：把 `FontChange` 落到输入态、选中文本对象
//! 或新建默认值，并同步默认值。从 `font::mod` 拆出，控制单文件规模。

use super::super::geometry::{expand_rect, union_rect};
use super::super::toolbar;
use super::SIZE_STEP;
use crate::editor::{self, Kind};

/// 一次字体变更（绝对值，非增量）。
pub(crate) enum FontChange {
    Family(std::sync::Arc<str>),
    Bold(bool),
    Italic(bool),
    /// ADR 0066：自动反色文字描边开关。
    Stroke(bool),
    Size(f32),
}

/// 把变更写入一组字体字段；返回是否真的改变。
pub(crate) fn apply_fields(
    change: &FontChange,
    family: &mut std::sync::Arc<str>,
    size: &mut f32,
    bold: &mut bool,
    italic: &mut bool,
    stroke: &mut bool,
) -> bool {
    match change {
        FontChange::Family(new) => {
            if family.as_ref() == new.as_ref() {
                return false;
            }
            *family = new.clone();
            true
        }
        FontChange::Bold(v) => std::mem::replace(bold, *v) != *v,
        FontChange::Italic(v) => std::mem::replace(italic, *v) != *v,
        FontChange::Stroke(v) => std::mem::replace(stroke, *v) != *v,
        FontChange::Size(v) => {
            let v = v.clamp(editor::FONT_SIZE_RANGE.0, editor::FONT_SIZE_RANGE.1);
            if (*size - v).abs() < 0.01 {
                return false;
            }
            *size = v;
            true
        }
    }
}

impl super::super::Overlay {
    /// 应用字体变更（EDT-4）：输入态 / 选中文本对象 / 默认值。
    pub(in crate::overlay) fn apply_font(&mut self, change: FontChange) {
        // EDT-23：水印输入态的字号 − / + 专用——水印字号是「框高 × 0.8 × 系数」，
        // 不是 `edit.font_size`（提交时按框重算），而且 10~96 的字号区间装不下水印的尺寸。
        // 这里直接缩放水印框 / 调系数（见 `water_edit::scale_water_text`）。
        if let FontChange::Size(v) = &change
            && self.text_edit.as_ref().is_some_and(|e| e.water)
        {
            let cur = self.text_edit.as_ref().map(|e| e.font_size).unwrap_or(0.0);
            self.scale_water_text(*v > cur);
            return;
        }
        // 1) 正在输入：改输入态，立即重绘
        if self.text_edit.is_some() {
            let changed = match self.text_edit.as_mut() {
                Some(edit) => apply_fields(
                    &change,
                    &mut edit.font_family,
                    &mut edit.font_size,
                    &mut edit.bold,
                    &mut edit.italic,
                    &mut edit.stroke,
                ),
                None => false,
            };
            if changed {
                self.sync_defaults(&change);
                self.repaint_text_edit();
                // 第二行显示的就是输入态的字号 / 字体 / 粗斜体 / 描边（`font_state` 第一优先级），
                // 而 `repaint_text_edit` 的脏区只有「选区 ∪ 输入框」，工具栏不在其中：
                // 不补这一下，字已经变粗 / 变了号，格子里的显示不动（issue #222 同族）。
                self.repaint_toolbar_chrome();
            }
            return;
        }
        // 2) 选中的文本对象：改对象（进撤销栈，尺寸缓存重测）
        if let Some(i) = self
            .selected
            .filter(|i| matches!(self.doc.objects().get(*i).map(|o| &o.kind), Some(Kind::Text { .. })))
        {
            let before = self.selected_clip();
            self.doc.begin();
            let changed = match &mut self.doc.objects_mut()[i].kind {
                Kind::Text {
                    font_family,
                    font_size,
                    bold,
                    italic,
                    stroke,
                    ..
                } => apply_fields(&change, font_family, font_size, bold, italic, stroke),
                _ => false,
            };
            if changed {
                crate::render::text::remeasure(&mut self.doc.objects_mut()[i].kind);
            }
            self.doc.commit(changed);
            if changed {
                self.sync_defaults(&change);
                if let Some(d) = union_rect(before, self.selected_clip()) {
                    self.repaint(expand_rect(d, 6));
                }
                self.repaint_toolbar_chrome();
            }
            return;
        }
        // 3) 只改默认值（下一次放置文本沿用）
        if apply_fields(
            &change,
            &mut self.font_family,
            &mut self.font_size,
            &mut self.bold,
            &mut self.italic,
            &mut self.stroke,
        ) {
            self.store_text_prefs();
            self.repaint_toolbar_chrome();
        }
    }

    /// 把本次选择记为新建文本的默认字体（EDT-4），并记入待写回配置的静态槽（issue #320）。
    fn sync_defaults(&mut self, change: &FontChange) {
        match change {
            FontChange::Family(f) => self.font_family = f.clone(),
            FontChange::Bold(v) => self.bold = *v,
            FontChange::Italic(v) => self.italic = *v,
            FontChange::Stroke(v) => self.stroke = *v,
            FontChange::Size(v) => self.font_size = v.clamp(editor::FONT_SIZE_RANGE.0, editor::FONT_SIZE_RANGE.1),
        }
        self.store_text_prefs();
    }

    /// 把当前文字默认样式记入静态槽，主线程在覆盖层结束时写回配置（issue #320）。
    pub(in crate::overlay) fn store_text_prefs(&self) {
        crate::settings::text::prefs_store(crate::settings::TextPrefs {
            font_family: self.font_family.to_string(),
            font_size: self.font_size,
            bold: self.bold,
            italic: self.italic,
            stroke: self.stroke,
        });
    }

    /// 第二行按钮的动作分发（由 `apply_action` 转调，避免标注模块膨胀）。
    pub(in crate::overlay) fn on_font_action(&mut self, action: toolbar::Action) {
        match action {
            toolbar::Action::FontPick => self.toggle_font_list(),
            // 其余按钮操作时收起面板（面板与按钮不同时占用注意力）
            _ => {
                self.close_font_list();
                match action {
                    toolbar::Action::ToggleBold => {
                        let (_, _, bold, _, _) = self.font_state();
                        self.apply_font(FontChange::Bold(!bold));
                    }
                    toolbar::Action::ToggleItalic => {
                        let (_, _, _, italic, _) = self.font_state();
                        self.apply_font(FontChange::Italic(!italic));
                    }
                    toolbar::Action::ToggleStroke => {
                        let (.., stroke) = self.font_state();
                        self.apply_font(FontChange::Stroke(!stroke));
                    }
                    toolbar::Action::FontSmaller => {
                        let (_, size, ..) = self.font_state();
                        self.apply_font(FontChange::Size(size - SIZE_STEP));
                    }
                    toolbar::Action::FontLarger => {
                        let (_, size, ..) = self.font_state();
                        self.apply_font(FontChange::Size(size + SIZE_STEP));
                    }
                    // 字号数值格仅展示，不响应点击
                    toolbar::Action::FontSize => {}
                    _ => {}
                }
            }
        }
    }
}

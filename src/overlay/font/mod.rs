// SPDX-License-Identifier: GPL-3.0-only
//! 字体设置（EDT-4）：字体族 / 粗体 / 斜体 / 字号的目标与默认值管理。
//! 作用目标优先级：正在输入的文本 > 选中的文本对象 > 新建文本的默认值
//! （前两者即时生效并进撤销栈，默认值供下一次放置文本沿用）。
//! 工具栏与字体面板的显隐、脏区合并与面板交互见 `panel`。

mod apply;
mod panel;
pub(super) use apply::FontChange;

use std::sync::Arc;

use super::geometry::{SelRect, expand_rect, union_rect};
use super::toolbar;
use crate::editor::{self, Kind};

/// 字号每步增量（第二行 − / + 按钮；滚轮仍为 1px 连续调节）。
pub(super) const SIZE_STEP: f32 = 2.0;

/// 工具栏布局是否需要重建：`None` = 还没建过布局，`Some(row2)` = 现有布局的第二行类型。
///
/// **`None` 不等于「不需要工具栏」**：元素全被隐藏时布局确实是 `None`，但贴图编辑
/// （ADR 0028）的选区是 seed 的、不走 `set_selection`，工具栏只能由 `refresh_toolbar`
/// 建出来——把「`None` + 不需要第二行」当成「无事可做」会让整条工具栏永不出现（issue #152）。
///
/// EDT-23：第二个参数从 bool 变成 `SecondRow`——“文本行 ⇄ 水印行”的切换也要重建布局。
fn bar_stale(bar: Option<crate::overlay::toolbar::SecondRow>, want_second: crate::overlay::toolbar::SecondRow) -> bool {
    match bar {
        None => true,
        Some(row2) => row2 != want_second,
    }
}

impl super::Overlay {
    /// 工具栏与弹出面板（字体列表 / 取色 / 线型 / 徽标形态）的合并脏区（可能分离，重绘需一并覆盖）。
    pub(super) fn chrome_rect(&self) -> Option<SelRect> {
        let panels = union_rect(
            self.font_list.as_ref().map(|p| p.rect),
            self.color_panel.as_ref().map(|p| p.rect),
        );
        let panels = union_rect(panels, self.line_menu.as_ref().map(|m| m.rect()));
        let panels = union_rect(panels, self.badge_menu.as_ref().map(|m| m.rect()));
        union_rect(self.bar.as_ref().map(|b| b.rect), panels)
    }

    /// 重绘工具栏与弹出面板（字体列表 / 取色）所在区域。
    pub(super) fn repaint_toolbar_chrome(&mut self) {
        if let Some(rect) = self.chrome_rect() {
            self.repaint(expand_rect(rect, 2));
        }
    }

    /// 第二行是否展开（EDT-4）：文本工具、选中文本对象或正在输入文本。
    pub(super) fn text_row_visible(&self) -> bool {
        self.text_edit.is_some()
            || self.mode.tool() == Some(editor::Tool::Text)
            || self
                .selected_object()
                .is_some_and(|o| matches!(o.kind, Kind::Text { .. }))
    }

    /// 水印第二行是否展开（EDT-23）：水印工具、或选中了水印对象（含双击再编辑文字）。
    fn water_row_visible(&self) -> bool {
        self.mode.tool() == Some(editor::Tool::Watermark)
            || self
                .selected_object()
                .is_some_and(|o| matches!(o.kind, Kind::Watermark { .. }))
    }

    /// 第二行内容（EDT-4 文本行 / EDT-23 水印行 / 无）：文本行优先。
    pub(super) fn second_row(&self) -> crate::overlay::toolbar::SecondRow {
        use crate::overlay::toolbar::SecondRow;
        if self.text_row_visible() {
            SecondRow::Text
        } else if self.water_row_visible() {
            // `tiled` 进入行型：单个水印没有间距滑杆，第二行宽度不同，
            // 切单个 / 平铺时 `bar_stale` 靠它重建布局
            SecondRow::Water {
                tiled: self.water_row().1,
            }
        } else {
            SecondRow::None
        }
    }

    /// 第二行展示的字体状态：输入态 > 选中文本对象 > 默认值。
    pub(super) fn font_state(&self) -> (Arc<str>, f32, bool, bool, bool) {
        if let Some(edit) = &self.text_edit {
            return (
                edit.font_family.clone(),
                edit.font_size,
                edit.bold,
                edit.italic,
                edit.stroke,
            );
        }
        if let Some(Kind::Text {
            font_family,
            font_size,
            bold,
            italic,
            stroke,
            ..
        }) = self.selected_object().map(|o| &o.kind)
        {
            return (font_family.clone(), *font_size, *bold, *italic, *stroke);
        }
        (
            self.font_family.clone(),
            self.font_size,
            self.bold,
            self.italic,
            self.stroke,
        )
    }

    /// 第二行显隐可能与当前状态不符时重建布局（并合并旧/新脏区重绘）。
    /// 元素显隐（EDT-16）只在设置面板改，而面板是模态的，覆盖层不会中途变配置，
    /// 所以这里只需盯「第二行要不要出现」。
    pub(super) fn refresh_toolbar(&mut self) {
        let Some(sel) = self.selection else {
            return;
        };
        let want = self.second_row();
        if !bar_stale(self.bar.as_ref().map(|b| b.row2), want) {
            return;
        }
        let old = self.chrome_rect();
        let (vw, vh) = (self.display.width() as i32, self.display.height() as i32);
        let bar = toolbar::layout_ex(sel, vw, vh, &self.toolbar_shown(), self.ui, self.bar_limit(sel));
        self.set_bar(bar);
        // 第二行显隐会改变工具栏高度，面板位置随之失效
        self.font_list = None;
        self.color_panel = None;
        // 工具栏高度变了：悬停底色与气泡随之作废（EDT-10）
        let old_tip = self.reset_tip().map(|r| expand_rect(r, 2));
        if let Some(dirty) = union_rect(union_rect(old, self.chrome_rect()), old_tip) {
            self.repaint(expand_rect(dirty, 2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::apply::{FontChange, apply_fields};
    use super::*;
    use crate::overlay::toolbar::SecondRow;

    fn fields() -> (Arc<str>, f32, bool, bool, bool) {
        (Arc::from(editor::DEFAULT_FONT_FAMILY), 24.0, false, false, false)
    }
    /// 工具栏重建判据（issue #152）：没有布局必须重建，哪怕当前不需要第二行。
    #[test]
    fn bar_rebuilds_when_missing_even_without_second_row() {
        // 贴图编辑的工具栏只能由 `refresh_toolbar` 建出来：`None + 不需要第二行` 必须重建，
        // 否则整条工具栏永不出现（v0.11.0 回归）
        assert!(bar_stale(None, SecondRow::None), "没建过布局就必须重建（贴图编辑路径）");
        assert!(bar_stale(None, SecondRow::Text), "需要第二行时同样要重建");
        // 已有布局：只有「第二行要不要出现 / 是哪一行」变化时才重建
        assert!(
            !bar_stale(Some(SecondRow::None), SecondRow::None),
            "单行且不需要第二行：无需重建"
        );
        assert!(
            !bar_stale(Some(SecondRow::Text), SecondRow::Text),
            "文本行且需要文本行：无需重建"
        );
        assert!(
            bar_stale(Some(SecondRow::None), SecondRow::Text),
            "需要第二行但当前是单行：重建"
        );
        assert!(
            bar_stale(Some(SecondRow::Text), SecondRow::None),
            "不需要第二行但当前是两行：重建"
        );
        // EDT-23：文本行 ⇄ 水印行也要重建（控件不同、宽度不同）
        assert!(
            bar_stale(Some(SecondRow::Text), SecondRow::Water { tiled: true }),
            "文本行切水印行：重建"
        );
        // 单个 ⇄ 平铺：间距滑杆出现 / 消失，第二行宽度变了，同样要重建
        assert!(
            bar_stale(
                Some(SecondRow::Water { tiled: true }),
                SecondRow::Water { tiled: false }
            ),
            "平铺切单个：重建"
        );
    }

    #[test]
    fn family_change_detects_noop() {
        let (mut family, mut size, mut bold, mut italic, mut stroke) = fields();
        let same = family.clone();
        assert!(!apply_fields(
            &FontChange::Family(same),
            &mut family,
            &mut size,
            &mut bold,
            &mut italic,
            &mut stroke
        ));
        let other: Arc<str> = Arc::from("SimSun");
        assert!(apply_fields(
            &FontChange::Family(other.clone()),
            &mut family,
            &mut size,
            &mut bold,
            &mut italic,
            &mut stroke
        ));
        assert_eq!(&*family, "SimSun");
    }

    #[test]
    fn bold_italic_toggle_and_size_clamp() {
        let (mut family, mut size, mut bold, mut italic, mut stroke) = fields();
        assert!(apply_fields(
            &FontChange::Bold(true),
            &mut family,
            &mut size,
            &mut bold,
            &mut italic,
            &mut stroke
        ));
        assert!(bold);
        assert!(!apply_fields(
            &FontChange::Bold(true),
            &mut family,
            &mut size,
            &mut bold,
            &mut italic,
            &mut stroke
        ));
        assert!(apply_fields(
            &FontChange::Italic(true),
            &mut family,
            &mut size,
            &mut bold,
            &mut italic,
            &mut stroke
        ));
        assert!(italic);
        // ADR 0066：描边开关同样按「真实变化才返回 true」
        assert!(apply_fields(
            &FontChange::Stroke(true),
            &mut family,
            &mut size,
            &mut bold,
            &mut italic,
            &mut stroke
        ));
        assert!(stroke);
        assert!(!apply_fields(
            &FontChange::Stroke(true),
            &mut family,
            &mut size,
            &mut bold,
            &mut italic,
            &mut stroke
        ));

        // 字号：越界被夹住，且不产生伪变化
        assert!(apply_fields(
            &FontChange::Size(1000.0),
            &mut family,
            &mut size,
            &mut bold,
            &mut italic,
            &mut stroke
        ));
        assert_eq!(size, editor::FONT_SIZE_RANGE.1);
        assert!(!apply_fields(
            &FontChange::Size(1000.0),
            &mut family,
            &mut size,
            &mut bold,
            &mut italic,
            &mut stroke
        ));
        assert!(apply_fields(
            &FontChange::Size(1.0),
            &mut family,
            &mut size,
            &mut bold,
            &mut italic,
            &mut stroke
        ));
        assert_eq!(size, editor::FONT_SIZE_RANGE.0);
    }
}

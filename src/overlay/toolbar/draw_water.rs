// SPDX-License-Identifier: GPL-3.0-only
//! 水印第二行的绘制（EDT-23）：分段按钮（文字 / 图片 / 单个 / 平铺 / 换图）、
//! 透明度数值格与行内分隔线锚点。从 `toolbar::draw` 拆出，让该文件守在 300 行硬限内。

use tiny_skia::Pixmap;

use crate::editor::WaterKind;
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::overlay::toolbar::{Action, SecondRow, State};
use crate::overlay::ui::Ui;
use crate::render::text::FontSpec;
use crate::theme::Palette;

use super::label::{LABEL_SIZE_BASE, centered_text};

/// 文本行里要画分隔线的锚点动作（字体族之后、字号 −+ 之前）。
const TEXT_DIVIDERS: [Action; 2] = [Action::ToggleBold, Action::FontSmaller];
/// 水印行里要画分隔线的锚点动作（图片之后、单个之前）。
const WATER_DIVIDERS: [Action; 2] = [Action::WaterKind(WaterKind::Image), Action::WaterTile(false)];

/// 当前第二行需要画分隔线的锚点（`SecondRow::None` 时为空）。
pub(super) fn divider_actions(row: SecondRow) -> &'static [Action] {
    match row {
        SecondRow::Text => &TEXT_DIVIDERS,
        SecondRow::Water => &WATER_DIVIDERS,
        SecondRow::None => &[],
    }
}

/// 画水印第二行的一个动作（调用方已确认它是水印行里的 Action）。
pub(super) fn action(pixmap: &mut Pixmap, r: SelRect, action: Action, state: &State, p: &Palette, ui: Ui) {
    match action {
        Action::WaterKind(k) => {
            let label = match k {
                WaterKind::Text => crate::i18n::OverlayKey::WaterText.text(),
                WaterKind::Image => crate::i18n::OverlayKey::WaterImage.text(),
            };
            seg_button(pixmap, r, state.water_kind == k, label, p, ui);
        }
        Action::WaterTile(tile) => {
            let label = if tile {
                crate::i18n::OverlayKey::WaterTile.text()
            } else {
                crate::i18n::OverlayKey::WaterSingle.text()
            };
            seg_button(pixmap, r, state.water_tile == tile, label, p, ui);
        }
        Action::WaterPickImage => {
            seg_button(pixmap, r, false, crate::i18n::OverlayKey::WaterPickImage.text(), p, ui);
        }
        // 透明度只展示数值（滚轮调），不单独展开
        Action::WaterOpacity => {
            let spec = FontSpec::new(ui.f(LABEL_SIZE_BASE));
            let text = format!("{}%", (state.water_alpha * 100.0).round() as i32);
            centered_text(pixmap, r, &text, &spec, p.text);
        }
        // 非水印动作：调用方不会走到这里，保持静默而不是 panic
        _ => {}
    }
}

/// 分段按钮：选中时强调底色 + 强调色文字，否则普通文字色。
fn seg_button(pixmap: &mut Pixmap, r: SelRect, on: bool, label: &str, p: &Palette, ui: Ui) {
    if on {
        rounded_rect(pixmap, r, ui.f(5.0), p.accent_soft, None);
    }
    let spec = FontSpec::new(ui.f(LABEL_SIZE_BASE));
    centered_text(pixmap, r, label, &spec, if on { p.accent } else { p.text });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 文本行 / 水印行各自有分隔线锚点，`None` 时为空（否则会去 `hits` 里找不存在的元素）。
    #[test]
    fn dividers_follow_row_kind() {
        assert_eq!(divider_actions(SecondRow::None), &[]);
        assert_eq!(
            divider_actions(SecondRow::Text),
            &[Action::ToggleBold, Action::FontSmaller]
        );
        assert_eq!(divider_actions(SecondRow::Water).len(), 2);
    }
}

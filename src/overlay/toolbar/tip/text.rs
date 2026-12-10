// SPDX-License-Identifier: GPL-3.0-only
//! 气泡文案表（EDT-10）：按钮名、色块色值、快捷键后缀拼接。

use crate::editor::Tool;
use crate::i18n::{self, OverlayKey as O};
use crate::settings::UNBOUND;
use crate::settings::hotkey::key_name;

use super::super::Action;

/// 按钮名称；返回 None 表示该控件不提示（第二行字体控件，ADR 0020）。
/// 色块例外：提示由 `hintable` 单独开启，文案见 `color_tip_text`（issue #122 / #123）。
pub(crate) fn action_label(action: Action) -> Option<O> {
    match action {
        Action::Tool(Tool::Rect) => Some(O::TipToolRect),
        Action::Tool(Tool::Arrow) => Some(O::TipToolArrow),
        Action::Tool(Tool::Text) => Some(O::TipToolText),
        Action::Tool(Tool::Highlight) => Some(O::TipToolHighlight),
        Action::Tool(Tool::Blur) => Some(O::TipToolBlur),
        Action::Tool(Tool::Glow) => Some(O::TipToolGlow),
        Action::Tool(Tool::Number) => Some(O::TipToolNumber),
        // EDT-20：序号格子右下角的形态下拉（数字 / 对勾 / 叉号）
        Action::BadgeMenu => Some(O::TipBadgeMenu),
        Action::Tool(Tool::Line) => Some(O::TipToolLine),
        Action::Tool(Tool::Ellipse) => Some(O::TipToolEllipse),
        Action::Tool(Tool::Freehand) => Some(O::TipToolFreehand),
        // EDT-23：水印（文字 / 图片、单个 / 平铺、可旋转）
        Action::Tool(Tool::Watermark) => Some(O::TipToolWatermark),
        // ADR 0036：移动态（指针）——拖选区内空白平移选区，拖对象移动该对象
        Action::Move => Some(O::TipToolMove),
        Action::ToggleFill => Some(O::TipFill),
        Action::LineMenu => Some(O::TipLineStyle),
        Action::Undo => Some(O::TipUndo),
        Action::Redo => Some(O::TipRedo),
        Action::Pin => Some(O::TipPin),
        Action::Longshot => Some(O::TipLongshot),
        Action::Copy => Some(O::TipCopy),
        Action::Save => Some(O::TipSave),
        Action::QuickSave => Some(O::TipQuickSave),
        // EDT-23：水印第二行的两条滑杆（拖动即调，松手一步撤销）
        Action::WaterAlpha => Some(O::TipWaterAlpha),
        Action::WaterGap => Some(O::TipWaterGap),
        _ => None,
    }
}

/// 组合键的显示名：`UNBOUND` → `None`（气泡里就不带快捷键那一段）。
pub(crate) fn combo_key_name(vk: u32, mods: u32) -> Option<String> {
    (vk != UNBOUND).then(|| key_name(vk, mods))
}

/// 控件是否显示悬停提示：`None` 表示不提示（第二行字体控件，ADR 0020）。
/// 色块也提示——双击改色不直观，显示色值 + 操作方式（issue #122 / #123）。
pub(crate) fn hintable(action: Action) -> bool {
    matches!(action, Action::Color(_)) || action_label(action).is_some()
}

/// 色块气泡文案：纯色块显示十六进制色值与双击改色；渐变色块显示起止色与双击换一套（EDT-19）。
pub(crate) fn color_tip_text(c: [u8; 4]) -> String {
    let hex = format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
    i18n::fill(O::TipColorSwatch.text(), &[("hex", &hex)])
}

/// 渐变色块气泡：起色 → 止色，双击换一套（不手选色标，见 ADR 0043）。
pub(crate) fn gradient_tip_text(g: &crate::editor::Gradient) -> String {
    let (a, b) = (g.stops[0], g.stops[crate::editor::GRADIENT_STOPS - 1]);
    i18n::fill(
        O::TipGradientSwatch.text(),
        &[
            ("from", &format!("{:02X}{:02X}{:02X}", a[0], a[1], a[2])),
            ("to", &format!("{:02X}{:02X}{:02X}", b[0], b[1], b[2])),
        ],
    )
}

/// 气泡文案：「名称 · 快捷键」；无快捷键时只有名称。
pub(crate) fn compose(label: &str, key: Option<&str>) -> String {
    match key {
        Some(k) => format!("{label} · {k}"),
        None => label.to_string(),
    }
}

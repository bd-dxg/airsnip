// SPDX-License-Identifier: GPL-3.0-only
//! 外观页的两类轻量控件（UI 重设计）：分组小标题、界面缩放的分段按钮。
//!
//! 主题预览卡片在 `theme_card`，通用绘制原语在 `shape`。
//! 本文件只装「一行文字」与「一排等分按钮」这两种轻量控件。

use tiny_skia::Pixmap;

use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::render::text as dwrite;

use super::Panel;
use super::controls::{Row, ui_scale_of};
use super::row_draw::draw_text;

/// 分组小标题（UI 重设计）：一行次级文字，左对齐到内容区左缘。
///
/// 字号 13 不是随手取的：ADR 0001 之后维护者反复反馈「字太小太淡」，
/// 分组标题虽是辅助信息，却是用户定位分组的唯一线索，不能压到 11～12 那档。
/// 颜色用 `text_dim` 而非 `icon_dim`——后者 alpha 只有 65～70，是留给禁用态的。
pub(super) fn draw_group_title(pixmap: &mut Pixmap, panel: &Panel, row: &Row) {
    let s = panel.scale;
    let size = 13.0 * s;
    let x = row.rect.x as f32;
    let y = row.rect.y as f32 + (row.rect.h as f32 - size * 1.2) / 2.0;
    draw_text(pixmap, x, y, row.label, size, panel.palette.text_dim);
}

/// 分段按钮（UI 重设计：界面缩放）：选中段实底胶囊，未选中透明，悬停给浅底。
///
/// 整排的外框由 `draw_segment_track` 统一画，这里只画每一段自己。
pub(super) fn draw_segment(pixmap: &mut Pixmap, panel: &Panel, row: &Row, hovered: bool) {
    let p = panel.palette;
    let s = panel.scale;
    let selected = ui_scale_of(row.id).is_some_and(|m| panel.config.ui_scale == m);
    let radius = (6.0 * s) as f32;

    if selected {
        rounded_rect(pixmap, row.control, radius, p.accent, None);
    } else if hovered {
        rounded_rect(pixmap, row.control, radius, p.row_hover, None);
    }

    let size = 15.0 * s;
    let (tw, _) = dwrite::measure(row.label, &dwrite::FontSpec::new(size));
    let x = row.rect.x as f32 + (row.rect.w as f32 - tw) / 2.0;
    let y = row.rect.y as f32 + (row.rect.h as f32 - size * 1.2) / 2.0;
    // 选中段用白字（强调色底上必须反白），其余用正文色
    let color = if selected { [255, 255, 255, 255] } else { p.text };
    draw_text(pixmap, x, y, row.label, size, color);
}

/// 整排分段控件的容器（UI 重设计）：浅底 + 外框，包住同一 y 上的所有段。
///
/// `track` 由布局阶段算好（`Layout::segment_bars`，见 `controls::segment`），
/// 这里只负责画，不再临时归组。
pub(super) fn draw_segment_track(pixmap: &mut Pixmap, panel: &Panel, track: SelRect) {
    if track.w <= 0 || track.h <= 0 {
        return;
    }
    let s = panel.scale;
    let p = panel.palette;
    rounded_rect(pixmap, track, (8.0 * s) as f32, p.bg, Some(p.border));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::panel::controls::{Item, RowKind, Section, layout};

    /// 外观页的两行分组标题必须真的被排进行且文案非空。
    /// 标题消失不会报错、只会让页面「看起来少了分组」，属于难发现的静默错。
    ///
    /// 几何约定（`control` / `hover` 为空、`rect` 在内容区内）由
    /// `controls::tests::rows_fit_inside_window_at_any_scale` 统一守——
    /// 那是布局层的契约，不在这里重复断言（审查 P2-3：三处重复同一约定，
    /// 改契约时要改三处）。
    #[test]
    fn appearance_has_two_group_titles() {
        let l = layout(Section::Appearance, 1.0);
        let titles: Vec<&Row> = l
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Row(r) if r.kind == RowKind::GroupTitle => Some(r),
                _ => None,
            })
            .collect();
        assert_eq!(titles.len(), 2, "外观页应有两个分组标题");
        for t in &titles {
            assert!(!t.label.is_empty(), "{:?} 分组标题不应为空", t.id);
        }
    }

    /// 六段缩放按钮必须各自对应一个不同的 `UiScale`：
    /// 重复映射会让两个段同时高亮，漏映射会让某段点了没反应。
    #[test]
    fn segment_rows_map_to_all_ui_scales() {
        let l = layout(Section::Appearance, 1.0);
        let mut seen = Vec::new();
        for item in &l.items {
            let Item::Row(r) = item else { continue };
            if r.kind != RowKind::Segments {
                continue;
            }
            let m = ui_scale_of(r.id).unwrap_or_else(|| panic!("{:?} 未映射到 UiScale", r.id));
            assert!(!seen.contains(&m), "{:?} 与另一段映射到同一倍率", r.id);
            seen.push(m);
        }
        assert_eq!(seen.len(), crate::settings::UiScale::ALL.len(), "六段应覆盖全部倍率");
    }
}

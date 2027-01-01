// SPDX-License-Identifier: GPL-3.0-only
//! 「工具栏」页专用绘制（EDT-16 / UI 重设计 / ADR 0069）：顶部预览条、图标按钮、
//! 组头三态勾选框与页脚提示。图形绘制（图标 / 色块）在 `toolbar_glyph`。

use tiny_skia::{Pixmap, Stroke, Transform};

use crate::i18n::SettingsKey as K;
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::{paint_of, rounded_rect, rounded_rect_outline};
use crate::render::text as dwrite;
use crate::settings::{GroupState, ToolbarSlot};

use super::Panel;
use super::controls::{Layout, Row, RowId, Section};
use super::row_draw::draw_text;
use super::toolbar_glyph::draw_slot_glyph;

/// 「工具栏」页脚注（EDT-16 R7 / UI 重设计）：常显提醒「隐藏 ≠ 禁用」。
pub(super) fn draw_hint(pixmap: &mut Pixmap, panel: &Panel, layout: &Layout) {
    if panel.section != Section::Toolbar {
        return;
    }
    let s = panel.scale;
    let text = K::ToolbarFooterHint.text();
    let x = (super::controls::NAV_W as f32 + super::controls::PAD as f32) * s;
    draw_text(pixmap, x, hint_y(layout, s), text, 14.0 * s, panel.palette.text_dim);
}

/// 页脚提示的基线 y：贴着页面底部内边距放（不随内容行数增长）。
/// 加行时先跑 `hint_sits_below_last_row`——提示会静默压住最后一排按钮。
fn hint_y(layout: &Layout, s: f32) -> f32 {
    layout.height as f32 - 26.0 * s
}

/// 组头（EDT-16 / UI 重设计）：左侧三态勾选框 + 紧跟右侧的组名。
/// 勾选框表达「全显 / 部分可见 / 全隐」，整行可点（点一下就批量切换）。
pub(super) fn draw_group(pixmap: &mut Pixmap, panel: &Panel, row: &Row, hovered: bool) {
    let p = panel.palette;
    let s = panel.scale;
    let RowId::ToolbarGroup(group) = row.id else {
        return;
    };
    let state = panel.config.toolbar.group_state(group);
    let size = 15.0 * s;
    let d = (16.0 * s) as i32;
    // 设计稿：勾选框在组名左侧（文字从勾选框右侧 8px 开始）
    let box_rect = SelRect {
        x: row.rect.x + row.label_pad,
        y: row.rect.y + (row.rect.h - d) / 2,
        w: d,
        h: d,
    };
    let lx = box_rect.x + d + (8.0 * s) as i32;
    let ly = row.rect.y as f32 + (row.rect.h as f32 - size * 1.2) / 2.0;
    draw_text(pixmap, lx as f32, ly, row.label, size, p.text);

    let radius = (4.0 * s) as f32;
    if state == GroupState::None {
        // 全隐：只留边框（悬停时边框提亮，提示可点）
        rounded_rect_outline(pixmap, box_rect, radius, if hovered { p.text } else { p.text_dim });
        return;
    }
    rounded_rect(pixmap, box_rect, radius, p.accent, None);
    let white = [255u8, 255, 255, 255];
    if state == GroupState::Partial {
        // 半选：实心底 + 白横线
        let bar_h = (3.0 * s).max(1.0) as i32;
        let bar = SelRect {
            x: box_rect.x + (d as f32 * 0.25) as i32,
            y: box_rect.y + (d - bar_h) / 2,
            w: (d as f32 * 0.5) as i32,
            h: bar_h,
        };
        rounded_rect(pixmap, bar, 1.0, white, None);
        return;
    }
    // 全显：实心底 + 白勾
    let (x0, y0, f) = (box_rect.x as f32, box_rect.y as f32, d as f32);
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x0 + f * 0.26, y0 + f * 0.52);
    pb.line_to(x0 + f * 0.44, y0 + f * 0.70);
    pb.line_to(x0 + f * 0.76, y0 + f * 0.32);
    if let Some(path) = pb.finish() {
        let stroke = Stroke {
            width: (2.0 * s).max(1.0),
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            ..Default::default()
        };
        pixmap.stroke_path(&path, &paint_of(white), &stroke, Transform::identity(), None);
    }
}

/// 一枚工具栏元素按钮（UI 重设计）：上方图标 / 色块、下方文字，整枚按钮即命中区。
/// 可见 = 浅蓝底（`accent_tint`）+ 强调色描边/文字/图标；隐藏 = 白底 + 常规描边 + 次要色（仍可点回来）。
pub(super) fn draw_slot(pixmap: &mut Pixmap, panel: &Panel, row: &Row, hovered: bool) {
    let p = panel.palette;
    let s = panel.scale;
    let visible = super::widgets::toggle_on(panel, row.id).unwrap_or(true);
    let btn = row.rect;
    let radius = (8.0 * s) as f32;
    let border = if visible { p.accent } else { p.border };
    // 常态底色：可见浅蓝、隐藏白（设计稿实测 #E8F1FD / #FFFFFF）；悬停再叠一层 accent_soft。
    // 描边放最后画（1px，与面板其它卡片描边同口径）：先描边再叠半透明层会把描边洗淡。
    let fill = if visible { p.accent_tint } else { p.card };
    rounded_rect(pixmap, btn, radius, fill, None);
    if hovered {
        rounded_rect(pixmap, btn, radius, p.accent_soft, None);
    }
    if let Some(path) = crate::overlay::shape::rounded_path(btn, radius) {
        let stroke = Stroke {
            width: 1.0,
            ..Default::default()
        };
        pixmap.stroke_path(&path, &paint_of(border), &stroke, Transform::identity(), None);
    }
    let RowId::Toolbar(slot) = row.id else {
        return;
    };
    let ink = if visible { p.accent } else { p.text_dim };
    let icon_size = 20.0 * s;
    let cx = btn.x as f32 + btn.w as f32 / 2.0;
    let cy = btn.y as f32 + btn.h as f32 * 0.30;
    draw_slot_glyph(pixmap, slot, cx, cy, icon_size * 0.42, icon_size, ink, p.swatch_border);
    // 文字在图标下方居中
    let size = 15.0 * s;
    let (tw, _) = dwrite::measure(row.label, &dwrite::FontSpec::new(size));
    let tx = btn.x as f32 + (btn.w as f32 - tw) / 2.0;
    let ty = btn.y as f32 + btn.h as f32 - size * 1.2 - 4.0 * s;
    draw_text(pixmap, tx, ty, row.label, size, ink);
}

/// 顶部预览条（UI 重设计）：左侧「预览」标签，右侧按工具栏顺序画当前可见项的迷你图标。
/// 隐藏的项不画 —— 用户改一下隐藏状态，这里立刻少一个图标。
pub(super) fn draw_preview(pixmap: &mut Pixmap, panel: &Panel, row: &Row) {
    let p = panel.palette;
    let s = panel.scale;
    let card = row.rect;
    rounded_rect(pixmap, card, (10.0 * s) as f32, p.card, Some(p.border));
    let size = 15.0 * s;
    let pad = (12.0 * s) as i32;
    let label = K::ToolbarPreview.text();
    draw_text(
        pixmap,
        (card.x + pad) as f32,
        card.y as f32 + (card.h as f32 - size * 1.2) / 2.0,
        label,
        size,
        p.text_dim,
    );
    let (label_w, _) = dwrite::measure(label, &dwrite::FontSpec::new(size));
    let icon_size = 18.0 * s;
    let gap = (4.0 * s) as i32;
    let cy = card.y as f32 + card.h as f32 / 2.0;
    let min_x = card.x + pad + label_w as i32 + (8.0 * s) as i32;
    let mut right = card.x + card.w - pad;
    for slot in ToolbarSlot::all()
        .filter(|s| panel.config.toolbar.visible(*s))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let w = icon_size as i32;
        if right - w < min_x {
            break;
        }
        right -= w;
        let cx = right as f32 + icon_size / 2.0;
        draw_slot_glyph(
            pixmap,
            slot,
            cx,
            cy,
            icon_size * 0.42,
            icon_size,
            p.text,
            p.swatch_border,
        );
        right -= gap;
    }
}

#[cfg(test)]
mod tests {
    use super::super::controls::{self, Item};
    use super::*;

    /// 页脚提示必须落在「工具栏」页最后一行之下。
    /// 这一页没有滚动条（高度固定 552），加行时若把内容顶到页脚位置，
    /// 提示会静默压住最后一排按钮 —— 这条测试就是那个「静默错误的报警器」。
    #[test]
    fn hint_sits_below_last_row() {
        for s in [1.0f32, 1.5, 2.0] {
            let layout = controls::layout(Section::Toolbar, s);
            let bottom = layout
                .items
                .iter()
                .filter_map(|item| match item {
                    Item::Row(r) => Some(r.rect.y + r.rect.h),
                    _ => None,
                })
                .max()
                .unwrap_or(0);
            // 留出 4px 呼吸空间：最后一行紧贴页脚时虽不重叠，视觉上已经糊成一块
            assert!(
                bottom as f32 + 4.0 * s <= hint_y(&layout, s),
                "@{s}x 「工具栏」页最后一行底部 {bottom} 离页脚提示 {} 太近（需 ≥4px）",
                hint_y(&layout, s)
            );
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! 「工具栏」页按钮 / 预览条的图形（UI 重设计 / ADR 0069）：工具栏元素的矢量图标与颜色色块。
//! 从 `toolbar_page` 拆出（那边保留预览条、按钮、组头与页脚提示的构图），保证单文件 ≤300 行。

use tiny_skia::{FillRule, LinearGradient, Paint, Pixmap, Point, SpreadMode, Stroke, Transform};

use crate::editor::{DEFAULT_COLORS, Gradient, SOLID_COUNT};
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::{paint_of, rounded_path, rounded_rect};
use crate::render::icon::{self, Icon};
use crate::settings::ToolbarSlot;

/// 一枚按钮 / 预览项的颜色型图标：纯色色块或渐变。
pub(super) enum SlotSwatch {
    Solid([u8; 4]),
    Gradient(Gradient),
}

/// 画一枚按钮 / 预览项的图形：颜色类画色块圆，其余画矢量图标。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_slot_glyph(
    pixmap: &mut Pixmap,
    slot: ToolbarSlot,
    cx: f32,
    cy: f32,
    swatch_r: f32,
    icon_size: f32,
    ink: [u8; 4],
    border: [u8; 4],
) {
    if let Some(sw) = slot_swatch(slot) {
        draw_swatch(pixmap, cx, cy, swatch_r, &sw, border);
    } else if let Some(icon) = slot_icon(slot) {
        icon::draw(pixmap, icon, cx, cy, icon_size, ink);
    }
}

/// 元素的图标（颜色类无矢量图标，由色块代替）。
pub(super) fn slot_icon(slot: ToolbarSlot) -> Option<Icon> {
    Some(match slot {
        ToolbarSlot::Move => Icon::Move,
        ToolbarSlot::Tool(t) => crate::overlay::toolbar::tool_icon(t),
        ToolbarSlot::Color(_) => return None,
        ToolbarSlot::Fill => Icon::Fill,
        ToolbarSlot::Line => Icon::Line,
        ToolbarSlot::Undo => Icon::Undo,
        ToolbarSlot::Redo => Icon::Redo,
        ToolbarSlot::TextRow => Icon::Text,
        ToolbarSlot::Pin => Icon::Pin,
        ToolbarSlot::Longshot => Icon::Longshot,
        ToolbarSlot::Copy => Icon::Copy,
        ToolbarSlot::Save => Icon::Save,
        ToolbarSlot::QuickSave => Icon::QuickSave,
    })
}

fn slot_swatch(slot: ToolbarSlot) -> Option<SlotSwatch> {
    match slot {
        ToolbarSlot::Color(i) if i < SOLID_COUNT => Some(SlotSwatch::Solid(DEFAULT_COLORS[i])),
        ToolbarSlot::Color(_) => Some(SlotSwatch::Gradient(Gradient::nth(DEFAULT_COLORS[0], 0))),
        _ => None,
    }
}

/// 色块圆：纯色直接填；渐变用水平线性渐变（与工具栏的渐变色块同源 stops）。
fn draw_swatch(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32, sw: &SlotSwatch, border: [u8; 4]) {
    let rect = SelRect {
        x: (cx - r).round() as i32,
        y: (cy - r).round() as i32,
        w: (r * 2.0).round() as i32,
        h: (r * 2.0).round() as i32,
    };
    match sw {
        SlotSwatch::Solid(c) => rounded_rect(pixmap, rect, r, *c, Some(border)),
        SlotSwatch::Gradient(g) => {
            let Some(path) = rounded_path(rect, r) else {
                return;
            };
            let n = g.stops.len();
            let stops: Vec<tiny_skia::GradientStop> = g
                .stops
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let t = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 };
                    tiny_skia::GradientStop::new(t, tiny_skia::Color::from_rgba8(c[0], c[1], c[2], c[3]))
                })
                .collect();
            let p0 = Point {
                x: rect.x as f32,
                y: cy,
            };
            let p1 = Point {
                x: (rect.x + rect.w) as f32,
                y: cy,
            };
            if let Some(shader) = LinearGradient::new(p0, p1, stops, SpreadMode::Pad, Transform::identity()) {
                let paint = Paint {
                    shader,
                    ..Default::default()
                };
                pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
            }
            let stroke = Stroke {
                width: 1.0,
                ..Default::default()
            };
            pixmap.stroke_path(&path, &paint_of(border), &stroke, Transform::identity(), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每个工具栏元素都能取到图形（图标或色块），不会出现空按钮。
    /// 漏映射会让某个按钮只剩文字、点了没用提示。
    #[test]
    fn every_slot_has_a_glyph() {
        for slot in crate::settings::ToolbarSlot::all() {
            let has_icon = slot_icon(slot).is_some();
            let has_swatch = slot_swatch(slot).is_some();
            assert!(has_icon ^ has_swatch, "{slot:?} 应恰好有一个图标或色块");
        }
    }
}

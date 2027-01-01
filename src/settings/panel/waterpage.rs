// SPDX-License-Identifier: GPL-3.0-only
//! 「保存 · 预设水印」子页的交互与绘制（issue #313）：四角文本框点击进入编辑（复用 `textbox`）、
//! 字体 / 颜色两个下拉复用 `savepage::select`，这里负责底色不透明度滑杆的绘制与拖动。
//! （字号比例不在设置页调：鼠标悬停在截图上的自动水印滚轮即可调，见 `overlay::wheel`。）

use tiny_skia::Pixmap;

use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::render::text as dwrite;

use super::Panel;
use super::controls::{Item, Row, RowId};
use super::row_draw::draw_text;

/// 滑杆行点击：四角文本框进入编辑 / 滑杆按下开始拖动 / 提示行吞掉点击。
pub(super) fn on_click(panel: &mut Panel, id: RowId, x: i32) -> bool {
    match id {
        RowId::WaterTopLeft | RowId::WaterTopRight | RowId::WaterBottomLeft | RowId::WaterBottomRight => {
            super::textbox::begin(panel, id);
        }
        RowId::WaterBgAlpha => {
            set_alpha_from_x(panel, x);
            panel.drag_row = Some(id);
        }
        RowId::WaterHint => {}
        _ => return false,
    }
    true
}

/// 拖动中的鼠标移动：按 x 更新滑杆值并标记待写回。
pub(super) fn drag(panel: &mut Panel, x: i32) {
    if panel.drag_row == Some(RowId::WaterBgAlpha) {
        set_alpha_from_x(panel, x);
    }
}

/// 按 x 在轨道上的比例更新底色不透明度（0–100%，按 1% 量化）。
fn set_alpha_from_x(panel: &mut Panel, x: i32) {
    let s = panel.scale;
    let layout = panel.layout();
    let Some(row) = layout.items.iter().find_map(|it| match it {
        Item::Row(r) if r.id == RowId::WaterBgAlpha => Some(r),
        _ => None,
    }) else {
        return;
    };
    let (track, _) = slider_parts(row.control, s);
    if track.w <= 0 {
        return;
    }
    let ratio = ((x - track.x) as f32 / track.w as f32).clamp(0.0, 1.0);
    let next = (ratio * 100.0).round() / 100.0;
    if (panel.config.watermark.bg_alpha - next).abs() > 1e-4 {
        panel.config.watermark.bg_alpha = next;
        panel.config_dirty = true;
    }
}

/// 轨道与右侧百分比文字的布局：绘制与命中共用。
fn slider_parts(control: SelRect, s: f32) -> (SelRect, i32) {
    let value_w = (48.0 * s) as i32;
    let tw = (control.w - value_w).max(10);
    let th = ((6.0 * s) as i32).max(4);
    let track = SelRect {
        x: control.x,
        y: control.y + (control.h - th) / 2,
        w: tw,
        h: th,
    };
    (track, value_w)
}

/// 绘制滑杆：底轨 + 已填充段 + 圆形滑块 + 右侧百分比。
pub(super) fn draw_slider(pixmap: &mut Pixmap, panel: &Panel, row: &Row) {
    let p = panel.palette;
    let s = panel.scale;
    let ratio = panel.config.watermark.bg_alpha_clamped();
    let (track, value_w) = slider_parts(row.control, s);
    // 底轨
    rounded_rect(pixmap, track, track.h as f32 * 0.5, p.border, None);
    // 已填充段
    let fill_w = (track.w as f32 * ratio).round() as i32;
    if fill_w > 0 {
        let fill = SelRect {
            x: track.x,
            y: track.y,
            w: fill_w.min(track.w),
            h: track.h,
        };
        rounded_rect(pixmap, fill, track.h as f32 * 0.5, p.accent, None);
    }
    // 滑块
    let knob = ((14.0 * s) as i32).max(8);
    let kx = track.x + fill_w - knob / 2;
    let ky = track.y + track.h / 2 - knob / 2;
    let knob_rect = SelRect {
        x: kx.clamp(track.x - knob / 2 + 1, track.x + track.w - knob / 2),
        y: ky,
        w: knob,
        h: knob,
    };
    rounded_rect(pixmap, knob_rect, knob as f32 * 0.5, p.accent, Some(p.bg));
    // 右侧百分比
    let text = format!("{}%", (ratio * 100.0).round() as i32);
    let size = 15.0 * s;
    let spec = dwrite::FontSpec::new(size);
    let (tw, _) = dwrite::measure(&text, &spec);
    let x = row.control.x + row.control.w - value_w + ((value_w as f32 - tw) / 2.0).max(0.0) as i32;
    let y = row.rect.y as f32 + (row.rect.h as f32 - size * 1.2) / 2.0;
    draw_text(pixmap, x as f32, y, &text, size, p.text);
}

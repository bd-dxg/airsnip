// SPDX-License-Identifier: GPL-3.0-only
//! 水印第二行的绘制（EDT-23）：分段按钮（文字 / 图片 / 单个 / 平铺 / 换图）、
//! 透明度与间距滑杆、行内分隔线锚点。从 `toolbar::draw` 拆出，让该文件守在 300 行硬限内。
//!
//! 滑杆**直接铺在第二行**（用户反馈：点数值再展开一层二级面板等于又藏了一次）：
//! 标签右对齐贴轨道左侧、数值左对齐贴轨道右侧，只有轨道本身是命中区。

use tiny_skia::{Pixmap, Transform};

use crate::editor::water::TILE_GAP_RANGE;
use crate::editor::{ALPHA_RANGE, Point, WaterKind};
use crate::i18n::OverlayKey;
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::overlay::toolbar::{Action, GAP_BASE, SecondRow, State};
use crate::overlay::ui::Ui;
use crate::render::text::{self, FontSpec};
use crate::theme::Palette;

use super::label::{LABEL_SIZE_BASE, centered_text};

/// 文本行里要画分隔线的锚点动作（字体族之后、字号 −+ 之前）。
const TEXT_DIVIDERS: [Action; 2] = [Action::ToggleBold, Action::FontSmaller];
/// 水印行里要画分隔线的锚点动作（图片之后、平铺之后）。
/// 两条滑杆之间不画线：分隔线位置由命中区反推，而滑杆的命中区是轨道本身、左边还隔着标签。
const WATER_DIVIDERS: [Action; 2] = [Action::WaterKind(WaterKind::Image), Action::WaterTile(false)];
/// 滑杆圆钮半径基准值（与旧二级面板一致）。
const KNOB_BASE: f32 = 5.5;
/// 轨道粗细基准值。
const TRACK_BASE: f32 = 4.0;

/// 当前第二行需要画分隔线的锚点（`SecondRow::None` 时为空）。
pub(super) fn divider_actions(row: SecondRow) -> &'static [Action] {
    match row {
        SecondRow::Text => &TEXT_DIVIDERS,
        SecondRow::Water { .. } => &WATER_DIVIDERS,
        SecondRow::None => &[],
    }
}

/// 画水印第二行的一个动作（调用方已确认它是水印行里的 Action）。
pub(super) fn action(pixmap: &mut Pixmap, r: SelRect, action: Action, state: &State, p: &Palette, ui: Ui) {
    match action {
        Action::WaterKind(k) => {
            let label = match k {
                WaterKind::Text => OverlayKey::WaterText.text(),
                WaterKind::Image => OverlayKey::WaterImage.text(),
            };
            seg_button(pixmap, r, state.water_kind == k, label, p, ui);
        }
        Action::WaterTile(tile) => {
            let label = if tile {
                OverlayKey::WaterTile.text()
            } else {
                OverlayKey::WaterSingle.text()
            };
            seg_button(pixmap, r, state.water_tile == tile, label, p, ui);
        }
        Action::WaterPickImage => {
            seg_button(pixmap, r, false, OverlayKey::WaterPickImage.text(), p, ui);
        }
        // 透明度 / 间距：拖动即调，松手一步撤销（`overlay::water_slider`）
        Action::WaterAlpha => slider(
            pixmap,
            r,
            OverlayKey::WaterAlpha.text(),
            state.water_alpha,
            ALPHA_RANGE,
            format!("{}%", (state.water_alpha * 100.0).round() as i32),
            p,
            ui,
        ),
        Action::WaterGap => slider(
            pixmap,
            r,
            OverlayKey::WaterGap.text(),
            state.water_gap,
            TILE_GAP_RANGE,
            format!("{:.2}", state.water_gap),
            p,
            ui,
        ),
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

/// 一条水印滑杆：标签（右对齐）｜ 轨道 + 圆钮 ｜ 数值（左对齐）。
/// `r` 是轨道的**命中矩形**（布局放进 `hits` 的就是它）；标签与数值由常量反推，不单独占命中区。
fn slider(
    pixmap: &mut Pixmap,
    r: SelRect,
    label: &str,
    value: f32,
    range: (f32, f32),
    shown: String,
    p: &Palette,
    ui: Ui,
) {
    let gap = ui.px(GAP_BASE);
    let spec = FontSpec::new(ui.f(LABEL_SIZE_BASE));
    // 标签右对齐到轨道左侧、数值左对齐到轨道右侧：绘制只关心这两条边界，
    // 宽度由布局按**量宽**算（重绘区域也用同一套算式，见 `Toolbar::water_slider_rect`）
    let label_rect = SelRect {
        x: 0,
        y: r.y,
        w: r.x - gap,
        h: r.h,
    };
    right_text(pixmap, label_rect, label, &spec, p.text);
    let value_rect = SelRect {
        x: r.x + r.w + gap,
        y: r.y,
        w: 0,
        h: r.h,
    };
    left_text(pixmap, value_rect, &shown, &spec, p.text_dim);

    // 轨道：底线 + 已填充段 + 圆钮（与工具栏其它控件同一套观感）
    let h = ui.f(TRACK_BASE);
    let bar = SelRect {
        x: r.x,
        y: r.y + (r.h - h as i32) / 2,
        w: r.w,
        h: h as i32,
    };
    rounded_rect(pixmap, bar, h / 2.0, p.border, None);
    let ratio = ((value - range.0) / (range.1 - range.0)).clamp(0.0, 1.0);
    let kx = r.x as f32 + ratio * (r.w - 1) as f32;
    let filled = SelRect {
        x: bar.x,
        y: bar.y,
        w: (kx - bar.x as f32).round().max(0.0) as i32,
        h: bar.h,
    };
    if filled.w > 0 {
        rounded_rect(pixmap, filled, h / 2.0, p.accent, None);
    }
    let radius = ui.f(KNOB_BASE);
    let knob = SelRect {
        x: (kx - radius).round() as i32,
        y: (r.y as f32 + r.h as f32 * 0.5 - radius).round() as i32,
        w: (radius * 2.0).round() as i32,
        h: (radius * 2.0).round() as i32,
    };
    rounded_rect(pixmap, knob, radius, p.text, Some(p.accent));
}

/// 右对齐文本（标签贴着轨道左侧）。
fn right_text(pixmap: &mut Pixmap, r: SelRect, body: &str, spec: &FontSpec, color: [u8; 4]) {
    let (tw, th) = text::measure(body, spec);
    let pos = Point::new((r.x + r.w) as f32 - tw, r.y as f32 + (r.h as f32 - th) * 0.5);
    text::draw_wrapped(pixmap, pos, body, spec, color, Transform::identity(), None);
}

/// 左对齐文本（数值贴着轨道右侧）。
fn left_text(pixmap: &mut Pixmap, r: SelRect, body: &str, spec: &FontSpec, color: [u8; 4]) {
    let (_, th) = text::measure(body, spec);
    let pos = Point::new(r.x as f32, r.y as f32 + (r.h as f32 - th) * 0.5);
    text::draw_wrapped(pixmap, pos, body, spec, color, Transform::identity(), None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;

    /// 文本行 / 水印行各自有分隔线锚点，`None` 时为空（否则会去 `hits` 里找不存在的元素）。
    #[test]
    fn dividers_follow_row_kind() {
        assert_eq!(divider_actions(SecondRow::None), &[]);
        assert_eq!(
            divider_actions(SecondRow::Text),
            &[Action::ToggleBold, Action::FontSmaller]
        );
        assert_eq!(divider_actions(SecondRow::Water { tiled: true }).len(), 2);
    }

    /// 数值格按**最宽取值**定宽：`100%` / `3.00` 都放得下，拖动时后面的元素不会左右跳。
    #[test]
    fn slider_value_fits_widest_text() {
        let ui = Ui::from_dpi(96);
        let spec = FontSpec::new(ui.f(LABEL_SIZE_BASE));
        let max = super::super::slider_value_w(ui) as f32;
        for body in ["100%", "3.00", "5%"] {
            let (w, _) = text::measure(body, &spec);
            assert!(w <= max, "数值 {body:?} 宽 {w} > {max}");
        }
    }

    /// 离屏画一条滑杆：轨道上有墨、标签与数值都在，且不画到轨道命中矩形之外太远。
    #[test]
    fn slider_paints_track_knob_and_texts() {
        let ui = Ui::from_dpi(96);
        let mut pm = Pixmap::new(400, 60).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        let pal = theme::palette(theme::Theme::Dark);
        let r = SelRect {
            x: 120,
            y: 16,
            w: 150,
            h: 26,
        };
        slider(&mut pm, r, "透明度", 0.4, ALPHA_RANGE, "40%".into(), pal, ui);
        let ink = |x0: usize, x1: usize| {
            pm.pixels()
                .iter()
                .enumerate()
                .filter(|(i, px)| (x0..x1).contains(&(i % 400)) && px.red() > 40)
                .count()
        };
        assert!(ink(r.x as usize, (r.x + r.w) as usize) > 100, "轨道与圆钮应有墨");
        // 标签在轨道左侧、数值在右侧（宽度由布局按量宽决定，这里只看边界两侧确有墨）
        assert!(ink((r.x - 60) as usize, r.x as usize) > 20, "标签应有墨");
        assert!(ink((r.x + r.w) as usize, (r.x + r.w + 60) as usize) > 10, "数值应有墨");
    }
}

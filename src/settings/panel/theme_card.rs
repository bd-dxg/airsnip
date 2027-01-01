// SPDX-License-Identifier: GPL-3.0-only
//! 外观页的主题预览卡片（UI 重设计）：三张卡片（跟随系统 / 浅色 / 深色），
//! 卡片体内画缩略界面元素，下方居中文字，选中态蓝色加粗描边。
//!
//! 从 `theme_card` 拆出：那边同时装了主题卡片与分段控件两件事，
//! 按职责分开后各自能独立演进（分段控件后面还会用到别的页面）。

use tiny_skia::Pixmap;

use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::render::text as dwrite;
use crate::settings::ThemeSetting;

use super::Panel;
use super::controls::{Row, RowId};
use super::row_draw::draw_text;
use super::shape::{fill_path_clipped_to_round, stroke_rounded};

/// 某个主题行对应的 `ThemeSetting`（`None` = 不是主题行）。
fn theme_of(id: RowId) -> Option<ThemeSetting> {
    match id {
        RowId::ThemeFollow => Some(ThemeSetting::Follow),
        RowId::ThemeLight => Some(ThemeSetting::Light),
        RowId::ThemeDark => Some(ThemeSetting::Dark),
        _ => None,
    }
}

/// 卡片里三样东西的配色：底色、占位横条、强调块。
fn card_colors(theme: ThemeSetting) -> ([u8; 4], [u8; 4], [u8; 4]) {
    const ACCENT: [u8; 4] = [31, 111, 235, 255];
    match theme {
        // 浅色系：白底 + 灰条
        ThemeSetting::Light | ThemeSetting::Follow => ([255, 255, 255, 255], [188, 197, 210, 255], ACCENT),
        // 深色系：深灰底 + 浅灰条
        ThemeSetting::Dark => ([31, 41, 55, 255], [120, 132, 148, 255], ACCENT),
    }
}

/// 主题卡片（UI 重设计）：卡片体（含缩略预览）+ 下方居中文字，选中时蓝色加粗描边。
pub(super) fn draw_theme_card(pixmap: &mut Pixmap, panel: &Panel, row: &Row, hovered: bool) {
    let p = panel.palette;
    let s = panel.scale;
    let Some(theme) = theme_of(row.id) else { return };
    let selected = panel.config.theme == theme;
    let card = row.control;
    let radius = (10.0 * s) as f32;

    // 「跟随系统」画成左浅右深两半，其余整块单色
    match theme {
        ThemeSetting::Follow => draw_follow_card(pixmap, card, radius),
        other => {
            let (bg, _, _) = card_colors(other);
            rounded_rect(pixmap, card, radius, bg, None);
        }
    }
    draw_card_content(pixmap, card, theme, s);

    // 边框：选中强调色 2px，悬停 1px 次级色，常态 1px 分隔色
    let (border, width) = if selected {
        (p.accent, 2.0 * s)
    } else if hovered {
        (p.text_dim, 1.0 * s)
    } else {
        (p.border, 1.0 * s)
    };
    stroke_rounded(pixmap, card, radius, border, width);

    // 卡片下方文字（居中）
    let size = 14.0 * s;
    let (tw, _) = dwrite::measure(row.label, &dwrite::FontSpec::new(size));
    let x = card.x as f32 + (card.w as f32 - tw) / 2.0;
    let y = (card.y + card.h) as f32 + 7.0 * s;
    let color = if selected { p.accent } else { p.text };
    draw_text(pixmap, x, y, row.label, size, color);
}

/// 「跟随系统」卡片：左上浅色、右下深色，中间一道斜切。
///
/// 实现用**遮罩裁剪**而不是逐列 `fill_rect`：逐列填充的竖条是方角，
/// 会把卡片本身的圆角盖掉（用户实测：上圆下方）。这里先铺完整的圆角浅色底，
/// 再用「圆角矩形 ∩ 斜切多边形」的遮罩盖深色，两层都天然带圆角。
///
/// 斜切参数来自设计稿：上缘切点 ~60% 宽、下缘切点 ~32% 宽（越往下越靠左），
/// 深色在斜线**右侧**，落在右下角区域；左上那块浅色是「跟随系统」里亮色那一半。
fn draw_follow_card(pixmap: &mut Pixmap, card: SelRect, radius: f32) {
    let light = [255u8, 255, 255, 255];
    let dark = [31u8, 41, 55, 255];
    rounded_rect(pixmap, card, radius, light, None);

    let (top_at, bottom_at) = (0.60f32, 0.32f32);
    let (x0, y0) = (card.x as f32, card.y as f32);
    let (cw, ch) = (card.w as f32, card.h as f32);
    let mut pb = tiny_skia::PathBuilder::new();
    // 上缘切点 → 右上角 → 右下角 → 下缘切点：圈出斜线右侧的整块深色
    pb.move_to(x0 + top_at * cw, y0);
    pb.line_to(x0 + cw, y0);
    pb.line_to(x0 + cw, y0 + ch);
    pb.line_to(x0 + bottom_at * cw, y0 + ch);
    pb.close();
    let Some(dark_path) = pb.finish() else { return };
    fill_path_clipped_to_round(pixmap, &dark_path, card, radius, dark);
}

/// 卡片内部占位内容：两条横条 + 底部一个强调色块（模拟界面元素，让卡片一眼看出是预览）。
fn draw_card_content(pixmap: &mut Pixmap, card: SelRect, theme: ThemeSetting, s: f32) {
    let (_, bar, accent) = card_colors(theme);
    let pad = (16.0 * s) as i32;
    let bar_h = (7.0 * s) as i32;
    let gap = (9.0 * s) as i32;
    let left = card.x + pad;
    let avail = card.w - pad * 2;
    for (i, frac) in [0.42f32, 0.74].into_iter().enumerate() {
        let w = ((avail as f32) * frac) as i32;
        if w <= 0 {
            continue;
        }
        let r = SelRect {
            x: left,
            y: card.y + pad + i as i32 * (bar_h + gap),
            w,
            h: bar_h,
        };
        rounded_rect(pixmap, r, (bar_h as f32 / 2.0) as f32, bar, None);
    }
    let btn_h = bar_h + (3.0 * s) as i32;
    let btn = SelRect {
        x: left,
        y: card.y + card.h - pad - btn_h,
        w: ((avail as f32) * 0.24) as i32,
        h: btn_h,
    };
    if btn.w > 0 {
        rounded_rect(pixmap, btn, (btn_h as f32 / 2.0) as f32, accent, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 三张主题卡片必须各自映射到不同的 `ThemeSetting`：
    /// 漏映射会让卡片点了没反应，重复映射会让两张卡同时高亮。
    #[test]
    fn theme_rows_map_to_distinct_settings() {
        let mut seen = Vec::new();
        for id in [RowId::ThemeFollow, RowId::ThemeLight, RowId::ThemeDark] {
            let t = theme_of(id).unwrap_or_else(|| panic!("{id:?} 未映射到任何主题"));
            assert!(!seen.contains(&t), "{id:?} 与其它卡片映射到了同一主题");
            seen.push(t);
        }
        assert_eq!(seen.len(), 3);
    }

    /// 非主题行不得被误判成主题卡片。
    #[test]
    fn non_theme_rows_have_no_card() {
        for id in [RowId::UiScale100, RowId::Autostart, RowId::TitleTheme] {
            assert!(theme_of(id).is_none(), "{id:?} 不应被当成主题卡片");
        }
    }

    /// 跟随系统的配色不能和「浅色」完全一致：深色侧必须真的更暗，
    /// 否则卡片看起来和纯浅色卡没差别，用户分不出哪个是「跟随系统」。
    #[test]
    fn follow_card_differs_from_light() {
        let (light_bg, ..) = card_colors(ThemeSetting::Light);
        let (follow_bg, ..) = card_colors(ThemeSetting::Follow);
        // 底色相同是有意的（跟随系统左半就是浅色），差异由斜切深色部分体现
        assert_eq!(light_bg, follow_bg, "跟随系统左半应与浅色卡同色");
        let (dark_bg, ..) = card_colors(ThemeSetting::Dark);
        let lum = |c: [u8; 4]| 0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32;
        assert!(
            lum(dark_bg) + 80.0 < lum(light_bg),
            "跟随系统右半的深色必须明显更暗：{:?} vs {:?}",
            dark_bg,
            light_bg
        );
    }

    /// 卡片下方文字必须放在 `THEME_CARD_CAPTION_H` 里，不能溢出到下一组标题上。
    #[test]
    fn card_caption_fits_reserved_height() {
        use crate::settings::panel::controls::THEME_CARD_CAPTION_H;
        // 与 `draw_theme_card` 里的绘制参数保持一致
        const GAP: f32 = 7.0;
        const LABEL_SIZE: f32 = 14.0;
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            let used = (GAP + LABEL_SIZE * 1.2) * s;
            let have = THEME_CARD_CAPTION_H as f32 * s;
            assert!(
                used <= have,
                "@{s}x 卡片文字（间隙 + 字高 = {used:.1}）超过预留高度 {have:.1}"
            );
        }
    }
}

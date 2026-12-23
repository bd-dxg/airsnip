// SPDX-License-Identifier: GPL-3.0-only
//! 首屏快捷键提示的几何与绘制（issue #271 / ADR 0057）：
//! 面板落点（固定左下角）、行文案量测与绘制。
//! 显示判据与鼠标避让（压上去就隐藏）见 `super`。

use tiny_skia::{Pixmap, Transform};

use crate::editor::Point;
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::overlay::ui::Ui;
use crate::render::text::{self as dwrite, FontSpec};

/// 离屏幕边缘的留白（基准像素）。
pub(in crate::overlay) const MARGIN_BASE: f32 = 12.0;

/// 离屏幕边缘留白的像素值（落点与避让计算共用）。
pub(in crate::overlay) fn margin_px(ui: Ui) -> i32 {
    ui.px(MARGIN_BASE)
}

/// 面板内边距。
const PAD_BASE: f32 = 14.0;
/// 面板圆角。
const RADIUS_BASE: f32 = 10.0;
/// 键名列与说明列之间的间距。
const COL_GAP_BASE: f32 = 18.0;
/// 行与行之间的间距。
const ROW_GAP_BASE: f32 = 10.0;
/// 键名字号：等宽字体，与说明同一档。**不许再用 11～12 那一档**（ADR 0055 已踩过两次）。
const KEY_FONT_BASE: f32 = 20.0;
/// 说明字号。
const DESC_FONT_BASE: f32 = 20.0;

/// 面板底色：固定深色不透明底 + 白字，在任意截图内容上都清晰（与 `toast` 同一口径，
/// 不跟主题走——覆盖层下面是用户的画面，不是我们的界面）。
const BG: [u8; 4] = [28, 28, 28, 232];
const BORDER: [u8; 4] = [255, 255, 255, 46];
const DESC_FG: [u8; 4] = [255, 255, 255, 240];
const KEY_FG: [u8; 4] = [122, 184, 255, 255];

/// 面板落点（纯几何，便于单测）：贴左侧、离开边缘 `MARGIN_BASE`、纵向贴底。
///
/// 固定左下角。ADR 0057 修订：不做让位动画，鼠标压上去就隐藏——位置不跟任何候选漂移，
/// 也就不存在「目标在一帧内变了好几次」这类问题。
///
/// 面板比屏幕还大时（极小屏 / 200% 缩放下的英文长句）无法完整放下：此时仍把**左上角锚在
/// `m` 上**，让它往右下溢出——文字从可见处起排，总好过为了「完整在屏内」把首字推出屏外。
/// 也正因此不需要屏幕宽度：横向永远是 `m`。
pub(in crate::overlay) fn place_panel(size: (i32, i32), vh: i32, ui: Ui) -> SelRect {
    let (w, h) = size;
    let m = margin_px(ui);
    SelRect {
        x: m,
        // 放得下就贴底；放不下就顶到 `m`（与 `x` 同一取舍：保上 / 左边界）
        y: (vh - m - h).max(m),
        w,
        h,
    }
}

/// 面板尺寸：两列文字 + 内边距，再留 2px 给描边。
pub(in crate::overlay) fn panel_size(rows: &[(String, &'static str)], ui: Ui) -> Option<(i32, i32)> {
    if rows.is_empty() {
        return None;
    }
    let m = metrics(rows, ui);
    let pad = ui.f(PAD_BASE);
    let w = (pad * 2.0 + m.key_w + ui.f(COL_GAP_BASE) + m.desc_w).ceil() as i32 + 2;
    let h =
        (pad * 2.0 + m.row_h * rows.len() as f32 + ui.f(ROW_GAP_BASE) * (rows.len() as f32 - 1.0)).ceil() as i32 + 2;
    Some((w, h))
}

/// 行文案量测结果（键名列宽 / 说明列宽 / 行高），量尺寸与绘制共用一份，避免两处各算一次而错位。
struct Metrics {
    key: FontSpec,
    desc: FontSpec,
    key_w: f32,
    desc_w: f32,
    row_h: f32,
}

fn metrics(rows: &[(String, &'static str)], ui: Ui) -> Metrics {
    let mut key = FontSpec::mono(ui.f(KEY_FONT_BASE));
    key.bold = true;
    let mut desc = FontSpec::new(ui.f(DESC_FONT_BASE));
    // 粗体：4K 上提示面板占屏面积更大、更醒目（issue #302 后续反馈），1080p 靠 Ui 缩放回落
    desc.bold = true;
    let (mut key_w, mut desc_w, mut row_h) = (0.0f32, 0.0f32, 0.0f32);
    for (k, d) in rows {
        let (kw, kh) = dwrite::measure(k, &key);
        let (dw, dh) = dwrite::measure(d, &desc);
        key_w = key_w.max(kw);
        desc_w = desc_w.max(dw);
        row_h = row_h.max(kh).max(dh);
    }
    Metrics {
        key,
        desc,
        key_w,
        desc_w,
        row_h,
    }
}

/// 绘制提示（屏幕显示层，不进导出烘焙）。
pub(in crate::overlay) fn paint(pixmap: &mut Pixmap, rect: SelRect, rows: &[(String, &'static str)], ui: Ui) {
    if rows.is_empty() {
        return;
    }
    rounded_rect(pixmap, rect, ui.f(RADIUS_BASE), BG, Some(BORDER));
    let m = metrics(rows, ui);
    let pad = ui.f(PAD_BASE);
    let gap = ui.f(ROW_GAP_BASE);
    let x0 = rect.x as f32 + pad;
    let mut y = rect.y as f32 + pad;
    for (k, d) in rows {
        // 键名与说明都按本行最高项纵向居中
        let (_, kh) = dwrite::measure(k, &m.key);
        let (_, dh) = dwrite::measure(d, &m.desc);
        dwrite::draw(
            pixmap,
            Point::new(x0, y + (m.row_h - kh) / 2.0),
            k,
            &m.key,
            KEY_FG,
            Transform::identity(),
        );
        dwrite::draw(
            pixmap,
            Point::new(x0 + m.key_w + ui.f(COL_GAP_BASE), y + (m.row_h - dh) / 2.0),
            d,
            &m.desc,
            DESC_FG,
            Transform::identity(),
        );
        y += m.row_h + gap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 字号下限（AGENTS.md「界面字号不得偏小」）：键名与说明都是正文级，
    /// 不许回落到 11～12 那一档（ADR 0055 的取色浮层已踩过两次）；
    /// 4K 反馈偏小后基准字号提到 20 并粗体，把下限钉在新档位。
    #[test]
    fn fonts_are_not_tiny() {
        assert!(KEY_FONT_BASE >= 20.0, "键名 {KEY_FONT_BASE} 偏小");
        assert!(DESC_FONT_BASE >= 20.0, "说明 {DESC_FONT_BASE} 偏小");
    }

    /// 固定落在左下角、贴左侧、完整在屏幕内。
    #[test]
    fn panel_sits_bottom_left_inside_screen() {
        let ui = Ui::from_dpi(96);
        for (vw, vh) in [(1920, 1080), (1366, 768), (3840, 2160)] {
            let size = (240, 120);
            let r = place_panel(size, vh, ui);
            assert!(r.x >= 0 && r.x + r.w <= vw, "越出屏幕：{r:?}");
            assert!(r.y >= 0 && r.y + r.h <= vh, "越出屏幕：{r:?}");
            assert_eq!(r.x, margin_px(ui), "应贴左侧留白：{r:?}");
            assert_eq!(r.y + r.h, vh - margin_px(ui), "应贴底：{r:?}");
        }
    }

    /// 屏比面板还小时：保左上边界（`m`），向右下溢出，而不是把首字推出屏外。
    #[test]
    fn tiny_screen_keeps_top_left_anchor() {
        let ui = Ui::from_scale(2.0);
        let m = margin_px(ui);
        // 面板比屏还大（640×360 屏 / 1200×800 面板）
        let r = place_panel((1200, 800), 360, ui);
        assert_eq!(r.x, m, "左边界必须锚在留白处：{r:?}");
        assert_eq!(r.y, m, "上边界必须锚在留白处：{r:?}");
        assert_eq!((r.w, r.h), (1200, 800), "尺寸不该被改：{r:?}");
    }

    /// 尺寸恰好放得下时仍贴左下（与上一条的分界：不得因放宽而失掉「贴底」）。
    #[test]
    fn exactly_fitting_panel_sticks_to_bottom_left() {
        let ui = Ui::from_scale(2.0);
        let m = margin_px(ui);
        let vh = 360;
        let size = (120, vh - 2 * m);
        let r = place_panel(size, vh, ui);
        assert_eq!(r.x, m, "{r:?}");
        assert_eq!(r.y + r.h, vh - m, "应贴底：{r:?}");
    }

    /// 四门语言 × 四档缩放：面板宽度不得吃掉大半屏（口径屏宽 1/3：
    /// 4K 反馈偏小后字号提到 20 粗体，日文 @1x 约 550px，1080p 下仍只占约 29%）。
    /// 说明文字变长在这里失败——去找更短的译法，而不是缩字号（ADR 0057 / ADR 0047 §5）。
    #[test]
    fn panel_fits_screen_in_every_language() {
        use crate::i18n::{self, Key, Lang, OverlayKey};
        for lang in Lang::ALL {
            for s in [1.0f32, 1.25, 1.5, 2.0] {
                let ui = Ui::from_scale(s);
                let mut key = FontSpec::mono(ui.f(KEY_FONT_BASE));
                key.bold = true;
                let mut desc = FontSpec::new(ui.f(DESC_FONT_BASE));
                desc.bold = true;
                let mut key_w = 0.0f32;
                let mut desc_w = 0.0f32;
                // 普通截图首屏行 + 贴图编辑行（issue #302）都要过宽度上限
                let pin_key = i18n::text(lang, Key::Overlay(OverlayKey::HintPinSaveKey));
                for k in ["Esc", "Shift+F1", "ホイール", pin_key] {
                    key_w = key_w.max(dwrite::measure(k, &key).0);
                }
                for k in [
                    OverlayKey::HintFullscreen,
                    OverlayKey::HintLastArea,
                    OverlayKey::HintWheelLevel,
                    OverlayKey::HintRecapture,
                    OverlayKey::HintExit,
                    OverlayKey::HintPinSave,
                    OverlayKey::TipUndo,
                    OverlayKey::HintPinCancel,
                ] {
                    desc_w = desc_w.max(dwrite::measure(i18n::text(lang, Key::Overlay(k)), &desc).0);
                }
                let w = ui.f(PAD_BASE) * 2.0 + key_w + ui.f(COL_GAP_BASE) + desc_w + 2.0;
                let vw = 1920.0 * s;
                assert!(
                    w <= vw / 3.0,
                    "{lang:?} @{s}x 提示宽 {w:.0}px 超过屏宽 1/3（{vw:.0}px）"
                );
            }
        }
    }
}

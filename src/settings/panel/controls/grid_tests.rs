// SPDX-License-Identifier: GPL-3.0-only
//! 设置面板多列网格的布局测试（ADR 0068 / issue #325）：四语 × 四缩放下两页网格
//! 每格都装得下「标签 + 控件」且至少 2 列；通用页 8 个开关确实同 y 多列成行，
//! 整行控件（语言 / 日志按钮 / 配置路径）依次排在网格之后。

use std::sync::Arc;

use crate::i18n::{Key, Lang, SettingsKey as K};
use crate::render::text::{self, FontSpec};

use super::{
    CELL_GAP, CELL_PAD, GRID_GAP, GRID_MAX_COLS, Item, RowId, RowKind, Section, TOGGLE_W, content_span, grid_columns,
    layout,
};

/// 通用页开关的网格标签（含动态文案的两态，与 `grid_pages::general_rows` 一致）。
fn general_labels(lang: Lang) -> Vec<&'static str> {
    [
        K::GeneralAutostart,
        K::GeneralConfirmCancel,
        K::GeneralPinOriginal,
        K::GeneralPinCenter,
        K::GeneralDoubleClickCopy,
        K::GeneralDoubleClickPin,
        K::GeneralWindowSnap,
        K::GeneralControlSnap,
        K::GeneralKeyHints,
        K::GeneralColorPicker,
    ]
    .into_iter()
    .map(|k| crate::i18n::text(lang, Key::Settings(k)))
    .collect()
}

/// 外观页的网格标签：主题三选 + 界面缩放六项。
fn appearance_labels(lang: Lang) -> Vec<&'static str> {
    let mut v = vec![
        crate::i18n::text(lang, Key::Settings(K::ThemeFollowSystem)),
        crate::i18n::text(lang, Key::Settings(K::ThemeLight)),
        crate::i18n::text(lang, Key::Settings(K::ThemeDark)),
    ];
    v.extend(
        crate::settings::UiScale::ALL
            .iter()
            .map(|m| crate::i18n::text(lang, Key::Settings(k_of_scale(*m)))),
    );
    v
}

fn k_of_scale(m: crate::settings::UiScale) -> K {
    use crate::settings::UiScale::*;
    match m {
        Auto => K::ScaleAuto,
        P100 => K::Scale100,
        P125 => K::Scale125,
        P150 => K::Scale150,
        P175 => K::Scale175,
        P200 => K::Scale200,
    }
}

/// 四语 × 四缩放：两页网格的每一格都装得下「标签 + 控件」，且列数不超上限；
/// 每种语言都至少 2 列（否则又变回竖排，重排失去意义）。
#[test]
fn grid_cells_fit_for_every_language_and_scale() {
    for lang in Lang::ALL {
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            let (_, width) = content_span(s);
            let gap = (GRID_GAP as f32 * s) as i32;
            let cellpad = (CELL_PAD as f32 * s) as i32;
            let cellgap = (CELL_GAP as f32 * s) as i32;
            let toggle = (TOGGLE_W as f32 * s) as i32;
            let spec = FontSpec::from_parts(&Arc::from(lang.ui_family()), 16.0 * s, false, false);
            for (page, labels) in [
                ("general", general_labels(lang)),
                ("appearance", appearance_labels(lang)),
            ] {
                let cols = grid_columns(lang, &labels, s, width);
                assert!(
                    (1..=GRID_MAX_COLS).contains(&cols),
                    "{lang:?} @{s}x {page}：列数 {cols} 超出范围"
                );
                let cell_w = (width - gap * (cols as i32 - 1)) / cols as i32;
                let room = cell_w - cellgap - 2 * cellpad - toggle;
                for label in &labels {
                    let (lw, _) = text::measure(label, &spec);
                    assert!(
                        lw as i32 <= room,
                        "{lang:?} @{s}x {page}：标签「{label}」量宽 {lw} 放不进单元格（标签区 {room}，{cols} 列）"
                    );
                }
                assert!(
                    cols >= 2,
                    "{lang:?} @{s}x {page}：应至少排 2 列（否则又变回竖排），实际 {cols}"
                );
            }
        }
    }
}

/// 网格单元格的控件紧跟标签右侧（`CELL_GAP`）：不压标签、不贴格子右缘；动态文案（贴图位置 /
/// 双击动作）按两态中较长者定位，开态文字更长时（如日文「ピン留め」）也不会压到控件
/// （issue #325 回归）。
#[test]
fn grid_cell_control_follows_its_label() {
    let l = layout(Section::General, 1.0);
    let lang = crate::i18n::current();
    let spec = FontSpec::new(16.0);
    let mut checked = 0;
    for it in &l.items {
        let Item::Row(r) = it else { continue };
        if r.kind != RowKind::Toggle {
            continue;
        }
        let alt = match r.id {
            RowId::PinPosCenter => Some(crate::i18n::text(lang, Key::Settings(K::GeneralPinCenter))),
            RowId::DoubleClick => Some(crate::i18n::text(lang, Key::Settings(K::GeneralDoubleClickPin))),
            _ => None,
        };
        let label_w = text::measure(r.label, &spec).0;
        let need = alt.map(|a| text::measure(a, &spec).0.max(label_w)).unwrap_or(label_w) as i32;
        let label_end = r.rect.x + r.label_pad + need;
        assert!(
            r.control.x >= label_end,
            "{:?}：控件压到标签（label_end {label_end}，control.x {}）",
            r.id,
            r.control.x
        );
        assert!(
            r.control.x - label_end <= CELL_GAP + 1,
            "{:?}：控件离自己标签太远（{}px > CELL_GAP {CELL_GAP}）",
            r.id,
            r.control.x - label_end
        );
        checked += 1;
    }
    assert_eq!(checked, 8, "应检查通用页 8 个开关格");
}

/// 通用页布局：8 个开关确实排成同一行的多列网格，整行控件排在网格之后；
/// 网格占据的行数少于 8（否则就是没生效的单列竖排）。
#[test]
fn general_page_rows_use_multi_column_grid() {
    let l = layout(Section::General, 1.0);
    let mut toggle_ys: Vec<i32> = Vec::new();
    let mut grid_toggles = 0usize;
    let (mut lang_y, mut log_y, mut path_y) = (0, 0, 0);
    for it in &l.items {
        let Item::Row(r) = it else { continue };
        match r.id {
            RowId::Lang => lang_y = r.rect.y,
            RowId::OpenLogFolder => log_y = r.rect.y,
            RowId::ConfigPath => path_y = r.rect.y,
            _ if r.kind == RowKind::Toggle => {
                grid_toggles += 1;
                if !toggle_ys.contains(&r.rect.y) {
                    toggle_ys.push(r.rect.y);
                }
            }
            _ => {}
        }
    }
    assert_eq!(grid_toggles, 8, "通用页应有 8 个开关");
    assert!(
        toggle_ys.len() < grid_toggles,
        "8 个开关应至少有两格同一行，实际行 y：{toggle_ys:?}"
    );
    assert!(
        lang_y > 0 && log_y > lang_y && path_y > log_y,
        "语言 / 日志按钮 / 配置路径应依次排在网格之后：{lang_y}, {log_y}, {path_y}"
    );
}

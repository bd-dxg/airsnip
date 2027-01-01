// SPDX-License-Identifier: GPL-3.0-only
//! 分类内容行（M3）：每一页要放哪些行、按什么几何排。
//! 从 `layout` 拆出（ADR 0041 的「保存」页与快捷键子页签把那边撑过 300 行）：
//! 几何原语（`mk_row` 等）留在 `layout`，这里只负责「哪一页有哪些行」。

use crate::i18n::SettingsKey as K;
use crate::overlay::geometry::SelRect;

use super::toolbar_layout::toolbar_rows;
use super::{
    CELLPAD, GRID_GAP, Item, KEY_ROW_H, KeyGroup, KeyRowSpec, NAV_W, PAD, QR_ROW_H, ROW_H, RowId, RowKind, SaveTab,
    Section, TabId, TabPlace, W, appearance_rows, general_rows, mk_key_cell, mk_row, mk_row_tall, mk_row_wide, rows_of,
    save_tab_specs, tab_bar, tab_bar_at,
};

/// 指定分类的内容行（`group` 只影响快捷键页：画哪一组的键帽；
/// `save_tab` 只影响保存页：画「保存」还是「预设水印」子页）。
/// `bar` 回传子页签分段控件的外框。
pub(super) fn section_rows(
    section: Section,
    y0: i32,
    s: f32,
    group: KeyGroup,
    save_tab: SaveTab,
    bar: &mut Option<SelRect>,
    items: &mut Vec<Item>,
) {
    let mut y = y0;
    let push = |id: RowId, kind: RowKind, label: &'static str, y: &mut i32, items: &mut Vec<Item>| {
        items.push(Item::Row(mk_row(id, kind, label, *y, s)));
        *y += (ROW_H as f32 * s) as i32;
    };
    match section {
        // 开关网格页（ADR 0068 / issue #325）：格子清单与排布在 `grid`（sections 保持 ≤300 行）
        Section::General => {
            general_rows(items, y0, s);
        }
        Section::Toolbar => toolbar_rows(y, s, items),
        Section::Hotkeys => hotkey_rows(y0, s, group, bar, items),
        Section::Save => match save_tab {
            SaveTab::Save => save_rows(y0, s, bar, items),
            SaveTab::Watermark => watermark_rows(y0, s, bar, items),
        },
        Section::Appearance => {
            appearance_rows(items, y0, s);
        }
        Section::About => {
            push(RowId::About, RowKind::About, K::AboutAppName.text(), &mut y, items);
            push(RowId::Homepage, RowKind::Link, K::AboutHomepage.text(), &mut y, items);
            push(RowId::Repo, RowKind::Link, K::AboutRepo.text(), &mut y, items);
            push(RowId::Licenses, RowKind::Link, K::AboutLicenses.text(), &mut y, items);
            push(
                RowId::CheckUpdate,
                RowKind::Button,
                K::AboutCheckUpdate.text(),
                &mut y,
                items,
            );
            // 更新模式（SYS-7 / ADR 0061，issue #282）：三档下拉——关闭 / 仅检查并提示 / 后台静默更新。
            // 行高不变（仍是 ROW_H），关于页本来就没竖向余量。
            push(
                RowId::AutoCheckUpdate,
                RowKind::Select,
                K::AboutAutoCheck.text(),
                &mut y,
                items,
            );
            let qh = (QR_ROW_H as f32 * s) as i32;
            items.push(Item::Row(mk_row_tall(
                RowId::Reward,
                RowKind::Qr,
                K::AboutReward.text(),
                y,
                s,
                qh,
            )));
        }
    }
}

/// 快捷键页（ADR 0041）：一排**分段控件**式子页签 + 当前组的两列键帽（标签左、键帽右）。
fn hotkey_rows(y0: i32, s: f32, group: KeyGroup, bar: &mut Option<SelRect>, items: &mut Vec<Item>) {
    let w = (W as f32 * s) as i32;
    let nav_w = (NAV_W as f32 * s) as i32;
    let pad = (PAD as f32 * s) as i32;
    let cellpad = (CELLPAD as f32 * s) as i32;
    let gap = (GRID_GAP as f32 * s) as i32;
    let row_h = (KEY_ROW_H as f32 * s) as i32;
    // 单元格左缘让出 CELLPAD，使单元格内标签与整行标签（NAV_W+PAD）对齐
    let cell_x0 = nav_w + pad - cellpad;
    // 子页签：等宽单元格拼成一条分段控件（外框由 `draw` 统一画）
    // UI 重设计：移到右上角、与节标题同行（ADR 0069）。
    // y 取 8（1×）而不是 0：标题文字从 12 开始、高 24（中心 24），
    // 页签高 32 要居中于此，8 + 16 = 24。
    let specs: Vec<(TabId, &'static str)> = KeyGroup::ALL.iter().map(|g| (TabId::Key(*g), g.title())).collect();
    tab_bar_at((8.0 * s) as i32, s, &specs, bar, items, TabPlace::TopRight);
    let rows: Vec<&KeyRowSpec> = rows_of(group).collect();
    // 列数只在 `controls::card::KEYCAP_COLS` 一处定义（卡片高度与 cell 宽度共用）。
    let cols = super::card::keycap_cols() as usize;
    let cell_w = (w - pad + cellpad - cell_x0 - gap * (cols as i32 - 1)) / cols as i32;
    // 键帽行整体下移一个卡片内边距：卡片上缘 = `y0`，才能落在标题下方，
    // 而不是上探到标题里（首版未偏移，卡片上缘 = `y0 - pad`，压住了标题）。
    let y_start = y0 + pad;
    for (i, spec) in rows.iter().enumerate() {
        let col = (i % cols) as i32;
        let row = (i / cols) as i32;
        let x = cell_x0 + col * (cell_w + gap);
        let y = y_start + row * row_h;
        items.push(Item::Row(mk_key_cell(spec.id, spec.label.text(), x, y, cell_w, s)));
    }
    // 底部提示与按钮（UI 重设计）：紧跟卡片下方一行，提示在左、按钮在右。
    // footer 的 y **不跟着本组行数走**（否则切页签上下跳）：取最高一组的排数。
    // 卡片底 = 首行顶 + 排数*行高 + 卡片内边距（`CARD_PAD`，不是 `PAD`）
    // 卡片高度按**本组实际排数**算（设计稿：截图组 2 行卡片就只高两行）；
    // 切页签时卡片高度变化是预期的，不取最高组。
    let max_lines = super::card::keycap_lines(rows.len());
    let card_pad = (super::card::CARD_PAD as f32 * s) as i32;
    let card_bottom = y_start + max_lines * row_h + card_pad;
    let footer_y = card_bottom + (8.0 * s) as i32;
    items.push(Item::Row(mk_row(
        RowId::Widenote,
        RowKind::Readonly,
        K::KeyHintLabel.text(),
        footer_y,
        s,
    )));
    items.push(Item::Row(mk_row(RowId::ResetKeys, RowKind::Button, "", footer_y, s)));
}

/// 「保存」页（OUT-2 / ADR 0041）：快速保存设置。
/// 路径拆成两段——**目录靠资源管理器选**（只读一行，点击即弹文件夹选择器），
/// **文件名才可手改**（可含变量）。
/// issue #313 起顶部拆成「保存 / 水印」两个子页签，原内容在「保存」子页。
fn save_rows(y0: i32, s: f32, bar: &mut Option<SelRect>, items: &mut Vec<Item>) {
    let specs = save_tab_specs();
    let mut y = tab_bar(y0, s, &specs, bar, items);
    let push = |id: RowId, kind: RowKind, label: &'static str, y: &mut i32, items: &mut Vec<Item>| {
        items.push(Item::Row(mk_row(id, kind, label, *y, s)));
        *y += (ROW_H as f32 * s) as i32;
    };
    push(RowId::SaveNotify, RowKind::Toggle, K::SaveNotify.text(), &mut y, items);
    push(RowId::SaveCopy, RowKind::Toggle, K::SaveAlsoCopy.text(), &mut y, items);
    // 保存位置与预览都撑到内容区右缘：目录与完整路径都要看得见，不能被 260px 控件区截成尾巴
    let wide = |id, kind, label: &'static str, y: &mut i32, items: &mut Vec<Item>| {
        let spec = crate::render::text::FontSpec::new(16.0 * s);
        let (lw, _) = crate::render::text::measure(label, &spec);
        items.push(Item::Row(mk_row_wide(id, kind, label, lw, *y, s)));
        *y += (ROW_H as f32 * s) as i32;
    };
    wide(RowId::QuickDir, RowKind::Readonly, K::SaveDir.text(), &mut y, items);
    wide(RowId::QuickName, RowKind::TextInput, K::SaveName.text(), &mut y, items);
    push(RowId::QuickFormat, RowKind::Select, K::SaveFormat.text(), &mut y, items);
    push(
        RowId::QuickOnExist,
        RowKind::Select,
        K::SaveOnExist.text(),
        &mut y,
        items,
    );
    wide(
        RowId::QuickPreview,
        RowKind::Readonly,
        K::SavePreview.text(),
        &mut y,
        items,
    );
    push(RowId::SaveOpenFolder, RowKind::Button, "", &mut y, items);
    push(RowId::VarHelp, RowKind::Button, "", &mut y, items);
}

/// 「保存 · 预设水印」子页（issue #313）：四角文本框 + 字体 / 颜色 / 黑底不透明度 + 占位符提示。
fn watermark_rows(y0: i32, s: f32, bar: &mut Option<SelRect>, items: &mut Vec<Item>) {
    let specs = save_tab_specs();
    let mut y = tab_bar(y0, s, &specs, bar, items);
    let wide = |id: RowId, label: &'static str, y: &mut i32, items: &mut Vec<Item>| {
        let spec = crate::render::text::FontSpec::new(16.0 * s);
        let (lw, _) = crate::render::text::measure(label, &spec);
        items.push(Item::Row(mk_row_wide(id, RowKind::TextInput, label, lw, *y, s)));
        *y += (ROW_H as f32 * s) as i32;
    };
    wide(RowId::WaterTopLeft, K::WaterTopLeft.text(), &mut y, items);
    wide(RowId::WaterTopRight, K::WaterTopRight.text(), &mut y, items);
    wide(RowId::WaterBottomLeft, K::WaterBottomLeft.text(), &mut y, items);
    wide(RowId::WaterBottomRight, K::WaterBottomRight.text(), &mut y, items);
    let push = |id: RowId, kind: RowKind, label: &'static str, y: &mut i32, items: &mut Vec<Item>| {
        items.push(Item::Row(mk_row(id, kind, label, *y, s)));
        *y += (ROW_H as f32 * s) as i32;
    };
    push(RowId::WaterFont, RowKind::Select, K::WaterFont.text(), &mut y, items);
    push(RowId::WaterColor, RowKind::Select, K::WaterColor.text(), &mut y, items);
    push(
        RowId::WaterBgAlpha,
        RowKind::Slider,
        K::WaterBgAlpha.text(),
        &mut y,
        items,
    );
    push(RowId::WaterHint, RowKind::Readonly, K::WaterHint.text(), &mut y, items);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use crate::render::text::{self, FontSpec};
    use crate::settings::panel::controls::CONTROL_W;
    use std::sync::Arc;

    fn label_spec(lang: Lang, s: f32) -> FontSpec {
        FontSpec::from_parts(&Arc::from(lang.ui_family()), 16.0 * s, false, false)
    }

    /// 工具栏页列数：中文 5 列（与引入 i18n 前一致），英文 / 日文自动降到 4 列。
    /// 这条是「加语言不改代码」的实测锚点 —— 掉到 3 列说明文案变长了，
    /// 去缩短标签，而不是继续降列数（3 列会把页高顶爆）。
    /// 整行标签的可用宽：内容区左到控件区（固定 260）左。
    fn label_room(s: f32) -> f32 {
        let w = (W as f32 * s) as i32;
        let nav_w = (NAV_W as f32 * s) as i32;
        let pad = (PAD as f32 * s) as i32;
        (w - pad - (CONTROL_W as f32 * s) as i32) as f32 - (nav_w + pad) as f32
    }

    /// 四门语言 × 四档缩放：与右侧控件区并排显示的行标签都不得溢到控件区。
    /// 控件重叠是「量宽没跟语言走」最直接的后果，而它只能在真字体下量出来。
    #[test]
    fn row_labels_do_not_overlap_controls() {
        // 与 260px 控件区并排出现的行标签（QuickDir / QuickName / QuickPreview 等
        // wide 行例外：它们的控件区撑到内容区右缘）
        const ROW_LABELS: &[K] = &[
            K::GeneralAutostart,
            K::GeneralConfirmCancel,
            K::GeneralLanguage,
            K::GeneralPinOriginal,
            K::GeneralPinCenter,
            K::GeneralDoubleClickCopy,
            K::GeneralDoubleClickPin,
            K::GeneralWindowSnap,
            K::GeneralControlSnap,
            K::GeneralKeyHints,
            K::GeneralColorPicker,
            K::GeneralOpenLogFolder,
            K::GeneralConfigPath,
            K::SaveNotify,
            K::SaveAlsoCopy,
            K::SaveFormat,
            K::SaveOnExist,
            K::ThemeFollowSystem,
            K::ThemeLight,
            K::ThemeDark,
            K::ScaleAuto,
            K::Scale100,
            K::Scale125,
            K::Scale150,
            K::Scale175,
            K::Scale200,
            K::AboutAppName,
            K::AboutHomepage,
            K::AboutRepo,
            K::AboutLicenses,
            K::AboutCheckUpdate,
            K::AboutAutoCheck,
            K::AboutReward,
            K::KeyHintLabel,
        ];
        for lang in Lang::ALL {
            for s in [1.0f32, 1.25, 1.5, 2.0] {
                let spec = label_spec(lang, s);
                // 留 8px 间隙，免贴到控件上
                let room = label_room(s) - 8.0 * s;
                for k in ROW_LABELS {
                    let label = crate::i18n::text(lang, crate::i18n::Key::Settings(*k));
                    let (lw, _) = text::measure(label, &spec);
                    assert!(
                        lw <= room,
                        "{lang:?} @{s}x：行标签「{label}」量宽 {lw:.1} 超过可用 {room:.1}"
                    );
                }
            }
        }
    }
}

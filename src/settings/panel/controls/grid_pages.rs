// SPDX-License-Identifier: GPL-3.0-only
//! 使用多列网格的两页布局（ADR 0068 / issue #325）：通用页的开关网格 + 三行整行、
//! 外观页的主题三选与界面缩放网格。网格引擎（量宽列数 / 缓存 / 填格）在 `grid`。

use crate::i18n::SettingsKey as K;
use crate::overlay::geometry::SelRect;
use crate::render::text::{self, FontSpec};

use super::{
    GRID_GAP, GROUP_TITLE_H, Grid, GridSpec, HOVER_PAD, Item, ROW_H, Row, RowId, RowKind, SEGMENT_H, TAB_INSET,
    THEME_CARD_CAPTION_H, THEME_CARD_H, content_span, grid_rows, mk_row, mk_row_wide, ui_scale_row,
};

/// 通用页（ADR 0068 / issue #325）：8 个开关排成多列网格（保持原来自上而下的开关顺序、
/// 行主序填充；动态文案的两态都参与量宽），语言下拉 / 长截图日志按钮 / 配置文件位置
/// 三行仍各占整行，排在网格之后。
pub(super) fn general_rows(items: &mut Vec<Item>, y0: i32, s: f32) {
    // 贴图位置与双击动作两行文案随开关状态变（ADR 0036，`draw::toggle_label`），
    // 这里写默认（关）态文案作兼底，两态都参与量宽。
    let toggles = [
        GridSpec {
            id: RowId::Autostart,
            kind: RowKind::Toggle,
            label: K::GeneralAutostart.text(),
            alt: None,
        },
        GridSpec {
            id: RowId::ConfirmCancel,
            kind: RowKind::Toggle,
            label: K::GeneralConfirmCancel.text(),
            alt: None,
        },
        GridSpec {
            id: RowId::PinPosCenter,
            kind: RowKind::Toggle,
            label: K::GeneralPinOriginal.text(),
            alt: Some(K::GeneralPinCenter.text()),
        },
        GridSpec {
            id: RowId::DoubleClick,
            kind: RowKind::Toggle,
            label: K::GeneralDoubleClickCopy.text(),
            alt: Some(K::GeneralDoubleClickPin.text()),
        },
        GridSpec {
            id: RowId::WindowSnap,
            kind: RowKind::Toggle,
            label: K::GeneralWindowSnap.text(),
            alt: None,
        },
        GridSpec {
            id: RowId::ControlSnap,
            kind: RowKind::Toggle,
            label: K::GeneralControlSnap.text(),
            alt: None,
        },
        GridSpec {
            id: RowId::KeyHints,
            kind: RowKind::Toggle,
            label: K::GeneralKeyHints.text(),
            alt: None,
        },
        GridSpec {
            id: RowId::ColorPicker,
            kind: RowKind::Toggle,
            label: K::GeneralColorPicker.text(),
            alt: None,
        },
    ];
    let mut y = grid_rows(
        items,
        &Grid {
            tag: "general-toggles",
            specs: &toggles,
        },
        y0,
        s,
    );
    let row_h = (ROW_H as f32 * s) as i32;
    // 界面语言（I18N-1 / ADR 0047）：一行真下拉，选项 = 跟随系统 + 四门语言。
    items.push(Item::Row(mk_row(
        RowId::Lang,
        RowKind::Select,
        K::GeneralLanguage.text(),
        y,
        s,
    )));
    y += row_h;
    // 长截图日志（SYS-9 / ADR 0046，issue #200）：日志常开，只给把文件取出来的入口；
    // 标签兼写隐私边界（不含密码 / 可删）。
    items.push(Item::Row(mk_row(
        RowId::OpenLogFolder,
        RowKind::Button,
        K::GeneralOpenLogFolder.text(),
        y,
        s,
    )));
    y += row_h;
    // 配置文件位置（ADR 0067）：只读宽行，右侧显示当前实际路径，撑到内容区右缘
    let path_label = K::GeneralConfigPath.text();
    let spec = FontSpec::new(16.0 * s);
    let (lw, _) = text::measure(path_label, &spec);
    items.push(Item::Row(mk_row_wide(
        RowId::ConfigPath,
        RowKind::Readonly,
        path_label,
        lw,
        y,
        s,
    )));
}

/// 外观页（UI 重设计）：两个分组标题 + 主题三张卡片 + 界面缩放一排分段按钮。
///
/// 分组标题是纯展示行（`RowKind::GroupTitle`），不可点；因此本页的行顺序固定为
/// 「标题主题 → 三张主题卡片 → 标题界面缩放 → 缩放分段」。
pub(super) fn appearance_rows(items: &mut Vec<Item>, y0: i32, s: f32) {
    let (left, width) = content_span(s);
    let gap = (GRID_GAP as f32 * s) as i32;
    let title_h = (GROUP_TITLE_H as f32 * s) as i32;
    let card_h = (THEME_CARD_H as f32 * s) as i32;
    let caption_h = (THEME_CARD_CAPTION_H as f32 * s) as i32;
    let segment_h = (SEGMENT_H as f32 * s) as i32;

    // 分组标题：主题
    let mut y = y0;
    items.push(Item::Row(mk_group_title(
        RowId::TitleTheme,
        K::ThemeGroupTitle.text(),
        y,
        s,
    )));
    y += title_h;

    // 主题三选：等宽三列卡片（卡片体 + 下方居中文字），整张卡片可点
    let themes = [
        (RowId::ThemeFollow, K::ThemeFollowSystem.text()),
        (RowId::ThemeLight, K::ThemeLight.text()),
        (RowId::ThemeDark, K::ThemeDark.text()),
    ];
    let cols = themes.len() as i32;
    let card_w = (width - gap * (cols - 1)) / cols;
    for (i, (id, label)) in themes.into_iter().enumerate() {
        let x = left + i as i32 * (card_w + gap);
        items.push(Item::Row(mk_theme_card(id, label, x, y, card_w, card_h, caption_h, s)));
    }
    y += card_h + caption_h + (APPEARANCE_GROUP_GAP as f32 * s) as i32;

    // 分组标题：界面缩放
    items.push(Item::Row(mk_group_title(
        RowId::TitleScale,
        K::ScaleGroupTitle.text(),
        y,
        s,
    )));
    y += title_h;

    // 界面缩放：一排等分分段按钮（自动 / 100% / … / 200%）。每段一个 Row（与开关 / 单选
    // 同一命中路径），整行共用一条外框（`Panel` 绘制时按同 y 的连续 Segments 行成组画）。
    let scales = segment_specs();
    let n = scales.len() as i32;
    let seg_w = width / n;
    for (i, (id, label)) in scales.into_iter().enumerate() {
        let x = left + i as i32 * seg_w;
        // 末段吃掉整除余数，避免右边露出未覆盖的空白
        let w = if i as i32 == n - 1 {
            width - seg_w * (n - 1)
        } else {
            seg_w
        };
        items.push(Item::Row(mk_segment(id, label, x, y, w, segment_h, s)));
    }
}

/// 分组小标题行（UI 重设计）：只占一行矮高度，不可点。
fn mk_group_title(id: RowId, label: &'static str, y: i32, s: f32) -> Row {
    let (left, width) = content_span(s);
    let h = (GROUP_TITLE_H as f32 * s) as i32;
    let mut row = mk_row(id, RowKind::GroupTitle, label, y, s);
    row.label_pad = 0;
    row.rect = SelRect {
        x: left,
        y,
        w: width,
        h,
    };
    // 空矩形：纯展示行不参与命中
    row.control = SelRect { x: 0, y: 0, w: 0, h: 0 };
    row.hover = SelRect { x: 0, y: 0, w: 0, h: 0 };
    row
}

/// 主题卡片（UI 重设计）：`rect` 是整张卡（含下方文字标签）的命中区，
/// `control` 是卡片体的绘制区（文字标签画在它下方）。
fn mk_theme_card(id: RowId, label: &'static str, x: i32, y: i32, w: i32, card_h: i32, caption_h: i32, s: f32) -> Row {
    let mut row = mk_row(id, RowKind::Radio, label, y, s);
    row.label_pad = 0;
    row.hover = SelRect {
        x: x + (HOVER_PAD as f32 * s) as i32 / 2,
        y,
        w: w - (HOVER_PAD as f32 * s) as i32,
        h: card_h + caption_h,
    };
    row.rect = SelRect {
        x,
        y,
        w,
        h: card_h + caption_h,
    };
    row.control = SelRect { x, y, w, h: card_h };
    row
}

/// 一段分段按钮（UI 重设计）：`rect` = 整段命中区，`control` = 内缩后的胶囊区。
pub(super) fn mk_segment(id: RowId, label: &'static str, x: i32, y: i32, w: i32, h: i32, s: f32) -> Row {
    let inset = (TAB_INSET as f32 * s) as i32;
    let mut row = mk_row(id, RowKind::Segments, label, y, s);
    row.label_pad = 0;
    row.rect = SelRect { x, y, w, h };
    row.hover = SelRect { x, y, w, h };
    row.control = SelRect {
        x: x + inset,
        y: y + inset,
        w: w - inset * 2,
        h: h - inset * 2,
    };
    row
}

/// 外观页两个分组之间的额外空隔（UI 重设计：主题卡片与「界面缩放」标题之间要拉开）。
pub(super) const APPEARANCE_GROUP_GAP: i32 = 14;

/// 界面缩放分段项（按展示顺序）：分段控件绘制 / 命中 / 测试共用。
///
/// 用 `segment_label()`（「自动」/「100%」）而不是 `title()`（「界面缩放·100%」）：
/// 分段控件是一整排六段平分内容区宽，带前缀的长文案根本放不下
/// （首版用了 title()，六段文字直接溢出重叠）。
pub(super) fn segment_specs() -> Vec<(RowId, &'static str)> {
    crate::settings::UiScale::ALL
        .iter()
        .map(|m| (ui_scale_row(*m), segment_label(*m)))
        .collect()
}

/// 分段按钮上的短文案（UI 重设计）：
/// 「自动」直接用 `ScaleAutoValue`，固定倍率用各自的 `*Short` 键。
fn segment_label(m: crate::settings::UiScale) -> &'static str {
    use crate::settings::UiScale as S;
    match m {
        S::Auto => K::ScaleAutoValue.text(),
        S::P100 => K::Scale100Short.text(),
        S::P125 => K::Scale125Short.text(),
        S::P150 => K::Scale150Short.text(),
        S::P175 => K::Scale175Short.text(),
        S::P200 => K::Scale200Short.text(),
    }
}

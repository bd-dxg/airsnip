// SPDX-License-Identifier: GPL-3.0-only
//! 通用页的新版式（UI 重设计 / ADR 0069）：分组标题 + 单列整行卡片。
//!
//! 设计稿里通用页不再是多列网格（ADR 0068），而是两组「标签左、控件右」的整行，
//! 每组包在一张圆角卡片里，底部另有一张卡片放长截图日志与配置文件位置。
//! 行高用 `LIST_ROW_H`（38，设计稿行高），比多列网格的 `ROW_H` 矮——
//! 两分组 + 底部卡片才装得进固定的 552 窗口高。
//! 卡片容器与行间分隔线由 `card::list_cards` 按行相邻关系算出（`Layout::cards` /
//! `Layout::dividers`），这里只负责把行推进 `items`。

use crate::i18n::SettingsKey as K;
use crate::overlay::geometry::SelRect;
use crate::render::text::{self, FontSpec};

use super::appearance_page::mk_group_title;
use super::{
    CONTROL_W, GROUP_TITLE_H, Item, LIST_CARD_GAP, LIST_GROUP_GAP, LIST_PAD, LIST_ROW_H, Row, RowId, RowKind,
    content_span, mk_row,
};

/// 通用页（UI 重设计）：两组带标题的卡片（启动与操作 / 截图行为）+ 底部日志与配置路径卡片。
pub(super) fn general_rows(items: &mut Vec<Item>, y0: i32, s: f32) {
    let title_h = (GROUP_TITLE_H as f32 * s) as i32;
    let row_h = (LIST_ROW_H as f32 * s) as i32;
    let group_gap = (LIST_GROUP_GAP as f32 * s) as i32;
    let card_gap = (LIST_CARD_GAP as f32 * s) as i32;
    let mut y = y0;

    // 分组一：启动与操作
    items.push(Item::Row(mk_group_title(
        RowId::TitleGeneralStartup,
        K::GeneralStartupGroup.text(),
        y,
        s,
    )));
    y += title_h;
    for (id, kind, label) in [
        (RowId::Autostart, RowKind::Toggle, K::GeneralAutostart.text()),
        (RowId::ConfirmCancel, RowKind::Toggle, K::GeneralConfirmCancel.text()),
        (RowId::Lang, RowKind::Select, K::GeneralLanguage.text()),
    ] {
        items.push(Item::Row(mk_list_row(id, kind, label, y, s)));
        y += row_h;
    }

    // 分组二：截图行为
    y += group_gap;
    items.push(Item::Row(mk_group_title(
        RowId::TitleGeneralCapture,
        K::GeneralCaptureGroup.text(),
        y,
        s,
    )));
    y += title_h;
    // 顺序按设计稿：窗口吸附 / 控件级捕捉 / 屏幕吸色与放大镜 / 首屏快捷键提示 /
    // 双击选区空白 / 贴图位置。行 id 与开关的对应见 `widgets::toggle_on`：
    // `PinPosCenter` 关 = 截图原位置、`DoubleClick` 关 = 复制截图（默认文案沿用关态）。
    for (id, kind, label) in [
        (RowId::WindowSnap, RowKind::Toggle, K::GeneralWindowSnap.text()),
        (RowId::ControlSnap, RowKind::Toggle, K::GeneralControlSnap.text()),
        (RowId::ColorPicker, RowKind::Toggle, K::GeneralColorPicker.text()),
        (RowId::KeyHints, RowKind::Toggle, K::GeneralKeyHints.text()),
        (RowId::DoubleClick, RowKind::Toggle, K::GeneralDoubleClickCopy.text()),
        (RowId::PinPosCenter, RowKind::Toggle, K::GeneralPinOriginal.text()),
    ] {
        items.push(Item::Row(mk_list_row(id, kind, label, y, s)));
        y += row_h;
    }

    // 底部卡片：长截图日志 + 配置文件位置
    y += card_gap;
    items.push(Item::Row(mk_list_row(
        RowId::OpenLogFolder,
        RowKind::Button,
        K::GeneralOpenLogFolder.text(),
        y,
        s,
    )));
    y += row_h;
    // 配置文件位置（ADR 0067）：设计稿里没有这一行，但它是既有功能（显示当前实际路径），
    // 放进底部卡片做第二行，不另起分组标题。
    let path_label = K::GeneralConfigPath.text();
    let spec = FontSpec::new(16.0 * s);
    let (lw, _) = text::measure(path_label, &spec);
    items.push(Item::Row(mk_list_row_wide(
        RowId::ConfigPath,
        RowKind::Readonly,
        path_label,
        lw,
        y,
        s,
    )));
}

/// 单列卡片里的一行：整行横跨内容区（= 卡片宽），标签左、控件右对齐。
/// 控件区沿用标准行右侧的 260px 宽（与 `layout::mk_row` 同口径），右缘再让出卡片内留白。
fn mk_list_row(id: RowId, kind: RowKind, label: &'static str, y: i32, s: f32) -> Row {
    let (left, width) = content_span(s);
    let h = (LIST_ROW_H as f32 * s) as i32;
    let pad = (LIST_PAD as f32 * s) as i32;
    let cw = (CONTROL_W as f32 * s) as i32;
    let mut row = mk_row(id, kind, label, y, s);
    row.label_pad = pad;
    row.rect = SelRect {
        x: left,
        y,
        w: width,
        h,
    };
    // 悬停高亮略内缩，不压到卡片圆角与行间分隔线上
    let inset_x = (4.0 * s) as i32;
    let inset_y = (2.0 * s) as i32;
    row.hover = SelRect {
        x: left + inset_x,
        y: y + inset_y,
        w: width - inset_x * 2,
        h: h - inset_y * 2,
    };
    row.control = SelRect {
        x: left + width - pad - cw,
        y,
        w: cw,
        h,
    };
    row
}

/// 单列卡片里的宽行（配置文件位置）：控件区从标签右侧一直撑到卡片右内缘
/// （路径要整条显示，不能挤在 260px 里字尾截断）。
fn mk_list_row_wide(id: RowId, kind: RowKind, label: &'static str, label_w: f32, y: i32, s: f32) -> Row {
    let mut row = mk_list_row(id, kind, label, y, s);
    let (left, width) = content_span(s);
    let pad = (LIST_PAD as f32 * s) as i32;
    let gap = (16.0 * s) as i32;
    let cx = left + pad + label_w as i32 + gap;
    let right = left + width - pad;
    row.control = SelRect {
        x: cx,
        y,
        w: (right - cx).max(0),
        h: row.rect.h,
    };
    row
}

// SPDX-License-Identifier: GPL-3.0-only
//! 「工具栏」页的行布局（UI 重设计 / ADR 0069）：顶部预览条 + 五组「组头 + 方形图标按钮网格」。
//!
//! 设计稿里每个元素是一枚图标在上、文字在下的方形按钮（不再是文字+开关的开关格）；
//! 按钮整格可点，可见性状态仍落在 `ToolbarConfig::visible`（点击分发不变）。
//! 版式上 工具 / 编辑 满行排，颜色（3 枚）与输出（2 枚）并排同一横排，文件单独一行。
//! 面板没有滚动条，预览条 + 五组必须落在固定高内（`hint_sits_below_last_row` 守门）。

use crate::overlay::geometry::SelRect;
use crate::settings::{ToolbarGroup, ToolbarSlot};

use super::{
    GROUP_H, Item, Row, RowId, RowKind, TOOLBAR_BTN_GAP, TOOLBAR_BTN_H, TOOLBAR_GROUP_GAP, TOOLBAR_PREVIEW_H,
    content_span, mk_row, mk_row_tall,
};

/// 满行网格里每行按钮的纵向占位：行高 + 行间距（与横向 `TOOLBAR_BTN_GAP` 同口径，
/// 按钮内文字到按钮左右边缘的最小留白（列数按量宽自适应时的约束）。
pub(super) const BTN_PAD: i32 = 8;

/// 按钮行距：行高 + 横向间距同值（设计稿横竖都留约 8px）。
fn row_stride(s: f32) -> i32 {
    (TOOLBAR_BTN_H as f32 * s) as i32 + (TOOLBAR_BTN_GAP as f32 * s) as i32
}

/// 「工具栏」页（UI 重设计）：预览条 → 五组。
pub(super) fn toolbar_rows(y0: i32, s: f32, items: &mut Vec<Item>) {
    let (left, width) = content_span(s);
    let preview_h = (TOOLBAR_PREVIEW_H as f32 * s) as i32;
    let group_gap = (TOOLBAR_GROUP_GAP as f32 * s) as i32;
    let btn_gap = (TOOLBAR_BTN_GAP as f32 * s) as i32;

    // 顶部预览条：纯展示行（不可点、不参与命中）
    let mut preview = mk_row_tall(RowId::ToolbarPreview, RowKind::ToolbarPreview, "", y0, s, preview_h);
    preview.label_pad = 0;
    preview.rect = SelRect {
        x: left,
        y: y0,
        w: width,
        h: preview_h,
    };
    preview.control = SelRect { x: 0, y: 0, w: 0, h: 0 };
    preview.hover = SelRect { x: 0, y: 0, w: 0, h: 0 };
    items.push(Item::Row(preview));

    let cols = toolbar_columns(crate::i18n::current(), s, width) as i32;
    let cell_w = (width - btn_gap * (cols - 1)) / cols;
    let mut y = y0 + preview_h + group_gap;
    // 工具 / 编辑：满行网格
    for g in [ToolbarGroup::Tools, ToolbarGroup::Edit] {
        y = block(g, left, cell_w, cols, y, s, items);
        y += group_gap;
    }
    // 颜色（3 列）与 输出（2 列）并排同一横排（设计稿 y 完全对齐）
    y = side_by_side(
        &[ToolbarGroup::Colors, ToolbarGroup::Output],
        left,
        cell_w,
        btn_gap,
        y,
        s,
        items,
    );
    y += group_gap;
    // 文件单独一行
    block(ToolbarGroup::File, left, cell_w, cols, y, s, items);
}

/// 一组（组头 + 满行网格），返回该组底部 y。
fn block(group: ToolbarGroup, left: i32, cell_w: i32, cols: i32, y: i32, s: f32, items: &mut Vec<Item>) -> i32 {
    let group_h = (GROUP_H as f32 * s) as i32;
    let btn_h = (TOOLBAR_BTN_H as f32 * s) as i32;
    let btn_gap = (TOOLBAR_BTN_GAP as f32 * s) as i32;
    items.push(Item::Row(mk_row_tall(
        RowId::ToolbarGroup(group),
        RowKind::Group,
        group.title(),
        y,
        s,
        group_h,
    )));
    let top = y + group_h;
    let slots = group.slots();
    for (i, slot) in slots.iter().enumerate() {
        let col = (i as i32) % cols;
        let line = (i as i32) / cols;
        items.push(Item::Row(mk_tool_button(
            *slot,
            left + col * (cell_w + btn_gap),
            top + line * row_stride(s),
            cell_w,
            btn_h,
            s,
        )));
    }
    let lines = slots.len().div_ceil(cols as usize) as i32;
    top + lines * btn_h + (lines - 1) * btn_gap
}

/// 两组并排同一横排（设计稿：颜色 3 枚在左、输出 2 枚在右，各占自己的列位）。
fn side_by_side(
    groups: &[ToolbarGroup],
    left: i32,
    cell_w: i32,
    btn_gap: i32,
    y: i32,
    s: f32,
    items: &mut Vec<Item>,
) -> i32 {
    let group_h = (GROUP_H as f32 * s) as i32;
    let btn_h = (TOOLBAR_BTN_H as f32 * s) as i32;
    let mut x = left;
    for &group in groups {
        let n = group.slots().len() as i32;
        let group_w = n * (cell_w + btn_gap) - btn_gap;
        // 并排组的组头只能占自己那一段：否则第二个组头会叠在第一个上（同 x 同 y）
        let mut head = mk_row_tall(RowId::ToolbarGroup(group), RowKind::Group, group.title(), y, s, group_h);
        head.label_pad = 0;
        head.rect = SelRect {
            x,
            y,
            w: group_w,
            h: group_h,
        };
        head.hover = SelRect {
            x,
            y,
            w: group_w,
            h: group_h,
        };
        items.push(Item::Row(head));
        for (i, slot) in group.slots().iter().enumerate() {
            items.push(Item::Row(mk_tool_button(
                *slot,
                x + (i as i32) * (cell_w + btn_gap),
                y + group_h,
                cell_w,
                btn_h,
                s,
            )));
        }
        x += n * (cell_w + btn_gap);
    }
    y + group_h + btn_h
}

/// 一枚工具栏元素按钮（UI 重设计）：整枚按钮即命中区（`rect` = 按钮方块），
/// 绘制由 `toolbar_page::draw_slot` 按按钮自身轮廓画。
fn mk_tool_button(slot: ToolbarSlot, x: i32, y: i32, w: i32, h: i32, s: f32) -> Row {
    let mut row = mk_row(RowId::Toolbar(slot), RowKind::Toggle, slot.label(), y, s);
    row.label_pad = 0;
    row.rect = SelRect { x, y, w, h };
    row.hover = SelRect { x, y, w, h };
    row.control = SelRect { x, y, w, h };
    row.clear = SelRect { x: 0, y: 0, w: 0, h: 0 };
    row
}

/// 工具栏页按钮列数：按当前语言最长标签量宽，在内容区宽里能放下的最大列数
/// （2..=`ToolbarGroup::MAX_COLUMNS`）；**不写 `if lang`**（ADR 0047）。
pub(super) fn toolbar_columns(lang: crate::i18n::Lang, s: f32, width: i32) -> usize {
    // 缓存：面板每次重绘会调好几次 `layout()`（绘制 / 命中各自一份），而算列数要量宽
    // 25 个标签（每次 `CreateTextLayout` 几十微秒）。语言 / 缩放 / 可用宽都是稳定键，
    // 照键缓存即可，不需要失效逻辑。
    type Key = (crate::i18n::Lang, i32, i32);
    static CACHE: std::sync::Mutex<Option<(Key, usize)>> = std::sync::Mutex::new(None);
    let key: Key = (lang, (s * 1000.0) as i32, width);
    if let Ok(guard) = CACHE.lock()
        && let Some((cached_key, cols)) = *guard
        && cached_key == key
    {
        return cols;
    }
    let cols = compute_columns(lang, s, width);
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some((key, cols));
    }
    cols
}

fn compute_columns(lang: crate::i18n::Lang, s: f32, width: i32) -> usize {
    let gap = (TOOLBAR_BTN_GAP as f32 * s) as i32;
    let pad = (BTN_PAD as f32 * s) as i32;
    let spec =
        crate::render::text::FontSpec::from_parts(&std::sync::Arc::from(lang.ui_family()), 15.0 * s, false, false);
    let need = ToolbarSlot::all()
        .map(|slot| crate::render::text::measure(slot.label_in(lang), &spec).0 as i32)
        .max()
        .unwrap_or(0);
    for cols in (2..=ToolbarGroup::MAX_COLUMNS).rev() {
        let cell_w = (width - gap * (cols as i32 - 1)) / cols as i32;
        if need + pad * 2 <= cell_w {
            return cols;
        }
    }
    2
}

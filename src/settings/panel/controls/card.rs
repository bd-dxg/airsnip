// SPDX-License-Identifier: GPL-3.0-only
//! 内容卡片（UI 重设计）：把一组行包进一张浅底圆角容器。
//!
//! 设计稿里快捷键页的键帽区、工具栏页的按钮组都画在一张白卡片里（行与行之间没有
//! 分隔线，靠卡片把它们归为一组）。卡片只是**背景容器**：行本身的几何、命中完全不变，
//! 绘制在行之前画一遍即可。
//!
//! 与 `segment_bars` 同构：在布局阶段算好范围存进 `Layout::cards`，绘制时直接遍历，
//! 不在每次重绘时临时扫描行。

use crate::overlay::geometry::SelRect;

use super::{Item, KEY_ROW_H, NAV_W, PAD, RowKind, Section, W};

/// 卡片的内边距（1× 逻辑像素）：行区到卡片边缘的留白。
pub const CARD_PAD: i32 = 10;

/// 键帽区的列数（快捷键页两列）。
const KEYCAP_COLS: i32 = 2;

/// 快捷键页的卡片排数：按**当前组的实际行数**算（设计稿里卡片高度随各组变）。
///
/// 卡片高度（`cards_of`）与 footer 位置（`hotkey_rows`）都靠它——
/// **只能算一次**：两处各算一遍就会出现「卡片底与 footer 对不上」的错位
/// （本页开发时就踩过：一处用 `PAD`、一处用 `CARD_PAD`）。
pub(super) fn keycap_lines(key_rows: usize) -> i32 {
    key_rows.div_ceil(KEYCAP_COLS as usize) as i32
}

/// 键帽区的列数（usize，供 cell 宽度计算用）——与 `keycap_lines` 同一来源。
pub(super) fn keycap_cols() -> usize {
    KEYCAP_COLS as usize
}

/// 从已排好的行里算出内容卡片的范围（按 `y` 分组，只包 `KeyCap` 行）。
///
/// 卡片只包键帽行：底部提示与按钮都在卡片外（设计稿：「无修饰键…」与「全部恢复默认」
/// 在卡片下方）。
///
/// `lines` 是**当前组的实际排数**（调用方传）：设计稿里卡片高度随各组行数变
/// （截图组 2 行、工具组 6 行），不取最高组。
pub fn keycap_card(items: &[Item], s: f32, left: i32, width: i32, lines: i32, row_h: i32) -> Option<SelRect> {
    let mut top = i32::MAX;
    for item in items {
        let Item::Row(r) = item else { continue };
        if r.kind != RowKind::KeyCap {
            continue;
        }
        top = top.min(r.rect.y);
    }
    if top == i32::MAX {
        return None;
    }
    let lines = lines.max(1);
    let pad = (CARD_PAD as f32 * s) as i32;
    Some(SelRect {
        x: left - pad,
        y: top - pad,
        w: width + pad * 2,
        h: lines * row_h + pad * 2,
    })
}

/// 单列卡片页（通用页，UI 重设计）的卡片与卡片内行间分隔线：
/// 把竖向相邻（下一行顶 == 上一行底）且同宽的行归成一张卡片，分组标题打断归组；
/// 卡片几何直接用行自己的 `rect`（行宽 = 内容区宽 = 卡片宽）。
///
/// 返回 `(cards, dividers)`：分隔线画在相邻行的交界上（每张卡片的首行之前不画）。
pub(super) fn list_cards(items: &[Item], s: f32) -> (Vec<SelRect>, Vec<SelRect>) {
    let line_h = (s.round() as i32).max(1);
    let mut cards: Vec<SelRect> = Vec::new();
    let mut dividers: Vec<SelRect> = Vec::new();
    let mut prev_bottom: Option<i32> = None;
    for item in items {
        // 非行项（导航 / 页签）也打断相邻归组：不能假设输入里只夹着分组标题
        let Item::Row(r) = item else {
            prev_bottom = None;
            continue;
        };
        if r.kind == RowKind::GroupTitle {
            prev_bottom = None;
            continue;
        }
        if r.rect.w <= 0 || r.rect.h <= 0 {
            prev_bottom = None;
            continue;
        }
        let top = r.rect.y;
        let bottom = top + r.rect.h;
        let joined = prev_bottom == Some(top) && cards.last().is_some_and(|c| c.x == r.rect.x && c.w == r.rect.w);
        if joined {
            if let Some(card) = cards.last_mut() {
                card.h = bottom - card.y;
            }
            dividers.push(SelRect {
                x: r.rect.x,
                y: top,
                w: r.rect.w,
                h: line_h,
            });
        } else {
            cards.push(SelRect {
                x: r.rect.x,
                y: top,
                w: r.rect.w,
                h: r.rect.h,
            });
        }
        prev_bottom = Some(bottom);
    }
    (cards, dividers)
}

/// 当前页的内容卡片与卡片内行间分隔线（UI 重设计）。
///
/// 通用页是单列卡片（分组标题打断：每组一张卡，行相邻归并）；
/// 快捷键页是键帽区一张白卡；其余页没有卡片。
pub(super) fn cards_of(section: Section, items: &[Item], s: f32) -> (Vec<SelRect>, Vec<SelRect>) {
    if section == Section::General {
        return list_cards(items, s);
    }
    if section != Section::Hotkeys {
        return (Vec::new(), Vec::new());
    }
    let nav_w = (NAV_W as f32 * s) as i32;
    let pad = (PAD as f32 * s) as i32;
    let w = (W as f32 * s) as i32;
    let row_h = (KEY_ROW_H as f32 * s) as i32;
    // 卡片高度按**本组实际排数**算：设计稿里卡片高度随各组行数变
    // （截图组 2 行、工具组 6 行），不再取最高组。
    let key_rows = items
        .iter()
        .filter(|it| matches!(it, Item::Row(r) if r.kind == RowKind::KeyCap))
        .count();
    let lines = keycap_lines(key_rows);
    let card = keycap_card(items, s, nav_w + pad, w - pad - (nav_w + pad), lines, row_h)
        .into_iter()
        .collect();
    (card, Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::panel::controls::{KeyGroup, Section, layout_with};

    /// 快捷键页应有一张卡片，包住当前组的全部键帽行，且不包含底部按钮与提示。
    #[test]
    fn hotkey_page_has_one_card_around_keycaps() {
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            for g in KeyGroup::ALL {
                let l = layout_with(Section::Hotkeys, s, g);
                let cards = &l.cards;
                assert_eq!(cards.len(), 1, "@{s}x {g:?} 应恰好一张键帽卡片");
                let card = cards[0];
                // 卡片应覆盖所有键帽行
                for item in &l.items {
                    let Item::Row(r) = item else { continue };
                    if r.kind == RowKind::KeyCap {
                        assert!(r.rect.y >= card.y, "@{s}x 键帽行在卡片上方：{:?}", r.id);
                        assert!(
                            r.rect.y + r.rect.h <= card.y + card.h,
                            "@{s}x 键帽行在卡片下方：{:?}",
                            r.id
                        );
                    }
                }
                // 卡片不得把底部按钮 / 提示包进去：footer 紧跟在卡片下方 8px
                let footer = l
                    .items
                    .iter()
                    .filter_map(|it| match it {
                        Item::Row(r) if r.id == crate::settings::panel::controls::RowId::ResetKeys => Some(r.rect.y),
                        _ => None,
                    })
                    .next()
                    .expect("应有底部按钮行");
                assert_eq!(
                    footer,
                    card.y + card.h + (8.0 * s) as i32,
                    "@{s}x {g:?} 底部行应紧跟在卡片下方"
                );
            }
        }
    }

    /// 通用页（UI 重设计）：两个分组各一张卡片 + 底部日志/配置路径一张卡片，共 3 张；
    /// 其余页面（快捷键之外）没有卡片。
    #[test]
    fn general_page_has_three_cards_and_others_none() {
        let l = crate::settings::panel::controls::layout(Section::General, 1.0);
        assert_eq!(l.cards.len(), 3, "通用页应有 3 张卡片（分组1 / 分组2 / 底部）");
        for pair in l.cards.windows(2) {
            assert!(
                pair[0].y + pair[0].h < pair[1].y,
                "卡片应竖向排开且不重叠：{:?} vs {:?}",
                pair[0],
                pair[1]
            );
        }
        // 3 张卡片包 3 + 6 + 2 行，行间分隔线 = 2 + 5 + 1 = 8 条
        assert_eq!(l.dividers.len(), 8, "通用页应有 8 条行间分隔线");
        // 卡片应精确包住自己的行：每个非标题行都落在某张卡片内（卡片上下缘 = 行包络）
        let rows: Vec<SelRect> = l
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Row(r) if r.kind != RowKind::GroupTitle => Some(r.rect),
                _ => None,
            })
            .collect();
        assert_eq!(rows.len(), 11, "通用页应有 11 个内容行");
        for r in &rows {
            assert!(
                l.cards
                    .iter()
                    .any(|c| c.x <= r.x && c.y <= r.y && r.x + r.w <= c.x + c.w && r.y + r.h <= c.y + c.h),
                "行 {r:?} 未被任何卡片包住"
            );
        }
        for sec in Section::ALL {
            if matches!(sec, Section::Hotkeys | Section::General) {
                continue;
            }
            let l = crate::settings::panel::controls::layout(sec, 1.0);
            assert!(l.cards.is_empty(), "{sec:?} 不应有内容卡片");
        }
    }
}

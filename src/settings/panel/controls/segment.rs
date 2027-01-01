// SPDX-License-Identifier: GPL-3.0-only
//! 分段控件的整排外框（UI 重设计：外观页的界面缩放）。
//!
//! 分段控件是「一排多个独立 `Row`」：每段各自负责命中与胶囊绘制，但整排的
//! 浅底 + 外框要一次性画。这里在**布局阶段**把同一 `y` 上的段首尾拼成外框，
//! 存进 `Layout::segment_bars`，绘制时直接遍历。
//!
//! 之所以放在布局而不是绘制：悬停会触发重绘，若每次重绘都临时归组（原先的实现
//! 用的是每次新建 `BTreeMap`），等于给热路径加了一次无谓遍历。

use crate::overlay::geometry::SelRect;

use super::{Item, RowKind};

/// 从已排好的行里算出分段控件的整排外框，按 `y` 递增。
///
/// 同一 `y` 上**连续**的段合并成一条；不同 `y` 各自成条。
/// 中间夹了非 `Segments` 行时必须断开：否则两排同高的分段控件（或中间的普通行）
/// 会被错误地拼成一条横跨中间的浅底条。
pub(super) fn segment_bars(items: &[Item]) -> Vec<SelRect> {
    let mut bars: Vec<SelRect> = Vec::new();
    // 上一项是否仍是「同一排的段」；中间夹了任何非 Segments 行都要断开
    let mut prev_was_seg = false;
    for item in items {
        let is_seg = matches!(item, Item::Row(r) if r.kind == RowKind::Segments);
        if !is_seg {
            prev_was_seg = false;
            continue;
        }
        let Item::Row(r) = item else { continue };
        // 只在「上一项也是同一 y 的段」时才并入，否则开新条
        match bars.last_mut() {
            Some(bar) if prev_was_seg && bar.y == r.rect.y => {
                let right = (bar.x + bar.w).max(r.rect.x + r.rect.w);
                bar.x = bar.x.min(r.rect.x);
                bar.w = right - bar.x;
                bar.h = bar.h.max(r.rect.h);
            }
            _ => bars.push(SelRect {
                x: r.rect.x,
                y: r.rect.y,
                w: r.rect.w,
                h: r.rect.h,
            }),
        }
        prev_was_seg = true;
    }
    bars
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::panel::controls::{Row, RowId, Section, layout};

    /// 外观页应恰好有一条分段外框，横跨内容区、与段同高。
    #[test]
    fn appearance_has_one_segment_bar() {
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            let l = layout(Section::Appearance, s);
            assert_eq!(l.segment_bars.len(), 1, "@{s}x 外观页应只有一排分段控件");
            let bar = l.segment_bars[0];
            assert!(bar.w > 0 && bar.h > 0, "@{s}x 外框尺寸非法：{bar:?}");
            // 覆盖全部六段
            let segs: Vec<&Row> = l
                .items
                .iter()
                .filter_map(|it| match it {
                    Item::Row(r) if r.kind == RowKind::Segments => Some(r),
                    _ => None,
                })
                .collect();
            assert_eq!(segs.len(), 6, "@{s}x 应有六段");
            for seg in &segs {
                assert!(seg.rect.x >= bar.x, "@{s}x 段越出外框左侧：{seg:?}");
                assert!(
                    seg.rect.x + seg.rect.w <= bar.x + bar.w,
                    "@{s}x 段越出外框右侧：{seg:?}"
                );
                assert_eq!(seg.rect.y, bar.y, "@{s}x 段与外框应同一 y");
            }
        }
    }

    /// 没有分段控件的页面不得产出外框（否则会画出一条莫名其妙的浅底条）。
    #[test]
    fn pages_without_segments_have_no_bar() {
        for sec in Section::ALL {
            if sec == Section::Appearance {
                continue;
            }
            let l = layout(sec, 1.0);
            assert!(l.segment_bars.is_empty(), "{sec:?} 不应有分段外框");
        }
    }

    /// 同 y 的连续段合并、异 y 分开，且边界取并集。
    #[test]
    fn merges_same_row_and_splits_by_y() {
        let items = vec![seg(0, 10, 50, 40), seg(50, 10, 50, 40), seg(0, 80, 60, 32)];
        let bars = segment_bars(&items);
        assert_eq!(bars.len(), 2, "应合并成一排 + 另一排");
        assert_eq!(
            bars[0],
            SelRect {
                x: 0,
                y: 10,
                w: 100,
                h: 40
            }
        );
        assert_eq!(
            bars[1],
            SelRect {
                x: 0,
                y: 80,
                w: 60,
                h: 32
            }
        );
    }

    /// 同 y 但中间夹了普通行时**必须断开**：否则会拼出一条跨过中间内容的浅底条。
    /// （上一版只对比 `bars.last()` 的 y，会错误合并，这条测试就是那个漏洞的回归。）
    #[test]
    fn same_y_with_other_row_between_splits() {
        let items = vec![seg(0, 10, 50, 40), plain(50, 10), seg(100, 10, 50, 40)];
        let bars = segment_bars(&items);
        assert_eq!(bars.len(), 2, "中间夹了普通行，不应合并成一条：{bars:?}");
        assert_eq!(
            bars[0],
            SelRect {
                x: 0,
                y: 10,
                w: 50,
                h: 40
            }
        );
        assert_eq!(
            bars[1],
            SelRect {
                x: 100,
                y: 10,
                w: 50,
                h: 40
            }
        );
    }

    /// 测试夹具：用真实行构建（`mk_segment` / `mk_row`），避免手写 `Row` 全字段——
    /// `Row` 加字段时夹具不该跟着改。
    fn seg(x: i32, y: i32, w: i32, h: i32) -> Item {
        use crate::settings::panel::controls::mk_segment;
        Item::Row(mk_segment(RowId::UiScale100, "100%", x, y, w, h, 1.0))
    }

    /// 普通行（非分段）：只用它把同 y 的两段隔开。
    fn plain(x: i32, y: i32) -> Item {
        use crate::settings::panel::controls::mk_row;
        let mut row = mk_row(RowId::Autostart, RowKind::Toggle, "", y, 1.0);
        // 水平位置无关紧要，这里只关心它占据一个非 Segments 项来打断合并
        row.rect.x = x;
        Item::Row(row)
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! 内容卡片的绘制（UI 重设计）：一行浅底 + 细边框 + 圆角的容器。
//!
//! 几何在布局阶段算好（`Layout::cards` → `controls::card`），这里只负责画。
//! 行本身仍然画在卡片之上，不受卡片影响。

use tiny_skia::Pixmap;

use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;

use super::Panel;

/// 卡片圆角半径（1× 逻辑像素）。
const CARD_RADIUS: i32 = 12;

/// 画一张内容卡片：浅底圆角 + 1px 分隔色边框。
///
/// 底色用 `bg`（与面板底色同）而不是纯白：深浅两套主题下都能自动适配，
/// 且行内的键帽本来就用 `bg` 填充（`keycap::draw`），这样键帽与卡片同色、
/// 只靠描边区分。
pub(super) fn draw_card(pixmap: &mut Pixmap, panel: &Panel, card: SelRect) {
    if card.w <= 0 || card.h <= 0 {
        return;
    }
    let s = panel.scale;
    let p = panel.palette;
    let fill = [p.bg[0], p.bg[1], p.bg[2], 255];
    rounded_rect(pixmap, card, (CARD_RADIUS as f32 * s) as f32, fill, Some(p.border));
}

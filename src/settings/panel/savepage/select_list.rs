// SPDX-License-Identifier: GPL-3.0-only
//! 下拉列表的几何、滚动、悬停 / 点击与绘制（OUT-2 / ADR 0041；issue #313）：
//! 从 `select`（选项表 / 索引 / 写回）拆出，控制单文件规模。
//! 长列表（字体列表几百项）只显示看得下的几行，`Panel::select_scroll` 记住滚动偏移。

use tiny_skia::{Pixmap, Transform};

use crate::editor::Point;
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::render::text as dwrite;

use super::super::Panel;
use super::super::controls::{Item, Layout, PAD, Row, RowId, W};
use super::super::row_draw::draw_text;
use super::select::{
    SWATCH_GAP, SWATCH_W, apply_option, draw_swatch, select_index, select_options, select_value, swatch_of,
};

/// 展开时最多显示几项（超出靠滚轮滚动；字体列表可能几百项）。
pub(super) const MAX_VISIBLE: usize = 8;

/// 控件胶囊的位置：绘制与命中共用这一份几何（否则「看着在哪」与「点在哪」会分叉）。
pub(super) fn pill_rect(panel: &Panel, row: &Row, value: &str) -> SelRect {
    let s = panel.scale;
    let size = 15.0 * s;
    let text = format!("{value}   ▾");
    let (tw, _) = dwrite::measure(&text, &dwrite::FontSpec::new(size));
    // 颜色行左侧多一个色块，胶囊要跟着加宽（否则色块会挤掉文字）
    let sw = if row.id == RowId::WaterColor {
        (SWATCH_W + SWATCH_GAP) * s
    } else {
        0.0
    };
    let bw = ((tw + sw + 24.0 * s) as i32).min(row.control.w);
    let bh = ((30.0 * s) as i32).min(row.control.h);
    SelRect {
        x: row.control.x + row.control.w - bw,
        y: row.control.y + (row.control.h - bh) / 2,
        w: bw,
        h: bh,
    }
}

/// 本次展开最多显示几项（按面板可用高度与 `MAX_VISIBLE` 取小）。
pub(super) fn visible_count(panel: &Panel, layout: &Layout, id: RowId) -> usize {
    let s = panel.scale;
    let item_h = (30.0 * s) as i32;
    let pad = (5.0 * s) as i32;
    let margin = (PAD as f32 * s) as i32;
    let room = (layout.height - 2 * margin - pad * 2).max(item_h);
    let cap = (room / item_h.max(1)).max(1) as usize;
    let n = select_options(panel, id).len();
    n.min(cap.min(MAX_VISIBLE)).max(1)
}

/// 当前滚动偏移夹到合法范围（总项数 - 可见项数）。
fn clamped_scroll(panel: &Panel, id: RowId, visible: usize) -> usize {
    let n = select_options(panel, id).len();
    panel.select_scroll.min(n.saturating_sub(visible))
}

/// 打开下拉时把选中项滚进可见区（长列表如字体列表用）。
pub(super) fn scroll_to_selected(panel: &mut Panel, id: RowId) {
    let layout = panel.layout();
    let visible = visible_count(panel, &layout, id);
    let n = select_options(panel, id).len();
    let idx = select_index(panel, id);
    panel.select_scroll = if idx != usize::MAX && n > visible {
        idx.min(n - visible)
    } else {
        0
    };
}

/// 展开列表的外框：右对齐到胶囊、默认贴其下方；下方塞不下就翻到上方，最后钳回面板内。
pub(in crate::settings::panel) fn list_rect(panel: &Panel, layout: &Layout, id: RowId) -> Option<SelRect> {
    let row = find_row(layout, id)?;
    let pill = pill_rect(panel, &row, &select_value(panel, id));
    let s = panel.scale;
    let opts = select_options(panel, id);
    let item_h = (30.0 * s) as i32;
    let pad = (5.0 * s) as i32;
    let visible = visible_count(panel, layout, id);
    let offset = clamped_scroll(panel, id, visible);
    // 宽度只按可见区内的几项量（字体列表几百项，每帧全量量宽会拖慢重绘）
    let spec = dwrite::FontSpec::new(15.0 * s);
    let sw = if id == RowId::WaterColor {
        (SWATCH_W + SWATCH_GAP) * s
    } else {
        0.0
    };
    let mut w = pill.w;
    for o in opts.iter().skip(offset).take(visible) {
        w = w.max(dwrite::measure(o, &spec).0 as i32 + sw as i32 + 2 * (14.0 * s) as i32);
    }
    let h = item_h * visible as i32 + pad * 2;
    let panel_w = (W as f32 * s) as i32;
    let margin = (PAD as f32 * s) as i32;
    let x = (pill.x + pill.w - w).clamp(margin, (panel_w - margin - w).max(margin));
    let below = pill.y + pill.h + (2.0 * s) as i32;
    let above = pill.y - h - (2.0 * s) as i32;
    let y = if below + h <= layout.height - margin {
        below
    } else if above >= margin {
        above
    } else {
        (layout.height - margin - h).max(margin)
    };
    Some(SelRect { x, y, w, h })
}

/// 列表里第 `i` 项（可见区内的局部下标）的矩形。
pub(in crate::settings::panel) fn item_rect(list: SelRect, i: usize, s: f32) -> SelRect {
    let item_h = (30.0 * s) as i32;
    let pad = (5.0 * s) as i32;
    SelRect {
        x: list.x + pad,
        y: list.y + pad + i as i32 * item_h,
        w: list.w - pad * 2,
        h: item_h,
    }
}

/// 鼠标落在哪一项上（返回全局选项下标；未展开或无命中则 `None`）。
pub(in crate::settings::panel) fn list_hover_at(panel: &Panel, layout: &Layout, x: i32, y: i32) -> Option<usize> {
    let id = panel.open_select?;
    let list = list_rect(panel, layout, id)?;
    let visible = visible_count(panel, layout, id);
    let offset = clamped_scroll(panel, id, visible);
    (0..visible)
        .find(|i| {
            let r = item_rect(list, *i, panel.scale);
            x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
        })
        .and_then(|i| {
            let g = offset + i;
            (g < select_options(panel, id).len()).then_some(g)
        })
}

/// 展开态的点击：命中选项则写回并收起，否则只收起。
/// **总是吃掉这次点击**（返回 `true`），绝不穿透到下层控件。
pub(in crate::settings::panel) fn on_list_click(panel: &mut Panel, x: i32, y: i32) -> bool {
    let Some(id) = panel.open_select else {
        return false;
    };
    let layout = panel.layout();
    if let Some(list) = list_rect(panel, &layout, id) {
        let inside = x >= list.x && x < list.x + list.w && y >= list.y && y < list.y + list.h;
        if inside {
            let visible = visible_count(panel, &layout, id);
            let offset = clamped_scroll(panel, id, visible);
            let n = select_options(panel, id).len();
            if let Some(local) = (0..visible).find(|i| {
                let r = item_rect(list, *i, panel.scale);
                x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
            }) {
                let g = offset + local;
                if g < n {
                    apply_option(panel, id, g);
                }
            }
        }
    }
    panel.open_select = None;
    panel.select_hover = None;
    panel.select_scroll = 0;
    true
}

/// 展开列表上的滚轮：滚动可见窗口。返回是否已消费。
pub(in crate::settings::panel) fn on_list_wheel(panel: &mut Panel, delta: i16) -> bool {
    let Some(id) = panel.open_select else {
        return false;
    };
    let layout = panel.layout();
    let visible = visible_count(panel, &layout, id);
    let n = select_options(panel, id).len();
    let cur = clamped_scroll(panel, id, visible);
    let next = if delta > 0 {
        cur.saturating_sub(1)
    } else {
        (cur + 1).min(n.saturating_sub(visible))
    };
    if next != cur {
        panel.select_scroll = next;
        return true;
    }
    false
}

/// 在布局里按 ID 取行的几何（`Row` 非 `Clone`，只复制几何字段）。
pub(super) fn find_row(layout: &Layout, id: RowId) -> Option<Row> {
    layout.items.iter().find_map(|it| match it {
        Item::Row(r) if r.id == id => Some(Row {
            id: r.id,
            kind: r.kind,
            label: r.label,
            label_pad: r.label_pad,
            hover: r.hover,
            rect: r.rect,
            control: r.control,
            clear: r.clear,
        }),
        _ => None,
    })
}

/// 展开的下拉列表（画在所有行之上；变量说明浮层之后、轻通知之前）。
pub(in crate::settings::panel) fn draw_list(pixmap: &mut Pixmap, panel: &Panel, layout: &Layout) {
    let Some(id) = panel.open_select else {
        return;
    };
    let Some(list) = list_rect(panel, layout, id) else {
        return;
    };
    let p = panel.palette;
    let s = panel.scale;
    rounded_rect(
        pixmap,
        list,
        (8.0 * s) as f32,
        [p.bg[0], p.bg[1], p.bg[2], 255],
        Some(p.border),
    );
    let current = select_index(panel, id);
    let opts = select_options(panel, id);
    let visible = visible_count(panel, layout, id);
    let offset = clamped_scroll(panel, id, visible);
    for local in 0..visible {
        let i = offset + local;
        let Some(text) = opts.get(i) else { break };
        let r = item_rect(list, local, s);
        if i == current {
            rounded_rect(pixmap, r, (5.0 * s) as f32, p.accent_soft, None);
        } else if panel.select_hover == Some(i) {
            rounded_rect(pixmap, r, (5.0 * s) as f32, p.row_hover, None);
        }
        let size = 15.0 * s;
        let color = if i == current { p.accent } else { p.text };
        let mut x = r.x as f32 + 14.0 * s;
        if let Some(sw) = swatch_of(id, i) {
            draw_swatch(pixmap, x, r.y as f32 + r.h as f32 / 2.0, s, sw, p.border);
            x += (SWATCH_W + SWATCH_GAP) * s;
        }
        let y = r.y as f32 + (r.h as f32 - size * 1.2) / 2.0;
        draw_text(pixmap, x, y, text, size, color);
    }
}

/// 下拉外观：右侧的数值 + 箭头（展开时用强调色边框 / 文字区分）。
pub(super) fn draw_select(pixmap: &mut Pixmap, panel: &Panel, row: &Row, value: &str, open: bool) {
    let p = panel.palette;
    let s = panel.scale;
    let size = 15.0 * s;
    // 箭头固定用 `▾`（不用 `▴`）：部分字体没有 `▴` 字形，会回退成别的形状反而看着是「朝下」。
    let text = format!("{value}   ▾");
    let rect = pill_rect(panel, row, value);
    rounded_rect(
        pixmap,
        rect,
        (6.0 * s) as f32,
        [p.bg[0], p.bg[1], p.bg[2], 255],
        Some(if open { p.accent } else { p.border }),
    );
    let (tw, _) = dwrite::measure(&text, &dwrite::FontSpec::new(size));
    let swatch = swatch_of(row.id, select_index(panel, row.id));
    let sw = if swatch.is_some() {
        (SWATCH_W + SWATCH_GAP) * s
    } else {
        0.0
    };
    let x0 = rect.x as f32 + (rect.w as f32 - (tw + sw)) / 2.0;
    let cy = rect.y as f32 + rect.h as f32 / 2.0;
    if let Some(c) = swatch {
        draw_swatch(pixmap, x0, cy, s, c, p.border);
    }
    let x = x0 + sw;
    let y = rect.y as f32 + (rect.h as f32 - size * 1.2) / 2.0;
    dwrite::draw(
        pixmap,
        Point::new(x, y),
        &text,
        &dwrite::FontSpec::new(size),
        if open { p.accent } else { p.text },
        Transform::identity(),
    );
}

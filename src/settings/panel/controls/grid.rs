// SPDX-License-Identifier: GPL-3.0-only
//! 设置面板多列网格引擎（ADR 0068 / issue #325）：列数按当前语言最长标签量宽自适应
//! （上限 `GRID_MAX_COLS`，不写 `if lang`）、列数缓存与单元格排布。
//! 单元格几何与工具栏页共用 `mk_cell`，行高固定 `ROW_H`；两页的格子清单在 `grid_pages`。

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::i18n::Lang;
use crate::render::text::{self, FontSpec};

use super::{CELL_GAP, CELL_PAD, GRID_GAP, Item, NAV_W, PAD, ROW_H, RowId, RowKind, TOGGLE_W, W, mk_cell};

/// 网格列数上限（issue #325）。
pub(super) const GRID_MAX_COLS: usize = 4;

/// 网格里的一格：行 ID、控件类型、标签（兼绘制兼底）与动态文案的另一态。
pub(super) struct GridSpec {
    pub id: RowId,
    pub kind: RowKind,
    pub label: &'static str,
    /// 动态文案的另一态（如开关打开时的文案）：只参与量宽与控件定位，不占格。
    pub alt: Option<&'static str>,
}

/// 一页里的一个网格块。
pub(super) struct Grid<'a> {
    /// 缓存键标识（同标签的静态指针不适合做键，用稳定短名，如 `general-toggles`）。
    pub tag: &'static str,
    /// 按顺序逐行填充的格子（行主序）。
    pub specs: &'a [GridSpec],
}

/// 内容区可用横向范围（已扣导航栏与左右边距）：`(left, width)`。
pub(super) fn content_span(s: f32) -> (i32, i32) {
    let w = (W as f32 * s) as i32;
    let left = (NAV_W as f32 * s) as i32 + (PAD as f32 * s) as i32;
    let width = w - left - (PAD as f32 * s) as i32;
    (left, width)
}

/// 列数：按 `labels` 在该语言下的最长量宽 + 控件宽 + 内距，在 `width` 里能放下的
/// 最大列数（1..=`GRID_MAX_COLS`）。一列都装不下时也返回 1（整行，靠整行宽度容纳）。
pub(super) fn grid_columns(lang: Lang, labels: &[&str], s: f32, width: i32) -> usize {
    let gap = (GRID_GAP as f32 * s) as i32;
    let cellpad = (CELL_PAD as f32 * s) as i32;
    let cellgap = (CELL_GAP as f32 * s) as i32;
    let toggle = (TOGGLE_W as f32 * s) as i32;
    let spec = FontSpec::from_parts(&Arc::from(lang.ui_family()), 16.0 * s, false, false);
    let need = labels
        .iter()
        .map(|l| text::measure(l, &spec).0 as i32)
        .max()
        .unwrap_or(0);
    for cols in (1..=GRID_MAX_COLS).rev() {
        let cell_w = (width - gap * (cols as i32 - 1)) / cols as i32;
        if need + cellgap + 2 * cellpad + toggle <= cell_w {
            return cols;
        }
    }
    1
}

/// 列数缓存（同工具栏页 `toolbar_columns`）：面板每次重绘会多次调 `layout_full`（绘制 / 命中 /
/// 各页测高），每次 `grid_rows` 都要量宽 8–10 个标签。语言 / 缩放 / 可用宽 / 网格块 / 标签集
/// 均稳定，照键缓存即可；键含标签内容的哈希，改文案或新增动态态后自动失效，不依赖 tag 同步。
/// 容量小（块数 × 语言 × 缩放上限），满了挤掉最旧一条。
fn cached_columns(tag: &'static str, lang: Lang, labels: &[&str], s: f32, width: i32) -> usize {
    type Key = (&'static str, Lang, i32, i32, u64);
    static CACHE: std::sync::Mutex<Vec<(Key, usize)>> = std::sync::Mutex::new(Vec::new());
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    labels.hash(&mut hasher);
    let labels_hash = hasher.finish();
    let key: Key = (tag, lang, (s * 1000.0) as i32, width, labels_hash);
    if let Ok(guard) = CACHE.lock()
        && let Some((_, cols)) = guard.iter().find(|(k, _)| *k == key)
    {
        return *cols;
    }
    let cols = grid_columns(lang, labels, s, width);
    if let Ok(mut guard) = CACHE.lock() {
        if guard.len() >= 8 {
            guard.remove(0);
        }
        guard.push((key, cols));
    }
    cols
}

/// 排一个网格块（行主序填格），把单元格推进 `items`，返回网格底部 y。
pub(super) fn grid_rows(items: &mut Vec<Item>, grid: &Grid, y0: i32, s: f32) -> i32 {
    let (left, width) = content_span(s);
    let labels: Vec<&str> = grid
        .specs
        .iter()
        .flat_map(|g| [Some(g.label), g.alt].into_iter().flatten())
        .collect();
    let cols = cached_columns(grid.tag, crate::i18n::current(), &labels, s, width) as i32;
    let gap = (GRID_GAP as f32 * s) as i32;
    let row_h = (ROW_H as f32 * s) as i32;
    let cell_w = (width - gap * (cols - 1)) / cols;
    for (i, spec) in grid.specs.iter().enumerate() {
        let col = (i as i32) % cols;
        let line = (i as i32) / cols;
        let x = left + col * (cell_w + gap);
        items.push(Item::Row(mk_cell(
            spec.kind,
            spec.id,
            spec.label,
            spec.alt,
            x,
            y0 + line * row_h,
            cell_w,
            row_h,
            s,
        )));
    }
    let rows = grid.specs.len().div_ceil(cols as usize) as i32;
    y0 + rows * row_h
}

// SPDX-License-Identifier: GPL-3.0-only
//! 鼠标交互接线（CAP-2、EDT-1/2/3/7）：按下 / 移动 / 松开的命中分发与拖动状态推进。
//! 从 `interaction` 拆出，控制单文件规模；阶段与拖动上下文类型见 `super`，
//! 命中判定见 `pick`，草稿绘制见 `draft`。
//!
//! 分工：`down` 按下（含窗口吸附候选待定）、`moved` 移动（含框选拉伸）、
//! `up` 松开与双击。

mod down;
mod moved;
mod up;

use crate::overlay::geometry::SelRect;

/// 选区存在性已在 `pick_target` 里保证，这里取默认值只为避免 `Option` 字段传染。
fn sel_of(sel: Option<SelRect>) -> SelRect {
    sel.unwrap_or(SelRect { x: 0, y: 0, w: 0, h: 0 })
}

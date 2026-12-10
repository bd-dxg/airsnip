// SPDX-License-Identifier: GPL-3.0-only
//! 标注状态与输出（EDT-1/2/7、OUT-1/2/3）：当前工具与样式、工具栏动作、
//! 撤销/重做、复制与保存。
//!
//! 分工：`mode` 工具 / 模式与按键映射、`action` 工具栏动作分发、`history` 撤销重做、
//! `cancel` 取消分层决策与退出。

mod action;
mod bar;
mod cancel;
mod color;
mod exit;
mod history;
mod mode;
mod output;
pub(super) mod style;
mod water;

pub(in crate::overlay) use style::has_stroke;

// 画布 ↔ 屏幕坐标换算：贴图 / 长截图 / 快速选区（ADR 0040）共用一份
pub(in crate::overlay) use output::to_screen;
// 复制到剪贴板的回包与等待超时（OUT-1）：`wndproc` 需要这两个符号做分派
pub(in crate::overlay) use output::{COPY_WAIT_TIMER_ID, WM_COPY_DONE};

#[cfg(test)]
mod tests;

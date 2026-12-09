// SPDX-License-Identifier: GPL-3.0-only
//! 固定页眉 / 页脚检测（LNG-5）：与上一帧逐行比较，找出顶部 / 底部的静止行数。
//!
//! 静止行可能是页面固定头部 / 底部工具栏；拆分时据此避免重复拼入。
//! 逐行用 `sig_match` 比较，页眉里有小动画（logo 旋转、时间跳动）也能识别。

use super::locate::Params;
use super::sig::{Signs, sig_match};

/// 检测帧顶部 / 底部的「固定区域」高度（LNG-5 页眉 / 页脚）：
/// 与上一帧逐行比较，返回（顶部静止行数, 底部静止行数）。
pub fn fixed_regions(prev: &Signs, new: &Signs, h: u32, params: &Params) -> (u32, u32) {
    let (ps, ns) = (&prev.sigs, &new.sigs);
    let h = h as usize;
    if ps.len() < h || ns.len() < h {
        return (0, 0);
    }
    let mut top = 0usize;
    while top < h && sig_match(&ps[top], &ns[top]) {
        top += 1;
    }
    if (top as u32) < params.min_fixed {
        top = 0;
    }
    let mut bottom = 0usize;
    while bottom < h && sig_match(&ps[h - 1 - bottom], &ns[h - 1 - bottom]) {
        bottom += 1;
    }
    // 顶部与底部不允许重叠。
    if bottom + top > h {
        bottom = h - top;
    }
    if (bottom as u32) < params.min_fixed {
        bottom = 0;
    }
    (top as u32, bottom as u32)
}

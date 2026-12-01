// SPDX-License-Identifier: GPL-3.0-only
//! 滚轮调水印字号后的预览收尾（EDT-23）：沿用拖动的那套低分辨率预览
//! （`render::watermark::set_low_res_preview`），再补一个「停手后恢复」的时机。
//!
//! 为什么需要：滚轮每滚一格都会改字号 / 框尺寸，内容块缓存（源图重采样、DirectWrite 栅格化）
//! 因此每格失效一次——release 实测单次重采样约 400ms，滚动会一顿一顿。拖动有「松手」这个
//! 天然收尾点，滚轮没有，所以用一次性 `WM_TIMER`：滚动期间保持低分辨率，
//! 250ms 内没有新滚动就恢复全质量并整片重绘（不引入轮询）。

use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

/// 本模块的 `WM_TIMER` ID（与其它用途不能撞车，见 `wndproc::tests::timer_ids_are_unique`）。
pub(super) const TIMER_ID: usize = 7;
/// 停手多久后恢复全质量（比提示消失的 2s 短：用户还在看画面）。
const SETTLE_MS: u32 = 250;

impl super::Overlay {
    /// 滚轮改了水印字号：开低分辨率预览，并（重新）起一次性定时器。
    /// `SetTimer` 失败就直接保持全质量——宁可慢一点，也不能让水印停在模糊状态。
    pub(super) fn begin_water_preview(&mut self) {
        crate::render::set_low_res_preview(true);
        let ok = unsafe { SetTimer(Some(self.hwnd), TIMER_ID, SETTLE_MS, None) };
        if ok == 0 {
            crate::render::set_low_res_preview(false);
        }
    }

    /// 定时器到期：恢复全质量，并把选区整片重绘一次（低分辨率期间画的是模糊版本）。
    pub(super) fn on_water_preview_timer(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_ID);
        }
        crate::render::set_low_res_preview(false);
        if let Some(sel) = self.selection {
            let pad = self.dirty_pad();
            self.repaint(super::geometry::expand_rect(sel, pad));
        }
    }
}

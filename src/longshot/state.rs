// SPDX-License-Identifier: GPL-3.0-only
//! 长截图执行窗口的运行时状态（LNG-1/3）：`Win` 字段、它的 `Drop`，以及气泡显隐两个方法。
//!
//! 与 `window`（建窗 / 消息循环 / 收尾）分开放：`Win` 被 `window`、`events`、`present`、
//! `tip` 多个模块读写，字段一多就把建窗流程挤到文件尾，读代码时要在两件不相干的事之间跳。
//!
//! 字段全为 `pub(super)`：本模块只管「装什么」，绘制/上屏在 `present`、消息分派在 `events`。

use windows::Win32::Graphics::Gdi::{DeleteDC, DeleteObject, HBITMAP, HDC};

use super::bar::{Bar, Button};
use super::preview::Preview;
use super::session::Session;
use super::tip::Tip;
use crate::theme::Palette;

/// 执行窗口运行时状态。
pub(super) struct Win {
    pub(super) session: Box<Session>,
    /// 视口边框窗口（M4，让用户看清截取范围）。
    pub(super) border_hwnd: Option<windows::Win32::Foundation::HWND>,
    /// 拼接结果预览窗（LNG-3，屏幕左右剩余空间放不下时为 None）。
    pub(super) preview: Option<Preview>,
    /// 状态条几何。
    pub(super) bar: Bar,
    /// 悬停中的按钮（EDT-10 对齐）：底色由 `bar::render` 画，气泡由 `tip` 窗弹。
    pub(super) hover: Option<Button>,
    /// 悬浮提示窗（与覆盖层工具栏同一套气泡）。拿不到就只是没有气泡。
    pub(super) tip: Option<Tip>,
    /// 主题调色板（与工具栏一致）。
    pub(super) palette: &'static Palette,
    /// 上屏用内存 DC 与其 DIB。
    pub(super) mem_dc: HDC,
    pub(super) dib_bmp: HBITMAP,
    pub(super) dib_bits: *mut u8,
    /// 状态条像素尺寸。
    pub(super) w: i32,
    pub(super) h: i32,
    /// 是否有待上屏的变更。
    pub(super) dirty: bool,
    /// 会话已结束，可以关窗。
    /// 与 `session.finished` 分开：「另存为」对话框打开期间拼接已停，但窗口要留着做 owner。
    pub(super) done: bool,
    /// 用户通过「另存为」选定的路径（None = 未另存，完成后走快速保存）。
    pub(super) save_as: Option<std::path::PathBuf>,
    /// 用户按了「快存」（ADR 0070）：按快速保存模板落盘，不弹对话框。
    pub(super) quick_save: bool,
    /// 保存偏好快照：文件名模板（`name_template`）/ 上次格式（`last_ext`）/ 上次目录
    /// （`last_dir`，另存为对话框用）+ 快速保存配置（`quick`，ADR 0070，状态条「快存」
    /// 与完成时的落盘用）。
    pub(super) save: crate::settings::SavePrefs,
    /// 配置里的贴图键（状态条「贴图」按钮的全局热键与气泡键名）。
    pub(super) pin_key: u32,
    /// 用户点了「贴图」/按了贴图键：结果为贴图，不复制不落盘。
    pub(super) pin: bool,
}

impl Drop for Win {
    fn drop(&mut self) {
        unsafe {
            if !self.dib_bmp.0.is_null() {
                let _ = DeleteObject(self.dib_bmp.into());
            }
            if !self.mem_dc.0.is_null() {
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}

impl Win {
    /// 悬停延迟到时弹气泡（一次性定时器调用方已 Kill）：锚点是按钮方框，
    /// 垂直参照整条状态条（与覆盖层工具栏一致，见 `tip::bubble_rect`）。
    pub(super) fn show_tip(&mut self) {
        let Some(button) = self.hover else {
            return;
        };
        let Some(anchor) = self.bar.button_box(button) else {
            return;
        };
        if let Some(tip) = self.tip.as_mut() {
            tip.show(button, anchor, &self.bar, self.palette, self.pin_key);
        }
    }

    /// 收起气泡（悬停变化 / 鼠标移出 / 按下鼠标）。
    pub(super) fn hide_tip(&mut self) {
        if let Some(tip) = self.tip.as_mut() {
            tip.hide();
        }
    }
}

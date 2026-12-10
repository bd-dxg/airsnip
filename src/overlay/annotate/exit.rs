// SPDX-License-Identifier: GPL-3.0-only
//! 取消与退出（OUT-3 / ADR 0027，issue #114/#120）：分层回退决策的接线与窗口关闭。

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

use super::cancel::{CancelStep, cancel_step};

impl crate::overlay::Overlay {
    /// 取消截图（OUT-3 / ADR 0027）：`Esc` 与右键共用。分层回退，
    /// 只有会丢失已完成的标注时才二次确认，避免一次误触清空全部工作（issue #114）。
    /// 二次确认是**同一键连按两次**（非模态提示，见 `cancel_hint`，issue #120），不再弹系统确认框；
    /// 设置里关掉「连按两次退出」后，有标注也直接退出。
    pub(in crate::overlay) fn on_cancel(&mut self, key: u32) {
        // 快速保存在途（OUT-2 / ADR 0041）：编码在后台线程里跑，这时关掉覆盖层只会让
        // 文件照旧落盘、回包没人接——「我取消了，但文件还是出现了」。直接不响应，
        // 几十毫秒后就出结果（成功 → 提示或直接收尾；失败 → 错误框）。
        if self.quick.pending {
            return;
        }
        match cancel_step(
            self.color_panel_open(),
            self.line_menu_open(),
            self.badge_menu_open(),
            self.font_list_open(),
            self.is_editing_text(),
            self.confirm_cancel && !self.doc.is_empty(),
        ) {
            CancelStep::ColorPanel => self.close_color_panel(),
            CancelStep::LineMenu => self.close_line_menu(),
            CancelStep::BadgeMenu => self.close_badge_menu(),
            CancelStep::FontPanel => self.close_font_list(),
            // 文本 / 序号输入中右键 = 完成本次输入（保留文字），而非丢弃；
            // Esc 取消输入走 `on_text_key`（键盘路径），不经过这里。
            CancelStep::CommitText => self.commit_text(),
            // 有未保存标注：第一次弹出「再按一次」提示，同键在时间窗内再按才退出（issue #120）
            CancelStep::Confirm => {
                if self.arm_cancel(key) {
                    self.exit_cancel();
                }
            }
            CancelStep::Exit => self.exit_cancel(),
        }
    }

    /// 直接取消：置标志并投递关闭消息，由消息循环退出覆盖层。
    fn exit_cancel(&mut self) {
        self.cancelled = true;
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    /// 结束覆盖层：取消标志已由调用方设置，这里只投递关闭消息。
    pub(in crate::overlay) fn close(&self) {
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

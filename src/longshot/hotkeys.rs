// SPDX-License-Identifier: GPL-3.0-only
//! 长截图执行窗口的全局热键（LNG-1 / ADR 0070）：**注册 / 注销**与热键 ID。
//!
//! 独立成模块的理由：执行窗口用 `WS_EX_NOACTIVATE` 不抢焦点，键盘全靠
//! `RegisterHotKey` 拿到 `WM_HOTKEY`——这套 ID 与注册逻辑被 `window`（注册）和
//! `events`（分发）共用，散在两处时加一个键（如 ADR 0070 的 `Alt+S`）要改三处。
//!
//! 键位与气泡文案的一致性分两种情况：
//! - **快存**（`QUICK_SAVE_VK` / `QUICK_SAVE_MOD` / `QUICK_SAVE_COMBO` 都在本文件）：
//!   `bar::Button::tip_text` 直接引用 `QUICK_SAVE_COMBO`，不存在两份；
//!   `quick_save_combo_matches_registration` 测试守住前两个常量与它对得上。
//! - **Enter / Esc / Ctrl+Z / Ctrl+S**：仍硬编码在 `bar::Button::tip_text` 与
//!   `register` 两处，改键时必须两边一起改，否则气泡会谎报。

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, RegisterHotKey, UnregisterHotKey,
};

/// Enter：完成（复制 + 落盘 + 结束）。
pub(super) const HK_ENTER: i32 = 301;
/// Esc：取消。
pub(super) const HK_ESC: i32 = 302;
/// Ctrl+Z：撤销最后一段。
pub(super) const HK_UNDO: i32 = 303;
/// Ctrl+S：另存为（弹系统对话框）。
pub(super) const HK_SAVE: i32 = 304;
/// 贴图（键位跟配置的 `pin_key`，默认 F3）。
pub(super) const HK_PIN: i32 = 305;
/// Alt+S：快存（ADR 0070），按设置里的快速保存模板直接落盘。
pub(super) const HK_QUICK_SAVE: i32 = 306;
/// 快存的虚拟键与修饰键标志（注册用）：与 `quick_save_combo_matches_registration`
/// 测试用的 `key_name` 同源，改键只改这里。
const QUICK_SAVE_VK: u32 = 0x53; // 'S'
const QUICK_SAVE_MOD: HOT_KEY_MODIFIERS = MOD_ALT;
/// 快存的键位文字（气泡文案用）。`const` 上下文里无法用 `format!`，故仍写定字面量；
/// 与 `QUICK_SAVE_VK` / `QUICK_SAVE_MOD` 的一致性由测试
/// `quick_save_combo_matches_registration` 守住（改一处不改另一处会红灯）。
pub(super) const QUICK_SAVE_COMBO: &str = "Alt+S";

/// 注册执行窗口的全局热键。
/// `pin_key` 可能是鼠标键（ADR 0019）：`RegisterHotKey` 不支持鼠标键，失败就只是没热键，
/// 按钮照常能用。
pub(super) fn register(hwnd: HWND, pin_key: u32) {
    unsafe {
        let _ = RegisterHotKey(Some(hwnd), HK_ENTER, HOT_KEY_MODIFIERS(0), 0x0D);
        let _ = RegisterHotKey(Some(hwnd), HK_ESC, HOT_KEY_MODIFIERS(0), 0x1B);
        let _ = RegisterHotKey(Some(hwnd), HK_UNDO, MOD_CONTROL, 0x5A);
        let _ = RegisterHotKey(Some(hwnd), HK_SAVE, MOD_CONTROL, 0x53);
        let _ = RegisterHotKey(Some(hwnd), HK_QUICK_SAVE, QUICK_SAVE_MOD, QUICK_SAVE_VK);
        let _ = RegisterHotKey(Some(hwnd), HK_PIN, HOT_KEY_MODIFIERS(0), pin_key);
    }
}

/// 注销上述全部热键（窗口销毁前调用）。
pub(super) fn unregister(hwnd: HWND) {
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HK_ENTER);
        let _ = UnregisterHotKey(Some(hwnd), HK_ESC);
        let _ = UnregisterHotKey(Some(hwnd), HK_UNDO);
        let _ = UnregisterHotKey(Some(hwnd), HK_SAVE);
        let _ = UnregisterHotKey(Some(hwnd), HK_QUICK_SAVE);
        let _ = UnregisterHotKey(Some(hwnd), HK_PIN);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 六个热键 ID 必须互不相同：撞了就是「按 Enter 却撤销」这类静默错乱。
    #[test]
    fn hotkey_ids_are_unique() {
        let ids = [HK_ENTER, HK_ESC, HK_UNDO, HK_SAVE, HK_PIN, HK_QUICK_SAVE];
        let mut seen = std::collections::HashSet::new();
        for id in ids {
            assert!(seen.insert(id), "热键 ID 重复：{id}");
        }
    }

    /// 气泡文案里的快存键位必须与 `register` 注册的键位一致。
    /// 用仓库已有的 `key_name`（「虚拟键 + MOD_* 位标志 → 显示名」的唯一实现）反推期望值：
    /// 它的 `MOD_*_BIT` 与 `HOT_KEY_MODIFIERS` 的位值同为 `1 << n`，因此可直接转换，
    /// 也自动覆盖 Shift / Win（手写 if-else 会漏掉这两个）。
    #[test]
    fn quick_save_combo_matches_registration() {
        let expect = crate::settings::hotkey::key_name(QUICK_SAVE_VK, QUICK_SAVE_MOD.0);
        assert_eq!(QUICK_SAVE_COMBO, expect, "快存气泡键位与注册的键位不一致");
    }
}

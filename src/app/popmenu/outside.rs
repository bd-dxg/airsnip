// SPDX-License-Identifier: GPL-3.0-only
//! 菜单存活期间的全局鼠标钩子：点到菜单外部立刻关闭。
//!
//! 为什么不能只靠 `WM_ACTIVATE(WA_INACTIVE)`：托盘右键发生在 explorer，
//! 本进程 `SetForegroundWindow` 可能被前台锁拒绝 —— 菜单拿不到激活，就永远收不到
//! `WA_INACTIVE`，表现为「不点菜单项就一直赖在原地」。钩子不依赖激活状态，
//! 只判断落点是否在菜单矩形内，因此两种情况下都能关。
//!
//! 开销：钩子只在菜单打开这几百毫秒存在，`Drop` 时卸载，不违反待机 0% CPU 红线。

use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// 当前菜单窗口（0 = 没有菜单）。
static MENU: AtomicIsize = AtomicIsize::new(0);
/// 当前菜单矩形（屏幕坐标）。
static MENU_RECT: Mutex<RECT> = Mutex::new(RECT {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
});

/// 菜单存活期间持有的鼠标钩子；析构即卸载。
pub(super) struct OutsideClick {
    hook: HHOOK,
    hwnd: HWND,
}

impl OutsideClick {
    /// 安装钩子。失败（策略/权限）时返回 None，调用方退回只靠 `WM_ACTIVATE`。
    pub(super) fn install(hwnd: HWND, rect: RECT) -> Option<Self> {
        // 先装钩子、再公开状态：反过来的话，装失败会留下一个非零的 `MENU`，
        // 钩子却不存在——回调查不到窗口不会出事，但状态就不诚实了。
        let hmod = unsafe { GetModuleHandleW(None) }.ok()?;
        let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(hook_proc), Some(HINSTANCE(hmod.0)), 0) }.ok()?;
        if let Ok(mut r) = MENU_RECT.lock() {
            *r = rect;
        }
        MENU.store(hwnd.0 as isize, Ordering::Relaxed);
        Some(Self { hook, hwnd })
    }
}

impl Drop for OutsideClick {
    fn drop(&mut self) {
        // 只清自己那一条：将来若出现嵌套菜单，内层析构不能把外层的钩子一起废掉
        if MENU.load(Ordering::Relaxed) == self.hwnd.0 as isize {
            MENU.store(0, Ordering::Relaxed);
        }
        unsafe {
            let _ = UnhookWindowsHookEx(self.hook);
        }
    }
}

/// 落点是否在菜单矩形外（矩形按半开区间，右/下边界算外部）。
fn outside(pt: POINT, rect: RECT) -> bool {
    pt.x < rect.left || pt.x >= rect.right || pt.y < rect.top || pt.y >= rect.bottom
}

fn is_button_down(msg: u32) -> bool {
    matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN)
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && is_button_down(wparam.0 as u32) {
        let raw = MENU.load(Ordering::Relaxed);
        if raw != 0 {
            // SAFETY: 低层鼠标钩子的 lparam 恒指向 MSLLHOOKSTRUCT
            let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            let rect = MENU_RECT.lock().map(|r| *r).unwrap_or_default();
            if outside(info.pt, rect) {
                unsafe {
                    let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        }
    }
    // 菜单仍要收到这一下（点在菜单内），且不拦截别处的点击，所以一律往下传
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
        RECT {
            left: l,
            top: t,
            right: r,
            bottom: b,
        }
    }

    #[test]
    fn inside_points_do_not_close() {
        let r = rect(0, 0, 200, 150);
        assert!(!outside(POINT { x: 0, y: 0 }, r), "左上角在菜单内");
        assert!(!outside(POINT { x: 199, y: 149 }, r), "右下角内侧在菜单内");
    }

    #[test]
    fn outside_points_close() {
        let r = rect(0, 0, 200, 150);
        assert!(outside(POINT { x: -1, y: 10 }, r), "左侧外部");
        assert!(outside(POINT { x: 200, y: 10 }, r), "右边界算外部");
        assert!(outside(POINT { x: 10, y: 150 }, r), "下边界算外部");
        assert!(outside(POINT { x: 10, y: -5 }, r), "上方外部");
    }

    /// 副屏（主屏左侧，坐标为负）：落在副屏里点不算外部。
    #[test]
    fn secondary_monitor_negative_coords() {
        let r = rect(-1920, 0, -1600, 300);
        assert!(!outside(POINT { x: -1800, y: 100 }, r), "副屏内部");
        assert!(outside(POINT { x: -1500, y: 100 }, r), "副屏右侧外部");
    }
}

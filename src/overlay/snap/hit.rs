// SPDX-License-Identifier: GPL-3.0-only
//! 窗口命中查询（CAP-6 / ADR 0037，issue #62）：Z 序枚举顶层窗口，第一个「可见、含光标、不是鼠标穿透层、
//! 不是本覆盖层」的窗口即目标。边界取 DWM 扩展边框——`GetWindowRect` 含 Win10+ 不可见的缩放边框与阴影，
//! 吸出来的矩形会比视觉窗口大若干像素。
//!
//! 不用 `WindowFromPoint`：覆盖层铺满虚拟屏且置顶，命中的永远是它自己；issue 建议的
//! 「临时加 `WS_EX_TRANSPARENT` 再查」存在样式回滚窗口，期间覆盖层对外部鼠标「不存在」。

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
#[cfg(test)]
use windows::Win32::UI::WindowsAndMessaging::LWA_COLORKEY;
use windows::Win32::UI::WindowsAndMessaging::{
    GW_HWNDNEXT, GWL_EXSTYLE, GetClassNameW, GetLayeredWindowAttributes, GetTopWindow, GetWindow, GetWindowLongPtrW,
    GetWindowRect, IsIconic, IsWindowVisible, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, WS_EX_LAYERED,
    WS_EX_TRANSPARENT,
};

use super::super::geometry::SelRect;

/// 桌面外壳窗口类名：铺满整屏，吸上去等于「整屏候选」，还会抢掉「按在空白处重新框选」。
const DESKTOP_CLASSES: [&str; 2] = ["Progman", "WorkerW"];

/// 光标（屏幕物理像素）落在哪个顶层窗口上：返回 `(窗口句柄, 覆盖层坐标矩形)`。
/// `overlay` 为覆盖层自身句柄（跳过）；`origin` 是抓屏原点，`size` 是虚拟屏尺寸（用于裁剪）。
pub(super) fn window_at(
    overlay: HWND,
    sx: i32,
    sy: i32,
    origin: (i32, i32),
    size: (i32, i32),
) -> Option<(isize, SelRect)> {
    let mut hwnd = unsafe { GetTopWindow(None) }.ok()?;
    while !hwnd.is_invalid() {
        // 先做最便宜的两步（拿矩形 + 判含光标），绝大多数窗口在这一步就被排除，
        // 类名 / cloak / DWM 边界这些贵的查询只会落在真正压住光标的那个窗口上
        if hwnd != overlay
            && let Some(hit) = raw_window_rect(hwnd)
            && contains(hit, sx, sy)
            && is_candidate(hwnd)
            // 命中判定用 `GetWindowRect`（便宜），最终矩形才问 DWM（贵）；
            // DWM 拿不到有意义的矩形（DirectX 独占全屏等）就整个跳过，不回退 `GetWindowRect`
            && let Some(frame) = visible_frame_hit(dwm_frame_rect(hwnd), sx, sy)
            && let Some(rect) = clip(frame, origin, size)
        {
            return Some((hwnd.0 as isize, rect));
        }
        hwnd = unsafe { GetWindow(hwnd, GW_HWNDNEXT) }.ok()?;
    }
    None
}

/// 候选窗口筛选：可见、未最小化、不是鼠标穿透层、未被 DWM 隐身、不是桌面壳。
fn is_candidate(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return false;
        }
    }
    // 先便宜的（`GetWindowLongPtrW`），再 DWM 查询，最后才是类名比较
    !is_click_through(hwnd) && !is_fully_transparent_layered(hwnd) && !is_cloaked(hwnd) && !is_desktop(hwnd)
}

/// 视觉上完全透明的 `WS_EX_LAYERED` 窗口（alpha = 0，ADR 0037「已知边界」）：用户看不见它，
/// 吸上去等于高亮一块空气。只在分层 + `LWA_ALPHA` 且 alpha == 0 时排除——`UpdateLayeredWindow`
/// 提交像素的分层窗口（如 AirSnip 贴图）不是这组属性，保持可吸附；
/// `alpha` 非 0 的半透明浮层（桌面歌词等）在屏幕上是可见的，也不排。
/// 查询失败按「不是透明窗口」处理（同 `is_click_through`：宁可多一个候选也别漏真窗口）。
fn is_fully_transparent_layered(hwnd: HWND) -> bool {
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    if !is_layered_ex_style(ex) {
        return false;
    }
    let mut alpha = 0u8;
    let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS::default();
    let ok = unsafe { GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags)) }.is_ok();
    ok && is_invisible_layered_alpha(flags.0, alpha)
}

/// 是否带 `WS_EX_LAYERED`（纯函数）。
fn is_layered_ex_style(ex: isize) -> bool {
    ex & WS_EX_LAYERED.0 as isize != 0
}

/// `GetLayeredWindowAttributes` 的 `(flags, alpha)` 是否表示「整窗完全透明」（纯函数）。
/// 只有设了 `LWA_ALPHA` 时 `alpha` 才有意义（`alpha == 0` 而 flag 未置位 = 该窗口没有 alpha 属性）；
/// 只设 `LWA_COLORKEY` 的窗口按颜色键抠洞，整体仍可见，不排。
fn is_invisible_layered_alpha(flags: u32, alpha: u8) -> bool {
    flags & LWA_ALPHA.0 != 0 && alpha == 0
}

/// 鼠标穿透层（`WS_EX_TRANSPARENT`）：用户物理上「指」不到它，命中它必然是误判。
///
/// 真实案例（issue #225）：TabTip 的 `ShellHandwritingCanvas` 用过一次手写 / 触摸键盘后就一直停在
/// `IsWindowVisible = TRUE`（重启前不复位）、尺寸整屏、Z 序排在全部真实应用窗口之前，
/// 于是 `contains()` 对它恒为真——窗口吸附退化成「悬停任何位置都高亮整屏」。
/// 它的扩展样式实测为 `0x0A0800A8` = TOPMOST | TRANSPARENT | TOOLWINDOW | LAYERED | COMPOSITED | NOACTIVATE。
///
/// 只判 TRANSPARENT 这一位，**不加**「全屏 + TOOLWINDOW 一律排除」：那会误伤真想框全屏的用户。
/// 任务栏、普通窗口、AirSnip 自己的贴图窗口都没有这一位（本机 Z 序枚举只筛出事件目标窗口，见 ADR 0037）。
fn is_click_through(hwnd: HWND) -> bool {
    // 查询失败返回 0，按「不是穿透层」处理——宁可多一个候选，也不要因为一次失败漏掉真窗口
    is_transparent_ex_style(unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) })
}

/// `is_click_through` 的纯函数部分：`ex` 为 `GWL_EXSTYLE` 的原始值。
fn is_transparent_ex_style(ex: isize) -> bool {
    ex & WS_EX_TRANSPARENT.0 as isize != 0
}

/// DWM 隐身的窗口（`DWMWA_CLOAKED`）：UWP 挂起、虚拟桌面切换后残留的幽灵窗口，
/// 视觉上不存在但仍在 Z 序里，不跳过就会吸到看不见的矩形。
fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    let ok = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32) }
        .is_ok();
    ok && cloaked != 0
}

fn is_desktop(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    if n <= 0 {
        return false;
    }
    let name = String::from_utf16_lossy(&buf[..n as usize]);
    DESKTOP_CLASSES.iter().any(|c| c.eq_ignore_ascii_case(&name))
}

/// 窗口矩形（屏幕物理像素），仅用于命中判定。
fn raw_window_rect(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
    let mut rc = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rc) }.ok()?;
    nonempty(rc)
}

/// DWM 扩展边框（屏幕物理像素）：去掉不可见的缩放边框与阴影，与视觉边界一致。
fn dwm_frame_rect(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
    let mut rc = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rc).cast(),
            size_of::<RECT>() as u32,
        )
    }
    .ok()?;
    nonempty(rc)
}

/// `GetWindowRect` 已（且已经）保证含光标，这里只校验可见边框：光标落在阴影带时
/// `frame` 不含光标，返回 `None` 让调用方沿 Z 序继续找。
fn visible_frame_hit(frame: Option<(i32, i32, i32, i32)>, sx: i32, sy: i32) -> Option<(i32, i32, i32, i32)> {
    let frame = frame?;
    contains(frame, sx, sy).then_some(frame)
}

fn nonempty(rc: RECT) -> Option<(i32, i32, i32, i32)> {
    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
    (w > 0 && h > 0).then_some((rc.left, rc.top, w, h))
}

/// 点是否在矩形内（半开区间）。
fn contains((x, y, w, h): (i32, i32, i32, i32), px: i32, py: i32) -> bool {
    px >= x && px < x + w && py >= y && py < y + h
}

/// 屏幕矩形 → 覆盖层坐标，并裁掉越出虚拟屏的部分（跨屏窗口、负坐标副屏）。
fn clip(rect: (i32, i32, i32, i32), origin: (i32, i32), size: (i32, i32)) -> Option<SelRect> {
    let (x, y, w, h) = rect;
    let x0 = (x - origin.0).max(0);
    let y0 = (y - origin.1).max(0);
    let x1 = (x - origin.0 + w).min(size.0);
    let y1 = (y - origin.1 + h).min(size.1);
    (x1 > x0 && y1 > y0).then_some(SelRect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 主屏原点 (0,0)：矩形原样映射。
    #[test]
    fn clip_on_primary_origin() {
        let r = clip((100, 200, 300, 400), (0, 0), (1920, 1080)).expect("应命中");
        assert_eq!((r.x, r.y, r.w, r.h), (100, 200, 300, 400));
    }

    /// 左侧副屏（负坐标）：抓屏原点是 (-1920, 0)，窗口仍在正确位置。
    #[test]
    fn clip_with_negative_origin() {
        let r = clip((-1800, 100, 400, 300), (-1920, 0), (3840, 1080)).expect("应命中");
        assert_eq!((r.x, r.y, r.w, r.h), (120, 100, 400, 300));
    }

    /// 跨屏窗口超出虚拟屏的部分被裁掉，不能出现负宽高。
    #[test]
    fn clip_trims_oversize_window() {
        let r = clip((-100, -50, 400, 300), (0, 0), (1920, 1080)).expect("应命中");
        assert_eq!((r.x, r.y, r.w, r.h), (0, 0, 300, 250));
        let r = clip((1800, 900, 500, 500), (0, 0), (1920, 1080)).expect("应命中");
        assert_eq!((r.x, r.y, r.w, r.h), (1800, 900, 120, 180));
    }

    /// 完全在虚拟屏之外 / 零尺寸：不产生候选。
    #[test]
    fn clip_drops_empty() {
        assert!(clip((3000, 100, 400, 300), (0, 0), (1920, 1080)).is_none());
        assert!(clip((0, 0, 0, 100), (0, 0), (1920, 1080)).is_none());
        assert!(clip((100, 100, 0, 0), (0, 0), (1920, 1080)).is_none());
    }

    /// 鼠标穿透层不算候选（issue #225）：位判定不能扫到正常窗口上。
    #[test]
    fn transparent_ex_style_is_click_through() {
        // TabTip 旧实例（issue 原文的 exstyle）：TOPMOST|TRANSPARENT|TOOLWINDOW|LAYERED|COMPOSITED|NOACTIVATE
        assert!(is_transparent_ex_style(0x0A08_00A8));
        // 只带这一位
        assert!(is_transparent_ex_style(WS_EX_TRANSPARENT.0 as isize));
        // 同一个窗口去掉 TRANSPARENT：不该被排除
        assert!(!is_transparent_ex_style(0x0A08_0088));

        // 普通窗口 / 任务栏 / AirSnip 贴图窗口（LAYERED 但可点）
        assert!(!is_transparent_ex_style(0));
        assert!(!is_transparent_ex_style(0x0000_0100)); // 仅 WINDOWEDGE
        assert!(!is_transparent_ex_style(0x0008_0000)); // 仅 LAYERED
        assert!(!is_transparent_ex_style(0x0809_0000)); // LAYERED|TOOLWINDOW|APPWINDOW
    }

    /// 完全透明的分层窗口不算候选（ADR 0037「已知边界」）：只有 `WS_EX_LAYERED` + `LWA_ALPHA` + alpha = 0
    /// 才排；普通窗口 / 非透明半透明浮层 / 只设 COLORKEY 的窗口 / 没有 alpha 属性的分层窗口都不排。
    #[test]
    fn invisible_layered_window_is_excluded() {
        // 分层位本身
        assert!(is_layered_ex_style(WS_EX_LAYERED.0 as isize));
        assert!(is_layered_ex_style(0x0028_0028)); // Recordly 那组 exstyle（TOPMOST|LAYERED|TRANSPARENT）
        assert!(!is_layered_ex_style(0x0000_0100)); // 仅 WINDOWEDGE
        assert!(!is_layered_ex_style(0));
        // `LWA_ALPHA` 置位且 alpha = 0 才是「看不见」
        assert!(is_invisible_layered_alpha(LWA_ALPHA.0, 0));
        assert!(is_invisible_layered_alpha(LWA_ALPHA.0 | LWA_COLORKEY.0, 0)); // ALPHA | COLORKEY
        // 半透明浮层（游戏叠层 / 桌面歌词）在屏幕上看得见，必须保留
        assert!(!is_invisible_layered_alpha(LWA_ALPHA.0, 1));
        assert!(!is_invisible_layered_alpha(LWA_ALPHA.0, 128));
        assert!(!is_invisible_layered_alpha(LWA_ALPHA.0, 255));
        // 只设 COLORKEY 的窗口整体可见；没有 `LWA_ALPHA` 时传回的 alpha 是 0，不能被当成透明
        assert!(!is_invisible_layered_alpha(1, 0));
        assert!(!is_invisible_layered_alpha(0, 0));
    }

    /// 阴影带里的点不属于窗口（issue #285）：`GetWindowRect` 含光标但 DWM 可见边框不含，
    /// 必须拒绝这一窗继续沿 Z 序找，不能拿一个不含光标的框当候选。
    #[test]
    fn cursor_in_shadow_band_is_rejected() {
        // 视觉窗口 (10,10)-(210,210)：阴影带里的点不在框内，必须拒绝
        let frame = (10, 10, 200, 200);
        assert_eq!(visible_frame_hit(Some(frame), 5, 100), None, "左阴影带不应命中");
        assert_eq!(visible_frame_hit(Some(frame), 100, 212), None, "底边阴影带不应命中");
        assert_eq!(
            visible_frame_hit(Some(frame), 100, 100),
            Some(frame),
            "可见边框内的点应命中"
        );
        assert_eq!(visible_frame_hit(None, 100, 100), None, "DWM 拿不到边框不回退");
    }

    /// 命中判定是半开区间：右/下边界上的点不属于该窗口（与 `SelRect::contains` 一致）。
    #[test]
    fn contains_is_half_open() {
        let r = (10, 10, 20, 20);
        assert!(contains(r, 10, 10));
        assert!(contains(r, 29, 29));
        assert!(!contains(r, 30, 20));
        assert!(!contains(r, 20, 30));
        assert!(!contains(r, 9, 10));
    }

    /// 真桌面集成测试（需手动触发）：造一个 `WS_EX_LAYERED` + `SetLayeredWindowAttributes(LWA_ALPHA, 0)`
    /// 的完全透明顶层窗口，验证 `window_at` 不会命中它（应该继续沿 Z 序落到下层窗口或 None）。
    /// `alpha = 0` 的窗口在屏幕上本来就看不见（摆在 200,200 起 200x200），不会影响桌面。
    /// `cargo test -- --ignored --nocapture invisible_layered_window_is_skipped_on_screen`
    #[test]
    #[ignore = "需要真实桌面"]
    fn invisible_layered_window_is_skipped_on_screen() {
        use windows::Win32::Foundation::{COLORREF, HINSTANCE, LPARAM, LRESULT, WPARAM};
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, RegisterClassW,
            SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOWNOACTIVATE,
            SetLayeredWindowAttributes, ShowWindow, WNDCLASSW, WS_POPUP,
        };
        unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(hwnd, msg, w, l) }
        }
        let hinst: HINSTANCE = unsafe { GetModuleHandleW(None) }.expect("模块句柄").into();
        let class_name = windows::core::w!("airsnip.alpha0.probe");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            lpszClassName: class_name,
            ..Default::default()
        };
        let atom = unsafe { RegisterClassW(&wc) };
        assert!(atom != 0, "注册窗口类失败");
        let (x, y, w, h) = (200, 200, 200, 200);
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED,
                class_name,
                windows::core::w!("airsnip-alpha0"),
                WS_POPUP,
                x,
                y,
                w,
                h,
                None,
                None,
                Some(hinst),
                None,
            )
        }
        .expect("创建透明分层窗口失败");
        unsafe {
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA).expect("设 alpha=0 失败");
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        let (ox, oy) = unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN)) };
        let (vw, vh) = unsafe {
            (
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        let got = window_at(HWND::default(), x + w / 2, y + h / 2, (ox, oy), (vw, vh));
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        assert!(
            got.is_none_or(|(hit, _)| hit != hwnd.0 as isize),
            "alpha = 0 的透明分层窗口不应被命中：{got:?}"
        );
    }
}

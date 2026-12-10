// SPDX-License-Identifier: GPL-3.0-only
//! 设置窗口创建与尺寸校正：窗口类注册（含 exe 图标）、客户区按 DPI 计算、
//! 上屏 DIB 重建。窗口过程见 `super::wndproc`，交互见 `interact`。

use tiny_skia::Pixmap;
use windows::Win32::Foundation::{HINSTANCE, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{BitBlt, GetDC, ReleaseDC, SRCCOPY};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::app::icon_resource;
use crate::i18n::SettingsKey as K;
use crate::overlay::surface::{convert_rgba_to_bgra, create_dib_surface};
use crate::overlay::ui::Ui;
use crate::settings::ThemeSetting;
use crate::theme::{self, Theme};

use super::controls::{self, Section, W};
use super::{Panel, WINDOW_CLASS};

/// 在工作区内水平 / 垂直居中。
///
/// 多屏下不能拿 `GetSystemMetrics(SM_CXSCREEN/SM_CYSCREEN)` 算中心（那是**主屏**）：
/// 副屏在主屏左侧时它的 x 区间是负数，居中结果会跨回主屏（ADR 0057）。
/// 抽成纯函数是为了能单测副屏负坐标区间——真实多屏环境 CI 不具备。
pub(super) fn center_in(work: RECT, w: i32, h: i32) -> (i32, i32) {
    (
        work.left + ((work.right - work.left) - w) / 2,
        work.top + ((work.bottom - work.top) - h) / 2,
    )
}

/// 把外框夹回工作区；工作区比窗口还小时贴左上（`i32::clamp` 在 min > max 时会 panic，`.max` 必须留着）。
pub(super) fn clamp_into(work: RECT, x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    (
        x.clamp(work.left, (work.right - w).max(work.left)),
        y.clamp(work.top, (work.bottom - h).max(work.top)),
    )
}

/// 创建设置窗口：初始按 scale=1 粗建，创建后按真实 DPI 校正。
pub(super) fn create_window(hinstance: HINSTANCE, panel: &mut Panel) -> Result<HWND, String> {
    unsafe {
        // 标题栏图标取自 exe 资源（app.ico）；不设则显示系统默认图标
        let icon = LoadIconW(Some(hinstance), icon_resource()).unwrap_or_default();
        let icon_sm = LoadImageW(
            Some(hinstance),
            icon_resource(),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        )
        .map(|h| HICON(h.0))
        .unwrap_or(icon);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(super::wndproc),
            hInstance: hinstance,
            hIcon: icon,
            hIconSm: icon_sm,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: Default::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: WINDOW_CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            // 面板可多次打开：类已注册不算错误
            if windows::Win32::Foundation::GetLastError().0 != 1410 {
                return Err(K::WindowClassFailed.text().into());
            }
        }

        // 固定尺寸窗口：标题栏 + 系统菜单 + 最小化（禁调整大小，避免黑边）
        const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);
        let (cw, ch) = (W, controls::layout(Section::General, 1.0).height);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: cw,
            bottom: ch,
        };
        let _ = AdjustWindowRectEx(&mut rect, STYLE, false, WINDOW_EX_STYLE(0));
        let (sw, sh) = (rect.right - rect.left, rect.bottom - rect.top);
        // 居中到**光标所在那块屏**：托盘在副屏点开时，设置窗口也该出现在副屏
        let mut cursor = POINT::default();
        // 查询失败时 cursor 停在 (0,0)，退回主屏原点那块屏——宁可位置不准也不能建不出窗口
        let _ = GetCursorPos(&mut cursor);
        let (cx, cy) = center_in(crate::app::work_area_at(cursor.x, cursor.y), sw, sh);

        let title: Vec<u16> = K::WindowTitle.text().encode_utf16().chain([0]).collect();
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            WINDOW_CLASS,
            PCWSTR(title.as_ptr()),
            STYLE,
            cx,
            cy,
            sw,
            sh,
            None,
            None,
            Some(hinstance),
            None,
        )
        .map_err(|e| crate::i18n::fill(K::WindowCreateFailed.text(), &[("e", &e.to_string())]))?;

        // 面板与截图覆盖层共用同一套界面缩放（ADR 0016）：面板内改设置能当场看到效果
        panel.scale = Ui::resolve(panel.config.ui_scale).scale();
        panel.fit_window(hwnd);
        Ok(hwnd)
    }
}

/// 语言切换后重设窗口标题（I18N-1 / ADR 0047）：标题由 DWM 画，不会跟着自绘面板变，
/// 而 `CreateWindowExW` 只在建窗时设过那一次。也顺手同步托盘 tooltip 要用的字串
/// （托盘那一侧是 B4 批次，这里只负责窗口自己）。
pub(super) fn retitle(panel: &Panel) {
    if panel.hwnd.0.is_null() {
        return;
    }
    let title: Vec<u16> = K::WindowTitle.text().encode_utf16().chain([0]).collect();
    unsafe {
        let _ = SetWindowTextW(panel.hwnd, PCWSTR(title.as_ptr()));
    }
}

/// 深色主题下让系统标题栏跟随（`DWMWA_USE_IMMERSIVE_DARK_MODE`，Win10 20H1+）。
/// 标题栏由 DWM 绘制，自绘只能覆盖客户区，必须显式告知主题。
pub(super) fn apply_dark_titlebar(hwnd: HWND, dark: bool) {
    let value: i32 = i32::from(dark);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &value as *const i32 as *const core::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

impl Panel {
    /// 内容区总宽（含 DPI 缩放）。
    pub(super) fn content_w(&self) -> i32 {
        (W as f32 * self.scale) as i32
    }

    /// 导航栏右缘 x 坐标（含 DPI 缩放）。
    pub(super) fn nav_w(&self) -> i32 {
        (super::controls::NAV_W as f32 * self.scale) as i32
    }

    /// 系统主题变化后重新解析调色板（仅「跟随系统」生效）：返回是否需要重绘。
    pub(super) fn refresh_system_theme(&mut self) -> bool {
        if self.config.theme != ThemeSetting::Follow {
            return false;
        }
        let resolved = theme::resolve(ThemeSetting::Follow);
        let next = theme::palette(resolved);
        // 调色板是常量引用：同一主题必为同一地址
        if std::ptr::eq(self.palette, next) {
            return false;
        }
        self.palette = next;
        apply_dark_titlebar(self.hwnd, resolved == Theme::Dark);
        true
    }

    /// 按当前节重建上屏 DIB，并把窗口外框调到「客户区 = 绘制位图」尺寸。
    /// 非客户区用 GetWindowRect/GetClientRect 实测差值补齐，窗口中心保持不动；
    /// 界面缩放变大后可能超出屏幕，夹回工作区内。
    pub(super) fn fit_window(&mut self, hwnd: HWND) {
        let w = self.content_w();
        let ch = self.layout().height;
        unsafe {
            if !self.dib_bmp.0.is_null() {
                let _ = windows::Win32::Graphics::Gdi::DeleteObject(self.dib_bmp.into());
            }
            if !self.mem_dc.0.is_null() {
                let _ = windows::Win32::Graphics::Gdi::DeleteDC(self.mem_dc);
            }
        }
        match create_dib_surface(w as u32, ch as u32) {
            Ok((dc, bmp, bits)) => {
                self.mem_dc = dc;
                self.dib_bmp = bmp;
                self.dib_bits = bits;
            }
            Err(_) => return,
        }
        unsafe {
            let mut wr = RECT::default();
            let mut cr = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wr);
            let _ = GetClientRect(hwnd, &mut cr);
            // SetWindowPos 的宽高是窗口外框：必须加上非客户区，否则客户区比绘制位图窄、右侧被裁
            let nc_w = (wr.right - wr.left) - (cr.right - cr.left);
            let nc_h = (wr.bottom - wr.top) - (cr.bottom - cr.top);
            let (outer_w, outer_h) = (w + nc_w, ch + nc_h);
            let nx = wr.left + ((cr.right - cr.left) - w) / 2;
            let ny = wr.top + ((cr.bottom - cr.top) - ch) / 2;
            // 缩放变大后窗口可能超出屏幕：夹回**本窗口所在显示器**的工作区（放不下时贴左上角）
            // 用窗口中心点选屏：这时窗口还没落位，中心点是它能代表的唯一位置
            let work = crate::app::work_area_at(nx + outer_w / 2, ny + outer_h / 2);
            let (nx, ny) = clamp_into(work, nx, ny, outer_w, outer_h);
            let _ = SetWindowPos(hwnd, None, nx, ny, outer_w, outer_h, SWP_NOZORDER);
        }
    }
}

#[cfg(test)]
mod place_tests {
    use super::*;

    fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
        RECT {
            left: l,
            top: t,
            right: r,
            bottom: b,
        }
    }

    /// 主屏左侧的副屏（x 全为负）：居中必须落在 `-1920..0`，不能被 `(主屏宽 - w) / 2` 拽回主屏。
    #[test]
    fn centers_on_secondary_monitor_with_negative_x() {
        let work = rect(-1920, 0, 0, 1080);
        let (x, y) = center_in(work, 560, 600);
        assert_eq!(x, -1920 + (1920 - 560) / 2);
        assert_eq!(y, (1080 - 600) / 2);
        assert!(x + 560 <= 0, "窗口越出副屏：x={x}");
    }

    /// 副屏在主屏上方时 y 为负，同一套算法成立。
    #[test]
    fn centers_on_monitor_above_main() {
        let (x, y) = center_in(rect(0, -1080, 1920, 0), 560, 600);
        assert_eq!(x, (1920 - 560) / 2);
        assert!(y < 0 && y + 600 <= 0, "窗口越出上方副屏：y={y}");
    }

    /// 缩放变大后窗口比工作区还大：贴左上，不 panic（`min > max` 会让 `clamp` panic）。
    #[test]
    fn clamps_oversized_window_to_top_left() {
        let (x, y) = clamp_into(rect(-1920, 0, 0, 1080), -1500, 900, 2400, 1200);
        assert_eq!((x, y), (-1920, 0));
    }

    /// 正常尺寸：贴着工作区右下角外面时被夹回，落在副屏内而不是主屏。
    #[test]
    fn clamps_into_its_own_monitor() {
        let (x, y) = clamp_into(rect(-1920, 0, 0, 1080), -20, 1050, 560, 600);
        assert_eq!(x, -560);
        assert_eq!(y, 480);
    }
}

/// 从窗口句柄取回面板状态（`GWLP_USERDATA` 里存的是 `Box::into_raw` 的指针）。
pub(super) fn app_from(hwnd: HWND) -> Option<&'static mut Panel> {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        if ptr == 0 {
            None
        } else {
            Some(&mut *(ptr as *mut Panel))
        }
    }
}

/// 全量重绘：tiny-skia 绘制 → RGBA→BGRA → BitBlt 上屏。
pub(super) fn repaint_full(hwnd: HWND, panel: &Panel) {
    let layout = panel.layout();
    let pw = (W as f32 * panel.scale) as u32;
    let Some(mut pixmap) = Pixmap::new(pw, layout.height as u32) else {
        return;
    };
    super::draw::render(&mut pixmap, panel, &layout);
    let w = pixmap.width() as i32;
    let h = pixmap.height() as i32;
    convert_rgba_to_bgra(pixmap.data(), panel.dib_bits as usize, w, 0, 0, w, h, 1);
    unsafe {
        let hdc = GetDC(Some(hwnd));
        if hdc.0.is_null() {
            return;
        }
        let _ = BitBlt(hdc, 0, 0, w, h, Some(panel.mem_dc), 0, 0, SRCCOPY);
        let _ = ReleaseDC(Some(hwnd), hdc);
    }
}

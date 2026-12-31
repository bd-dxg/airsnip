// SPDX-License-Identifier: GPL-3.0-only
//! 长截图执行窗口（LNG-1/3/6）：置顶**分层**状态条，风格与截图工具栏一致
//! （tiny-skia 绘制，见 `bar`）。键位：Enter 完成、Ctrl+S 另存为、Alt+S 快存、
//! Esc 取消、Ctrl+Z 撤销；也可用鼠标点条上的按钮。定时器每 ~90ms 驱动 `Session::tick`
//! 抓帧拼接。
//!
//! 用户自行在目标页面上滚动鼠标滚轮（不做自动滚动）；执行窗口用 `WS_EX_NOACTIVATE`
//! 不抢焦点，键盘走注册到本窗口的全局热键（见 `hotkeys`）。运行时状态 `Win` 在 `state`。

use windows::Win32::UI::Input::Ime::{HIMC, ImmAssociateContext};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use super::bar;
use super::border;
use super::present::redraw;
use super::preview::Preview;
use super::session::Session;
use super::state::Win;
use super::tip::Tip;
use crate::overlay::geometry::SelRect;
use crate::overlay::ui::Ui;
use crate::theme::Palette;

/// 定时器 ID（抓帧拍；气泡延迟用 2，见 `tip::TIMER_ID`）。
pub(super) const TIMER_ID: usize = 1;

/// 每拍间隔（毫秒）。
const TICK_MS: u32 = 90;

/// 执行窗口结果：拼接图 + 用户另存为选定的路径。
pub struct Outcome {
    /// 拼接结果。
    pub pixmap: tiny_skia::Pixmap,
    /// 用户通过「另存为」选定的路径；`None` 时由调用方按快速保存模板落盘。
    pub save_as: Option<std::path::PathBuf>,
    /// 用户要的是贴图（「贴图」按钮 / 贴图键）：只贴图，不复制不落盘。
    pub pin: bool,
    /// 用户按了「快存」（ADR 0070）：按快速保存模板落盘，不走另存为。
    pub quick_save: bool,
}

/// 启动长截图执行并阻塞到完成/取消。完成后返回拼接结果；取消返回 None。
pub fn run(
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    hinstance: windows::Win32::Foundation::HINSTANCE,
    max_height: u32,
    palette: &'static Palette,
    ui_scale: crate::settings::UiScale,
    save: crate::settings::SavePrefs,
    pin_key: u32,
) -> Option<Outcome> {
    let session = match Session::new(x, y, w, h, max_height) {
        Ok(s) => s,
        Err(e) => {
            let text = crate::i18n::fill(crate::i18n::LongshotKey::ErrorInit.text(), &[("e", &e)]);
            crate::app::message_box(None, &text, MB_OK | MB_ICONERROR);
            return None;
        }
    };

    // 界面缩放：与截图覆盖层同一设置（手动倍率或按光标所在显示器自动，CAP-5）
    let ui = Ui::resolve(ui_scale);

    // 视口边框：提前创建让用户立刻看到截取范围。
    let border_hwnd = border::spawn(x, y, w, h, hinstance, ui);

    unsafe {
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(super::events::wndproc),
            hInstance: hinstance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("airsnip.longshot"),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let screen_w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let screen_h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        let bar = bar::layout(x, w, y, h, screen_w, screen_h, ui);
        // 预览窗：在视口左右剩余空间显示拼接缩略图（放不下则不显示，长截图照常）。
        // 先于状态条创建，让状态条在 Z 序上位于预览之上。
        let preview = Preview::spawn(
            SelRect {
                x,
                y,
                w: w as i32,
                h: h as i32,
            },
            hinstance,
            palette,
            ui,
        );
        let (bw, bh) = (bar.rect.w, bar.rect.h);
        let (bx, by) = (bar.rect.x, bar.rect.y);

        let hwnd = CreateWindowExW(
            // WS_EX_LAYERED：UpdateLayeredWindow 提交带圆角透明的像素（与工具栏一致）；
            // WS_EX_NOACTIVATE：不抢焦点（手动模式下用户自行在目标页面滚动，状态条不抢焦点）。
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("airsnip.longshot"),
            w!("长截图"), // i18n:keep（WS_POPUP 无标题栏，标题不可见；仅调试身份标识）
            WS_POPUP,
            bx,
            by,
            bw,
            bh,
            None,
            None,
            Some(hinstance),
            None,
        )
        .map_err(|e| {
            let text = crate::i18n::fill(crate::i18n::LongshotKey::ErrorWindow.text(), &[("e", &e.to_string())]);
            crate::app::message_box(None, &text, MB_OK | MB_ICONERROR);
        })
        .ok()?;
        // 执行窗口禁输入法：中文 IME 会截走 Enter/Esc/Space 等按键。
        let _ = ImmAssociateContext(hwnd, HIMC(std::ptr::null_mut()));

        let (mem_dc, dib_bmp, dib_bits) = crate::overlay::surface::create_dib_surface(bw as u32, bh as u32).ok()?;
        // 悬浮提示窗：与状态条同一个分层窗口族（不抢焦点、鼠标穿透），拿不到只少一个气泡。
        let tip = Tip::create(hinstance, ui, pin_key);
        let win = Box::new(Win {
            session: Box::new(session),
            border_hwnd,
            preview,
            bar,
            hover: None,
            tip,
            palette,
            mem_dc,
            dib_bmp,
            dib_bits,
            w: bw,
            h: bh,
            dirty: true,
            done: false,
            save_as: None,
            quick_save: false,
            save,
            pin_key,
            pin: false,
        });
        let raw = Box::into_raw(win);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), bx, by, bw, bh, SWP_SHOWWINDOW);
        super::hotkeys::register(hwnd, pin_key);
        let _ = SetTimer(Some(hwnd), TIMER_ID, TICK_MS, None);
        // 首帧立即上屏。
        redraw(hwnd);

        let mut msg = MSG::default();
        loop {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 == 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
            if msg.hwnd == hwnd && msg.message == WM_DESTROY {
                break;
            }
        }

        // 局部持有 Box 指针，不重新查询窗口 userdata（销毁后不可靠，见 app 模块教训）。
        let result = if !(*raw).session.cancelled {
            (*raw).session.result().ok().map(|pixmap| Outcome {
                pixmap,
                save_as: (*raw).save_as.take(),
                pin: (*raw).pin,
                quick_save: (*raw).quick_save,
            })
        } else {
            None
        };
        super::hotkeys::unregister(hwnd);
        if let Some(bh) = (*raw).border_hwnd {
            border::destroy(bh);
        }
        let _ = Box::from_raw(raw);
        result
    }
}

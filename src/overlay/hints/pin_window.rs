// SPDX-License-Identifier: GPL-3.0-only
//! 贴图编辑操作提示的独立浮窗（issue #302 / ADR 0063）：
//! 贴图编辑覆盖层只是包住「贴图 + 工具栏」的小窗口（ADR 0028），画不到物理屏幕左下角；
//! 所以提示单独开一个不抢焦点、鼠标穿透的分层小窗，钉在虚拟屏幕左下角，
//! 不占贴图区域。编辑期间一直显示（鼠标穿透，不做悬停隐藏）。

use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, DeleteDC, DeleteObject, HBITMAP, HDC};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use super::draw;
use crate::overlay::geometry::SelRect;
use crate::overlay::ui::Ui;

/// 贴图编辑提示浮窗（创建失败时为 None：提示是锦上添花，不能拖垮贴图编辑）。
pub(in crate::overlay) struct PinHintWindow {
    hwnd: HWND,
    mem_dc: HDC,
    bmp: HBITMAP,
}

/// 窗口过程：不处理任何消息，全部交给系统默认（不抢焦点、不吃鼠标）。
unsafe extern "system" fn def_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

impl PinHintWindow {
    /// 创建并显示提示浮窗：虚拟屏幕左下角、独立分层窗、鼠标穿透。
    pub(in crate::overlay) fn show(hinstance: HINSTANCE, rows: &[(String, &'static str)], ui: Ui) -> Option<Self> {
        let (w, h) = draw::panel_size(rows, ui)?;
        if w <= 0 || h <= 0 {
            return None;
        }
        let mut pix = tiny_skia::Pixmap::new(w as u32, h as u32)?;
        let local = SelRect { x: 0, y: 0, w, h };
        draw::paint(&mut pix, local, rows, ui);
        let bgra = to_bgra(pix.data());
        let (vx, vy, _, vh) = virtual_screen();
        let panel = draw::place_panel((w, h), vh, ui);
        unsafe {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(def_proc),
                hInstance: hinstance,
                lpszClassName: w!("airsnip.pin.hint"),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                w!("airsnip.pin.hint"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(hinstance),
                None,
            )
            .ok()?;
            let (mem_dc, bmp, bits) = match crate::overlay::surface::create_dib_surface(w as u32, h as u32) {
                Ok(v) => v,
                Err(_) => {
                    let _ = DestroyWindow(hwnd);
                    return None;
                }
            };
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits, bgra.len());
            let dst = POINT {
                x: vx + panel.x,
                y: vy + panel.y,
            };
            let size = SIZE { cx: w, cy: h };
            let src_pt = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let ok = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&dst),
                Some(&size),
                Some(mem_dc),
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            if ok.is_err() {
                let _ = DestroyWindow(hwnd);
                let _ = DeleteObject(bmp.into());
                let _ = DeleteDC(mem_dc);
                return None;
            }
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Some(Self { hwnd, mem_dc, bmp })
        }
    }
}

impl Drop for PinHintWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            if !self.bmp.0.is_null() {
                let _ = DeleteObject(self.bmp.into());
            }
            if !self.mem_dc.0.is_null() {
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}

/// 虚拟屏矩形（所有显示器的并集），与首屏提示同一坐标系。
fn virtual_screen() -> (i32, i32, i32, i32) {
    unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
        )
    }
}

/// RGBA（premultiplied）→ BGRA（UpdateLayeredWindow 的 DIB 字节序）。
fn to_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for px in rgba.chunks_exact(4) {
        out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    out
}

// SPDX-License-Identifier: GPL-3.0-only
//! 上屏缓冲与全量重绘：按 DPI 重建 DIB 并把窗口外框调到客户区尺寸（`fit_window`）、
//! 取回窗口句柄对应的面板状态（`app_from`）、重绘并 BitBlt 上屏（`repaint_full`）。
//! 窗口创建 / 标题 / 定位见 `window`，绘制内容见 `draw`。从 `window` 按职责拆出。

use tiny_skia::Pixmap;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{BitBlt, GetDC, ReleaseDC, SRCCOPY};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::overlay::surface::{convert_rgba_to_bgra, create_dib_surface};

use super::controls::W;
use super::{Panel, window::clamp_into};

impl Panel {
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

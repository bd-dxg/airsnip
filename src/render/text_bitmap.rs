// SPDX-License-Identifier: GPL-3.0-only
//! 文本位图缓冲（EDT-4）：DirectWrite 栅格化用的内存 DIB 与字形像素混合。
//! 字形先以黑字白底画进 DIB，按反色覆盖度把目标色混合进 tiny_skia 像素图。

use tiny_skia::{Pixmap, Transform};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    GetCurrentObject, GetDIBits, HBITMAP, HDC, OBJ_BITMAP, SelectObject,
};

use crate::editor::Point;

/// 创建位图渲染目标使用的（w×h 32bpp top-down）内存 DIB 的 DC 与位图。
pub(super) fn create_dib(w: u32, h: u32) -> Option<(HDC, HBITMAP)> {
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.0.is_null() {
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            bmiColors: [Default::default()],
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        match CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(bmp) => {
                let _ = SelectObject(dc, bmp.into());
                Some((dc, bmp))
            }
            Err(_) => {
                let _ = DeleteDC(dc);
                None
            }
        }
    }
}

/// 从位图渲染目标的内存 DC 读回 32bpp 像素（BGRX，黑色字形）。
pub(super) fn read_glyphs(dc: HDC, w: u32, h: u32) -> Option<Vec<u8>> {
    unsafe {
        let bmp = GetCurrentObject(dc, OBJ_BITMAP);
        if bmp.0.is_null() {
            return None;
        }
        let hbmp = HBITMAP(bmp.0);
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            bmiColors: [Default::default()],
        };
        let mut out = vec![0u8; (w as usize * h as usize * 4).max(4)];
        let n = GetDIBits(
            dc,
            hbmp,
            0,
            h,
            Some(out.as_mut_ptr() as *mut core::ffi::c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        if n == 0 {
            return None;
        }
        Some(out)
    }
}

/// 按覆盖度图（0-255，`cw × ch`）把目标色混合进像素图，位置与变换映射同绘制约定。
/// 字形本身与描边（ADR 0066 膨胀后的覆盖度）共用这一个入口，只是颜色不同。
#[allow(clippy::too_many_arguments)]
pub(super) fn blend_coverage(
    pixmap: &mut Pixmap,
    tr: Transform,
    pos: Point,
    pad: u32,
    cw: u32,
    ch: u32,
    cov: &[u8],
    color: [u8; 4],
) {
    if cov.len() < (cw as usize) * (ch as usize) {
        return;
    }
    let (pw, ph) = (pixmap.width() as i32, pixmap.height() as i32);
    let ox = pos.x - pad as f32;
    let oy = pos.y - pad as f32;
    let data = pixmap.data_mut();
    for y in 0..ch {
        let sy = oy + y as f32;
        for x in 0..cw {
            let c = cov[(y * cw + x) as usize];
            if c == 0 {
                continue;
            }
            let sx = ox + x as f32;
            let tx = (tr.sx * sx + tr.kx * sy + tr.tx).round() as i32;
            let ty = (tr.ky * sx + tr.sy * sy + tr.ty).round() as i32;
            if tx < 0 || ty < 0 || tx >= pw || ty >= ph {
                continue;
            }
            let off = (ty as usize * pw as usize + tx as usize) * 4;
            blend_one(&mut data[off..off + 4], color, c);
        }
    }
}

/// 单像素混合：`cov`（0-255）为字形覆盖度。按 **预乘 source-over** 混合，`d` 是 tiny_skia
/// 的预乘 RGBA 存储。
///
/// **目标 alpha 不能写死 255**（EDT-23 修）：截图底图不透明时两者等价（`a + 255·inv/255 = 255`），
/// 但水印画在**透明图层**上时，AA 边缘（`cov` 很小）会变成「alpha 255 + RGB≈0」= 不透明近黑，
/// 叠到画布上就是每个字外围一圈黑色描边（用户反馈「很丑」的原因）。
fn blend_one(d: &mut [u8], color: [u8; 4], cov: u8) {
    let a = color[3] as u32 * cov as u32 / 255;
    let inv = 255 - a;
    for c in 0..3 {
        d[c] = ((d[c] as u32 * inv + color[c] as u32 * a) / 255) as u8;
    }
    d[3] = (a + d[3] as u32 * inv / 255).min(255) as u8;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 不透明底上行为与旧实现完全一致（截图上的标注文字不能变样）。
    #[test]
    fn opaque_destination_stays_opaque() {
        let mut d = [10, 20, 30, 255];
        blend_one(&mut d, [255, 255, 255, 255], 128);
        assert_eq!(d[3], 255, "不透明底的 alpha 必须保持 255：{d:?}");
        assert_eq!(d[0], ((10 * 127 + 255 * 128) / 255) as u8);
    }

    /// 透明底（水印图层）上：预乘存储的 RGB 必须与 alpha 成正比，
    /// 否则 AA 边缘会变成不透明近黑 —— 屏幕上就是一圈黑色描边（EDT-23）。
    #[test]
    fn transparent_destination_keeps_premultiplied_alpha() {
        let mut d = [0, 0, 0, 0];
        blend_one(&mut d, [255, 255, 255, 255], 128);
        assert_eq!(d[3], 128, "半覆盖对应半透明：{d:?}");
        assert_eq!(d[0], 128, "预乘白：RGB 应等于 alpha：{d:?}");
        // 极低覆盖度（AA 边缘）不能变成不透明黑
        let mut e = [0, 0, 0, 0];
        blend_one(&mut e, [255, 255, 255, 255], 1);
        assert!(e[3] <= 2, "边缘像素应几乎透明：{e:?}");
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! DirectWrite 字形栅格化（EDT-4 / issue #221）：`IDWriteTextLayout` → 自定义
//! `IDWriteTextRenderer` → `IDWriteBitmapRenderTarget`（内存 DIB，黑字白底）→ 反色取覆盖度。
//!
//! 从 `text::draw` 拆出（ADR 0066 加描边后撞单文件 300 行）：这里只负责把文字变成覆盖度图，
//! 描边膨胀与混合进像素图在 `draw`。

use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::{DeleteDC, DeleteObject, GdiFlush, HBITMAP, HDC, PatBlt, WHITENESS};
use windows::core::{BOOL, IUnknown, Ref, Result, implement};

/// 自定义文字器：只把字形转发给位图渲染目标（黑字白底），忽略下划线/删除线。
// 实现目标为 `Renderer_Impl`（windows-implement 0.60 约定），字段经 `this` 访问。
#[implement(IDWriteTextRenderer)]
struct Renderer {
    target: IDWriteBitmapRenderTarget,
    params: IDWriteRenderingParams,
}

impl IDWritePixelSnapping_Impl for Renderer_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const core::ffi::c_void) -> Result<BOOL> {
        Ok(false.into())
    }

    fn GetCurrentTransform(&self, _: *const core::ffi::c_void, transform: *mut DWRITE_MATRIX) -> Result<()> {
        unsafe {
            *transform = DWRITE_MATRIX {
                m11: 1.0,
                m12: 0.0,
                m21: 0.0,
                m22: 1.0,
                dx: 0.0,
                dy: 0.0,
            };
        }
        Ok(())
    }

    fn GetPixelsPerDip(&self, _: *const core::ffi::c_void) -> Result<f32> {
        Ok(1.0)
    }
}

impl IDWriteTextRenderer_Impl for Renderer_Impl {
    fn DrawGlyphRun(
        &self,
        _ctx: *const core::ffi::c_void,
        x: f32,
        y: f32,
        mode: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _desc: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _effect: Ref<IUnknown>,
    ) -> Result<()> {
        unsafe {
            self.this
                .target
                .DrawGlyphRun(x, y, mode, run, &self.this.params, COLORREF(0), None)
        }?;
        Ok(())
    }

    fn DrawUnderline(
        &self,
        _: *const core::ffi::c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_UNDERLINE,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }

    fn DrawStrikethrough(
        &self,
        _: *const core::ffi::c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_STRIKETHROUGH,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }

    fn DrawInlineObject(
        &self,
        _: *const core::ffi::c_void,
        _: f32,
        _: f32,
        _: Ref<IDWriteInlineObject>,
        _: BOOL,
        _: BOOL,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }
}

/// 内存 DIB 的 RAII 守卫：任何提前返回都保证删除位图与 DC（旧实现每条错误路径手写 cleanup）。
struct Dib {
    dc: HDC,
    bmp: HBITMAP,
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// 栅格化结果：字形覆盖度图（`cw × ch`，0-255）与绘制内边距。
/// `pos - pad` 是覆盖度图左上角对应的画布坐标（与 `blend_coverage` 共用口径）。
pub(super) struct Raster {
    pub pad: u32,
    pub cw: u32,
    pub ch: u32,
    pub cov: Vec<u8>,
}

/// 把文本栅格化成覆盖度图；DirectWrite 不可用或任一步失败返回 `None`（静默跳过绘制）。
pub(super) fn rasterize(text: &str, spec: &super::FontSpec, wrap: Option<f32>) -> Option<Raster> {
    let f = super::factory()?;
    let (w, h) = super::measure_wrapped(text, spec, wrap);
    let pad = crate::editor::text::pad(spec.size).ceil() as u32;
    let cw = (w.ceil() as u32 + pad * 2).max(4);
    let ch = (h.ceil() as u32 + pad * 2).max(4);

    // 内存 DIB（top-down BGRA），DirectWrite 栅格化画布
    let (dc, bmp) = crate::render::text_bitmap::create_dib(cw, ch)?;
    let dib = Dib { dc, bmp };
    let target = unsafe {
        f.GetGdiInterop()
            .and_then(|i| i.CreateBitmapRenderTarget(Some(dib.dc), cw, ch))
    }
    .ok()?;
    unsafe { target.SetPixelsPerDip(1.0) }.ok()?;
    // 渲染目标的内存 DC：白化 + 读回共用这一个句柄
    let rt_dc = unsafe { target.GetMemoryDC() };
    unsafe {
        let _ = PatBlt(rt_dc, 0, 0, cw as i32, ch as i32, WHITENESS);
    }
    let format = super::create_format(f, spec)?;
    let params = unsafe { f.CreateRenderingParams() }.ok()?;
    let width = wrap.map_or(super::MAX_LAYOUT, |v| v.max(1.0));
    let layout = unsafe { f.CreateTextLayout(&super::utf16(text), &format, width, super::MAX_LAYOUT) }.ok()?;
    let renderer = Renderer { target, params };
    let renderer: super::IDWriteTextRenderer = renderer.into();
    // origin 取 (pad, pad)：字形在 DIB 中相对四周内边距居中，blend 时映射回 pos 即为文字左上角
    unsafe { layout.Draw(None, &renderer, pad as f32, pad as f32) }.ok()?;
    let _ = unsafe { GdiFlush() };
    // 字形绘制在 render target 内部位图上，用 GetDIBits 读回像素
    let px = crate::render::text_bitmap::read_glyphs(rt_dc, cw, ch)?;
    let cov = px.as_chunks::<4>().0.iter().map(|p| 255 - p[0]).collect();
    Some(Raster { pad, cw, ch, cov })
}

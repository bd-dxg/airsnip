// SPDX-License-Identifier: GPL-3.0-only
//! 水印图片解码与进程内缓存（EDT-23 / ADR 0051）。
//!
//! 三种格式各用一个现成解码器：PNG 用 `png`（已用于剪贴板）、JPEG 用 `jpeg-decoder`
//! （MIT/Apache-2.0，新增依赖）、WebP 用已有的 `image-webp`。解码结果统一成 tiny-skia
//! 的**预乘 RGBA** `Pixmap`，绘制侧只管贴图。
//!
//! 缓存按「路径 + 修改时间 + 文件大小」失效：水印只记路径，用户换了文件要能立刻看到。
//! 文件不存在 / 解码失败一律返回 `None`，调用方静默不画（对象保留，可重新选图）。

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use tiny_skia::Pixmap;

/// 缓存条目上限：水印一般只用一两张图，超了整表清空（做 LRU 不值得）。
const MAX_CACHE: usize = 4;
/// 单张图缩放上限（边长）：防止误选一张 20000px 的图把内存吃穿。
const MAX_SIDE: u32 = 8192;

struct Entry {
    /// (修改时间毫秒, 文件字节数)：任一变化即重新解码。
    stamp: (u128, u64),
    pixmap: Arc<Pixmap>,
}

fn cache() -> &'static Mutex<HashMap<String, Entry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Entry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 解码并缓存指定路径的图片；文件丢失或格式不支持时返回 `None`。
pub fn load(path: &str) -> Option<Arc<Pixmap>> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let stamp = (mtime, meta.len());
    if let Ok(c) = cache().lock()
        && let Some(e) = c.get(path)
        && e.stamp == stamp
    {
        return Some(e.pixmap.clone());
    }
    let pm = Arc::new(decode(path)?);
    if let Ok(mut c) = cache().lock() {
        if c.len() >= MAX_CACHE {
            c.clear();
        }
        c.insert(
            path.to_string(),
            Entry {
                stamp,
                pixmap: pm.clone(),
            },
        );
    }
    Some(pm)
}

/// 图片宽高比（宽 / 高）；不可用时 `None`（拖框退回自由拉伸）。
pub fn aspect(path: &str) -> Option<f32> {
    let pm = load(path)?;
    let h = pm.height();
    (h > 0).then(|| pm.width() as f32 / h as f32)
}

fn decode(path: &str) -> Option<Pixmap> {
    let bytes = std::fs::read(path).ok()?;
    let ext = Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => decode_png(&bytes),
        "jpg" | "jpeg" => decode_jpeg(&bytes),
        "webp" => decode_webp(&bytes),
        // 扩展名不认识（用户改了名）：按文件头猜一次
        _ => decode_png(&bytes)
            .or_else(|| decode_jpeg(&bytes))
            .or_else(|| decode_webp(&bytes)),
    }
}

fn decode_png(bytes: &[u8]) -> Option<Pixmap> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::EXPAND);
    let mut reader = dec.read_info().ok()?;
    let (w, h) = reader.info().size();
    let mut data = vec![0u8; reader.output_buffer_size().unwrap_or(w as usize * h as usize * 4)];
    let info = reader.next_frame(&mut data).ok()?;
    let raw = &data[..info.buffer_size()];
    match info.color_type {
        png::ColorType::Rgba => from_rgba(w, h, raw),
        png::ColorType::Rgb => from_rgb(w, h, raw),
        png::ColorType::Grayscale => from_gray(w, h, raw),
        png::ColorType::GrayscaleAlpha => {
            let rgba: Vec<u8> = raw.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect();
            from_rgba(w, h, &rgba)
        }
        // EXPAND 之后不会出现调色板
        png::ColorType::Indexed => None,
    }
}

fn decode_jpeg(bytes: &[u8]) -> Option<Pixmap> {
    let mut dec = jpeg_decoder::Decoder::new(std::io::Cursor::new(bytes));
    let pixels = dec.decode().ok()?;
    let info = dec.info()?;
    let (w, h) = (info.width as u32, info.height as u32);
    match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => from_rgb(w, h, &pixels),
        jpeg_decoder::PixelFormat::L8 => from_gray(w, h, &pixels),
        _ => None,
    }
}

fn decode_webp(bytes: &[u8]) -> Option<Pixmap> {
    let mut dec = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (w, h) = dec.dimensions();
    let mut buf = vec![0u8; dec.output_buffer_size()?];
    dec.read_image(&mut buf).ok()?;
    if dec.has_alpha() {
        from_rgba(w, h, &buf)
    } else {
        from_rgb(w, h, &buf)
    }
}

/// 直通 RGBA → 预乘 RGBA `Pixmap`（tiny-skia 内部是预乘，不换算颜色会发白）。
fn from_rgba(w: u32, h: u32, rgba: &[u8]) -> Option<Pixmap> {
    let mut pm = new_pixmap(w, h)?;
    for (dst, src) in pm.data_mut().chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
        let a = src[3] as u32;
        dst[0] = ((src[0] as u32 * a + 127) / 255) as u8;
        dst[1] = ((src[1] as u32 * a + 127) / 255) as u8;
        dst[2] = ((src[2] as u32 * a + 127) / 255) as u8;
        dst[3] = src[3];
    }
    Some(pm)
}

fn from_rgb(w: u32, h: u32, rgb: &[u8]) -> Option<Pixmap> {
    let mut pm = new_pixmap(w, h)?;
    for (dst, src) in pm.data_mut().chunks_exact_mut(4).zip(rgb.chunks_exact(3)) {
        dst[0] = src[0];
        dst[1] = src[1];
        dst[2] = src[2];
        dst[3] = 255;
    }
    Some(pm)
}

fn from_gray(w: u32, h: u32, gray: &[u8]) -> Option<Pixmap> {
    let mut pm = new_pixmap(w, h)?;
    for (dst, src) in pm.data_mut().chunks_exact_mut(4).zip(gray.iter()) {
        dst[0] = *src;
        dst[1] = *src;
        dst[2] = *src;
        dst[3] = 255;
    }
    Some(pm)
}

/// 建一张空 Pixmap；尺寸超限或为 0 时返回 `None`（不 panic，静默不画）。
fn new_pixmap(w: u32, h: u32) -> Option<Pixmap> {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return None;
    }
    Pixmap::new(w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 预乘换算：半透明像素的 RGB 要按 alpha 压暗，否则 tiny-skia 合成时会发白。
    #[test]
    fn rgba_is_premultiplied() {
        let pm = from_rgba(1, 1, &[200, 100, 50, 128]).unwrap();
        let px = pm.pixel(0, 0).unwrap();
        assert_eq!(px.alpha(), 128);
        assert!(px.red() < 200 && px.green() < 100, "RGB 应被 alpha 预乘");
    }

    /// RGB / 灰度都要补出 alpha=255，否则整张图是透明的。
    #[test]
    fn rgb_and_gray_become_opaque() {
        let rgb = from_rgb(1, 1, &[1, 2, 3]).unwrap();
        assert_eq!(rgb.pixel(0, 0).unwrap().alpha(), 255);
        let gray = from_gray(2, 1, &[7, 9]).unwrap();
        assert_eq!(gray.pixel(1, 0).unwrap().red(), 9);
        assert_eq!(gray.pixel(1, 0).unwrap().alpha(), 255);
    }

    /// 文件不存在时静默返回 None（对象保留、不崩、不弹框）。
    #[test]
    fn missing_file_is_none() {
        assert!(load("Z:\\不存在的目录\\watermark.png").is_none());
        assert!(aspect("Z:\\不存在的目录\\watermark.png").is_none());
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! 临时探针：测量「从按下 Enter 到 CF_DIB 真正可用」的耗时——也就是用户
//! 立刻 Ctrl+V 会拿到旧内容的窗口期。
//!
//! 对比两种顺序：
//!   A. 旧序：encode_png → BGRA → 写 CF_DIB → 写 PNG（PNG 编码挡在 DIB 前面）
//!   B. 新序：BGRA → 写 CF_DIB → encode_png → 补写 PNG（DIB 先落锁）
//!
//! 这是 bin crate，example 无法 use 主 crate 内部模块，所以内联等价实现。
//!
//! `cargo run --release --example clip-timing`

use std::mem::size_of;
use std::time::Instant;

use tiny_skia::Pixmap;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_DIB;
use windows::core::w;

fn main() {
    let cases = [
        ("1080p 选区小图 400x300", 400u32, 300u32),
        ("1080p 全屏 1920x1080", 1920, 1080),
        ("4K 全屏 3840x2160", 3840, 2160),
    ];

    println!("{:<24} {:>12} {:>12}", "场景", "旧序 DIB 可用", "新序 DIB 可用");
    println!("{}", "-".repeat(52));
    for (name, w, h) in cases {
        let pixmap = make_pixmap(w, h);
        let old = old_order(&pixmap);
        let new = new_order(&pixmap);
        println!("{name:<24} {:>12?} {:>12?}", old, new);
        assert!(
            unsafe { IsClipboardFormatAvailable(CF_DIB.0 as u32) }.is_ok(),
            "两种顺序都应在返回时让 CF_DIB 可用"
        );
    }
}

fn make_pixmap(w: u32, h: u32) -> Pixmap {
    let mut pixmap = Pixmap::new(w, h).expect("pixmap");
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let d = pixmap.data_mut();
            d[i] = (x % 256) as u8;
            d[i + 1] = (y % 256) as u8;
            d[i + 2] = ((x + y) % 256) as u8;
            d[i + 3] = 255;
        }
    }
    pixmap
}

/// 旧序：PNG 编码排在最前面（这是用户遇到问题的那个版本）。
fn old_order(pixmap: &Pixmap) -> std::time::Duration {
    let t = Instant::now();
    let png = encode_png(pixmap);
    let bgra = rgba_to_bgra(pixmap.data());
    write_dib_retry(pixmap.width(), pixmap.height(), &bgra).expect("DIB");
    let _ = write_png_retry(&png);
    t.elapsed()
}

/// 新序：BGRA → CF_DIB 落锁 → 再编码 PNG 补写。
fn new_order(pixmap: &Pixmap) -> std::time::Duration {
    let t = Instant::now();
    let bgra = rgba_to_bgra(pixmap.data());
    write_dib_retry(pixmap.width(), pixmap.height(), &bgra).expect("DIB");
    let elapsed_to_dib = t.elapsed();
    let png = encode_png(pixmap);
    let _ = write_png_retry(&png);
    elapsed_to_dib
}

fn rgba_to_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut bgra = Vec::with_capacity(rgba.len());
    for px in rgba.chunks_exact(4) {
        bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    bgra
}

fn encode_png(pixmap: &Pixmap) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, pixmap.width(), pixmap.height());
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc.write_header().expect("header");
        writer.write_image_data(pixmap.data()).expect("data");
    }
    out
}

/// 带重试的 DIB 写入（与 `src/output/image_clipboard.rs` 一致；探针里不重试就会
/// 时不时撞上剪贴板竞争，把对比跑成失败）。
fn write_dib_retry(w: u32, h: u32, bgra: &[u8]) -> Result<(), String> {
    let delays = [10u64, 20, 40, 80, 160, 320];
    let mut last = String::from("unknown");
    for attempt in 0..=delays.len() {
        match write_dib(w, h, bgra) {
            Ok(()) => return Ok(()),
            Err(e) => last = e,
        }
        if let Some(d) = delays.get(attempt) {
            std::thread::sleep(std::time::Duration::from_millis(*d));
        }
    }
    Err(last)
}

fn write_dib(w: u32, h: u32, bgra: &[u8]) -> Result<(), String> {
    unsafe {
        OpenClipboard(None).map_err(|e| e.to_string())?;
        if EmptyClipboard().is_err() {
            let _ = CloseClipboard();
            return Err("EmptyClipboard".into());
        }
        let stride = w as usize * 4;
        let header_size = size_of::<BITMAPINFOHEADER>();
        let hdib = GlobalAlloc(GMEM_MOVEABLE, header_size + bgra.len()).map_err(|e| e.to_string())?;
        let ptr = GlobalLock(hdib);
        let header = BITMAPINFOHEADER {
            biSize: header_size as u32,
            biWidth: w as i32,
            biHeight: h as i32,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: (stride * h as usize) as u32,
            ..Default::default()
        };
        std::ptr::copy_nonoverlapping(&header as *const _ as *const u8, ptr as *mut u8, header_size);
        let pixels = (ptr as *mut u8).add(header_size);
        for y in 0..h as usize {
            let src = bgra.as_ptr().add((h as usize - 1 - y) * stride);
            std::ptr::copy_nonoverlapping(src, pixels.add(y * stride), stride);
        }
        let _ = GlobalUnlock(hdib);
        if SetClipboardData(CF_DIB.0 as u32, Some(HANDLE(hdib.0))).is_err() {
            let _ = GlobalFree(Some(HGLOBAL(hdib.0)));
            let _ = CloseClipboard();
            return Err("SetClipboardData DIB".into());
        }
        let _ = CloseClipboard();
        Ok(())
    }
}

fn write_png_retry(bytes: &[u8]) -> Result<(), String> {
    let delays = [10u64, 20, 40, 80, 160, 320];
    let mut last = String::from("unknown");
    for attempt in 0..=delays.len() {
        match write_png(bytes) {
            Ok(()) => return Ok(()),
            Err(e) => last = e,
        }
        if let Some(d) = delays.get(attempt) {
            std::thread::sleep(std::time::Duration::from_millis(*d));
        }
    }
    Err(last)
}

fn write_png(bytes: &[u8]) -> Result<(), String> {
    unsafe {
        OpenClipboard(None).map_err(|e| e.to_string())?;
        let fmt = RegisterClipboardFormatW(w!("PNG"));
        let hpng = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| e.to_string())?;
        let pptr = GlobalLock(hpng);
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), pptr as *mut u8, bytes.len());
        let _ = GlobalUnlock(hpng);
        if SetClipboardData(fmt, Some(HANDLE(hpng.0))).is_err() {
            let _ = GlobalFree(Some(HGLOBAL(hpng.0)));
        }
        let _ = CloseClipboard();
        Ok(())
    }
}

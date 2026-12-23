// SPDX-License-Identifier: GPL-3.0-only
//! 复制光标（ADR 0062 / issue #304）：`Ctrl` 悬停在可复制对象上时显示的「箭头 + 加号」。
//! Win32 没有内置复制光标，这里自绘白色箭头和加号 + 1px 黑描边（暗 / 浅背景都看得见）。
//! 热点在箭头尖端左上角；画布尺寸随显示器 DPI 缩放（CAP-5）。

use std::mem::size_of;
use std::sync::atomic::{AtomicI32, AtomicIsize, Ordering};

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, DestroyCursor, HCURSOR, ICONINFO};

use super::super::ui::Ui;
use super::CANVAS_BASE;

/// 复制光标句柄缓存（进程内按尺寸只保留一个，避免每次截图泄漏 GDI 句柄）。
static COPY_CURSOR: AtomicIsize = AtomicIsize::new(0);
/// 缓存的复制光标画布边长。
static COPY_SIZE: AtomicI32 = AtomicI32::new(0);

/// 箭头指针多边形（基准 32px 画布坐标）：尖端左上、尾柄指向右下。
const ARROW: [(f32, f32); 7] = [
    (1.0, 1.0),
    (1.0, 18.0),
    (5.5, 14.0),
    (8.5, 22.5),
    (12.0, 21.0),
    (9.0, 12.5),
    (16.0, 12.5),
];

/// 加号：横 / 竖两条矩形，中心 (24, 24)，臂长 5、半宽 1.5。
const PLUS_H: (f32, f32, f32, f32) = (19.0, 22.5, 29.0, 25.5);
const PLUS_V: (f32, f32, f32, f32) = (22.5, 19.0, 25.5, 29.0);

/// 点是否在多边形内（射线法）。
fn in_poly(px: f32, py: f32, pts: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        let (xi, yi) = pts[i];
        let (xj, yj) = pts[j];
        if ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / (yj - yi) + xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn in_rect(px: f32, py: f32, r: (f32, f32, f32, f32)) -> bool {
    px >= r.0 && px <= r.2 && py >= r.1 && py <= r.3
}

/// 复制光标的形状（基准画布坐标）：箭头 + 右下角加号。
fn copy_shape(bx: f32, by: f32) -> bool {
    in_poly(bx, by, &ARROW) || in_rect(bx, by, PLUS_H) || in_rect(bx, by, PLUS_V)
}

/// 把形状绘制到 BGRA 缓冲区：形状白色 + 外侧 1px 黑边。
fn paint_copy(px: &mut [u8], s: i32) {
    let k = s as f32 / CANVAS_BASE;
    for y in 0..s {
        for x in 0..s {
            let bx = (x as f32 + 0.5) / k;
            let by = (y as f32 + 0.5) / k;
            let inside = copy_shape(bx, by);
            let halo = !inside && (-1..=1).any(|dy| (-1..=1).any(|dx| copy_shape(bx + dx as f32, by + dy as f32)));
            if !inside && !halo {
                continue;
            }
            let i = ((y * s + x) * 4) as usize;
            let (r, g, b) = if inside { (255, 255, 255) } else { (0, 0, 0) };
            px[i] = b;
            px[i + 1] = g;
            px[i + 2] = r;
            px[i + 3] = 255;
        }
    }
}

/// 自绘复制光标（`Ctrl` 悬停可复制对象时使用）。
pub(super) fn copy_cursor(ui: Ui) -> HCURSOR {
    let size = ui.px(CANVAS_BASE);
    let cached = COPY_CURSOR.load(Ordering::Relaxed);
    if cached != 0 && COPY_SIZE.load(Ordering::Relaxed) == size {
        return HCURSOR(cached as *mut core::ffi::c_void);
    }
    if cached != 0 {
        unsafe {
            let _ = DestroyCursor(HCURSOR(cached as *mut core::ffi::c_void));
        }
    }
    let cur = create_copy_cursor(size);
    COPY_CURSOR.store(cur.0 as isize, Ordering::Relaxed);
    COPY_SIZE.store(size, Ordering::Relaxed);
    cur
}

fn create_copy_cursor(s: i32) -> HCURSOR {
    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: s,
                biHeight: -s,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            bmiColors: [Default::default()],
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let hbm_color = match CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(b) => b,
            Err(_) => return HCURSOR::default(),
        };
        let px = std::slice::from_raw_parts_mut(bits as *mut u8, (s * s * 4) as usize);
        paint_copy(px, s);

        let k = s as f32 / CANVAS_BASE;
        let mask = CreateBitmap(s, s, 1, 1, None);
        let info = ICONINFO {
            fIcon: false.into(),
            // 热点在箭头尖端（基准画布 (1, 1)），与系统箭头一致压在指针尖上
            xHotspot: (1.0 * k).round() as u32,
            yHotspot: (1.0 * k).round() as u32,
            hbmMask: mask,
            hbmColor: hbm_color,
        };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(hbm_color.into());
        if !mask.0.is_null() {
            let _ = DeleteObject(mask.into());
        }
        HCURSOR(icon.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Ui {
        Ui::from_dpi(96)
    }

    /// 复制光标创建并缓存（Ctrl 悬停可复制对象时用）。
    #[test]
    fn copy_cursor_is_cached() {
        let a = copy_cursor(base());
        let b = copy_cursor(base());
        assert!(!a.0.is_null(), "复制光标创建失败");
        assert_eq!(a.0, b.0, "复制光标应复用缓存句柄");
    }

    /// 光标要有白色形状与黑色描边，且箭头与加号是分开的两块（不糊成一团）。
    #[test]
    fn copy_shape_has_arrow_plus_and_outline() {
        for (ui, min_px) in [(base(), 80), (Ui::from_dpi(192), 200)] {
            let s = ui.px(CANVAS_BASE);
            let mut px = vec![0u8; (s * s * 4) as usize];
            paint_copy(&mut px, s);
            let count = |rgb: [u8; 3]| {
                px.chunks_exact(4)
                    .filter(|p| p[0] == rgb[2] && p[1] == rgb[1] && p[2] == rgb[0] && p[3] == 255)
                    .count()
            };
            let white = count([255, 255, 255]);
            let black = count([0, 0, 0]);
            assert!(white > min_px, "白色形状过小（{s}px）：{white}");
            assert!(black > min_px, "黑色轮廓过小（{s}px）：{black}");
            // 加号中心（基准 24,24）必须是白色
            let k = ui.scale();
            let (cx, cy) = ((24.0 * k) as i32, (24.0 * k) as i32);
            let idx = ((cy * s + cx) * 4) as usize;
            assert_eq!(px[idx], 255, "加号中心应为白色");
            // 箭头与加号之间的空隙（基准 17,18）应是透明
            let (gx, gy) = ((17.0 * k) as i32, (18.0 * k) as i32);
            let idx = ((gy * s + gx) * 4) as usize;
            assert_eq!(px[idx + 3], 0, "箭头与加号之间不应连成一片");
        }
    }

    /// 人眼核对用（`#[ignore]`）：导出 100% / 150% / 200% 放大图，检查箭头 + 加号是否清晰。
    #[test]
    #[ignore]
    fn copy_cursor_visual_dump() {
        use tiny_skia::{Pixmap, PremultipliedColorU8};
        for s in [32i32, 48, 64] {
            let mut buf = vec![0u8; (s * s * 4) as usize];
            paint_copy(&mut buf, s);
            let (z, w) = (8u32, s as u32);
            let mut out = Pixmap::new(w * z, w * z).unwrap();
            for y in 0..w * z {
                for x in 0..w * z {
                    let i = (((y / z) * w + (x / z)) * 4) as usize;
                    let a = buf[i + 3] as f32 / 255.0;
                    let v = (buf[i] as f32 * a + 90.0 * (1.0 - a)).round() as u8;
                    let px = PremultipliedColorU8::from_rgba(v, v, v, 255).unwrap();
                    out.pixels_mut()[(y * w * z + x) as usize] = px;
                }
            }
            let path = std::env::temp_dir().join(format!("airsnip-copy-cursor-{s}.png"));
            std::fs::write(&path, out.encode_png().unwrap()).unwrap();
            eprintln!("已输出 {path:?}");
        }
    }
}

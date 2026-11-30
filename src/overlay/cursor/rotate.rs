// SPDX-License-Identifier: GPL-3.0-only
//! 旋转光标（EDT-23）：Win32 没有「旋转」内置光标，而旋转水印时给四向移动光标
//! 会让人以为是在平移（用户反馈）。形状与画布上的旋转手柄同源：顶部留缺口的圆弧
//! + 两端向外指的箭头。画布尺寸随显示器 DPI 缩放（CAP-5）。

use std::mem::size_of;
use std::sync::atomic::{AtomicI32, AtomicIsize, Ordering};

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, DestroyCursor, HCURSOR, ICONINFO};

use super::super::ui::Ui;
use super::CANVAS_BASE;

/// 圆弧半径与线宽（基准 32px 画布）。
const ARC_R: f32 = 10.0;
const ARC_LW: f32 = 2.0;
/// 箭头长度 / 半宽（必须明显**宽于**弧的线宽，否则三角会和圆弧连成一条、看不出来）。
const HEAD_LEN: f32 = 6.0;
const HEAD_HALF: f32 = 4.6;
/// 圆弧只取顶部 100°（屏幕坐标下 270° 为正上方）。
const ARC_FROM: f32 = 220.0;
const ARC_TO: f32 = 320.0;
/// 每像素的超采样边长（`SS × SS` 个样本）：形状是圆弧 + 斜边三角，
/// 不倒采样会满屏锯齿（用户反馈）。
const SS: i32 = 4;

/// 旋转光标句柄缓存（进程内按尺寸只保留一个，避免每次截图泄漏 GDI 句柄）。
static ROTATE_CURSOR: AtomicIsize = AtomicIsize::new(0);
/// 缓存的旋转光标画布边长。
static ROTATE_SIZE: AtomicI32 = AtomicI32::new(0);

/// 自绘旋转光标（拖水印旋转手柄时使用）。
pub(super) fn rotate_cursor(ui: Ui) -> HCURSOR {
    let size = ui.px(CANVAS_BASE);
    let cached = ROTATE_CURSOR.load(Ordering::Relaxed);
    if cached != 0 && ROTATE_SIZE.load(Ordering::Relaxed) == size {
        return HCURSOR(cached as *mut core::ffi::c_void);
    }
    if cached != 0 {
        unsafe {
            let _ = DestroyCursor(HCURSOR(cached as *mut core::ffi::c_void));
        }
    }
    let cur = create_rotate_cursor(size);
    ROTATE_CURSOR.store(cur.0 as isize, Ordering::Relaxed);
    ROTATE_SIZE.store(size, Ordering::Relaxed);
    cur
}

/// 点是否在三角形内（同向叉积，给箭头三角用）。
fn in_triangle(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let cross = |o: (f32, f32), u: (f32, f32), v: (f32, f32)| (u.0 - o.0) * (v.1 - o.1) - (u.1 - o.1) * (v.0 - o.0);
    let (d1, d2, d3) = (cross(p, a, b), cross(p, b, c), cross(p, c, a));
    !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
}

/// 箭头三角（`t` 为圆弧端点角，`m` 为方向符号：−1 = 起点、+1 = 终点）。
fn head_triangle(t: f32, m: f32, c: (f32, f32)) -> [(f32, f32); 3] {
    let p = (c.0 + ARC_R * t.cos(), c.1 + ARC_R * t.sin());
    let dir = (-t.sin() * m, t.cos() * m);
    let tip = (p.0 + dir.0 * HEAD_LEN, p.1 + dir.1 * HEAD_LEN);
    let base = (p.0 - dir.0 * HEAD_LEN * 0.4, p.1 - dir.1 * HEAD_LEN * 0.4);
    let perp = (-dir.1 * HEAD_HALF, dir.0 * HEAD_HALF);
    [
        tip,
        (base.0 + perp.0, base.1 + perp.1),
        (base.0 - perp.0, base.1 - perp.1),
    ]
}

/// 旋转光标的形状（基准画布坐标）：顶部 100° 圆弧 + 两端向外（下）的箭头。
fn rotate_shape(bx: f32, by: f32) -> bool {
    let c = (CANVAS_BASE * 0.5, CANVAS_BASE * 0.5);
    let (dx, dy) = (bx - c.0, by - c.1);
    let dist = (dx * dx + dy * dy).sqrt();
    // 屏幕坐标下角度 0° = 右、90° = 下、270° = 上；弧只画 220°~320°（正上方一段）
    let ang = dy.atan2(dx).to_degrees().rem_euclid(360.0);
    if (ARC_FROM..=ARC_TO).contains(&ang) && (dist - ARC_R).abs() <= ARC_LW * 0.5 {
        return true;
    }
    let (a0, a1) = (ARC_FROM.to_radians(), ARC_TO.to_radians());
    for (t, m) in [(a0, -1.0f32), (a1, 1.0f32)] {
        let tri = head_triangle(t, m, c);
        if in_triangle((bx, by), tri[0], tri[1], tri[2]) {
            return true;
        }
    }
    false
}

/// 形状向外膨胀 1 个基准像素（黑描边的范围）。
fn rotate_halo(bx: f32, by: f32) -> bool {
    (-1..=1).any(|dy| (-1..=1).any(|dx| rotate_shape(bx + dx as f32, by + dy as f32)))
}

/// 把旋转形状绘制到 BGRA 缓冲区：形状白色 + 外侧 1px 黑边（暗/浅背景都看得见）。
/// 每个像素做 `SS × SS` 超采样，白/黑分界按灰度过渡，外轮廓走 alpha，**没有锯齿轮廓**。
fn paint_rotate(px: &mut [u8], s: i32) {
    let k = s as f32 / CANVAS_BASE;
    let total = (SS * SS) as f32;
    for y in 0..s {
        for x in 0..s {
            let (mut inside, mut grown) = (0.0f32, 0.0f32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let bx = (x as f32 + (sx as f32 + 0.5) / SS as f32) / k;
                    let by = (y as f32 + (sy as f32 + 0.5) / SS as f32) / k;
                    if rotate_shape(bx, by) {
                        inside += 1.0;
                        grown += 1.0;
                    } else if rotate_halo(bx, by) {
                        grown += 1.0;
                    }
                }
            }
            let alpha = (255.0 * grown / total).round() as u8;
            if alpha == 0 {
                continue;
            }
            // 完全被形状盖住的像素用灰度描白/黑过渡（alpha 不透明，无所谓预乘口径）；
            // 部分覆盖的边界像素用最接近的那个色 + 半透明（靠 alpha 抗锯齿）。
            let white = inside / total;
            let shade = if grown >= total - 0.001 {
                (255.0 * white).round() as u8
            } else if white * 2.0 >= grown / total {
                255
            } else {
                0
            };
            let i = ((y * s + x) * 4) as usize;
            px[i] = shade;
            px[i + 1] = shade;
            px[i + 2] = shade;
            px[i + 3] = alpha;
        }
    }
}

/// 自绘旋转光标。
fn create_rotate_cursor(s: i32) -> HCURSOR {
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
        paint_rotate(px, s);

        let mask = CreateBitmap(s, s, 1, 1, None);
        let info = ICONINFO {
            fIcon: false.into(),
            xHotspot: (s / 2) as u32,
            yHotspot: (s / 2) as u32,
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

    /// 旋转光标创建并缓存（拖水印旋转手柄时用）。
    #[test]
    fn rotate_cursor_is_cached() {
        let a = rotate_cursor(base());
        let b = rotate_cursor(base());
        assert!(!a.0.is_null(), "旋转光标创建失败");
        assert_eq!(a.0, b.0, "旋转光标应复用缓存句柄");
    }

    /// 人眼核对用（`#[ignore]`）：把光标按 100% / 150% / 200% 三种画布尺寸各放大 8 倍导出 PNG，
    /// 跑 `cargo test -- --ignored rotate_cursor_visual_dump` 后看临时目录里的图。
    /// 像素断言只能说「有白有黑有半透明」，看不出「形状像不像旋转 / 还有没有锯齿」。
    #[test]
    #[ignore]
    fn rotate_cursor_visual_dump() {
        use tiny_skia::{Pixmap, PremultipliedColorU8};
        for s in [32i32, 48, 64] {
            let mut buf = vec![0u8; (s * s * 4) as usize];
            paint_rotate(&mut buf, s);
            let (z, w) = (8u32, s as u32);
            let mut out = Pixmap::new(w * z, w * z).unwrap();
            for y in 0..w * z {
                for x in 0..w * z {
                    let i = (((y / z) * w + (x / z)) * 4) as usize;
                    let a = buf[i + 3] as f32 / 255.0;
                    // 合成到中灰底：既能看出白形，也能看出黑色描边
                    let v = (buf[i] as f32 * a + 90.0 * (1.0 - a)).round() as u8;
                    let px = PremultipliedColorU8::from_rgba(v, v, v, 255).unwrap();
                    out.pixels_mut()[(y * w * z + x) as usize] = px;
                }
            }
            let path = std::env::temp_dir().join(format!("airsnip-rotate-cursor-{s}.png"));
            std::fs::write(&path, out.encode_png().unwrap()).unwrap();
            eprintln!("已输出 {path:?}");
        }
    }

    /// 形状要有白色笔画与黑色轮廓，且**只在顶部**（下方留白）、
    /// 边缘有半透明像素（抗锯齿）——用户反馈旧光标「有锯齿感」。
    #[test]
    fn rotate_shape_has_gap_and_outline() {
        for (ui, min_px) in [(base(), 40), (Ui::from_dpi(192), 120)] {
            let s = ui.px(CANVAS_BASE);
            let mut px = vec![0u8; (s * s * 4) as usize];
            paint_rotate(&mut px, s);
            let count = |rgb: [u8; 3]| {
                px.chunks_exact(4)
                    .filter(|p| p[0] == rgb[2] && p[1] == rgb[1] && p[2] == rgb[0] && p[3] > 128)
                    .count()
            };
            let max_px = 500 * (ui.scale() * ui.scale()) as usize;
            let white = count([255, 255, 255]);
            let black = count([0, 0, 0]);
            assert!(white > min_px, "白色形状过小（{s}px）：{white}");
            assert!(black > min_px, "黑色轮廓过小（{s}px）：{black}");
            assert!(white < max_px, "形状过大（{s}px）：{white}");
            // 半透明边缘：抗锯齿的判据（硬边光标一个都没有）
            let soft = px.chunks_exact(4).filter(|p| p[3] > 8 && p[3] < 248).count();
            assert!(soft > 10, "边缘应有半透明像素（抗锯齿）：{soft}");
            // 只画顶部：正下方（角度 90°）应是空的
            let below = (s / 2, s / 2 + (ARC_R * ui.scale()) as i32);
            let idx = ((below.1 * s + below.0) * 4) as usize;
            assert_eq!(px[idx + 3], 0, "圆弧只在顶部，正下方不应有墨");
            // 正下方以外的斜下方也不能有（说明还是画了整圈）
            let diag = (
                s / 2 + (ARC_R * ui.scale() * 0.7) as i32,
                s / 2 + (ARC_R * ui.scale() * 0.7) as i32,
            );
            let idx = ((diag.1 * s + diag.0) * 4) as usize;
            assert_eq!(px[idx + 3], 0, "右下侧不应有圆弧");
        }
    }
}

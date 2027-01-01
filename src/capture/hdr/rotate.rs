// SPDX-License-Identifier: GPL-3.0-only
//! DDA 帧方向修正（CAP-1，issue #328）。
//!
//! Desktop Duplication 返回的帧始终是面板未旋转方向（如 ROTATE270 的 2400×3840
//! 桌面返回 3840×2400 的帧），必须按 `DXGI_OUTPUT_DESC.Rotation` 转回桌面方向
//! 才能贴进虚拟屏画布。抽成纯函数便于逐像素单测；不旋转时走零拷贝快路径。

use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_MODE_ROTATION, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_ROTATE90, DXGI_MODE_ROTATION_ROTATE180,
    DXGI_MODE_ROTATION_ROTATE270, DXGI_MODE_ROTATION_UNSPECIFIED,
};

use super::output::Frame;

/// 把 DDA 帧按 `rotation` 顺时针旋转到桌面方向（RGBA8，四通道不拆分）。
///
/// 实测 ROTATE270 需顺时针 270°（逆时针 90°）才与桌面 BitBlt 画面一致。
/// `UNSPECIFIED` / `IDENTITY` 直接移动原 `Frame`，不分配、不复制。
pub fn rotate_rgba(frame: Frame, rotation: DXGI_MODE_ROTATION) -> Frame {
    let (w, h) = (frame.width, frame.height);
    let src = &frame.rgba;
    match rotation {
        DXGI_MODE_ROTATION_ROTATE90 => {
            // 顺时针 90°：dst(x, y) = src(y, h - 1 - x)，尺寸 h × w
            let (nw, nh) = (h, w);
            let mut dst = vec![0u8; (nw as usize) * (nh as usize) * 4];
            for y in 0..nh {
                for x in 0..nw {
                    let si = ((h - 1 - x) as usize * w as usize + y as usize) * 4;
                    let di = (y as usize * nw as usize + x as usize) * 4;
                    dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
            Frame {
                width: nw,
                height: nh,
                rgba: dst,
            }
        }
        DXGI_MODE_ROTATION_ROTATE180 => {
            let mut dst = vec![0u8; src.len()];
            for y in 0..h {
                for x in 0..w {
                    let si = (y as usize * w as usize + x as usize) * 4;
                    let di = ((h - 1 - y) as usize * w as usize + (w - 1 - x) as usize) * 4;
                    dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
            Frame {
                width: w,
                height: h,
                rgba: dst,
            }
        }
        DXGI_MODE_ROTATION_ROTATE270 => {
            // 顺时针 270°（逆时针 90°）：dst(x, y) = src(w - 1 - y, x)，尺寸 h × w
            let (nw, nh) = (h, w);
            let mut dst = vec![0u8; (nw as usize) * (nh as usize) * 4];
            for y in 0..nh {
                for x in 0..nw {
                    let si = (x as usize * w as usize + (w - 1 - y) as usize) * 4;
                    let di = (y as usize * nw as usize + x as usize) * 4;
                    dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
            Frame {
                width: nw,
                height: nh,
                rgba: dst,
            }
        }
        // 纯 CPU 逐像素旋转在 4K 下开销显著，无旋转必须零拷贝（250ms 红线）。
        DXGI_MODE_ROTATION_UNSPECIFIED | DXGI_MODE_ROTATION_IDENTITY => frame,
        _ => frame, // 未知枚举值按不旋转处理，避免误转画面
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造每个像素四通道都不同的样本帧，任何转置 / 镜像错误都会被逐像素断言挡住。
    fn sample(w: u32, h: u32) -> Frame {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&[x as u8 + 1, y as u8 + 1, (x * 10 + y + 1) as u8, 255]);
            }
        }
        Frame {
            width: w,
            height: h,
            rgba,
        }
    }

    fn px(f: &Frame, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * f.width + x) * 4) as usize;
        f.rgba[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn rotate90_is_clockwise_pixel_exact() {
        let expected = sample(3, 2);
        let out = rotate_rgba(sample(3, 2), DXGI_MODE_ROTATION_ROTATE90);
        assert_eq!((out.width, out.height), (2, 3));
        for y in 0..out.height {
            for x in 0..out.width {
                assert_eq!(px(&out, x, y), px(&expected, y, 1 - x), "dst({x},{y})");
            }
        }
    }

    #[test]
    fn rotate180_is_pixel_exact() {
        let expected = sample(3, 2);
        let out = rotate_rgba(sample(3, 2), DXGI_MODE_ROTATION_ROTATE180);
        assert_eq!((out.width, out.height), (3, 2));
        for y in 0..out.height {
            for x in 0..out.width {
                assert_eq!(px(&out, x, y), px(&expected, 2 - x, 1 - y), "dst({x},{y})");
            }
        }
    }

    #[test]
    fn rotate270_is_counterclockwise_pixel_exact() {
        // 对应本机 rot 270° 竖屏：面板 3×2 → 桌面 2×3
        let expected = sample(3, 2);
        let out = rotate_rgba(sample(3, 2), DXGI_MODE_ROTATION_ROTATE270);
        assert_eq!((out.width, out.height), (2, 3));
        for y in 0..out.height {
            for x in 0..out.width {
                assert_eq!(px(&out, x, y), px(&expected, 2 - y, x), "dst({x},{y})");
            }
        }
    }

    #[test]
    fn rotate270_then_90_restores_original() {
        let expected = sample(3, 2);
        let out = rotate_rgba(
            rotate_rgba(sample(3, 2), DXGI_MODE_ROTATION_ROTATE270),
            DXGI_MODE_ROTATION_ROTATE90,
        );
        assert_eq!((out.width, out.height), (3, 2));
        assert_eq!(out.rgba, expected.rgba);
    }

    #[test]
    fn identity_and_unspecified_are_zero_copy() {
        for rotation in [DXGI_MODE_ROTATION_UNSPECIFIED, DXGI_MODE_ROTATION_IDENTITY] {
            let f = sample(4, 3);
            let ptr = f.rgba.as_ptr();
            let out = rotate_rgba(f, rotation);
            assert_eq!((out.width, out.height), (4, 3));
            assert_eq!(out.rgba.as_ptr(), ptr, "无旋转必须零拷贝，不复制整帧");
        }
    }
}

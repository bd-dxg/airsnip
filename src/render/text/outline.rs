// SPDX-License-Identifier: GPL-3.0-only
//! 文字描边（ADR 0066）：圆角向外扩。
//!
//! 对 DirectWrite 栅格化出的字形覆盖度做两遍 3×3 chamfer 距离变换
//! （正交 1、对角 √2）近似欧氏距离，再按「距字形轮廓不足 `radius` 的像素填满、
//! 边界 1px 内线性过渡」生成描边覆盖度；纯 CPU 线性扫描，不引入模糊。

/// 把字形覆盖度 `cov`（`w × h`）向外膨胀 `radius` 像素，返回描边覆盖度（含原字形）。
/// 与字形取 max，保证细笔画与抗锯齿边缘不会因膨胀而变澹。
pub(super) fn dilate(cov: &[u8], w: u32, h: u32, radius: f32) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let n = w * h;
    if n == 0 || w == 0 || h == 0 || cov.len() < n {
        return Vec::new();
    }
    const INF: f32 = 1.0e6;
    const DIAG: f32 = std::f32::consts::SQRT_2;
    // 初始距离：墨迹像素按覆盖度给亚像素起点（满覆盖 = 0），空白 = 无穷
    let mut d = vec![INF; n];
    for i in 0..n {
        let c = cov[i];
        if c > 0 {
            d[i] = (255 - c) as f32 / 255.0;
        }
    }
    // 前向扫描：左、左上、上、右上
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let mut best = d[i];
            if x > 0 {
                best = best.min(d[i - 1] + 1.0);
            }
            if y > 0 {
                let up = i - w;
                best = best.min(d[up] + 1.0);
                if x > 0 {
                    best = best.min(d[up - 1] + DIAG);
                }
                if x + 1 < w {
                    best = best.min(d[up + 1] + DIAG);
                }
            }
            d[i] = best;
        }
    }
    // 后向扫描：右、右下、下、左下
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            let mut best = d[i];
            if x + 1 < w {
                best = best.min(d[i + 1] + 1.0);
            }
            if y + 1 < h {
                let dn = i + w;
                best = best.min(d[dn] + 1.0);
                if x + 1 < w {
                    best = best.min(d[dn + 1] + DIAG);
                }
                if x > 0 {
                    best = best.min(d[dn - 1] + DIAG);
                }
            }
            d[i] = best;
        }
    }
    let mut out = vec![0u8; n];
    for i in 0..n {
        let a = (radius + 1.0 - d[i]).clamp(0.0, 1.0);
        out[i] = ((a * 255.0).round() as u8).max(cov[i]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 膨胀后字形像素仍满覆盖，且向四周多出一圈（半径 2 时外扩 2 像素内填满）。
    #[test]
    fn dilate_expands_round_outward() {
        let (w, h) = (21u32, 21u32);
        let mut cov = vec![0u8; (w * h) as usize];
        // 中心 3×3 墨迹
        for y in 9..12 {
            for x in 9..12 {
                cov[(y * w + x) as usize] = 255;
            }
        }
        let out = dilate(&cov, w, h, 2.0);
        let at = |x: u32, y: u32| out[(y * w + x) as usize];
        assert_eq!(at(10, 10), 255, "原字形覆盖不变");
        assert_eq!(at(10, 8), 255, "上方 2px 内应被填满");
        assert!(at(10, 6) < 30, "半径外（4px）不应有描边：{}", at(10, 6));
        // 圆角：斜对角更远处离中心更远，应比正交方向淡
        assert!(
            at(7, 7) < at(10, 7),
            "圆角应比正交边更淡：{} vs {}",
            at(7, 7),
            at(10, 7)
        );
    }

    /// 空图不 panic，输出全 0。
    #[test]
    fn dilate_empty_stays_empty() {
        let out = dilate(&[0u8; 16], 4, 4, 2.0);
        assert!(out.iter().all(|&v| v == 0));
        assert!(dilate(&[], 0, 0, 2.0).is_empty());
    }
}

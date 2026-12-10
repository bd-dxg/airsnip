// SPDX-License-Identifier: GPL-3.0-only
//! 基础几何量（EDT-1/EDT-2/EDT-3）：坐标点、外接矩形与箭头头部长度。

/// 坐标点。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// 对象的外接矩形（已含线宽/箭头头部的余量）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Bounds {
    pub(super) fn around(x0: f32, y0: f32, x1: f32, y1: f32, pad: f32) -> Self {
        Self {
            x0: x0 - pad,
            y0: y0 - pad,
            x1: x1 + pad,
            y1: y1 + pad,
        }
    }
}

/// 线性插值（箭头控制点的初始位置用）。
pub(super) fn lerp(a: Point, b: Point, t: f32) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

/// 箭头头部长度（EDT-2：随线宽缩放，并保证最小可见尺寸）。
pub fn arrow_head_len(width: f32) -> f32 {
    (width * 4.0).max(10.0)
}

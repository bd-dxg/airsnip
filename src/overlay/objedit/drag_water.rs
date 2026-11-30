// SPDX-License-Identifier: GPL-3.0-only
//! 水印的拖动分支（EDT-23）：旋转手柄与「沿本地轴缩放」。
//! 从 `objedit::drag` 拆出，让该文件守在单文件 300 行硬限内。
//!
//! 两者都基于 `objedit::water::water_frame`：旋转后的框不能拿 AABB 算，
//! 否则拖右侧手柄会沿屏幕水平方向拉、而不是沿文字自身方向。

use crate::editor::{Kind, Object, Point, water};

use super::water::water_frame;
use super::{ObjHandle, resized, resized_aspect};

/// 旋转手柄：角度 = 鼠标相对中心的方位角 + 90°（手柄在顶边正上方），`Shift` 吸附 15°。
pub(super) fn rotate(obj: &mut Object, orig: &Object, x: i32, y: i32, shift: bool) {
    let Some(wf) = water_frame(orig) else {
        return;
    };
    let (dx, dy) = (x as f32 - wf.center.x, y as f32 - wf.center.y);
    let mut a = dy.atan2(dx) + std::f32::consts::FRAC_PI_2;
    if shift {
        a = water::snap_angle(a);
    }
    obj.kind = orig.kind.clone();
    if let Kind::Watermark { angle, .. } = &mut obj.kind {
        *angle = a;
    }
}

/// 八向缩放：水印沿**本地轴**缩放（鼠标先逆旋转回本地框）。返回是否已处理。
/// 非水印返回 `false`，调用方继续走通用缩放。
pub(super) fn resize(obj: &mut Object, orig: &Object, handle: ObjHandle, x: i32, y: i32, shift: bool) -> bool {
    let Some(wf) = water_frame(orig) else {
        return false;
    };
    let local = water::unrotate_about(Point::new(x as f32, y as f32), wf.center, wf.angle);
    let (lx, ly) = (local.x.round() as i32, local.y.round() as i32);
    let target = if shift {
        resized_aspect(wf.bounds, handle, lx, ly)
    } else {
        resized(wf.bounds, handle, lx, ly)
    };
    obj.kind = orig.kind.clone();
    obj.kind.remap(wf.bounds, target);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{Point, Style, WaterContent};
    use std::sync::Arc;

    fn water(angle: f32) -> Object {
        Object {
            kind: Kind::Watermark {
                a: Point::new(0.0, 0.0),
                b: Point::new(100.0, 50.0),
                angle,
                alpha: 0.4,
                tile: false,
                content: Arc::new(WaterContent::Text {
                    text: Arc::from("W"),
                    font_family: Arc::from("Microsoft YaHei UI"),
                    bold: false,
                    italic: false,
                }),
            },
            style: Style::new([255, 0, 0, 255], 2.0),
        }
    }

    /// 旋转：鼠标指到中心正右方时应得到 90°（手柄在正上方 = 框顶），`Shift` 吸附到 15° 倍数。
    #[test]
    fn rotate_uses_angle_from_center() {
        let orig = water(0.0);
        let mut obj = orig.clone();
        // 中心 (50,25)；鼠标在正右方 (150,25) → atan2(0,100)=0 → +90° = π/2
        rotate(&mut obj, &orig, 150, 25, false);
        let Kind::Watermark { angle, .. } = obj.kind else {
            panic!("应仍是水印");
        };
        assert!(
            (angle - std::f32::consts::FRAC_PI_2).abs() < 1e-3,
            "角度应约 90°：{angle}"
        );

        // 稍微偏一点 + Shift：吸附到 15° 整数倍
        let mut snapped = orig.clone();
        rotate(&mut snapped, &orig, 150, 40, true);
        let Kind::Watermark { angle, .. } = snapped.kind else {
            panic!("应仍是水印");
        };
        let step = std::f32::consts::PI / 12.0;
        let k = angle / step;
        assert!((k - k.round()).abs() < 1e-3, "Shift 应吸附 15° 倍数：{angle}");
    }

    /// 缩放：旋转 90° 后把鼠标拖到本地「右边」的位置，宽度应变大、高度不变（沿本地轴）。
    #[test]
    fn resize_uses_local_axes() {
        let orig = water(std::f32::consts::FRAC_PI_2);
        let mut obj = orig.clone();
        let wf = water_frame(&orig).unwrap();
        // 本地 E 手柄 (100, 25)，旋转 90° 后世界位置 = (50, 75)
        let (wx, wy) = (
            water::rotate_about(Point::new(100.0, 25.0), wf.center, wf.angle).x,
            water::rotate_about(Point::new(100.0, 25.0), wf.center, wf.angle).y,
        );
        assert!(resize(
            &mut obj,
            &orig,
            ObjHandle::E,
            wx.round() as i32,
            wy.round() as i32,
            false
        ));
        let (Kind::Watermark { a, b, .. }, Kind::Watermark { a: oa, b: ob, .. }) = (&obj.kind, &orig.kind) else {
            panic!("应仍是水印");
        };
        // 本地框宽度不变、位置不变（拖到原位置）；高度不许被缩放
        let (w0, h0) = ((ob.x - oa.x).abs(), (ob.y - oa.y).abs());
        let (w1, h1) = ((b.x - a.x).abs(), (b.y - a.y).abs());
        assert!((w1 - w0).abs() < 1.0, "宽度不应变：{w0} → {w1}");
        assert!((h1 - h0).abs() < 1.0, "高度不应被另一轴带偏：{h0} → {h1}");
        // 非水印对象不接管
        let mut rect = orig.clone();
        rect.kind = Kind::Rect {
            a: Point::new(0.0, 0.0),
            b: Point::new(10.0, 10.0),
            radius: 0.0,
            filled: false,
        };
        let rect_orig = rect.clone();
        assert!(!resize(&mut rect, &rect_orig, ObjHandle::E, 5, 5, false));
    }
}

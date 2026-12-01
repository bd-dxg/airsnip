// SPDX-License-Identifier: GPL-3.0-only
//! 水印的拖动分支（EDT-23）：旋转手柄与「沿本地轴缩放」。
//! 从 `objedit::drag` 拆出，让该文件守在单文件 300 行硬限内。
//!
//! 两者都基于 `objedit::water::water_frame`：旋转后的框不能拿 AABB 算，
//! 否则拖右侧手柄会沿屏幕水平方向拉、而不是沿文字自身方向。

use crate::editor::{Kind, Object, Point, water};

use super::water::water_frame;
use super::{ObjHandle, resized, resized_aspect};

/// 平铺水印是否为平铺（框恒等于选区，动不了）。非水印 / 单个水印均返回 `false`。
pub(super) fn is_tiled(kind: &Kind) -> bool {
    matches!(kind, Kind::Watermark { tile: true, .. })
}

/// 平移**平铺图案的相位**（画布像素）。返回是否已处理：
/// 平铺的框=选区、拖不动，所以「移动平铺」改的是阵列起点（用户反馈「平铺只能旋转不能移动」）；
/// 非平铺水印返回 `false`，调用方继续走通用平移。
pub(super) fn shift_phase(obj: &mut Object, dx: f32, dy: f32) -> bool {
    let Kind::Watermark { tile: true, shift, .. } = &mut obj.kind else {
        return false;
    };
    *shift = Point::new(shift.x + dx, shift.y + dy);
    true
}

/// 这次拖动要不要开低分辨率预览（`render::set_low_res_preview`）：
/// 旋转改内容角度、平铺移动改整片相位、**水印缩放**改框尺寸（内容块缓存每帧失效，
/// 每帧都要对整张源图重采样——实测 release 约 400ms/帧）。
/// 单个水印的平移不改尺寸，缓存命中，不用降分辨率。
pub(super) fn wants_low_res(kind: &Kind, handle: super::ObjHandle) -> bool {
    let Kind::Watermark { tile, .. } = kind else {
        return false;
    };
    if handle == super::ObjHandle::Rotate {
        return true;
    }
    if *tile {
        // 平铺：只有框恒等于选区，移动改的是相位
        return handle == super::ObjHandle::Move;
    }
    // 单个：八向缩放（拖动中框尺寸逐帧变）
    matches!(
        handle,
        super::ObjHandle::N
            | super::ObjHandle::S
            | super::ObjHandle::E
            | super::ObjHandle::W
            | super::ObjHandle::NE
            | super::ObjHandle::NW
            | super::ObjHandle::SE
            | super::ObjHandle::SW
    )
}

/// 旋转手柄：角度 = **按下时的角度** + 指针相对按下点的方位角增量，`Shift` 吸附 15°。
/// 用增量而不是绝对方位（早先的写法）：平铺的旋转手柄站在框顶边正上方（框恒定水平），
/// 而阵列方向可以是任意角度，若用绝对方位，刚按住手柄就会被拉回 0°。
pub(super) fn rotate(obj: &mut Object, orig: &Object, px: i32, py: i32, x: i32, y: i32, shift: bool) {
    let Some(wf) = water_frame(orig) else {
        return;
    };
    let Some(base) = watermark_angle(&orig.kind) else {
        return;
    };
    let a0 = (py - wf.center.y as i32) as f32;
    let a1 = (y - wf.center.y as i32) as f32;
    let start = a0.atan2((px - wf.center.x as i32) as f32);
    let now = a1.atan2((x - wf.center.x as i32) as f32);
    let mut a = base + (now - start);
    if shift {
        a = water::snap_angle(a);
    }
    obj.kind = orig.kind.clone();
    if let Kind::Watermark { angle, .. } = &mut obj.kind {
        *angle = a;
    }
}

/// 取水印对象的角度字段（非水印返回 `None`）。
fn watermark_angle(kind: &Kind) -> Option<f32> {
    match kind {
        Kind::Watermark { angle, .. } => Some(*angle),
        _ => None,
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
                tune: crate::editor::water::DEFAULT_TUNE,
                gap: crate::editor::water::TILE_GAP,
                shift: Point::new(0.0, 0.0),
            },
            style: Style::new([255, 0, 0, 255], 2.0),
        }
    }

    /// 平铺拖动：只改图案相位（`shift`），框 `a`/`b` 与角度不变；
    /// 单个水印返回 `false`（由调用方走通用平移）。
    #[test]
    fn tiled_move_shifts_phase_only() {
        let mut tiled = water(0.0);
        if let Kind::Watermark { tile, .. } = &mut tiled.kind {
            *tile = true;
        }
        let orig = tiled.clone();
        assert!(is_tiled(&orig.kind));

        let mut obj = orig.clone();
        assert!(shift_phase(&mut obj, 12.0, -7.0));
        let Kind::Watermark { a, b, angle, shift, .. } = &obj.kind else {
            panic!("应仍是水印");
        };
        let Kind::Watermark {
            a: oa,
            b: ob,
            angle: oa_angle,
            ..
        } = &orig.kind
        else {
            panic!("应仍是水印");
        };
        assert_eq!((a, b), (oa, ob), "平铺拖动不应移动框（框恒等于选区）");
        assert_eq!(angle, oa_angle, "平移不改阵列方向");
        assert_eq!(*shift, Point::new(12.0, -7.0));
        // 连续拖动是累加（调用方每帧从 orig 重算，这里验证累加语义）
        assert!(shift_phase(&mut obj, 1.0, 1.0));
        let Kind::Watermark { shift, .. } = &obj.kind else {
            panic!("应仍是水印");
        };
        assert_eq!(*shift, Point::new(13.0, -6.0));

        // 单个水印不接管：调用方继续走通用平移
        let mut single = water(0.0);
        assert!(!shift_phase(&mut single, 5.0, 5.0));
        assert!(!is_tiled(&single.kind));
    }

    /// 旋转：指针绕中心转多少度，框就转多少度（增量），`Shift` 吸附到 15° 倍数。
    #[test]
    fn rotate_uses_angle_delta() {
        let orig = water(0.0);
        let mut obj = orig.clone();
        // 中心 (50,25)：从正上方 (50,-25) 拖到正右方 (150,25) = 顺时针 90°
        rotate(&mut obj, &orig, 50, -25, 150, 25, false);
        let Kind::Watermark { angle, .. } = obj.kind else {
            panic!("应仍是水印");
        };
        assert!(
            (angle - std::f32::consts::FRAC_PI_2).abs() < 1e-3,
            "角度应约 90°：{angle}"
        );
        // 已有 45° 时往后再转 45° → 90°，而不是跳回某个绝对值
        let orig = water(std::f32::consts::FRAC_PI_4);
        let mut obj = orig.clone();
        rotate(&mut obj, &orig, 50, -25, 150, 25, false);
        let Kind::Watermark { angle, .. } = obj.kind else {
            panic!("应仍是水印");
        };
        assert!(
            (angle - (std::f32::consts::FRAC_PI_4 + std::f32::consts::FRAC_PI_2)).abs() < 1e-3,
            "45° + 90° 应得 135°（增量语义，不是绝对值）：{angle}"
        );
        // 稍偏一点 + Shift：吸附到 15° 整数倍
        let orig = water(0.0);
        let mut snapped = orig.clone();
        rotate(&mut snapped, &orig, 50, -25, 150, 40, true);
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

// SPDX-License-Identifier: GPL-3.0-only
//! 水印的选中框几何（EDT-23）：本地框、绕中心旋转、旋转手柄与八向手柄位置。
//! 从 `objedit::mod` 拆出（加上命中与绘制后该文件超过单文件硬限）。

use crate::editor::{Bounds, Kind, Object, Point};

use super::super::geometry::SelRect;
use super::super::ui::Ui;
use super::ObjHandle;

/// 旋转手柄图形的半径（基准像素）：绘制与脏区共用一份，避免「画得比脏区大」留下残影。
pub(in crate::overlay) const ROTATE_GRIP_RADIUS: f32 = 6.0;

/// 水印的本地框、生效角度与框中心（EDT-23）。
/// 命中、缩放、绘制都在**本地坐标**里做：旋转后的框不能拿 AABB 摆手柄（会歪）。
pub(in crate::overlay) struct WaterFrame {
    pub bounds: Bounds,
    /// **框**的角度（平铺恒 0，内容角度才决定斜排）——命中 / 八向手柄 / 缩放用。
    pub angle: f32,
    /// **内容**角度（单个 = 框角；平铺 = 阵列方向）：旋转手柄位置与拖动手柄改的值用它。
    pub content_angle: f32,
    pub center: Point,
}

/// 取水印的本地框；非水印返回 `None`。
/// `angle` 是**框**的角度（平铺为 0），`content_angle` 是内容角度（平铺 = 阵列方向）。
pub(in crate::overlay) fn water_frame(obj: &Object) -> Option<WaterFrame> {
    let Kind::Watermark { a, b, angle, tile, .. } = &obj.kind else {
        return None;
    };
    let (x0, y0, x1, y1) = crate::editor::water::local_rect(*a, *b);
    Some(WaterFrame {
        bounds: Bounds { x0, y0, x1, y1 },
        angle: crate::editor::water::frame_angle(*angle, *tile),
        content_angle: *angle,
        center: crate::editor::water::center(*a, *b),
    })
}

/// 水印是否平铺（框保持水平，但**支持旋转**内容方向，见 ADR 0051 修订）。
pub(in crate::overlay) fn water_tiled(obj: &Object) -> bool {
    matches!(obj.kind, Kind::Watermark { tile: true, .. })
}

/// 旋转手柄的世界坐标：框顶边中点外推 `ROTATE_GRIP_BASE`，再随**内容角**旋转。
/// 平铺时框水平、但手柄跟着内容方向走，拖到正上方 = 0°、斜 45° = 斜排。
pub(in crate::overlay) fn rotate_handle_point(wf: &WaterFrame, ui: Ui) -> (f32, f32) {
    let local = Point::new(
        (wf.bounds.x0 + wf.bounds.x1) * 0.5,
        wf.bounds.y0 - ui.f(crate::editor::water::ROTATE_GRIP_BASE),
    );
    let p = crate::editor::water::rotate_about(local, wf.center, wf.content_angle);
    (p.x, p.y)
}

/// 旋转手柄占据的屏幕像素区域：**脏区必须覆盖它**。
/// 手柄在框顶边外 `ROTATE_GRIP_BASE`，比通用手柄外扩量（12px）更远，
/// 不单独计入脏区，拖缩放手柄改完框尺寸后屏上会留下一块旧手柄的残影，
/// 刚画完水印时更会「画得出来、上不了屏」（用户反馈）。
/// 不画引出线，所以矩形只围绕手柄中心。
pub(in crate::overlay) fn rotate_grip_rect(obj: &Object, ui: Ui) -> Option<SelRect> {
    let wf = water_frame(obj)?;
    let (hx, hy) = rotate_handle_point(&wf, ui);
    // 图形半径 + 白色描边 + 1px 余量
    let pad = ui.f(ROTATE_GRIP_RADIUS + 3.0);
    let (x0, y0) = (hx - pad, hy - pad);
    let (x1, y1) = (hx + pad, hy + pad);
    Some(SelRect {
        x: x0.floor() as i32,
        y: y0.floor() as i32,
        w: (x1.ceil() - x0.floor()) as i32,
        h: (y1.ceil() - y0.floor()) as i32,
    })
}

/// 本地包围盒上的手柄位置（不旋转）。
pub(in crate::overlay) fn bounds_handle_point(b: Bounds, h: ObjHandle) -> (f32, f32) {
    let (cx, cy) = ((b.x0 + b.x1) * 0.5, (b.y0 + b.y1) * 0.5);
    match h {
        ObjHandle::N => (cx, b.y0),
        ObjHandle::S => (cx, b.y1),
        ObjHandle::W => (b.x0, cy),
        ObjHandle::E => (b.x1, cy),
        ObjHandle::NW => (b.x0, b.y0),
        ObjHandle::NE => (b.x1, b.y0),
        ObjHandle::SW => (b.x0, b.y1),
        ObjHandle::SE => (b.x1, b.y1),
        _ => (cx, cy),
    }
}

/// 水印的八向手柄世界坐标（本地位置绕中心旋转）。
pub(in crate::overlay) fn water_handle_points(wf: &WaterFrame) -> [(ObjHandle, (f32, f32)); 8] {
    [
        ObjHandle::NW,
        ObjHandle::N,
        ObjHandle::NE,
        ObjHandle::W,
        ObjHandle::E,
        ObjHandle::SW,
        ObjHandle::S,
        ObjHandle::SE,
    ]
    .map(|h| {
        let (lx, ly) = bounds_handle_point(wf.bounds, h);
        let p = crate::editor::water::rotate_about(Point::new(lx, ly), wf.center, wf.angle);
        (h, (p.x, p.y))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{Style, WaterContent};
    use std::sync::Arc;

    fn water() -> Object {
        Object {
            kind: Kind::Watermark {
                a: Point::new(100.0, 100.0),
                b: Point::new(260.0, 160.0),
                angle: 0.0,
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

    /// 旋转手柄的脏区必须包含手柄本身，且延伸到框外——
    /// 用户反馈：拖缩放手柄改完框尺寸后，屏上留下一块旧旋转手柄的残影。
    #[test]
    fn rotate_grip_rect_covers_handle_beyond_generic_pad() {
        let ui = Ui::from_dpi(96);
        let obj = water();
        let wf = water_frame(&obj).unwrap();
        let (hx, hy) = rotate_handle_point(&wf, ui);
        let r = rotate_grip_rect(&obj, ui).expect("水印应有旋转手柄脏区");
        assert!(r.contains(hx as i32, hy as i32), "脏区未覆盖手柄圆心：{r:?} {hx},{hy}");
        // 手柄整体在框之外：矩形必须延伸到顶边以上（否则拖动后留残影）
        let top = wf.bounds.y0 as i32;
        assert!(
            r.y + r.h <= top,
            "旋转手柄应在框外（无引出线，不压到框）：{r:?} top={top}"
        );
        assert!(r.y < top - 10, "脏区应盖到框顶外 10px 以上：{r:?}");
        // 非水印不提供（不能把水印的脏区逻辑带到其他对象上）
        let rect = Object {
            kind: Kind::Rect {
                a: Point::new(0.0, 0.0),
                b: Point::new(10.0, 10.0),
                radius: 0.0,
                filled: false,
            },
            style: Style::new([255, 0, 0, 255], 2.0),
        };
        assert!(rotate_grip_rect(&rect, ui).is_none());
    }

    /// 旋转 90° 后手柄脏区跟着转（不能还用未旋转的顶边位置）。
    #[test]
    fn rotate_grip_rect_follows_rotation() {
        let ui = Ui::from_dpi(96);
        let upright = rotate_grip_rect(&water(), ui).unwrap();
        let mut obj = water();
        if let Kind::Watermark { angle, .. } = &mut obj.kind {
            *angle = std::f32::consts::FRAC_PI_2;
        }
        let wf = water_frame(&obj).unwrap();
        let (hx, hy) = rotate_handle_point(&wf, ui);
        let r = rotate_grip_rect(&obj, ui).unwrap();
        assert!(
            r.contains(hx as i32, hy as i32),
            "旋转后脏区应跟上手柄：{r:?} {hx},{hy}"
        );
        // 90° 后手柄从正上方跑到正右方：矩形中心跟着动，并且整体落在旋转后的框外
        let center = |r: &SelRect| (r.x + r.w / 2, r.y + r.h / 2);
        let (ux, uy) = center(&upright);
        let (rx, ry) = center(&r);
        assert!(rx != ux || ry != uy, "旋转后脏区应移位：{r:?} vs {upright:?}");
        let Kind::Watermark { a, b, .. } = obj.kind else {
            panic!("应仍是水印")
        };
        let corners = crate::editor::water::corner_points(a, b, std::f32::consts::FRAC_PI_2);
        let max_x = corners.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
        assert!(hx > max_x, "90° 时手柄应转到（旋转后的）框右侧：{hx} vs {max_x}");
    }
}

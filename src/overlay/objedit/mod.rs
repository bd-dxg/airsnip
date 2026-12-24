// SPDX-License-Identifier: GPL-3.0-only
//! 对象二次编辑（§4.3 / EDT-7）：选中对象的包围框与八向控制柄、拖动移动与缩放、
//! 删除与层级调整（置顶/置底）。
//!
//! 文件分工：本文件是手柄几何与命中，`drag` 是拖动/删除/层级的状态机与脏区重绘，
//! `frame` 是包围框与控制柄绘制。几何变换复用 `editor::transform`（纯几何，可单测）；
//! 命中优先级（对象手柄 > 曲线控制柄 > 选区手柄 > 对象）见 `interaction`。

mod copy;
mod drag;
mod drag_water;
mod frame;
mod nudge;
mod water;

pub(in crate::overlay) use frame::draw_frame;
pub(super) use water::{
    WaterFrame, bounds_handle_point, rotate_grip_rect, rotate_handle_point, water_frame, water_handle_points,
};

use crate::editor::{Bounds, Kind, Object, Point};
use crate::render;

use super::geometry::SelRect;
use super::pick::pick_radius;
use super::ui::Ui;

/// 对象手柄类型（八向缩放 + `Move`；箭头用两端点手柄 `ArrowFrom`/`ArrowTo`）。
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum ObjHandle {
    Move,
    N,
    S,
    E,
    W,
    NE,
    NW,
    SE,
    SW,
    /// 箭头起点（EDT-2）：拖动拉长 / 改向。
    ArrowFrom,
    /// 箭头终点（尖端）。
    ArrowTo,
    /// 直线起点（EDT-13）：拖动改向 / 拉伸。
    LineFrom,
    /// 直线终点（EDT-13）。
    LineTo,
    /// 圆角控制柄（EDT-1）：拖拽改变矩形类对象的圆角半径。
    Radius,
    /// 旋转手柄（EDT-23 水印专用）：绕框中心旋转，`Shift` 吸 15° 整数倍。
    Rotate,
}

/// 缩放后的最小边长（物理像素），避免对象被拖成零尺寸。
const MIN_SIZE: f32 = 4.0;

/// 圆角控制柄到右上角的最小内缩距离基准值（物理像素）。
/// 半径为 0 时弧就在角上，不内缩就会和右上角缩放手柄重叠，反而拖不到。
const RADIUS_GRIP_BASE: f32 = 14.0;

/// 圆弧 45° 点到角的距离与半径之比（`r - r/√2 ≈ 0.293r`）。
/// 控制柄贴着弧走，半径越大离角越远，与设计工具的直觉一致。
const ARC_TO_CORNER: f32 = 0.293;

/// 拖动中的上下文。
pub(super) struct ObjDrag {
    index: usize,
    pub(super) handle: ObjHandle,
    /// 按下时的对象：每帧从它重算几何，避免逐帧增量的误差累积。
    orig: Object,
    /// 按下时的包围盒（映射基准）。
    frame: Bounds,
    px: i32,
    py: i32,
    /// 是否发生过实际变化（无变化不进撤销栈）。
    moved: bool,
}

/// 对象包围盒的像素矩形（含线宽 / 文本测量余量）。
pub(super) fn frame_of(obj: &Object) -> SelRect {
    let c = render::bounds_to_clip(&obj.bounds());
    SelRect {
        x: c.0,
        y: c.1,
        w: c.2 - c.0,
        h: c.3 - c.1,
    }
}

/// 手柄在包围盒上的位置。
fn handle_point(f: SelRect, h: ObjHandle) -> (f32, f32) {
    let (x0, y0) = (f.x as f32, f.y as f32);
    let (x1, y1) = ((f.x + f.w) as f32, (f.y + f.h) as f32);
    let (cx, cy) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
    match h {
        ObjHandle::Move => (cx, cy),
        ObjHandle::N => (cx, y0),
        ObjHandle::S => (cx, y1),
        ObjHandle::W => (x0, cy),
        ObjHandle::E => (x1, cy),
        ObjHandle::NW => (x0, y0),
        ObjHandle::NE => (x1, y0),
        ObjHandle::SW => (x0, y1),
        ObjHandle::SE => (x1, y1),
        // 箭头端点手柄不基于包围框（见 `frame::draw_frame` 的早退分支），不参与此处布局；
        // 旋转手柄（EDT-23）的位置由 `rotate_handle_point` 单独算
        ObjHandle::ArrowFrom
        | ObjHandle::ArrowTo
        | ObjHandle::Radius
        | ObjHandle::LineFrom
        | ObjHandle::LineTo
        | ObjHandle::Rotate => (cx, cy),
    }
}

/// 圆角控制柄位置：包围框**内侧右上角**，随半径变大而往中心方向移（贴着圆弧走）。
/// 半径很小时弧就在角上，此时留出 `RADIUS_GRIP` 的余量，避开右上角缩放手柄。
/// 只有矩形类对象有圆角，其余返回 None。
pub(super) fn radius_handle_point(obj: &Object, ui: Ui) -> Option<(f32, f32)> {
    let r = obj.kind.corner()?;
    let f = frame_of(obj);
    let inset = (ui.f(RADIUS_GRIP_BASE) + ARC_TO_CORNER * r)
        .min(f.w as f32 * 0.45)
        .min(f.h as f32 * 0.45);
    Some(((f.x + f.w) as f32 - inset, f.y as f32 + inset))
}

/// 拖拽位移 → 圆角半径的变化量（物理像素）。
/// **朝矩形中心方向拖（左下）增大、朝角拖（右上）减小**：控制柄代表圆弧本身，
/// 弧离角越远半径越大，所以往里拖就是变圆。
pub(super) fn radius_delta(dx: i32, dy: i32) -> f32 {
    (dy - dx) as f32 * 0.5
}

/// 命中对象手柄：箭头只有两端点手柄（没有包围框），其余对象为八个控制柄。
/// 「内部整体移动」不在此判定：未填充矩形的内部是空白，按下应当能画新标注；
/// 拖动已有对象由 `interaction` 在对象命中（`hit_object`）后发起（EDT-7）。
pub(in crate::overlay) fn hit_handle(obj: &Object, x: i32, y: i32, ui: Ui) -> Option<ObjHandle> {
    let pick = pick_radius(ui) as f32;
    // 角落自动水印（issue #313）：不提供拖拽 / 旋转 / 缩放手柄，只可点选删除
    if matches!(obj.kind, Kind::CornerWatermark { .. }) {
        return None;
    }
    if let Kind::Arrow { from, to, .. } = &obj.kind {
        for (h, p) in [(ObjHandle::ArrowFrom, from), (ObjHandle::ArrowTo, to)] {
            if (p.x - x as f32).abs() <= pick && (p.y - y as f32).abs() <= pick {
                return Some(h);
            }
        }
        return None;
    }
    // EDT-13 直线：只有头尾两个端点手柄（与箭头一致，不做包围框缩放）
    if let Kind::Line { from, to } = &obj.kind {
        for (h, p) in [(ObjHandle::LineFrom, from), (ObjHandle::LineTo, to)] {
            if (p.x - x as f32).abs() <= pick && (p.y - y as f32).abs() <= pick {
                return Some(h);
            }
        }
        return None;
    }
    let f = frame_of(obj);
    // EDT-23 水印：本地坐标判定——先把鼠标点逆旋转回未旋转的框，再按旋转 / 八向手柄判定。
    // 平铺也提供旋转手柄（改阵列方向），所以这里不再按 tile 分支。
    if let Some(wf) = water_frame(obj) {
        let (hx, hy) = rotate_handle_point(&wf, ui);
        if (hx - x as f32).abs() <= pick && (hy - y as f32).abs() <= pick {
            return Some(ObjHandle::Rotate);
        }
        let local = crate::editor::water::unrotate_about(Point::new(x as f32, y as f32), wf.center, wf.angle);
        for h in [
            ObjHandle::NW,
            ObjHandle::N,
            ObjHandle::NE,
            ObjHandle::W,
            ObjHandle::E,
            ObjHandle::SW,
            ObjHandle::S,
            ObjHandle::SE,
        ] {
            let (px, py) = bounds_handle_point(wf.bounds, h);
            if (px - local.x).abs() <= pick && (py - local.y).abs() <= pick {
                return Some(h);
            }
        }
        return None;
    }
    // 圆角控制柄优先：它离右上角缩放手柄很近，不先判定就永远抢不到
    if let Some((hx, hy)) = radius_handle_point(obj, ui)
        && (hx - x as f32).abs() <= pick
        && (hy - y as f32).abs() <= pick
    {
        return Some(ObjHandle::Radius);
    }
    for h in [
        ObjHandle::NW,
        ObjHandle::N,
        ObjHandle::NE,
        ObjHandle::W,
        ObjHandle::E,
        ObjHandle::SW,
        ObjHandle::S,
        ObjHandle::SE,
    ] {
        let (hx, hy) = handle_point(f, h);
        if (hx - x as f32).abs() <= pick && (hy - y as f32).abs() <= pick {
            return Some(h);
        }
    }
    None
}

/// Shift 移动约束（EDT-7）：锁定到位移较大的轴（水平或垂直）。
pub(super) fn lock_axis(dx: i32, dy: i32) -> (i32, i32) {
    if dx.abs() >= dy.abs() { (dx, 0) } else { (0, dy) }
}

/// 等比缩放（Shift + 角手柄）：按主导轴比例同步另一轴，保持原宽高比。
/// 对边手柄无意义，直接返回普通缩放结果。
pub(super) fn resized_aspect(frame: Bounds, handle: ObjHandle, x: i32, y: i32) -> Bounds {
    if !matches!(handle, ObjHandle::NW | ObjHandle::NE | ObjHandle::SW | ObjHandle::SE) {
        return resized(frame, handle, x, y);
    }
    let new = resized(frame, handle, x, y);
    let (w0, h0) = (frame.x1 - frame.x0, frame.y1 - frame.y0);
    if w0 < 1e-3 || h0 < 1e-3 {
        return new;
    }
    // 取主导轴比例，另一轴按原宽高比跟算（不允许翻转：拖过头时夹住）
    let sx = ((new.x1 - new.x0) / w0).abs();
    let sy = ((new.y1 - new.y0) / h0).abs();
    let s = sx.max(sy);
    let (w, h) = (w0 * s, h0 * s);
    let west = matches!(handle, ObjHandle::NW | ObjHandle::SW);
    let north = matches!(handle, ObjHandle::NW | ObjHandle::NE);
    let (x0, x1) = if west {
        (new.x1 - w, new.x1)
    } else {
        (new.x0, new.x0 + w)
    };
    let (y0, y1) = if north {
        (new.y1 - h, new.y1)
    } else {
        (new.y0, new.y0 + h)
    };
    Bounds { x0, y0, x1, y1 }
}

/// 目标包围盒：把手柄拖到 (x, y) 后的新包围盒（含最小尺寸保护）。
fn resized(frame: Bounds, handle: ObjHandle, x: i32, y: i32) -> Bounds {
    let (mut x0, mut y0, mut x1, mut y1) = (frame.x0, frame.y0, frame.x1, frame.y1);
    let (fx, fy) = (x as f32, y as f32);
    let (west, north) = (
        matches!(handle, ObjHandle::W | ObjHandle::NW | ObjHandle::SW),
        matches!(handle, ObjHandle::N | ObjHandle::NW | ObjHandle::NE),
    );
    let (east, south) = (
        matches!(handle, ObjHandle::E | ObjHandle::NE | ObjHandle::SE),
        matches!(handle, ObjHandle::S | ObjHandle::SW | ObjHandle::SE),
    );
    if west {
        x0 = fx;
    } else if east {
        x1 = fx;
    }
    if north {
        y0 = fy;
    } else if south {
        y1 = fy;
    }
    // 最小尺寸：优先保住被拖动的那条边（拖过头时不让另一条边跟着跑）
    if x1 - x0 < MIN_SIZE {
        if west {
            x0 = x1 - MIN_SIZE;
        } else {
            x1 = x0 + MIN_SIZE;
        }
    }
    if y1 - y0 < MIN_SIZE {
        if north {
            y0 = y1 - MIN_SIZE;
        } else {
            y1 = y0 + MIN_SIZE;
        }
    }
    Bounds { x0, y0, x1, y1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{Kind, Point, Style};

    /// 基准缩放（100% DPI）。
    fn base() -> Ui {
        Ui::from_dpi(96)
    }

    fn rect_obj(a: (f32, f32), b: (f32, f32)) -> Object {
        Object {
            kind: Kind::Rect {
                a: Point::new(a.0, a.1),
                b: Point::new(b.0, b.1),
                radius: 0.0,
                filled: false,
            },
            style: Style::new([255, 0, 0, 255], 2.0),
        }
    }

    fn water_obj(angle: f32, tile: bool) -> Object {
        Object {
            kind: Kind::Watermark {
                a: Point::new(0.0, 0.0),
                b: Point::new(100.0, 50.0),
                angle,
                alpha: 0.4,
                tile,
                content: std::sync::Arc::new(crate::editor::WaterContent::Text {
                    text: std::sync::Arc::from("内测版"),
                    font_family: std::sync::Arc::from("Microsoft YaHei UI"),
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

    /// EDT-23：旋转 90° 后旋转手柄仍能从**旋转后**的位置命中；平铺不提供旋转手柄。
    #[test]
    fn rotated_watermark_rotation_handle_hits() {
        let upright = water_obj(0.0, false);
        let wf = water_frame(&upright).expect("水印应有本地框");
        let (hx, hy) = rotate_handle_point(&wf, base());
        assert!(
            (hy - (wf.bounds.y0 - base().f(crate::editor::water::ROTATE_GRIP_BASE))).abs() < 1.0,
            "未旋转时手柄应在框顶上方：{hx} {hy}"
        );
        assert_eq!(
            hit_handle(&upright, hx as i32, hy as i32, base()),
            Some(ObjHandle::Rotate)
        );

        // 旋转 90°：手柄位置不再在顶边正上方，但仍能命中
        let rotated = water_obj(std::f32::consts::FRAC_PI_2, false);
        let wf90 = water_frame(&rotated).unwrap();
        let (rx, ry) = rotate_handle_point(&wf90, base());
        assert!((rx - hx).abs() > 5.0 || (ry - hy).abs() > 5.0, "手柄应随角度移动");
        assert_eq!(
            hit_handle(&rotated, rx as i32, ry as i32, base()),
            Some(ObjHandle::Rotate)
        );

        // 平铺也提供旋转手柄（改阵列方向），所以同样命中；位置随内容角度转
        let tiled = water_obj(0.0, true);
        let wf_t = water_frame(&tiled).unwrap();
        let (tx, ty) = rotate_handle_point(&wf_t, base());
        assert_eq!(
            hit_handle(&tiled, tx as i32, ty as i32, base()),
            Some(ObjHandle::Rotate)
        );
    }

    /// EDT-23：平铺的**框**始终水平（阵列方向由旋转手柄调）——
    /// 否则用户会拖出一个斜框、手柄也跟着转。
    #[test]
    fn tiled_watermark_frame_stays_horizontal() {
        let tiled = water_obj(0.6, true);
        let wf = water_frame(&tiled).expect("应有本地框");
        assert_eq!(wf.angle, 0.0, "平铺框不应跟随对象角度");
        // 同一对象关掉平铺后框跟着转（单个水印的正常行为）
        let single = water_obj(0.6, false);
        assert!((water_frame(&single).unwrap().angle - 0.6).abs() < 1e-6);
        // 新建平铺的默认角度是 45°
        assert!((crate::editor::water::default_angle(true) - crate::editor::water::TILE_ANGLE).abs() < 1e-6);
    }

    /// EDT-23：八向手柄跟着框一起逆时针旋转 90°（本地顶部 → 世界右侧）。
    #[test]
    fn watermark_handles_follow_rotation() {
        let rotated = water_obj(std::f32::consts::FRAC_PI_2, false);
        let wf = water_frame(&rotated).unwrap();
        let pts = water_handle_points(&wf);
        let n = pts.iter().find(|(h, _)| *h == ObjHandle::N).unwrap().1;
        let e = pts.iter().find(|(h, _)| *h == ObjHandle::E).unwrap().1;
        // 中心 (50, 25)，本地 N(50, 0) 顺时针 90° → (75, 25) = 原本 E 的位置
        assert!(
            (n.0 - 75.0).abs() < 1.0 && (n.1 - 25.0).abs() < 1.0,
            "N 应转到右侧：{n:?}"
        );
        // 本地 E(100, 25) → (50, 75)
        assert!(
            (e.0 - 50.0).abs() < 1.0 && (e.1 - 75.0).abs() < 1.0,
            "E 应转到下方：{e:?}"
        );
    }

    #[test]
    fn handle_hit_matches_corners_and_edges() {
        let obj = rect_obj((50.0, 50.0), (150.0, 100.0));
        let f = frame_of(&obj);
        // 左上角手柄
        assert_eq!(hit_handle(&obj, f.x, f.y, base()), Some(ObjHandle::NW));
        // 右边中点（E）
        assert_eq!(hit_handle(&obj, f.x + f.w, f.y + f.h / 2, base()), Some(ObjHandle::E));
        // 内部不是手柄（未填充矩形的内部要留给新标注）
        assert_eq!(hit_handle(&obj, f.x + f.w / 2, f.y + f.h / 2, base()), None);
        // 远处 → 不命中
        assert_eq!(hit_handle(&obj, f.x - 60, f.y - 60, base()), None);
    }

    /// 圆角控制柄必须优先于右上角缩放手柄命中，否则永远拖不到。
    #[test]
    fn radius_handle_wins_over_corner_handle() {
        let obj = Object {
            kind: Kind::Rect {
                a: Point::new(50.0, 50.0),
                b: Point::new(250.0, 150.0),
                radius: 20.0,
                filled: false,
            },
            style: Style::new([255, 0, 0, 255], 2.0),
        };
        let (hx, hy) = radius_handle_point(&obj, base()).expect("矩形应有圆角控制柄");
        assert_eq!(hit_handle(&obj, hx as i32, hy as i32, base()), Some(ObjHandle::Radius));
        // 右上角本身仍归缩放手柄
        let f = frame_of(&obj);
        assert_eq!(hit_handle(&obj, f.x + f.w, f.y, base()), Some(ObjHandle::NE));
    }

    /// 四边形类（矩形 / 高亮 / 模糊 / 聚光）都有圆角控制柄，箭头与文本没有。
    #[test]
    fn radius_handle_for_all_rect_like() {
        let (a, b) = (Point::new(50.0, 50.0), Point::new(250.0, 150.0));
        for kind in [
            Kind::Rect {
                a,
                b,
                radius: 0.0,
                filled: false,
            },
            Kind::Highlight { a, b, corner: 0.0 },
            Kind::Blur {
                a,
                b,
                radius: 16.0,
                corner: 0.0,
            },
            Kind::Glow { a, b, corner: 0.0 },
        ] {
            let obj = Object {
                kind,
                style: Style::new([255, 255, 0, 255], 2.0),
            };
            assert!(radius_handle_point(&obj, base()).is_some(), "{obj:?} 应有圆角控制柄");
        }
        // 箭头与文本无圆角
        let arrow = Object {
            kind: Kind::arrow(Point::new(0.0, 0.0), Point::new(50.0, 50.0)),
            style: Style::new([255, 0, 0, 255], 2.0),
        };
        assert!(radius_handle_point(&arrow, base()).is_none(), "箭头不应有圆角控制柄");
    }

    /// 小对象上圆角控制柄要按比例内缩，不能跑出包围框。
    #[test]
    fn radius_handle_stays_inside_small_frame() {
        let obj = rect_obj((0.0, 0.0), (20.0, 16.0));
        let (hx, hy) = radius_handle_point(&obj, base()).expect("矩形应有圆角控制柄");
        let f = frame_of(&obj);
        assert!(hx > f.x as f32 && hx < (f.x + f.w) as f32, "横向越界：{hx} 不在 {f:?}");
        assert!(hy > f.y as f32 && hy < (f.y + f.h) as f32, "纵向越界：{hy} 不在 {f:?}");
    }

    /// 半径越大控制柄越靠里（贴着圆弧走），但始终在包围框内。
    #[test]
    fn radius_handle_moves_inward_as_radius_grows() {
        let mut obj = rect_obj((0.0, 0.0), (400.0, 200.0));
        let small = radius_handle_point(&obj, base()).expect("应有控制柄");
        obj.kind.set_corner(90.0);
        let big = radius_handle_point(&obj, base()).expect("应有控制柄");
        assert!(
            big.0 < small.0 && big.1 > small.1,
            "半径变大后应向左下内移：{small:?} → {big:?}"
        );
    }

    /// 拖拽方向：朝矩形中心（左下）拖增大半径，朝角（右上）拖减小。
    #[test]
    fn radius_drag_direction_matches_arc_metaphor() {
        // 向左下 = 往中心方向 = 变大
        assert!(radius_delta(-10, 10) > 0.0);
        // 向右上 = 往角方向 = 变小
        assert!(radius_delta(10, -10) < 0.0);
        // 原地不动 = 不变
        assert_eq!(radius_delta(0, 0), 0.0);
    }

    /// 高 DPI 下命中半径放大：原本勉强能点到的手柄在 4K 上更好点（CAP-5）。
    #[test]
    fn handle_hit_radius_scales_with_dpi() {
        let obj = rect_obj((50.0, 50.0), (250.0, 150.0));
        let f = frame_of(&obj);
        // 距左上角 10px：100% 下超出 6px 命中半径，200% 下在 12px 内
        let (x, y) = (f.x - 10, f.y - 10);
        assert_eq!(hit_handle(&obj, x, y, base()), None);
        assert_eq!(hit_handle(&obj, x, y, Ui::from_dpi(192)), Some(ObjHandle::NW));
    }

    #[test]
    fn shift_locks_move_to_dominant_axis() {
        assert_eq!(lock_axis(30, 4), (30, 0), "水平位移大→锁水平");
        assert_eq!(lock_axis(4, -30), (0, -30), "垂直位移大→锁垂直");
        assert_eq!(lock_axis(0, 0), (0, 0));
    }

    #[test]
    fn shift_resize_keeps_aspect_ratio_on_corners() {
        let f = Bounds {
            x0: 0.0,
            y0: 0.0,
            x1: 100.0,
            y1: 50.0,
        }; // 2:1
        // 拖 SE 到 (200,60)：宽高比仍为 2:1，不动角 (0,0) 不变
        let n = resized_aspect(f, ObjHandle::SE, 200, 60);
        let (w, h) = (n.x1 - n.x0, n.y1 - n.y0);
        assert!((w / h - 2.0).abs() < 0.01, "实际 {w}×{h}");
        assert_eq!((n.x0, n.y0), (0.0, 0.0));
        // 拖 NW：不动角为 SE
        let n = resized_aspect(f, ObjHandle::NW, -100, -25);
        let (w, h) = (n.x1 - n.x0, n.y1 - n.y0);
        assert!((w / h - 2.0).abs() < 0.01, "实际 {w}×{h}");
        assert_eq!((n.x1, n.y1), (100.0, 50.0));
    }

    #[test]
    fn shift_resize_ignores_edge_handles() {
        let f = Bounds {
            x0: 0.0,
            y0: 0.0,
            x1: 100.0,
            y1: 50.0,
        };
        assert_eq!(
            resized_aspect(f, ObjHandle::E, 200, 0),
            resized(f, ObjHandle::E, 200, 0),
            "边手柄不做等比"
        );
    }

    #[test]
    fn arrow_handles_are_endpoints_only() {
        let arrow = Object {
            kind: Kind::arrow(Point::new(40.0, 200.0), Point::new(200.0, 60.0)),
            style: Style::new([255, 0, 0, 255], 4.0),
        };
        // 头尾端点命中
        assert_eq!(hit_handle(&arrow, 40, 200, base()), Some(ObjHandle::ArrowFrom));
        assert_eq!(hit_handle(&arrow, 200, 60, base()), Some(ObjHandle::ArrowTo));
        // 包围框角上不应有手柄（箭头不画包围框）
        let f = frame_of(&arrow);
        assert_eq!(hit_handle(&arrow, f.x, f.y, base()), None, "箭头不应有包围框手柄");
    }

    /// EDT-13 直线：只有头尾两个端点手柄（不是八向包围框手柄）。
    #[test]
    fn line_handles_are_endpoints_only() {
        let line = Object {
            kind: Kind::Line {
                from: Point::new(40.0, 200.0),
                to: Point::new(200.0, 60.0),
            },
            style: Style::new([255, 0, 0, 255], 4.0),
        };
        // 头尾端点命中
        assert_eq!(hit_handle(&line, 40, 200, base()), Some(ObjHandle::LineFrom));
        assert_eq!(hit_handle(&line, 200, 60, base()), Some(ObjHandle::LineTo));
        // 包围框角上不应有手柄（直线不画包围框）
        let f = frame_of(&line);
        assert_eq!(hit_handle(&line, f.x, f.y, base()), None, "直线不应有包围框手柄");
        // 中间位置也不是手柄
        assert_eq!(
            hit_handle(&line, (40 + 200) / 2, (200 + 60) / 2, base()),
            None,
            "直线中段不应有手柄"
        );
    }

    #[test]
    fn resize_east_edge_keeps_opposite_side() {
        let f = Bounds {
            x0: 10.0,
            y0: 20.0,
            x1: 110.0,
            y1: 70.0,
        };
        let n = resized(f, ObjHandle::E, 200, 0);
        assert_eq!((n.x0, n.y0), (10.0, 20.0), "西边/上下不应动");
        assert_eq!((n.x1, n.y1), (200.0, 70.0));
    }

    #[test]
    fn resize_has_min_size_when_dragged_past() {
        let f = Bounds {
            x0: 10.0,
            y0: 20.0,
            x1: 110.0,
            y1: 70.0,
        };
        // 把东边拖到西边左侧：应保住西边，宽度不小于 MIN_SIZE
        let n = resized(f, ObjHandle::E, -50, 0);
        assert_eq!(n.x0, 10.0);
        assert!(n.x1 - n.x0 >= MIN_SIZE, "实际 {n:?}");
        // 把西边拖到东边右侧：应保住东边
        let n = resized(f, ObjHandle::W, 300, 0);
        assert_eq!(n.x1, 110.0);
        assert!(n.x1 - n.x0 >= MIN_SIZE, "实际 {n:?}");
    }

    #[test]
    fn corner_resize_moves_both_axes() {
        let f = Bounds {
            x0: 0.0,
            y0: 0.0,
            x1: 100.0,
            y1: 50.0,
        };
        let n = resized(f, ObjHandle::NW, 20, 10);
        assert_eq!((n.x0, n.y0), (20.0, 10.0));
        assert_eq!((n.x1, n.y1), (100.0, 50.0));
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! 对象模型单测：撤销栈、命中、包围盒与几何约束。

use super::*;
use std::sync::Arc;

fn rect(a: (f32, f32), b: (f32, f32)) -> Object {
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

fn arrow(a: (f32, f32), b: (f32, f32)) -> Object {
    Object {
        kind: Kind::arrow(Point::new(a.0, a.1), Point::new(b.0, b.1)),
        style: Style::new([255, 0, 0, 255], 2.0),
    }
}

#[test]
fn add_undo_redo_roundtrip() {
    let mut doc = Document::new();
    doc.begin();
    doc.push(rect((0.0, 0.0), (10.0, 10.0)));
    doc.commit(true);

    assert_eq!(doc.objects().len(), 1);
    assert!(doc.can_undo());

    assert!(doc.undo());
    assert!(doc.objects().is_empty());
    assert!(doc.can_redo());

    assert!(doc.redo());
    assert_eq!(doc.objects().len(), 1);
}

#[test]
fn commit_false_keeps_history_clean() {
    let mut doc = Document::new();
    doc.begin();
    doc.push(rect((0.0, 0.0), (1.0, 1.0)));
    doc.commit(false); // 误触，丢弃

    assert!(!doc.can_undo());
    assert_eq!(doc.objects().len(), 1);
}

#[test]
fn new_edit_clears_redo() {
    let mut doc = Document::new();
    doc.begin();
    doc.push(rect((0.0, 0.0), (5.0, 5.0)));
    doc.commit(true);
    doc.undo();
    assert!(doc.can_redo());

    doc.begin();
    doc.push(arrow((0.0, 0.0), (9.0, 9.0)));
    doc.commit(true);
    assert!(!doc.can_redo());

    assert!(doc.undo());
    assert!(doc.objects().is_empty());
    assert!(doc.redo());
    assert!(matches!(&doc.objects()[0].kind, Kind::Arrow { .. }));
}

#[test]
fn undoing_past_empty_is_noop() {
    let mut doc = Document::new();
    assert!(!doc.undo());
    assert!(!doc.redo());
}

#[test]
fn history_is_bounded() {
    let mut doc = Document::new();
    for i in 0..(MAX_HISTORY + 20) {
        doc.begin();
        doc.push(rect((i as f32, 0.0), (i as f32 + 1.0, 1.0)));
        doc.commit(true);
    }
    let mut pops = 0;
    while doc.undo() {
        pops += 1;
    }
    assert!(pops <= MAX_HISTORY);
}

#[test]
fn bounds_include_stroke_and_arrow_head() {
    let thin = rect((10.0, 20.0), (30.0, 40.0));
    let b = thin.bounds();
    assert!(b.x0 < 10.0 && b.y0 < 20.0 && b.x1 > 30.0 && b.y1 > 40.0);

    // 水平箭头：头部沿 x 方向外扩
    let a = arrow((0.0, 0.0), (100.0, 0.0));
    let ab = a.bounds();
    assert!(ab.x1 > 100.0, "箭头头部应超出尖端：{ab:?}");
    assert!(ab.x0 <= 0.0);
}

#[test]
fn new_arrow_is_straight_with_third_point_handles() {
    let a = arrow((0.0, 0.0), (90.0, 0.0));
    let [c1, c2] = a.kind.control_points().unwrap();
    assert!(
        (c1.x - 30.0).abs() < 1e-3 && (c2.x - 60.0).abs() < 1e-3,
        "控制柄应在 1/3、2/3 处"
    );
    // 直线：中点在两点连线上
    let mid = point_at(Point::new(0.0, 0.0), c1, c2, Point::new(90.0, 0.0), 0.5);
    assert!((mid.x - 45.0).abs() < 0.01 && mid.y.abs() < 0.01);
}

#[test]
fn control_drag_bends_then_reset_restores_straight() {
    let mut obj = arrow((0.0, 0.0), (90.0, 0.0));
    obj.kind.set_control(0, Point::new(30.0, 60.0));
    let [c1, _] = obj.kind.control_points().unwrap();
    assert_eq!(c1, Point::new(30.0, 60.0));
    // 弯曲后包围盒应向上扩张
    assert!(obj.bounds().y1 > 40.0);

    obj.kind.reset_curve();
    let [c1, c2] = obj.kind.control_points().unwrap();
    assert!((c1.x - 30.0).abs() < 1e-3 && c1.y.abs() < 1e-3);
    assert!((c2.x - 60.0).abs() < 1e-3 && c2.y.abs() < 1e-3);
}

#[test]
fn hit_test_rect_and_arrow() {
    let r = rect((10.0, 10.0), (60.0, 60.0));
    assert!(r.hit(Point::new(10.0, 30.0), 3.0), "左边框应命中");
    assert!(!r.hit(Point::new(35.0, 35.0), 3.0), "未填充矩形内部不命中");

    let filled = Object {
        kind: Kind::Rect {
            a: Point::new(10.0, 10.0),
            b: Point::new(60.0, 60.0),
            radius: 0.0,
            filled: true,
        },
        style: Style::new([0, 0, 0, 255], 2.0),
    };
    assert!(filled.hit(Point::new(35.0, 35.0), 3.0), "填充矩形内部应命中");

    // 弯曲箭头：曲线经过 (45, 45) 附近，而非直线中点
    let mut a = arrow((0.0, 0.0), (90.0, 0.0));
    a.kind.set_control(0, Point::new(0.0, 60.0));
    a.kind.set_control(1, Point::new(90.0, 60.0));
    let on_curve = point_at(
        Point::new(0.0, 0.0),
        Point::new(0.0, 60.0),
        Point::new(90.0, 60.0),
        Point::new(90.0, 0.0),
        0.5,
    );
    assert!(a.hit(on_curve, 3.0), "曲线上的点应命中：{on_curve:?}");
    assert!(!a.hit(Point::new(45.0, 0.0), 3.0), "直线位置不应命中弯曲箭头");
}

#[test]
fn text_object_hit_and_bounds_with_measure_cache() {
    let mut obj = Object {
        kind: Kind::Text {
            pos: Point::new(100.0, 50.0),
            text: std::sync::Arc::from("测试"),
            font_size: 24.0,
            font_family: std::sync::Arc::from(DEFAULT_FONT_FAMILY),
            bold: false,
            italic: false,
            stroke: false,
            wrap: None,
            size: (48.0, 33.0), // 渲染层测量后的缓存
        },
        style: Style::new([255, 255, 255, 255], 2.0),
    };
    assert!(obj.hit(Point::new(110.0, 60.0), 3.0), "文字矩形内应命中");
    assert!(!obj.hit(Point::new(200.0, 90.0), 3.0), "文字矩形外不命中");

    let b = obj.bounds();
    assert!(
        b.x0 < 100.0 && b.y0 < 50.0 && b.x1 > 148.0 && b.y1 > 83.0,
        "包围盒应含文字范围与内边距：{b:?}"
    );
    assert!(obj.kind.control_points().is_none(), "文本无控制柄");

    // 对象保持 Copy 语义（Arc 引用计数，快照克隆不拷贝字符串内容）
    let clone = obj.clone();
    assert_eq!(obj, clone, "文本对象应可 Copy");

    // 编辑文本后尺寸缓存由调用方重测
    obj.kind = Kind::Text {
        pos: Point::new(100.0, 50.0),
        text: std::sync::Arc::from("测试"),
        font_size: 32.0,
        font_family: std::sync::Arc::from(DEFAULT_FONT_FAMILY),
        bold: true,
        italic: false,
        stroke: false,
        wrap: None,
        size: (64.0, 44.0),
    };
    let b2 = obj.bounds();
    assert!(b2.x1 > b.x1, "字号变大后包围盒应变大");
    assert!(obj.hit(Point::new(120.0, 70.0), 3.0));
}

/// EDT-23：旋转后的水印按**逆旋转**命中——旋转后 AABB 里的空白角落不算命中。
#[test]
fn rotated_watermark_hit_uses_local_rect() {
    let obj = Object {
        kind: Kind::Watermark {
            a: Point::new(0.0, 0.0),
            b: Point::new(100.0, 100.0),
            angle: std::f32::consts::FRAC_PI_4,
            alpha: 0.4,
            tile: false,
            content: std::sync::Arc::new(WaterContent::Text {
                text: std::sync::Arc::from("内测版"),
                font_family: std::sync::Arc::from(DEFAULT_FONT_FAMILY),
                bold: false,
                italic: false,
            }),
            tune: crate::editor::water::DEFAULT_TUNE,
            gap: crate::editor::water::TILE_GAP,
            shift: Point::new(0.0, 0.0),
        },
        style: Style::new([255, 0, 0, 255], 2.0),
    };
    // 中心：一定命中
    assert!(obj.hit(Point::new(50.0, 50.0), 0.0));
    // 本地 (95, 50) 旋转 45° 后的位置：仍在框内
    assert!(obj.hit(Point::new(81.8, 81.8), 0.0));
    // 旋转后 AABB 的角落：框外（逆旋转会落到 (50, -49)）
    assert!(!obj.hit(Point::new(-20.0, -20.0), 0.0), "AABB 角落不应命中");
}

#[test]
fn tool_all_includes_text() {
    assert!(Tool::ALL.contains(&Tool::Text));
    assert!(Tool::ALL.contains(&Tool::Glow));
    assert!(Tool::ALL.contains(&Tool::Number));
    assert!(Tool::ALL.contains(&Tool::Line));
    assert!(Tool::ALL.contains(&Tool::Ellipse));
    assert!(Tool::ALL.contains(&Tool::Freehand));
    assert!(Tool::ALL.contains(&Tool::Watermark));
    assert_eq!(Tool::ALL.len(), 11);
}

/// `settings::last_tool` 把 `Tool as u8` 当 `Tool::ALL` 的下标用（见 ADR 0030），
/// 因此「枚举声明顺序 == `ALL` 顺序」是隐含契约：以后无论重排枚举还是重排工具栏，
/// 这条断言会立即报错，而不是默默把用户上次的工具还原成别的。
#[test]
fn tool_discriminant_matches_all_index() {
    for (i, t) in Tool::ALL.iter().enumerate() {
        assert_eq!(
            *t as usize, i,
            "{t:?} 的判别值应与 Tool::ALL 下标一致（settings::last_tool 依赖）"
        );
    }
}

fn number(center: (f32, f32), tip: (f32, f32), n: u32) -> Object {
    Object {
        kind: Kind::Number {
            center: Point::new(center.0, center.1),
            tip: Point::new(tip.0, tip.1),
            mark: Badge::Num(n),
            font_size: 20.0,
            radius: 14.0,
        },
        style: Style::new([255, 0, 0, 255], 3.0),
    }
}

#[test]
fn number_bounds_cover_badge_and_arrow() {
    // 只有徽标（tip 重合）：包围盒应覆盖圆心 ± 半径
    let badge = number((100.0, 100.0), (100.0, 100.0), 1);
    let b = badge.bounds();
    assert!(b.x0 < 100.0 - 14.0 && b.x1 > 100.0 + 14.0, "应包住徽标圆：{b:?}");
    assert!(b.y0 < 100.0 - 14.0 && b.y1 > 100.0 + 14.0);
    // 带引线：包围盒应延伸到尖端之外（箭头头部随线宽外扩）
    let arrow = number((100.0, 100.0), (300.0, 100.0), 1);
    assert!(arrow.bounds().x1 > 300.0, "引线箭头应超出尖端：{:?}", arrow.bounds());
}

#[test]
fn number_hit_badge_and_leader() {
    let obj = number((50.0, 50.0), (200.0, 50.0), 1);
    assert!(obj.hit(Point::new(50.0, 50.0), 2.0), "徽标圆心应命中");
    assert!(obj.hit(Point::new(50.0 + 12.0, 50.0), 2.0), "徽标圆内应命中");
    assert!(obj.hit(Point::new(150.0, 50.0), 2.0), "引线线段上应命中");
    assert!(!obj.hit(Point::new(150.0, 120.0), 2.0), "引线外不应命中");
}

#[test]
fn number_arrow_start_sits_on_badge_edge() {
    let start = number_arrow_start(Point::new(0.0, 0.0), Point::new(100.0, 0.0), 10.0);
    assert!((start.x - 10.0).abs() < 1e-3 && start.y.abs() < 1e-3, "{start:?}");
    // 未拖动（tip 重合）：返回圆心，不产生 NaN
    assert_eq!(
        number_arrow_start(Point::new(5.0, 6.0), Point::new(5.0, 6.0), 10.0),
        Point::new(5.0, 6.0)
    );
}

#[test]
fn next_number_takes_max_plus_one() {
    assert_eq!(next_number(&[]), 1, "空文档从 1 开始");
    // 中间删掉一个（1、3）也不重排：新号取最大值 +1
    let objs = vec![number((0.0, 0.0), (0.0, 0.0), 1), number((0.0, 0.0), (0.0, 0.0), 3)];
    assert_eq!(next_number(&objs), 4);
}

#[test]
fn area_objects_hit_and_bounds() {
    let hl = Object {
        kind: Kind::Highlight {
            a: Point::new(10.0, 10.0),
            b: Point::new(50.0, 40.0),
            corner: 0.0,
        },
        style: Style::new([255, 240, 0, 255], 2.0),
    };
    assert!(hl.hit(Point::new(30.0, 25.0), 3.0), "高亮内部应命中");
    assert!(!hl.hit(Point::new(60.0, 25.0), 3.0), "高亮外部不应命中");
    let b = hl.bounds();
    assert!(b.x0 <= 10.0 && b.x1 >= 50.0 && b.y0 <= 10.0 && b.y1 >= 40.0);

    let blur = Object {
        kind: Kind::Blur {
            a: Point::new(1.0, 2.0),
            b: Point::new(11.0, 22.0),
            radius: 16.0,
            corner: 0.0,
        },
        style: Style::new([0, 0, 0, 255], 2.0),
    };
    assert!(blur.hit(Point::new(5.0, 10.0), 3.0), "模糊内部应命中");
    assert!(!blur.hit(Point::new(30.0, 30.0), 3.0), "模糊外部不应命中");
    assert!(blur.kind.control_points().is_none(), "区域类无控制柄");
    assert!(Tool::ALL.contains(&Tool::Highlight) && Tool::ALL.contains(&Tool::Blur));
}

/// EDT-13 直线：点到线段距离命中；包围盒含线宽余量；无控制柄 / 圆角。
#[test]
fn line_hit_bounds_and_no_handles() {
    let line = Object {
        kind: Kind::Line {
            from: Point::new(10.0, 10.0),
            to: Point::new(110.0, 10.0),
        },
        style: Style::new([255, 0, 0, 255], 4.0),
    };
    assert!(line.hit(Point::new(60.0, 12.0), 3.0), "线身上应命中");
    assert!(!line.hit(Point::new(60.0, 40.0), 3.0), "离线身较远不应命中");
    assert!(!line.hit(Point::new(10.0, 40.0), 3.0), "线段之外不应命中");
    let b = line.bounds();
    assert!(b.x0 < 10.0 && b.x1 > 110.0, "包围盒应含线宽余量：{b:?}");
    assert!(line.kind.control_points().is_none(), "直线无控制柄");
    assert!(line.kind.corner().is_none(), "直线无圆角");
}

/// EDT-14 椭圆：描边命中轮廓、内部不命中；填充后内部命中；Shift 正圆外接正方形。
#[test]
fn ellipse_hit_stroke_and_fill() {
    let stroke = Object {
        kind: Kind::Ellipse {
            a: Point::new(0.0, 0.0),
            b: Point::new(200.0, 100.0),
            filled: false,
        },
        style: Style::new([0, 0, 255, 255], 2.0),
    };
    // 右端点 (200,50) 在轮廓上
    assert!(stroke.hit(Point::new(200.0, 50.0), 4.0), "轮廓右端应命中");
    // 中心 (100,50) 不在轮廓上
    assert!(!stroke.hit(Point::new(100.0, 50.0), 4.0), "未填充椭圆内部不命中");
    let b = stroke.bounds();
    assert!(b.x0 <= 0.0 && b.x1 >= 200.0 && b.y0 <= 0.0 && b.y1 >= 100.0, "{b:?}");

    let filled = Object {
        kind: Kind::Ellipse {
            a: Point::new(0.0, 0.0),
            b: Point::new(200.0, 100.0),
            filled: true,
        },
        style: Style::new([0, 0, 255, 255], 2.0),
    };
    assert!(filled.hit(Point::new(100.0, 50.0), 4.0), "填充椭圆内部应命中");
    // 外接矩形角上（椭圆外）仍不命中
    assert!(!filled.hit(Point::new(2.0, 2.0), 2.0), "外接矩形角不在椭圆内");
    assert!(stroke.kind.corner().is_none(), "椭圆无圆角手柄");
}

/// EDT-15 手绘：折线命中；包围盒覆盖全点列；remap 按包围盒映射所有点。
#[test]
fn freehand_hit_bounds_and_remap() {
    let mut obj = Object {
        kind: Kind::Freehand {
            pts: Arc::new(vec![
                Point::new(10.0, 10.0),
                Point::new(60.0, 40.0),
                Point::new(110.0, 10.0),
            ]),
        },
        style: Style::new([0, 0, 0, 255], 2.0),
    };
    assert!(obj.hit(Point::new(60.0, 40.0), 3.0), "顶点应命中");
    assert!(obj.hit(Point::new(35.0, 25.0), 3.0), "线段中点应命中");
    assert!(!obj.hit(Point::new(60.0, 90.0), 3.0), "远处不应命中");
    let b = obj.bounds();
    assert!(b.x0 < 10.0 && b.x1 > 110.0 && b.y0 < 10.0 && b.y1 > 40.0, "{b:?}");

    // 平移所有点
    obj.kind.translate(5.0, -5.0);
    let Kind::Freehand { pts } = &obj.kind else {
        panic!("应仍是手绘")
    };
    assert_eq!(pts[0], Point::new(15.0, 5.0));

    // 按包围盒放大一倍：首点相对位置不变、跨度翻倍
    let from = obj.bounds();
    let to = Bounds {
        x0: from.x0,
        x1: from.x0 + (from.x1 - from.x0) * 2.0,
        y0: from.y0,
        y1: from.y0 + (from.y1 - from.y0) * 2.0,
    };
    obj.kind.remap(from, to);
    let Kind::Freehand { pts } = &obj.kind else {
        panic!("应仍是手绘")
    };
    let span = pts.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max)
        - pts.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
    assert!(span > 150.0, "映射后水平跨度应明显变大：{span}");
    assert!(obj.kind.corner().is_none(), "手绘无圆角手柄");
}

/// EDT-15：点列 `Arc` 共享——`Document::begin` 的整份快照不得因后续编辑被污染，
/// 同时未编辑时快照之间共享同一份点列（内存不随笔画长度 × 历史层数膨胀）。
#[test]
fn freehand_points_share_history_payload() {
    let mut obj = Object {
        kind: Kind::Freehand {
            pts: Arc::new(vec![Point::new(0.0, 0.0), Point::new(10.0, 0.0)]),
        },
        style: Style::new([0, 0, 0, 255], 2.0),
    };
    let snapshot = obj.clone();
    let (Kind::Freehand { pts }, Kind::Freehand { pts: snap }) = (&obj.kind, &snapshot.kind) else {
        panic!("应仍是手绘")
    };
    assert!(Arc::ptr_eq(pts, snap), "未编辑时应共享同一份点列");
    let (first_before, len_before) = (snap[0], snap.len());

    obj.kind.translate(5.0, 5.0);
    let Kind::Freehand { pts } = &obj.kind else {
        panic!("应仍是手绘")
    };
    assert!(!Arc::ptr_eq(pts, snap), "编辑后应各自持有一份（写时拷贝）");
    assert_eq!((snap[0], snap.len()), (first_before, len_before), "历史快照不应被污染");
    assert_eq!(pts[0], Point::new(5.0, 5.0), "新对象应已平移");
}

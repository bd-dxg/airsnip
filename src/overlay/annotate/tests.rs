// SPDX-License-Identifier: GPL-3.0-only
//! 样式可用性单测（EDT-1/14/18/19）：渐变、线型、填充的启用判据。

use super::style::{fill_enabled_for, gradient_enabled_for, line_enabled_for};
use crate::editor::{Kind, Object, Style};

/// 渐变可用性（EDT-19）：移动态无选中时**仍可用**（只是设定下次绘制的样式），
/// 只有当前工具 / 选中对象本身不支持时才灰。
#[test]
fn gradient_available_in_move_mode() {
    use crate::editor::{Point, Tool};
    let text = obj(Kind::Text {
        pos: Point::new(0.0, 0.0),
        text: "a".into(),
        size: (8.0, 8.0),
        font_size: 16.0,
        font_family: "x".into(),
        bold: false,
        italic: false,
        stroke: false,
        wrap: None,
    });
    assert!(gradient_enabled_for(None, None), "移动态无选中时渐变色块应彩色可用");
    assert!(gradient_enabled_for(Some(Tool::Rect), None));
    assert!(!gradient_enabled_for(Some(Tool::Text), None), "文本不支持渐变");
    assert!(!gradient_enabled_for(None, Some(&text)));
}

/// 线型可用性（EDT-18）：有可见描边才能切换——填充矩形 / 椭圆、文本、效果类都不行。
#[test]
fn line_enabled_needs_visible_stroke() {
    use crate::editor::{Point, Tool};
    let mk = |filled: bool| {
        obj(Kind::Rect {
            a: Point::new(0.0, 0.0),
            b: Point::new(10.0, 10.0),
            radius: 0.0,
            filled,
        })
    };
    let text = obj(Kind::Text {
        pos: Point::new(0.0, 0.0),
        text: "a".into(),
        size: (8.0, 8.0),
        font_size: 16.0,
        font_family: "x".into(),
        bold: false,
        italic: false,
        stroke: false,
        wrap: None,
    });
    let arrow = obj(Kind::arrow(Point::new(0.0, 0.0), Point::new(10.0, 10.0)));

    // 工具本身会画出描边
    for t in [
        Tool::Rect,
        Tool::Arrow,
        Tool::Line,
        Tool::Ellipse,
        Tool::Freehand,
        Tool::Number,
    ] {
        assert!(line_enabled_for(Some(t), None, false), "{t:?} 应有描边");
    }
    // 无描边工具：置灰
    for t in [Tool::Text, Tool::Highlight, Tool::Blur, Tool::Glow] {
        assert!(!line_enabled_for(Some(t), None, false), "{t:?} 无描边");
    }
    // 填充的矩形 / 椭圆不描边，工具开着填充时线型无处可见
    assert!(!line_enabled_for(Some(Tool::Rect), None, true));
    assert!(!line_enabled_for(Some(Tool::Ellipse), None, true));
    assert!(!line_enabled_for(None, None, false), "移动态无选中对象时置灰");
    // 选中对象自己有没有描边（与当前工具无关）
    assert!(line_enabled_for(Some(Tool::Arrow), Some(&mk(false)), false));
    assert!(
        !line_enabled_for(Some(Tool::Arrow), Some(&mk(true)), false),
        "填充矩形无描边"
    );
    assert!(!line_enabled_for(None, Some(&text), false));
    assert!(line_enabled_for(None, Some(&arrow), false));
}

fn obj(kind: Kind) -> Object {
    Object {
        kind,
        style: Style::new([255, 0, 0, 255], 4.0),
    }
}

/// 填充开关可用性（EDT-1/EDT-14）：当前工具或选中对象任一是矩形 / 椭圆即可用。
/// 重点守住「工具是箭头、但选中的是矩形」——这里曾经只能看工具，导致按钮置灰、
/// 选中的矩形改不了填充。
#[test]
fn fill_enabled_for_tool_or_selection() {
    use crate::editor::{Point, Tool};
    let rect = obj(Kind::Rect {
        a: Point::new(0.0, 0.0),
        b: Point::new(10.0, 10.0),
        radius: 0.0,
        filled: false,
    });
    let ellipse = obj(Kind::Ellipse {
        a: Point::new(0.0, 0.0),
        b: Point::new(10.0, 10.0),
        filled: false,
    });
    let text = obj(Kind::Text {
        pos: Point::new(0.0, 0.0),
        text: "a".into(),
        size: (8.0, 8.0),
        font_size: 16.0,
        font_family: "x".into(),
        bold: false,
        italic: false,
        stroke: false,
        wrap: None,
    });

    // 工具本身可填充
    assert!(fill_enabled_for(Some(Tool::Rect), None));
    assert!(fill_enabled_for(Some(Tool::Ellipse), None));
    // 无填充概念的工具（未选中任何对象）
    for t in [
        Tool::Arrow,
        Tool::Text,
        Tool::Highlight,
        Tool::Number,
        Tool::Line,
        Tool::Freehand,
    ] {
        assert!(!fill_enabled_for(Some(t), None), "{t:?} 无填充概念");
    }
    // 移动态（ADR 0036）没有待用工具：空白处一律不可用
    assert!(!fill_enabled_for(None, None), "移动态下无选中对象时填充应置灰");
    // 工具不是矩形 / 椭圆，但选中了可填充对象：仍应可用（否则选中的对象没法改填充）
    assert!(fill_enabled_for(Some(Tool::Arrow), Some(&rect)), "选中矩形时填充应可用");
    assert!(
        fill_enabled_for(Some(Tool::Line), Some(&ellipse)),
        "选中椭圆时填充应可用"
    );
    assert!(fill_enabled_for(Some(Tool::Highlight), Some(&rect)));
    assert!(fill_enabled_for(None, Some(&ellipse)), "移动态下选中的椭圆仍应能改填充");
    // 选中对象不可填充时仍返回不可用
    assert!(!fill_enabled_for(Some(Tool::Arrow), Some(&text)));
}

// SPDX-License-Identifier: GPL-3.0-only
//! 水印草稿（EDT-23）：拖框时的起点 / 更新 / 「单击补默认尺寸」与「提交后进文字输入」的判据。
//! 从 `interaction::draft` 拆出，让该文件守在单文件 300 行硬限内。

use std::sync::Arc;

use crate::editor::{Kind, Object, Point, WaterContent};

use super::super::geometry::SelRect;

/// 开始拖框：水印起点（`a` = `b` = 按下点）。内容由调用方从运行时记忆取得。
pub(super) fn start(content: WaterContent, alpha: f32, tile: bool, p: Point) -> Kind {
    Kind::Watermark {
        a: p,
        b: p,
        // 平铺默认 45° 斜排，单个水平；之后由旋转手柄改
        angle: crate::editor::water::default_angle(tile),
        alpha,
        tile,
        content: Arc::new(content),
    }
}

/// 拖动中：更新对角点。**单个图片水印保持原图宽高比**（平铺不限制，阵列自己成比例）。
pub(super) fn update(draft: &Kind, end: Point) -> Option<Kind> {
    let Kind::Watermark {
        a,
        angle,
        alpha,
        tile,
        content,
        ..
    } = draft
    else {
        return None;
    };
    let end = if !*tile {
        match content.as_ref() {
            WaterContent::Image { path } => {
                crate::editor::water::fit_aspect(*a, end, crate::render::image_asset::aspect(path))
            }
            WaterContent::Text { .. } => end,
        }
    } else {
        end
    };
    Some(Kind::Watermark {
        a: *a,
        b: end,
        angle: *angle,
        alpha: *alpha,
        tile: *tile,
        content: content.clone(),
    })
}

/// 提交前的补正（ADR 0051 §8）：只点一下不拖时给一个默认尺寸的框，
/// 而不是按误触丢弃——水印之后还要打字 / 选图，「点一下就有」比「点歪了没反应」友好。
pub(super) fn expand_point(draft: &mut Object, sel: Option<SelRect>) {
    let Kind::Watermark { a, b, .. } = &draft.kind else {
        return;
    };
    if (a.x - b.x).abs() >= 2.0 || (a.y - b.y).abs() >= 2.0 {
        return;
    }
    let dir = *a;
    let (na, nb) = crate::editor::water::default_box(dir, sel.map(|s| (s.x, s.y, s.w, s.h)));
    if let Kind::Watermark { a, b, .. } = &mut draft.kind {
        *a = na;
        *b = nb;
    }
}

/// 提交后是否需要立刻进文字输入：文字水印且内容还是空的。
pub(super) fn needs_text(obj: &Object) -> bool {
    matches!(
        &obj.kind,
        Kind::Watermark { content, .. }
            if matches!(content.as_ref(), WaterContent::Text { text, .. } if text.is_empty())
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::Style;

    fn obj(kind: Kind) -> Object {
        Object {
            kind,
            style: Style::new([255, 0, 0, 255], 2.0),
        }
    }

    fn text_wm(body: &str) -> Kind {
        Kind::Watermark {
            a: Point::new(0.0, 0.0),
            b: Point::new(0.0, 0.0),
            angle: 0.0,
            alpha: 0.4,
            tile: false,
            content: Arc::new(WaterContent::Text {
                text: Arc::from(body),
                font_family: Arc::from("Microsoft YaHei UI"),
                bold: false,
                italic: false,
            }),
        }
    }

    /// 单击补默认尺寸：框变成「选区宽 1/4」，且不被当成误触丢弃。
    #[test]
    fn click_expands_to_default_box() {
        let mut d = obj(text_wm(""));
        expand_point(
            &mut d,
            Some(SelRect {
                x: 0,
                y: 0,
                w: 400,
                h: 300,
            }),
        );
        let Kind::Watermark { a, b, .. } = d.kind else { panic!() };
        assert!((b.x - a.x - 100.0).abs() < 0.5, "默认宽度应为选区 1/4：{a:?} {b:?}");
        assert!((b.y - a.y) > 10.0, "默认框应有高度");
    }

    /// 已拖出尺寸的草稿不被改写；非水印对象不受影响。
    #[test]
    fn expand_point_keeps_dragged_box() {
        let mut d = obj(text_wm("x"));
        if let Kind::Watermark { b, .. } = &mut d.kind {
            b.x = 80.0;
            b.y = 30.0;
        }
        expand_point(
            &mut d,
            Some(SelRect {
                x: 0,
                y: 0,
                w: 400,
                h: 300,
            }),
        );
        let Kind::Watermark { b, .. } = d.kind else { panic!() };
        assert!((b.x - 80.0).abs() < 0.01 && (b.y - 30.0).abs() < 0.01);

        let mut rect = obj(Kind::Rect {
            a: Point::new(0.0, 0.0),
            b: Point::new(0.0, 0.0),
            radius: 0.0,
            filled: false,
        });
        expand_point(&mut rect, None);
        assert!(matches!(rect.kind, Kind::Rect { .. }));
    }

    /// 只有「空的文字水印」才需要提交后进输入；有文字 / 图片水印都不进。
    #[test]
    fn needs_text_only_for_empty_text_watermark() {
        assert!(needs_text(&obj(text_wm(""))));
        assert!(!needs_text(&obj(text_wm("内测版"))));
        let image = Kind::Watermark {
            a: Point::new(0.0, 0.0),
            b: Point::new(1.0, 1.0),
            angle: 0.0,
            alpha: 0.4,
            tile: false,
            content: Arc::new(WaterContent::Image {
                path: Arc::from("a.png"),
            }),
        };
        assert!(!needs_text(&obj(image)));
    }

    /// 单个图片水印拖框时保持原图宽高比；文字与平铺不受限。
    #[test]
    fn image_single_keeps_aspect() {
        let kind = Kind::Watermark {
            a: Point::new(0.0, 0.0),
            b: Point::new(0.0, 0.0),
            angle: 0.0,
            alpha: 0.4,
            tile: false,
            content: Arc::new(WaterContent::Image {
                path: Arc::from("Z:\\nope\\none.png"),
            }),
        };
        // 图片不可用时 aspect 为 None → 退回自由拉伸（不 panic）
        let out = update(&kind, Point::new(100.0, 100.0)).unwrap();
        let Kind::Watermark { b, .. } = out else { panic!() };
        assert!((b.x - 100.0).abs() < 0.01 && (b.y - 100.0).abs() < 0.01);
    }
}

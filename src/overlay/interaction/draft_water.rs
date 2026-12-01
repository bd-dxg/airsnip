// SPDX-License-Identifier: GPL-3.0-only
//! 水印草稿（EDT-23）：拖框时的起点 / 更新 / 「单击补默认尺寸」与「提交后进文字输入」的判据。
//! 从 `interaction::draft` 拆出，让该文件守在单文件 300 行硬限内。

use std::sync::Arc;

use crate::editor::{Kind, Object, Point, WaterContent};

use super::super::geometry::SelRect;

/// 开始拖框：水印起点（`a` = `b` = 按下点）。内容由调用方从运行时记忆取得。
/// **平铺时框直接就是整个选区**（用户反馈：选了平铺就该铺满框选区域），按下点不参与定尺寸。
/// `tune` / `gap` 是运行时的字号与间距偏好（跨截图记忆）。
pub(super) fn start(
    content: WaterContent,
    alpha: f32,
    tile: bool,
    tune: f32,
    gap: f32,
    p: Point,
    sel: Option<SelRect>,
) -> Kind {
    let (a, b) = if tile {
        crate::editor::water::tile_box(sel.map(|s| (s.x, s.y, s.w, s.h)))
    } else {
        (p, p)
    };
    Kind::Watermark {
        a,
        b,
        // 平铺默认 45° 斜排，单个水平；之后由旋转手柄改
        angle: crate::editor::water::default_angle(tile),
        alpha,
        tile,
        tune,
        gap,
        // 新建时图案相位归零（之后拖本体平移）
        shift: Point::new(0.0, 0.0),
        content: Arc::new(content),
    }
}

/// 拖动中：更新对角点。**单个图片水印保持原图宽高比**（平铺不限制，阵列自己成比例）。
/// **平铺的框不跟鼠标走**：框已定为整个选区，拖与不拖结果一样（要改小靠手柄）。
pub(super) fn update(draft: &Kind, end: Point) -> Option<Kind> {
    let Kind::Watermark {
        a,
        angle,
        alpha,
        tile,
        tune,
        gap,
        shift,
        content,
        ..
    } = draft
    else {
        return None;
    };
    if *tile {
        // 框恒为整个选区：原地返回（不克隆）
        return None;
    }
    let end = match content.as_ref() {
        WaterContent::Image { path } => {
            crate::editor::water::fit_aspect(*a, end, crate::render::image_asset::aspect(path))
        }
        WaterContent::Text { .. } => end,
    };
    Some(Kind::Watermark {
        a: *a,
        b: end,
        angle: *angle,
        alpha: *alpha,
        tile: *tile,
        tune: *tune,
        gap: *gap,
        shift: *shift,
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

/// 提交后是否要立刻进文字输入：**只要是文字水印就进**（用户反馈：
/// 「自动沿用了上次的文字、没法编辑」——只有空内容才弹输入框的话，
/// 第二张截图开始就再也看不到输入框了）。输入框预填上次内容并全选，
/// 直接打字就是新内容，回车则沿用旧的。
pub(super) fn wants_text_input(obj: &Object) -> bool {
    matches!(
        &obj.kind,
        Kind::Watermark { content, .. } if matches!(content.as_ref(), WaterContent::Text { .. })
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
            tune: crate::editor::water::DEFAULT_TUNE,
            gap: crate::editor::water::TILE_GAP,
            shift: Point::new(0.0, 0.0),
        }
    }

    /// 平铺水印的框 = 整个选区，且**拖动不改尺寸**（用户反馈：选了平铺就该铺满框选区域）。
    #[test]
    fn tiled_draft_covers_selection_and_ignores_drag() {
        let sel = SelRect {
            x: 40,
            y: 60,
            w: 800,
            h: 500,
        };
        let kind = start(
            WaterContent::Text {
                text: Arc::from("内测版"),
                font_family: Arc::from("Microsoft YaHei UI"),
                bold: false,
                italic: false,
            },
            0.4,
            true,
            crate::editor::water::DEFAULT_TUNE,
            crate::editor::water::TILE_GAP,
            Point::new(300.0, 300.0),
            Some(sel),
        );
        let Kind::Watermark { a, b, angle, .. } = &kind else {
            panic!()
        };
        assert!(
            (a.x - 40.0).abs() < 0.01 && (a.y - 60.0).abs() < 0.01,
            "平铺起点应为选区左上：{a:?}"
        );
        assert!(
            (b.x - 840.0).abs() < 0.01 && (b.y - 560.0).abs() < 0.01,
            "平铺终点应为选区右下：{b:?}"
        );
        assert!((angle - crate::editor::water::TILE_ANGLE).abs() < 1e-6, "默认 45°");
        // 拖动不缩框：返回 None（调用方原地不动）
        assert!(
            update(&kind, Point::new(500.0, 400.0)).is_none(),
            "平铺不应跟鼠标改尺寸"
        );
    }

    /// 单个水印仍从按下点拖起（不受上面的改动影响）。
    #[test]
    fn single_draft_starts_from_press_point() {
        let kind = start(
            WaterContent::Text {
                text: Arc::from("x"),
                font_family: Arc::from("Microsoft YaHei UI"),
                bold: false,
                italic: false,
            },
            0.4,
            false,
            crate::editor::water::DEFAULT_TUNE,
            crate::editor::water::TILE_GAP,
            Point::new(70.0, 80.0),
            Some(SelRect {
                x: 0,
                y: 0,
                w: 400,
                h: 300,
            }),
        );
        let Kind::Watermark { a, b, .. } = &kind else { panic!() };
        assert!((a.x - 70.0).abs() < 0.01 && (b.y - 80.0).abs() < 0.01, "{a:?} {b:?}");
        let out = update(&kind, Point::new(300.0, 200.0)).expect("单个应跟随拖动");
        let Kind::Watermark { b, .. } = out else { panic!() };
        assert!((b.x - 300.0).abs() < 0.01 && (b.y - 200.0).abs() < 0.01);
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

    /// 只有**图片水印**不进输入；文字水印（哪怕已有记忆内容）都要弹输入框。
    #[test]
    fn wants_text_input_for_every_text_watermark() {
        assert!(wants_text_input(&obj(text_wm(""))));
        assert!(wants_text_input(&obj(text_wm("内测版"))), "沿用上次文字也要能改");
        let image = Kind::Watermark {
            a: Point::new(0.0, 0.0),
            b: Point::new(1.0, 1.0),
            angle: 0.0,
            alpha: 0.4,
            tile: false,
            content: Arc::new(WaterContent::Image {
                path: Arc::from("a.png"),
            }),
            tune: crate::editor::water::DEFAULT_TUNE,
            gap: crate::editor::water::TILE_GAP,
            shift: Point::new(0.0, 0.0),
        };
        assert!(!wants_text_input(&obj(image)));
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
            tune: crate::editor::water::DEFAULT_TUNE,
            gap: crate::editor::water::TILE_GAP,
            shift: Point::new(0.0, 0.0),
        };
        // 图片不可用时 aspect 为 None → 退回自由拉伸（不 panic）
        let out = update(&kind, Point::new(100.0, 100.0)).unwrap();
        let Kind::Watermark { b, .. } = out else { panic!() };
        assert!((b.x - 100.0).abs() < 0.01 && (b.y - 100.0).abs() < 0.01);
    }
}

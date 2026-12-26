// SPDX-License-Identifier: GPL-3.0-only
//! 文本输入框绘制（EDT-4）：文字 + 带描边的光标 + 组合串下划线。
//! 从 `textinput` 拆出，控制单文件规模；输入状态与字符逻辑见 `super` 与 `text_edit_state`。

use tiny_skia::Pixmap;

use crate::overlay::text_edit_state::TextEdit;
use crate::overlay::ui::Ui;

use super::clip::draw_hint;

/// 全选高亮的透明度：用选区那股强调色的半透明版，看起来就是「这块被选中」。
const SEL_FILL_ALPHA: u8 = 96;

/// 输入框绘制（selection::repaint 调用于对象之上）：全选高亮 + 文字 + 带描边的光标 + 组合串下划线。
pub(in crate::overlay) fn draw_edit(pixmap: &mut Pixmap, edit: &TextEdit, color: [u8; 4], ui: Ui) {
    let pad = crate::editor::text::pad(edit.font_size);

    // 描边自动选色（ADR 0066）在读全选高亮之前采样，避免把强调色当成背景
    let stroke = edit.stroke.then(|| {
        let size = crate::render::text::measure_wrapped(&edit.display(), &edit.spec(), edit.wrap);
        crate::render::text::stroke_for(
            pixmap,
            edit.pos,
            size,
            edit.font_size,
            color,
            tiny_skia::Transform::identity(),
        )
    });

    // 全选高亮（issue #220）：本批只有「全选 / 无」两态，整块半透明底就够，
    // 不需要按行拆的选区模型；画在文字之前，重叠处按 alpha 混合。
    if edit.select_all && !edit.number && !edit.chars.is_empty() {
        draw_select_all(pixmap, edit, pad);
    }

    // 文本（已确认 + 组合串）：带折行宽度（issue #221）与可选描边（ADR 0066）
    crate::render::text::draw_wrapped_stroked(
        pixmap,
        edit.pos,
        &edit.display(),
        &edit.spec(),
        color,
        stroke,
        tiny_skia::Transform::identity(),
        edit.wrap,
    );

    // 光标（竖线，白底 + 黑描边，任意底色下可见）；位置与行顶由 layout 给（软换行后自己算不准）
    let (dx, top) = edit.caret_pos();
    let cx = (edit.pos.x + dx).round();
    let cy = edit.pos.y + top + pad * 0.4;
    if let Some(rect) = tiny_skia::Rect::from_xywh(cx, cy, 2.0, edit.font_size * 1.1)
        && let Some(path) = caret_path(rect)
    {
        let mut black = tiny_skia::Paint::default();
        black.set_color_rgba8(0, 0, 0, 255);
        let edge = tiny_skia::Stroke {
            width: 1.0,
            ..Default::default()
        };
        pixmap.stroke_path(&path, &black, &edge, tiny_skia::Transform::identity(), None);
        let mut white = tiny_skia::Paint::default();
        white.set_color_rgba8(255, 255, 255, 255);
        pixmap.fill_path(
            &path,
            &white,
            tiny_skia::FillRule::Winding,
            tiny_skia::Transform::identity(),
            None,
        );
    }

    // 组合串下划线（IME 候选标记，贴在光标行文本下方）
    if !edit.comp.is_empty() {
        let (cw, _) = crate::render::text::measure(&edit.comp.iter().collect::<String>(), &edit.spec());
        let x0 = edit.pos.x + dx - cw;
        let y = edit.pos.y + top + edit.line_height() + pad * 0.3;
        if let Some(rect) = tiny_skia::Rect::from_xywh(x0, y, cw.max(1.0), 1.0) {
            let mut pb = tiny_skia::PathBuilder::new();
            pb.push_rect(rect);
            if let Some(path) = pb.finish() {
                let mut paint = tiny_skia::Paint::default();
                paint.set_color_rgba8(255, 255, 255, 180);
                pixmap.fill_path(
                    &path,
                    &paint,
                    tiny_skia::FillRule::Winding,
                    tiny_skia::Transform::identity(),
                    None,
                );
            }
        }
    }

    // 复制 / 粘贴的轻提示（issue #220）：画在框外，只在屏幕显示层
    if let Some(hint) = &edit.hint {
        draw_hint(pixmap, hint, ui);
    }
}

/// 全选高亮：整块文本包围盒内缩到文字范围（内边距会让高亮看起来「胖了一圈」）。
fn draw_select_all(pixmap: &mut Pixmap, edit: &TextEdit, pad: f32) {
    let (w, h) = crate::render::text::measure_wrapped(&edit.display(), &edit.spec(), edit.wrap);
    let h = h.max(edit.line_height());
    let Some(rect) = tiny_skia::Rect::from_xywh(
        edit.pos.x - pad * 0.25,
        edit.pos.y - pad * 0.25,
        (w + pad * 0.5).max(1.0),
        h + pad * 0.5,
    ) else {
        return;
    };
    let path = tiny_skia::PathBuilder::from_rect(rect);
    let accent = crate::overlay::shape::ACCENT;
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(accent[0], accent[1], accent[2], SEL_FILL_ALPHA);
    pixmap.fill_path(
        &path,
        &paint,
        tiny_skia::FillRule::Winding,
        tiny_skia::Transform::identity(),
        None,
    );
}

/// 光标竖线路径（四周外扩 1px 供描边）。
fn caret_path(rect: tiny_skia::Rect) -> Option<tiny_skia::Path> {
    let mut pb = tiny_skia::PathBuilder::new();
    pb.push_rect(tiny_skia::Rect::from_ltrb(
        rect.left() - 1.0,
        rect.top() - 1.0,
        rect.right() + 1.0,
        rect.bottom() + 1.0,
    )?);
    pb.finish()
}

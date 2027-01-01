// SPDX-License-Identifier: GPL-3.0-only
//! 输入框的绘制、可见区裁剪与 IME 锚点（OUT-2 / ADR 0041；issue #313）。
//! 从 `textbox` 拆出（编辑态与读写留在父模块），控制单文件行数。

use tiny_skia::Pixmap;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::Ime::{
    CANDIDATEFORM, CFS_CANDIDATEPOS, CFS_POINT, COMPOSITIONFORM, ImmGetContext, ImmReleaseContext,
    ImmSetCandidateWindow, ImmSetCompositionWindow,
};

use super::{Editing, text_of};
use crate::settings::panel::Panel;
use crate::settings::panel::controls::{Item, Row, RowKind};

/// 把输入法候选框锚到自绘光标处（ADR 0041；坐标为客户区，面板无边框时与窗口坐标同源）。
/// 与覆盖层文本输入（`overlay::ime`）同一套做法：`CFS_CANDIDATEPOS` + `CFS_POINT`。
pub(in crate::settings::panel) fn sync_ime_pos(panel: &Panel) {
    let Some(e) = panel.editing.as_ref() else {
        return;
    };
    let Some(row) = template_row(panel) else {
        return;
    };
    let s = panel.scale;
    let size = 15.0 * s;
    let spec = crate::render::text::FontSpec::new(size);
    let prefix: String = e.chars()[..e.caret()].iter().collect();
    let (pw, _) = crate::render::text::measure(&prefix, &spec);
    let pad = (8.0 * s) as i32;
    let x = row.control.x + pad + pw as i32;
    let y = row.control.y + row.control.h;
    unsafe {
        let ctx = ImmGetContext(panel.hwnd);
        if ctx.0.is_null() {
            return;
        }
        let candidate = CANDIDATEFORM {
            dwIndex: 0,
            dwStyle: CFS_CANDIDATEPOS,
            ptCurrentPos: POINT { x, y },
            rcArea: Default::default(),
        };
        let composition = COMPOSITIONFORM {
            dwStyle: CFS_POINT,
            ptCurrentPos: POINT { x, y },
            rcArea: Default::default(),
        };
        let _ = ImmSetCandidateWindow(ctx, &candidate);
        let _ = ImmSetCompositionWindow(ctx, &composition);
        let _ = ImmReleaseContext(panel.hwnd, ctx);
    }
}

/// 当前布局里正在编辑的那一行（IME 锚点与命中都用它）。
fn template_row(panel: &Panel) -> Option<Row> {
    let row = panel.editing.as_ref()?.row();
    let layout = panel.layout();
    layout.items.into_iter().find_map(|it| match it {
        Item::Row(r) if r.id == row && r.kind == RowKind::TextInput => Some(r),
        _ => None,
    })
}

/// 输入框里「看得见的那一段」与光标偏移（纯函数，便于单测）：
/// 光标始终留在框内——先向左取够前缀，再向右补到宽度用完。
/// 起点用**二分**而不是逐字符向左收缩：逐字符是 O(n²) 的 DirectWrite 布局，
/// 上百字符的路径每按一次键都要跑一遍。
pub(in crate::settings::panel) fn visible_slice(
    e: &Editing,
    inner_w: f32,
    measure: &dyn Fn(&str) -> f32,
) -> (String, f32) {
    let chars = e.chars();
    let caret = e.caret();
    let prefix = |from: usize| -> String { chars[from..caret].iter().collect() };
    // 宽度随起点右移单调递减（空串必为 0），二分找最小的可行起点
    let budget = inner_w - 8.0;
    let (mut lo, mut hi) = (0usize, caret);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if measure(&prefix(mid)) <= budget {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    let mut out = prefix(lo);
    let caret_x = measure(&out);
    // 光标右侧继续补到宽度用完（可见区通常只装得下几十个字符）
    let mut end = caret;
    while end < chars.len() {
        let mut cand = out.clone();
        cand.push(chars[end]);
        if measure(&cand) > inner_w {
            break;
        }
        out = cand;
        end += 1;
    }
    (out, caret_x)
}

/// 画输入框（供 `draw` 调用）：圆角底 + 边框（编辑中为强调色）+ 文本 + 光标。
pub(in crate::settings::panel) fn draw(pixmap: &mut Pixmap, panel: &Panel, row: &Row) {
    use crate::overlay::shape::rounded_rect;
    let p = panel.palette;
    let s = panel.scale;
    let editing_here = panel.editing.as_ref().is_some_and(|e| e.row() == row.id);
    let border = if editing_here { p.accent } else { p.border };
    rounded_rect(
        pixmap,
        row.control,
        (6.0 * s) as f32,
        [p.bg[0], p.bg[1], p.bg[2], 255],
        Some(border),
    );
    let size = 15.0 * s;
    let spec = crate::render::text::FontSpec::new(size);
    let pad = (8.0 * s) as i32;
    let (text, caret_w) = if editing_here {
        let e = panel.editing.as_ref().unwrap();
        let inner_w = (row.control.w - pad * 2) as f32;
        visible_slice(e, inner_w, &|t| crate::render::text::measure(t, &spec).0)
    } else {
        // 非编辑态：长文本尾部截断（与「预览」行同一套），否则文字会画出框外压到边框上
        let inner_w = (row.control.w - pad * 2) as f32;
        (
            super::super::savepage::fit_tail(&text_of(panel, row.id), inner_w, &spec),
            0.0,
        )
    };
    let x = row.control.x + pad;
    let y = row.control.y as f32 + (row.control.h as f32 - size * 1.2) / 2.0;
    super::super::row_draw::draw_text(pixmap, x as f32, y, &text, size, p.text);
    if editing_here {
        // 光标：细竖条，随文字颜色
        let caret_x = x as f32 + caret_w;
        let top = row.control.y as f32 + 6.0 * s;
        let h = row.control.h as f32 - 12.0 * s;
        if let Some(bar) = tiny_skia::Rect::from_xywh(caret_x, top, 1.5 * s, h) {
            pixmap.fill_rect(
                bar,
                &crate::overlay::shape::paint_of(p.text),
                tiny_skia::Transform::identity(),
                None,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::panel::controls::RowId;

    fn measure(s: &str) -> f32 {
        s.chars().count() as f32 * 8.0
    }

    /// 光标始终留在可见区内：长文本靠后编辑时，显式切出的是靠光标那一段。
    #[test]
    fn visible_slice_keeps_caret_in_view() {
        let mut e = Editing::new(RowId::QuickName, "D:\\a\\b\\c\\d\\e\\f\\g\\h\\i\\j\\k\\l\\m\\n\\o\\p");
        e.end();
        // 80px 只放得下 10 个字符
        let (shown, caret_x) = visible_slice(&e, 80.0, &measure);
        assert!(shown.chars().count() <= 10, "超出宽度：{shown:?}");
        assert!(caret_x <= 80.0, "光标应在框内：{caret_x}");
        // 光标在开头时从头显示
        e.home();
        let (head, caret_x) = visible_slice(&e, 80.0, &measure);
        assert!(head.starts_with("D:\\a"), "{head:?}");
        assert_eq!(caret_x, 0.0);
    }
}

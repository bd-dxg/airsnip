// SPDX-License-Identifier: GPL-3.0-only
//! 悬浮提示单测：文案表、气泡几何与 DPI 缩放。

use super::super::Toolbar;
use super::*;
use crate::editor::Tool;
use crate::overlay::ui::Ui;
use crate::settings::UNBOUND;

fn base() -> Ui {
    Ui::from_dpi(96)
}

fn bar_at(sel: SelRect, vw: i32, vh: i32) -> Toolbar {
    let vis = crate::settings::ToolbarConfig::default();
    super::super::layout_ex(
        sel,
        vw,
        vh,
        &super::super::Shown {
            vis: &vis,
            second: super::super::SecondRow::None,
            show_output: true,
            show_move: true,
            hidden: false,
        },
        base(),
        // 提示气泡的用例不涉及多屏边界
        None,
    )
    .expect("元素未全隐藏时应有工具栏")
}

fn sel(x: i32, y: i32, w: i32, h: i32) -> SelRect {
    SelRect { x, y, w, h }
}

/// 第一行按钮与色块都有提示；第二行字体控件明确不提示（ADR 0020）。
#[test]
fn labels_cover_first_row_only() {
    let first_row = Tool::ALL.map(Action::Tool).into_iter().chain([
        Action::ToggleFill,
        // EDT-18：线型格子也得有提示（否则用户只能从下拉猜这一格是什么）
        Action::LineMenu,
        Action::Undo,
        Action::Redo,
        Action::Pin,
        Action::Longshot,
        Action::Copy,
        Action::Save,
        // OUT-2 / ADR 0041：「快存」也得有提示（否则鼠标悬停什么也不说，
        // 用户只能从设置页才知道 `Alt+S` 存在）
        Action::QuickSave,
        Action::Color(0),
    ]);
    for a in first_row {
        assert!(hintable(a), "{a:?} 应有提示");
    }
    for a in [
        Action::FontPick,
        Action::ToggleBold,
        Action::ToggleItalic,
        Action::ToggleStroke,
        Action::FontSmaller,
        Action::FontLarger,
        Action::FontSize,
    ] {
        assert!(action_label(a).is_none(), "{a:?} 不应提示");
    }
}

#[test]
fn compose_appends_hotkey() {
    assert_eq!(compose("矩形工具", Some("1")), "矩形工具 · 1");
    assert_eq!(compose("填充", None), "填充");
}

/// 保存 / 快速保存的快捷键后缀（OUT-2 / ADR 0041）：读配置的键 + 修饰键，
/// `UNBOUND` 时不出后缀（否则气泡里会出现「未设置」）。
/// 映射本身（`Action::Save → self.quick.save_key`）靠代码直接读字段，这里只钉住渲染规则。
#[test]
fn save_suffixes_read_key_and_modifiers() {
    use super::text::combo_key_name;
    use crate::settings::hotkey::{MOD_ALT_BIT, MOD_CTRL_BIT};
    assert_eq!(combo_key_name(0x53, MOD_CTRL_BIT).as_deref(), Some("Ctrl+S"));
    assert_eq!(combo_key_name(0x53, MOD_ALT_BIT).as_deref(), Some("Alt+S"));
    assert_eq!(combo_key_name(UNBOUND, 0), None, "清空后不应出现后缀");
    assert_eq!(compose("快速保存", combo_key_name(UNBOUND, 0).as_deref()), "快速保存");
    assert_eq!(action_label(Action::QuickSave), Some(O::TipQuickSave));
    assert_eq!(O::TipQuickSave.text(), "快速保存");
    assert!(hintable(Action::QuickSave), "快存按钮必须有悬浮提示");
}

/// 色块气泡：第一段为十六进制色值（与色块颜色一致），第二段为「双击改色」；
/// 改色后输入不同颜色，文案随之更新（issue #122 / #123）。
#[test]
fn color_tip_shows_hex_then_doubleclick_hint() {
    assert_eq!(color_tip_text([255, 0, 0, 255]), "#FF0000 · 双击改色");
    assert_eq!(color_tip_text([30, 136, 229, 255]), "#1E88E5 · 双击改色");
    assert_eq!(color_tip_text([0, 0, 0, 255]), "#000000 · 双击改色");
}

/// 常规位置：气泡贴在工具栏下方、屏幕内，且不与工具栏重叠。
#[test]
fn bubble_sits_below_toolbar() {
    let (vw, vh) = (2560, 1440);
    let bar = bar_at(sel(600, 500, 800, 400), vw, vh);
    let r = bubble_rect(bar.hits[0].0, bar.rect, "矩形工具 · 1", vw, vh, base());
    assert!(
        r.y >= bar.rect.y + bar.rect.h,
        "气泡应在工具栏下方：{r:?} / {:?}",
        bar.rect
    );
    assert!(r.y + r.h <= vh, "气泡应在屏幕内：{r:?}");
    assert!(r.x >= 0 && r.x + r.w <= vw, "气泡应在屏幕内：{r:?}");
}

/// 水平方向跟随悬停的按钮：左边按钮的气泡靠左、右边靠右，未被屏边钳制时中心对齐按钮。
#[test]
fn bubble_follows_hovered_button() {
    let (vw, vh) = (2560, 1440);
    let bar = bar_at(sel(500, 500, 900, 400), vw, vh);
    let (left, right) = (bar.hits[0].0, bar.hits[bar.hits.len() - 1].0);
    let a = bubble_rect(left, bar.rect, "矩形工具 · 1", vw, vh, base());
    let b = bubble_rect(right, bar.rect, "保存 · Ctrl+S", vw, vh, base());
    assert!(b.x > a.x, "右侧按钮的气泡应更靠右：{a:?} / {b:?}");
    let center = |r: SelRect| r.x + r.w / 2;
    assert!((center(a) - center(left)).abs() <= 1, "气泡 {a:?} 未对齐按钮 {left:?}");
    assert!(
        (center(b) - center(right)).abs() <= 1,
        "气泡 {b:?} 未对齐按钮 {right:?}"
    );
}

/// 工具栏贴底时气泡翻到上方；贴顶 + 贴底（两侧都塞不下）也不能越出屏幕。
#[test]
fn bubble_flips_above_and_stays_inside() {
    let (vw, vh) = (1366, 768);
    // 工具栏自身贴在屏幕底部（下方只剩不到气泡高）→ 气泡应翻到它的上方
    let bottom = bar_at(sel(100, 400, 292, 300), vw, vh);
    let r = bubble_rect(bottom.hits[0].0, bottom.rect, "高斯模糊 · 4", vw, vh, base());
    assert!(
        r.y + r.h <= bottom.rect.y,
        "下方无空间时应翻到上方：{r:?} / {:?}",
        bottom.rect
    );
    assert!(r.y >= 0);

    for s in [sel(4, 4, 400, 300), sel(4, 4, 900, 760), sel(900, 2, 400, 760)] {
        let bar = bar_at(s, vw, vh);
        for ui in [base(), Ui::from_dpi(192)] {
            let r = bubble_rect(bar.hits[0].0, bar.rect, "长截图 · S", vw, vh, ui);
            assert!(r.x >= 0 && r.x + r.w <= vw, "气泡越出屏幕：{r:?}（选区 {s:?}）");
            assert!(r.y >= 0 && r.y + r.h <= vh, "气泡越出屏幕：{r:?}（选区 {s:?}）");
        }
    }
}

/// 高 DPI 下气泡同步放大（CAP-5）。
#[test]
fn bubble_scales_with_dpi() {
    let (vw, vh) = (3840, 2160);
    let s = sel(1000, 700, 900, 500);
    let base_r = bubble_rect(
        bar_at(s, 2560, 1440).hits[0].0,
        bar_at(s, 2560, 1440).rect,
        "保存 · Ctrl+S",
        2560,
        1440,
        base(),
    );
    let hidpi_bar = bar_at(s, vw, vh);
    let hidpi = bubble_rect(
        hidpi_bar.hits[0].0,
        hidpi_bar.rect,
        "保存 · Ctrl+S",
        vw,
        vh,
        Ui::from_dpi(192),
    );
    assert!(hidpi.h > base_r.h, "200% 下气泡应更高：{hidpi:?} / {base_r:?}");
    assert!(hidpi.w > base_r.w, "200% 下气泡应更宽");
}

// SPDX-License-Identifier: GPL-3.0-only
//! 设置面板自绘（M3）：tiny-skia 绘制控件，文字经 DirectWrite 栅格化（PRD §6.4）。
//! 布局：左侧分类导航 + 右侧内容区。
//!
//! 本文件只管「整体构图」——背景、页签容器、导航栏、节标题、分隔线，
//! 以及按项派发；**单行怎么画**在 `row_draw`（`RowKind` 分派与开关动态文案）。

use tiny_skia::{Pixmap, Rect, Transform};

use crate::overlay::geometry::SelRect;
use crate::overlay::shape::{paint_of, rounded_rect};
use crate::render::text as dwrite;

use super::Panel;
use super::controls::{Item, Layout, NAV_W, Section};
use super::row_draw::{draw_row, draw_text};

/// 绘制整个面板：背景 → 页签容器 → 导航栏 → 节标题 → 内容行。
pub(super) fn render(pixmap: &mut Pixmap, panel: &Panel, layout: &Layout) {
    let p = panel.palette;
    pixmap.fill(tiny_skia::Color::from_rgba8(p.bg[0], p.bg[1], p.bg[2], 255));
    // 快捷键页子页签的容器（ADR 0041）：**必须先于** `Tab` 项画，否则这层不透明的
    // 底会把页签文字盖掉（曾经就错在这里：标签看不见）。
    if let Some(bar) = layout.tab_bar {
        // UI 重设计：页签轨道用 `row_hover`（浅灰底）——设计稿里选中胶囊是白色的，
        // 轨道必须比面板底色略深才衬得出来（原用 `bg` 与面板同色，看不到轨道）。
        rounded_rect(pixmap, bar, (8.0 * panel.scale) as f32, p.row_hover, None);
    }
    let mut nav_idx = 0usize;
    let mut row_idx = 0usize;
    // 内容卡片（UI 重设计）：行的浅底圆角容器，必须先于行绘制。
    for card in &layout.cards {
        super::card_draw::draw_card(pixmap, panel, *card);
    }
    // 卡片内行间分隔线（通用页）：与 cards 同源，画在行之前（行本身无背景，除悬停外不会盖住它）
    for line in &layout.dividers {
        if let Some(rect) = Rect::from_xywh(line.x as f32, line.y as f32, line.w as f32, line.h as f32) {
            pixmap.fill_rect(rect, &paint_of(p.divider), Transform::identity(), None);
        }
    }
    // 分段控件（UI 重设计：界面缩放）的整排容器必须先于各段绘制，
    // 否则不透明的底会把选中段的胶囊盖掉（同 `tab_bar` 的坑）。
    // 外框在布局阶段已算好（`Layout::segment_bars`），这里直接画。
    for bar in &layout.segment_bars {
        super::page_controls::draw_segment_track(pixmap, panel, *bar);
    }
    for item in &layout.items {
        match item {
            Item::Nav(sec) => {
                draw_nav_item(pixmap, panel, *sec, nav_idx);
                nav_idx += 1;
            }
            Item::Tab(tab) => draw_tab(pixmap, panel, tab),
            Item::Row(row) => {
                draw_row(pixmap, panel, row, row_idx);
                row_idx += 1;
            }
        }
    }
    draw_content_header(pixmap, panel);
    // 「变量说明」浮层（OUT-2 / ADR 0041）：画在所有行之上，避免被后面的行盖掉
    super::savepage::draw_help(pixmap, panel);
    // 展开的下拉列表（OUT-2 / ADR 0041）：比行更晚画，才能盖住下面的内容
    super::savepage::draw_list(pixmap, panel, layout);
    // 「工具栏」页脚注（文件组全隐时的提醒，EDT-16 R7）
    super::toolbar_page::draw_hint(pixmap, panel, layout);
    // 关于页底部退款提示条（SYS-8 后续）
    super::footer::draw(pixmap, panel, layout);
    // 导航与内容分隔线
    let h = layout.height;
    let nav_w = (NAV_W as f32 * panel.scale) as f32;
    if let Some(rect) = Rect::from_xywh(nav_w - 1.0, 0.0, 1.0, h as f32) {
        pixmap.fill_rect(rect, &paint_of(p.divider), Transform::identity(), None);
    }
    // 「我要反馈」轻通知（SYS-8）：画在最上层
    super::copyinfo::draw_toast(pixmap, panel, layout.height);
}

/// 左侧导航项：选中项左侧竖条 + 强调底色。
fn draw_nav_item(pixmap: &mut Pixmap, panel: &Panel, sec: Section, idx: usize) {
    let p = panel.palette;
    let s = panel.scale;
    let h = (super::controls::NAV_H as f32 * s) as i32;
    let rect = SelRect {
        x: 0,
        y: idx as i32 * h,
        w: (super::controls::NAV_W as f32 * s) as i32,
        h,
    };
    let selected = panel.section == sec;
    let hovered = panel.nav_hover == Some(sec);
    if selected {
        pixmap.fill_rect(
            Rect::from_ltrb(
                rect.x as f32,
                rect.y as f32,
                (rect.x + rect.w) as f32,
                (rect.y + rect.h) as f32,
            )
            .unwrap(),
            &paint_of(p.accent_soft),
            Transform::identity(),
            None,
        );
        // 左侧选中竖条
        if let Some(bar) = Rect::from_xywh(0.0, rect.y as f32, 3.0, rect.h as f32) {
            pixmap.fill_rect(bar, &paint_of(p.accent), Transform::identity(), None);
        }
    } else if hovered {
        pixmap.fill_rect(
            Rect::from_ltrb(
                rect.x as f32,
                rect.y as f32,
                (rect.x + rect.w) as f32,
                (rect.y + rect.h) as f32,
            )
            .unwrap(),
            &paint_of(p.row_hover),
            Transform::identity(),
            None,
        );
    }
    let size = 16.0 * s;
    let color = if selected { p.accent } else { p.text };
    let x = super::controls::PAD as f32 * 0.7 * s;
    let y = rect.y as f32 + (rect.h as f32 - size * 1.2) / 2.0;
    draw_text(pixmap, x, y, sec.title(), size, color);
}

/// 快捷键页的子页签（ADR 0041）：分段控件——未选中透明（只靠外框让人知道这排可点），
/// 选中项内缩成一个强调色胶囊，悬停项给浅底。三个页签等宽，因此选中态不会让文字跳位。
fn draw_tab(pixmap: &mut Pixmap, panel: &Panel, tab: &super::controls::Tab) {
    let p = panel.palette;
    let s = panel.scale;
    let selected = match tab.id {
        super::controls::TabId::Key(g) => panel.hotkey_group == g,
        super::controls::TabId::Save(t) => panel.save_tab == t,
    };
    let hovered = panel.tab_hover == Some(tab.id);
    let inset = (super::controls::TAB_INSET as f32 * s) as i32;
    let pill = SelRect {
        x: tab.rect.x + inset,
        y: tab.rect.y + inset,
        w: tab.rect.w - inset * 2,
        h: tab.rect.h - inset * 2,
    };
    if selected {
        // UI 重设计：选中态改用「白胶囊 + 浅灰描边 + 深色字」（设计稿的标签页样式），
        // 不再用强调色胶囊——标签页是导航不是选项，不宜抢注意力。
        rounded_rect(pixmap, pill, (6.0 * s) as f32, [255, 255, 255, 255], Some(p.border));
    } else if hovered {
        rounded_rect(pixmap, pill, (6.0 * s) as f32, p.row_hover, None);
    }
    let size = 15.0 * s;
    let title = tab.id.title();
    let (tw, _) = dwrite::measure(title, &dwrite::FontSpec::new(size));
    let x = tab.rect.x as f32 + (tab.rect.w as f32 - tw) / 2.0;
    let y = tab.rect.y as f32 + (tab.rect.h as f32 - size * 1.2) / 2.0;
    let color = if selected {
        p.text
    } else if hovered {
        p.text
    } else {
        p.text_dim
    };
    draw_text(pixmap, x, y, title, size, color);
}

/// 右侧内容区顶部节标题。
fn draw_content_header(pixmap: &mut Pixmap, panel: &Panel) {
    let p = panel.palette;
    let s = panel.scale;
    let size = 20.0 * s;
    let x = (super::controls::NAV_W as f32 + super::controls::PAD as f32) * s;
    draw_text(pixmap, x, (12.0 * s).max(4.0), panel.section.title(), size, p.text);
}

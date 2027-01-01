// SPDX-License-Identifier: GPL-3.0-only
//! 设置面板离屏渲染测试（ADR 0041）· 快捷键页 / 保存页：页签可见、键帽有墨、下拉真画。
//!
//! 从 `render_tests.rs` 拆出（超 300 行）：公共工具在 `render_util`。

use super::render_util::{ink_of, paint, panel_for_test};
use crate::settings::panel::controls::{Item, KeyGroup, RowKind, Section};

/// 回归：页签文字必须看得见——分段控件的容器底不能画在 `Tab` 之后。
/// 判据：页签内缩区域的**颜色种类数** ≥ 3（背景 + 胶囊 + 文字 + 抗锯齿）；
/// 被不透明底盖住时里面只剩一种颜色。
#[test]
fn hotkey_tabs_text_is_visible() {
    for theme in [crate::theme::Theme::Light, crate::theme::Theme::Dark] {
        for group in KeyGroup::ALL {
            let panel = panel_for_test(Section::Hotkeys, theme, group);
            let (pm, layout) = paint(&panel);
            let mut checked = 0;
            for item in &layout.items {
                let Item::Tab(tab) = item else { continue };
                let inset = (crate::settings::panel::controls::TAB_INSET as f32 * panel.scale) as i32;
                let mut colors = std::collections::BTreeSet::new();
                for y in (tab.rect.y + inset)..(tab.rect.y + tab.rect.h - inset) {
                    for x in (tab.rect.x + inset)..(tab.rect.x + tab.rect.w - inset) {
                        let (Ok(xu), Ok(yu)) = (u32::try_from(x), u32::try_from(y)) else {
                            continue;
                        };
                        let px = pm.pixel(xu, yu).expect("像素");
                        colors.insert((px.red(), px.green(), px.blue()));
                    }
                }
                assert!(
                    colors.len() >= 3,
                    "{theme:?} 下 {:?} 页签看不到文字（区域内只有 {} 种颜色）",
                    tab.id,
                    colors.len()
                );
                checked += 1;
            }
            assert_eq!(checked, KeyGroup::ALL.len(), "应有三个页签");
        }
    }
}

/// 回归：快捷键行「标签左、键帽右」两边都必须有墨迹（标签没画 / 键帽文字没画都要红）。
#[test]
fn keycap_cells_paint_label_and_caps() {
    let panel = panel_for_test(Section::Hotkeys, crate::theme::Theme::Dark, KeyGroup::Output);
    let (pm, layout) = paint(&panel);
    let bg = panel.palette.bg;
    let mut n = 0;
    for item in &layout.items {
        let Item::Row(r) = item else { continue };
        if r.kind != RowKind::KeyCap {
            continue;
        }
        n += 1;
        let label_rect = crate::overlay::geometry::SelRect {
            x: r.rect.x + r.label_pad,
            y: r.rect.y + r.label_pad / 2,
            w: r.control.x - (r.rect.x + r.label_pad),
            h: r.rect.h - r.label_pad,
        };
        assert!(
            ink_of(&pm, label_rect, bg) > 10,
            "{:?} 的标签没画出来（{label_rect:?}）",
            r.id
        );
        assert!(
            ink_of(&pm, r.control, bg) > 10,
            "{:?} 的键帽文字没画出来（{:?}）",
            r.id,
            r.control
        );
    }
    assert!(n > 0, "输出组应有键帽行");
}

/// 回归：下拉展开后列表真的画出来了，且盖在行之上（ADR 0041：
/// 「看着像下拉就得是下拉」，不能再是点击循环切换）。
#[test]
fn save_page_paints_open_dropdown() {
    use crate::settings::panel::controls::RowId;
    for theme in [crate::theme::Theme::Light, crate::theme::Theme::Dark] {
        let mut panel = panel_for_test(Section::Save, theme, KeyGroup::Capture);
        panel.open_select = Some(RowId::QuickFormat);
        let (pm, layout) = paint(&panel);
        let list =
            crate::settings::panel::savepage::list_rect(&panel, &layout, RowId::QuickFormat).expect("应有列表矩形");
        // 列表里应有文字与选中项底色（不只是一种颜色）
        let bg = panel.palette.bg;
        assert!(ink_of(&pm, list, bg) > 100, "{theme:?} 下拉列表看不出内容：{list:?}");
        let mut colors = std::collections::BTreeSet::new();
        for y in list.y..(list.y + list.h) {
            for x in list.x..(list.x + list.w) {
                let (Ok(xu), Ok(yu)) = (u32::try_from(x), u32::try_from(y)) else {
                    continue;
                };
                let px = pm.pixel(xu, yu).expect("像素");
                colors.insert((px.red(), px.green(), px.blue()));
            }
        }
        assert!(
            colors.len() >= 4,
            "{theme:?} 列表应含底色/边框/文字/选中底：{} 种",
            colors.len()
        );
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! 设置面板离屏渲染测试的公共工具（ADR 0041）：构造无窗口 Panel、真渲染一页、
//! 度量墨水。拆分前这些工具与测试混在 `render_tests.rs` 里。

use super::draw::render;
use super::{Panel, Section};
use crate::settings::panel::controls::{KeyGroup, Layout, W as PANEL_W};

/// 构造一个不依赖窗口的 `Panel`（仅用于离屏渲染）。
pub(super) fn panel_for_test(section: Section, theme: crate::theme::Theme, group: KeyGroup) -> Panel {
    let mut p = Panel::for_test(section, theme);
    p.hotkey_group = group;
    p
}

/// 真渲染一页；`AIRSNIP_PANEL_DUMP` 时落盘 PNG。
pub(super) fn paint(panel: &Panel) -> (tiny_skia::Pixmap, Layout) {
    let layout = panel.layout();
    let mut pm = tiny_skia::Pixmap::new(PANEL_W as u32, layout.height as u32).expect("画布");
    render(&mut pm, panel, &layout);
    if std::env::var_os("AIRSNIP_PANEL_DUMP").is_some() {
        let path = std::env::temp_dir().join(format!(
            "airsnip-panel-{:?}-{:?}.png",
            panel.section, panel.hotkey_group
        ));
        std::fs::write(&path, pm.encode_png().expect("png")).ok();
        eprintln!("已输出 {path:?}");
    }
    (pm, layout)
}

/// 与面板底色的「距离」（用来判墨水）。
pub(super) fn ink_of(pm: &tiny_skia::Pixmap, rect: crate::overlay::geometry::SelRect, bg: [u8; 4]) -> usize {
    let mut count = 0;
    for y in rect.y.max(0)..(rect.y + rect.h).max(0) {
        for x in rect.x.max(0)..(rect.x + rect.w).max(0) {
            let (Ok(xu), Ok(yu)) = (u32::try_from(x), u32::try_from(y)) else {
                continue;
            };
            if xu >= pm.width() || yu >= pm.height() {
                continue;
            }
            let px = pm.pixel(xu, yu).expect("像素");
            let d = (px.red() as i32 - bg[0] as i32).abs()
                + (px.green() as i32 - bg[1] as i32).abs()
                + (px.blue() as i32 - bg[2] as i32).abs();
            if d > 30 {
                count += 1;
            }
        }
    }
    count
}

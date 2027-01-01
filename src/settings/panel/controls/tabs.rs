// SPDX-License-Identifier: GPL-3.0-only
//! 子页签模型与分段控件几何（ADR 0041 / issue #313）：快捷键页的分组页签与保存页的
//! 「保存 / 预设水印」两个子页签共用同一套外观（`Tab` 几何 + `tab_bar` 布局）。

use crate::i18n::SettingsKey as K;
use crate::overlay::geometry::SelRect;

use super::{CELLPAD, Item, KeyGroup, NAV_W, PAD, TAB_H, TAB_PAD};

/// 「保存」页的两个子页签（issue #313）：保存 / 预设水印。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SaveTab {
    #[default]
    Save,
    Watermark,
}

impl SaveTab {
    pub const ALL: [SaveTab; 2] = [SaveTab::Save, SaveTab::Watermark];

    pub fn title(self) -> &'static str {
        match self {
            SaveTab::Save => K::NavSave.text(),
            // 写「预设水印」而不是「水印」：与工具栏的水印工具区分（issue #313 反馈）
            SaveTab::Watermark => K::WaterPresetTab.text(),
        }
    }
}

/// 子页签归属（快捷键页的分组页签 / 保存页的子页签，共用一个分段控件外观）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TabId {
    Key(KeyGroup),
    Save(SaveTab),
}

impl TabId {
    pub fn title(self) -> &'static str {
        match self {
            TabId::Key(g) => g.title(),
            TabId::Save(s) => s.title(),
        }
    }
}

/// 一个子页签的几何与归属（绘制 / 命中共用）。
#[derive(Debug)]
pub struct Tab {
    pub id: TabId,
    pub rect: SelRect,
}

/// 保存页两个子页签的 specs（`save_rows` / `watermark_rows` 共用）。
pub fn save_tab_specs() -> Vec<(TabId, &'static str)> {
    SaveTab::ALL.iter().map(|t| (TabId::Save(*t), t.title())).collect()
}

/// 子页签位置（UI 重设计）：快捷键页的页签在右上角与节标题同行，
/// 保存页的仍在内容区左上。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TabPlace {
    /// 内容区左上（旧版位置）：紧跟节标题下方。
    TopLeft,
    /// 右上角、与节标题同行（UI 重设计：快捷键页）。
    TopRight,
}

/// 子页签分段控件（快捷键页 / 保存页共用几何）：返回页签行下缘的 y。
/// `specs` 给出每个页签的归属与标题，宽度按最长文字自适应。
pub fn tab_bar(
    y0: i32,
    s: f32,
    specs: &[(TabId, &'static str)],
    bar: &mut Option<SelRect>,
    items: &mut Vec<Item>,
) -> i32 {
    tab_bar_at(y0, s, specs, bar, items, TabPlace::TopLeft)
}

/// 带位置选择的 `tab_bar`：`TopRight` 时靠内容区右缘、且 `y` 就是 `y0`
/// （调用方传节标题行的 y，让它与标题同行）。
pub fn tab_bar_at(
    y0: i32,
    s: f32,
    specs: &[(TabId, &'static str)],
    bar: &mut Option<SelRect>,
    items: &mut Vec<Item>,
    place: TabPlace,
) -> i32 {
    let nav_w = (NAV_W as f32 * s) as i32;
    let pad = (PAD as f32 * s) as i32;
    let cellpad = (CELLPAD as f32 * s) as i32;
    let cell_x0 = nav_w + pad - cellpad;
    let tab_h = (TAB_H as f32 * s) as i32;
    let tab_pad = (TAB_PAD as f32 * s) as i32;
    let spec = crate::render::text::FontSpec::new(15.0 * s);
    let mut max_text = 0f32;
    for (_, title) in specs {
        max_text = max_text.max(crate::render::text::measure(title, &spec).0);
    }
    let tab_w = max_text as i32 + tab_pad * 2;
    let total_w = tab_w * specs.len() as i32;
    // 右上角：靠内容区右缘（右边界 = 面板宽 - PAD）
    let x0 = match place {
        TabPlace::TopLeft => cell_x0,
        TabPlace::TopRight => (crate::settings::panel::controls::W as f32 * s) as i32 - pad - total_w + cellpad,
    };
    for (i, (id, _)) in specs.iter().enumerate() {
        items.push(Item::Tab(Tab {
            id: *id,
            rect: SelRect {
                x: x0 + i as i32 * tab_w,
                y: y0,
                w: tab_w,
                h: tab_h,
            },
        }));
    }
    *bar = Some(SelRect {
        x: x0,
        y: y0,
        w: total_w,
        h: tab_h,
    });
    y0 + tab_h
}

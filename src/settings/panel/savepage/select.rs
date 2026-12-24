// SPDX-License-Identifier: GPL-3.0-only
//! 真下拉的数据层（OUT-2 / ADR 0041；issue #313 字体 / 颜色）：候选选项、当前索引与值、
//! 写回配置、颜色行的色块与色名。列表几何、滚动、悬停 / 点击与绘制在 `super::select_list`。
//! 点开一层列表 → 点选项生效 → 点列表外 / `Esc` 收起；展开期间点击**只**用于选项或收起，
//! 绝不穿透到下层控件（`interact::on_click` 会先问 `on_list_click`）。

use std::borrow::Cow;

use tiny_skia::Pixmap;

use crate::i18n::{self, LangPref, SettingsKey as K};
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::settings::{ExistingFile, SaveFormat};

use super::super::Panel;
use super::super::controls::RowId;

/// 下拉选项类型：静态文案借 `&'static str`，字体族等动态文案 `Owned`。
pub(super) type Opt = Cow<'static, str>;

/// 颜色下拉的色块边长与文字间距（相对 UI 缩放）。
pub(super) const SWATCH_W: f32 = 14.0;
pub(super) const SWATCH_GAP: f32 = 8.0;

/// 下拉候选（顺序即列表顺序，索引用于写回）。
pub(super) fn select_options(_panel: &Panel, id: RowId) -> Vec<Opt> {
    match id {
        RowId::QuickFormat => SaveFormat::ALL.iter().map(|f| Opt::Borrowed(f.title())).collect(),
        RowId::QuickOnExist => ExistingFile::ALL.iter().map(|e| Opt::Borrowed(e.title())).collect(),
        // 界面语言（I18N-1 / ADR 0047）：「跟随系统」随界面语言翻译，语言自称不翻译
        RowId::Lang => LangPref::ALL.iter().map(|p| Opt::Borrowed(lang_label(*p))).collect(),
        // 更新模式（SYS-7 / ADR 0061，issue #282）：三档下拉
        RowId::AutoCheckUpdate => crate::settings::UpdateMode::ALL
            .iter()
            .map(|m| Opt::Borrowed(m.title()))
            .collect(),
        // 字体（issue #313）：复用覆盖层字体列表面板枚举出来的系统字体（缓存，不重复访问系统 API）
        RowId::WaterFont => crate::render::fonts::families()
            .iter()
            .map(|f| Opt::Borrowed(f.as_str()))
            .collect(),
        // 文字颜色（issue #313）：复用取色面板的 12 个快捷色，显示色块 + 色名
        // （十六进制值用户看不懂，改成直白的名称）
        RowId::WaterColor => (0..crate::editor::palette::QUICK.len())
            .map(|i| Opt::Borrowed(color_name(i)))
            .collect(),
        _ => Vec::new(),
    }
}

/// 快捷色名（四语 i18n，顺序与 `editor::palette::QUICK` 一致）。
fn color_name(i: usize) -> &'static str {
    debug_assert_eq!(
        crate::editor::palette::QUICK.len(),
        12,
        "color_name must cover all 12 palette::QUICK entries"
    );
    match i {
        0 => K::WaterColorWhite.text(),
        1 => K::WaterColorBlack.text(),
        2 => K::WaterColorGray.text(),
        3 => K::WaterColorRed.text(),
        4 => K::WaterColorOrange.text(),
        5 => K::WaterColorYellow.text(),
        6 => K::WaterColorGreen.text(),
        7 => K::WaterColorCyan.text(),
        8 => K::WaterColorBlue.text(),
        9 => K::WaterColorPurple.text(),
        10 => K::WaterColorPink.text(),
        _ => K::WaterColorBrown.text(),
    }
}

/// 颜色行的色块（列表项 / 胶囊左侧的小方块）：非颜色行返回 `None`。
pub(super) fn swatch_of(id: RowId, index: usize) -> Option<[u8; 4]> {
    if id == RowId::WaterColor {
        crate::editor::palette::QUICK.get(index).copied()
    } else {
        None
    }
}

/// 画一个小圆角色块（列表项 / 胶囊共用）。
pub(super) fn draw_swatch(pixmap: &mut Pixmap, x: f32, cy: f32, s: f32, color: [u8; 4], border: [u8; 4]) {
    let w = (SWATCH_W * s) as i32;
    rounded_rect(
        pixmap,
        SelRect {
            x: x as i32,
            y: (cy - w as f32 / 2.0) as i32,
            w,
            h: w,
        },
        (2.0 * s).max(1.0),
        color,
        Some(border),
    );
}

/// 语言选项的文字。
fn lang_label(pref: LangPref) -> &'static str {
    match pref.explicit() {
        Some(_) => pref.native_name(),
        None => K::LanguageFollowSystem.text(),
    }
}

/// 当前选中的下标（未匹配返回 `usize::MAX`：不高亮任何项）。
pub(super) fn select_index(panel: &Panel, id: RowId) -> usize {
    match id {
        RowId::QuickFormat => SaveFormat::ALL
            .iter()
            .position(|f| *f == panel.config.quick_save.format)
            .unwrap_or(0),
        RowId::QuickOnExist => ExistingFile::ALL
            .iter()
            .position(|e| *e == panel.config.quick_save.on_exist)
            .unwrap_or(0),
        RowId::Lang => LangPref::ALL
            .iter()
            .position(|p| *p == panel.config.language)
            .unwrap_or(0),
        RowId::AutoCheckUpdate => crate::settings::UpdateMode::ALL
            .iter()
            .position(|m| *m == panel.config.update_mode)
            .unwrap_or_else(|| {
                crate::settings::UpdateMode::ALL
                    .iter()
                    .position(|m| *m == crate::settings::UpdateMode::default())
                    .unwrap_or(0)
            }),
        RowId::WaterFont => {
            let want = panel.config.watermark.font_family();
            crate::render::fonts::families()
                .iter()
                .position(|f| *f == want)
                .unwrap_or(usize::MAX)
        }
        RowId::WaterColor => {
            let c = panel.config.watermark.text_color();
            crate::editor::palette::QUICK
                .iter()
                .position(|q| q[..3] == c[..3])
                .unwrap_or(usize::MAX)
        }
        _ => 0,
    }
}

/// 当前值文字。
pub(super) fn select_value(panel: &Panel, id: RowId) -> Opt {
    match id {
        // 字体：显示配置里的族名（即便系统里没装这个字体，不假装成列表第一项）
        RowId::WaterFont => Opt::Owned(panel.config.watermark.font_family()),
        _ => {
            let opts = select_options(panel, id);
            let idx = select_index(panel, id);
            opts.get(idx).cloned().unwrap_or_else(|| Opt::Borrowed(""))
        }
    }
}

/// 写回选中项（并标记待应用）。
pub(super) fn apply_option(panel: &mut Panel, id: RowId, index: usize) {
    match id {
        RowId::QuickFormat => match SaveFormat::ALL.get(index) {
            Some(f) => panel.config.quick_save.format = *f,
            None => return,
        },
        RowId::QuickOnExist => match ExistingFile::ALL.get(index) {
            Some(e) => panel.config.quick_save.on_exist = *e,
            None => return,
        },
        // 界面语言（I18N-1 / ADR 0047）：**立即生效**。查表是纯内存操作，没有
        // 「重载资源」这回事；面板下一帧重绘就换语言（`layout` 每帧重算，尺寸不变）。
        // 标题栏是 DWM 画的，必须单独重设（它不跟自绘内容走）。
        RowId::Lang => match LangPref::ALL.get(index) {
            Some(p) => {
                panel.config.language = *p;
                i18n::set_current(p.resolve());
                super::super::window::retitle(panel);
            }
            None => return,
        },
        RowId::AutoCheckUpdate => match crate::settings::UpdateMode::ALL.get(index) {
            Some(m) => panel.config.update_mode = *m,
            None => return,
        },
        RowId::WaterFont => match crate::render::fonts::families().get(index) {
            Some(f) => panel.config.watermark.font = f.clone(),
            None => return,
        },
        RowId::WaterColor => match crate::editor::palette::QUICK.get(index) {
            Some(c) => panel.config.watermark.color = *c,
            None => return,
        },
        _ => return,
    }
    panel.config_dirty = true;
}

#[cfg(test)]
mod tests {
    use super::super::select_list::*;
    use super::*;
    use crate::settings::panel::controls::{Item, W};

    fn panel() -> Panel {
        Panel::for_test(
            crate::settings::panel::controls::Section::Save,
            crate::theme::Theme::Light,
        )
    }

    /// 点下拉选项：写回对应枚举、收起列表、标记待应用。
    #[test]
    fn dropdown_applies_option_and_closes() {
        let mut p = panel();
        p.open_select = Some(RowId::QuickFormat);
        let layout = p.layout();
        let list = list_rect(&p, &layout, RowId::QuickFormat).expect("应有列表矩形");
        // 第三项 = .webp
        let r = item_rect(list, 2, p.scale);
        assert!(on_list_click(&mut p, r.x + 4, r.y + 4));
        assert_eq!(p.config.quick_save.format, SaveFormat::Webp);
        assert!(p.open_select.is_none(), "选完应收起");
        assert!(p.config_dirty, "应标记待应用");

        // 另一个下拉同样生效（保留序号策略）
        p.open_select = Some(RowId::QuickOnExist);
        let layout = p.layout();
        let list = list_rect(&p, &layout, RowId::QuickOnExist).expect("应有列表矩形");
        let r = item_rect(list, 1, p.scale);
        assert!(on_list_click(&mut p, r.x + 4, r.y + 4));
        assert_eq!(p.config.quick_save.on_exist, ExistingFile::Overwrite);
    }

    /// 点列表外只收起，不改值（且吞掉点击，不穿透到下层行）。
    #[test]
    fn dropdown_click_outside_only_closes() {
        let mut p = panel();
        p.open_select = Some(RowId::QuickFormat);
        let before = p.config.quick_save.format;
        assert!(on_list_click(&mut p, 5, 5), "应吞掉点击");
        assert_eq!(p.config.quick_save.format, before);
        assert!(p.open_select.is_none());
    }

    /// 列表矩形始终落在面板内，且右对齐到胶囊、不压住胶囊自身。
    #[test]
    fn dropdown_list_fits_inside_panel() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            for id in [RowId::QuickFormat, RowId::QuickOnExist] {
                let mut p = panel();
                p.scale = scale;
                p.open_select = Some(id);
                let layout = p.layout();
                let list = list_rect(&p, &layout, id).expect("应有列表矩形");
                let panel_w = (W as f32 * scale) as i32;
                assert!(
                    list.x >= 0 && list.x + list.w <= panel_w,
                    "@{scale}x 越出面板：{list:?}"
                );
                assert!(
                    list.y >= 0 && list.y + list.h <= layout.height,
                    "@{scale}x 越出面板纵向：{list:?}"
                );
                let row = layout
                    .items
                    .iter()
                    .find_map(|it| match it {
                        Item::Row(r) if r.id == id => Some(r.control),
                        _ => None,
                    })
                    .expect("应有控件区");
                let pill = pill_rect(&p, &find_row(&layout, id).unwrap(), &select_value(&p, id));
                assert!(pill.x >= row.x && pill.x + pill.w <= row.x + row.w, "胶囊应在控件区内");
                // 列表要么全在胶囊下方、要么全在上方（不重叠胶囊）
                assert!(
                    list.y >= pill.y + pill.h || list.y + list.h <= pill.y,
                    "@{scale}x 列表与胶囊重叠：{list:?} / {pill:?}"
                );
            }
        }
    }

    /// 更新模式下拉（SYS-7 / ADR 0061，issue #282）：三档选项与写回、当前值显示。
    /// 选项文案走 `UpdateMode::title()`（随当前界面语言变），不写死中文。
    #[test]
    fn update_mode_dropdown_roundtrip() {
        let mut p = panel();
        use crate::settings::UpdateMode;
        assert_eq!(
            select_options(&p, RowId::AutoCheckUpdate),
            vec![
                Opt::Borrowed(UpdateMode::Off.title()),
                Opt::Borrowed(UpdateMode::Notify.title()),
                Opt::Borrowed(UpdateMode::Silent.title())
            ]
        );
        // 默认值 = 后台静默更新（用户指定）
        assert_eq!(
            select_value(&p, RowId::AutoCheckUpdate),
            UpdateMode::Silent.title(),
            "默认 = 后台静默更新"
        );
        for (i, m) in UpdateMode::ALL.iter().enumerate() {
            apply_option(&mut p, RowId::AutoCheckUpdate, i);
            assert_eq!(p.config.update_mode, *m);
            assert_eq!(select_index(&p, RowId::AutoCheckUpdate), i);
            assert_eq!(select_value(&p, RowId::AutoCheckUpdate), m.title());
            assert!(p.config_dirty);
        }
        // 越界下标不改值
        p.config_dirty = false;
        let before = p.config.update_mode;
        apply_option(&mut p, RowId::AutoCheckUpdate, 99);
        assert_eq!(p.config.update_mode, before);
        assert!(!p.config_dirty);
    }

    /// 字体 / 颜色下拉（issue #313）：选项来自现有字体列表与快捷色板，写回后显示更新。
    #[test]
    fn watermark_font_and_color_dropdowns() {
        let mut p = panel();
        p.save_tab = crate::settings::panel::controls::SaveTab::Watermark;
        let fonts = crate::render::fonts::families();
        let opts = select_options(&p, RowId::WaterFont);
        assert_eq!(opts.len(), fonts.len(), "字体选项应复用系统字体列表");
        assert_eq!(select_value(&p, RowId::WaterFont), p.config.watermark.font_family());
        apply_option(&mut p, RowId::WaterFont, 0);
        assert_eq!(p.config.watermark.font, fonts[0]);

        let colors = select_options(&p, RowId::WaterColor);
        assert_eq!(colors.len(), crate::editor::palette::QUICK.len());
        assert_eq!(
            select_value(&p, RowId::WaterColor),
            K::WaterColorWhite.text(),
            "默认白字应显示色名而不是十六进制"
        );
        assert_eq!(swatch_of(RowId::WaterColor, 0), Some([255, 255, 255, 255]));
        assert_eq!(swatch_of(RowId::WaterFont, 0), None, "非颜色行不画色块");
        apply_option(&mut p, RowId::WaterColor, 1);
        assert_eq!(p.config.watermark.color[..3], crate::editor::palette::QUICK[1][..3]);
    }

    /// 长列表（字体）只画看得下的几项且能滚动，不越出面板。
    #[test]
    fn long_list_is_capped_and_scrollable() {
        let mut p = panel();
        p.save_tab = crate::settings::panel::controls::SaveTab::Watermark;
        let layout = p.layout();
        p.open_select = Some(RowId::WaterFont);
        let list = list_rect(&p, &layout, RowId::WaterFont).expect("应有列表矩形");
        let visible = visible_count(&p, &layout, RowId::WaterFont);
        assert!(visible <= MAX_VISIBLE, "可见项应受限：{visible}");
        assert!(list.y >= 0 && list.y + list.h <= layout.height, "长列表应落在面板内");
        let before = p.select_scroll;
        assert!(on_list_wheel(&mut p, -120), "应可向下滚动");
        assert_eq!(p.select_scroll, before + 1);
        assert!(on_list_wheel(&mut p, 120), "应可滚回");
        assert_eq!(p.select_scroll, before);
    }
}

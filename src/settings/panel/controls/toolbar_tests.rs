// SPDX-License-Identifier: GPL-3.0-only
//! 工具栏页布局测试（UI 重设计 / ADR 0069）：量宽自适应、并排横排与整页高度守门。
//! 从 `toolbar_layout` 拆出（那边 + 测试块超单文件 300 行上限）。

#[cfg(test)]
mod tests {
    use crate::i18n::Lang;
    use crate::render::text::{self, FontSpec};
    use crate::settings::panel::controls::toolbar_layout::{BTN_PAD, toolbar_columns};
    use crate::settings::panel::controls::{
        CONTENT_HEADER_H, GROUP_H, H, Item, NAV_W, PAD, RowId, Section, TOOLBAR_BTN_GAP, TOOLBAR_BTN_H,
        TOOLBAR_GROUP_GAP, TOOLBAR_PREVIEW_H, W, layout,
    };
    use crate::settings::{ToolbarGroup, ToolbarSlot};
    use std::sync::Arc;

    fn label_spec(lang: Lang, s: f32) -> FontSpec {
        FontSpec::from_parts(&Arc::from(lang.ui_family()), 15.0 * s, false, false)
    }

    /// 四门语言 × 四档缩放：每个按钮的标签都放得进按钮宽（不靠省略号掩盖溢出）。
    #[test]
    fn toolbar_columns_fit_labels_for_every_language() {
        for lang in Lang::ALL {
            for s in [1.0f32, 1.25, 1.5, 2.0] {
                let w = (W as f32 * s) as i32;
                let gap = (TOOLBAR_BTN_GAP as f32 * s) as i32;
                let width = w - (NAV_W as f32 * s) as i32 - 2 * (PAD as f32 * s) as i32;
                let cols = toolbar_columns(lang, s, width);
                assert!(
                    (2..=ToolbarGroup::MAX_COLUMNS).contains(&cols),
                    "{lang:?} @{s}x：列数 {cols} 超出范围"
                );
                let cell_w = (width - gap * (cols as i32 - 1)) / cols as i32;
                let spec = label_spec(lang, s);
                for slot in ToolbarSlot::all() {
                    let label = slot.label_in(lang);
                    let (lw, _) = text::measure(label, &spec);
                    assert!(
                        lw as i32 + (BTN_PAD as f32 * s) as i32 * 2 <= cell_w,
                        "{lang:?} @{s}x：按钮文字「{label}」量宽 {lw} 放不进按钮（cell_w {cell_w}，{cols} 列）"
                    );
                }
            }
        }
    }

    /// 中文按设计稿排 6 列；英文 / 日文按量宽自适应（不掉到 4 列以下）。
    #[test]
    fn toolbar_columns_follow_label_width() {
        let width = W - NAV_W - PAD * 2;
        assert_eq!(toolbar_columns(Lang::ZhHans, 1.0, width), 6, "中文应按设计稿排 6 列");
        for lang in Lang::ALL {
            let cols = toolbar_columns(lang, 1.0, width);
            assert!((4..=6).contains(&cols), "{lang:?} 列数应不小于 4，实际 {cols}");
        }
    }

    /// 颜色与输出必须并排同一横排（设计稿）：两组组头同 y、按钮同 y、颜色 3 枚在左输出 2 枚在右。
    #[test]
    fn colors_and_output_share_one_row() {
        let l = layout(Section::Toolbar, 1.0);
        let row_of = |id: RowId| {
            l.items
                .iter()
                .find_map(|it| match it {
                    Item::Row(r) if r.id == id => Some(r),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("缺少 {id:?}"))
        };
        let hc = row_of(RowId::ToolbarGroup(ToolbarGroup::Colors));
        let ho = row_of(RowId::ToolbarGroup(ToolbarGroup::Output));
        assert_eq!(hc.rect.y, ho.rect.y, "颜色与输出组头应同 y（并排）");
        let c1 = row_of(RowId::Toolbar(ToolbarSlot::Color(0)));
        let pin = row_of(RowId::Toolbar(ToolbarSlot::Pin));
        assert_eq!(c1.rect.y, pin.rect.y, "颜色与输出的按钮应同 y");
        assert!(
            c1.rect.x < pin.rect.x,
            "颜色应在左、输出应在右：{} vs {}",
            c1.rect.x,
            pin.rect.x
        );
        // 颜色三枚连续、输出两枚连续，且两组不重叠
        assert!(
            row_of(RowId::Toolbar(ToolbarSlot::Color(0))).rect.x < row_of(RowId::Toolbar(ToolbarSlot::Color(1))).rect.x
        );
        assert!(
            row_of(RowId::Toolbar(ToolbarSlot::Color(2))).rect.x + row_of(RowId::Toolbar(ToolbarSlot::Color(2))).rect.w
                <= row_of(RowId::Toolbar(ToolbarSlot::Pin)).rect.x
        );
    }

    /// 预览条 + 五组后整页仍在 H 内，且页脚提示不会被最后一排按钮压住。
    #[test]
    fn toolbar_page_fits_height_for_every_language() {
        for lang in Lang::ALL {
            for s in [1.0f32, 1.25, 1.5, 2.0] {
                let width = (W as f32 * s) as i32 - (NAV_W as f32 * s) as i32 - 2 * (PAD as f32 * s) as i32;
                let cols = toolbar_columns(lang, s, width) as i32;
                let group_h = (GROUP_H as f32 * s) as i32;
                let btn_h = (TOOLBAR_BTN_H as f32 * s) as i32;
                let gap = (TOOLBAR_GROUP_GAP as f32 * s) as i32;
                let mut bottom = (CONTENT_HEADER_H as f32 * s) as i32 + (TOOLBAR_PREVIEW_H as f32 * s) as i32 + gap;
                // 工具 / 编辑 满行两组
                for g in [ToolbarGroup::Tools, ToolbarGroup::Edit] {
                    bottom += group_h + g.slots().len().div_ceil(cols as usize) as i32 * btn_h + gap;
                }
                // 颜色 + 输出并排一行、文件一行
                bottom += group_h + btn_h + gap;
                bottom += group_h + ToolbarGroup::File.slots().len().div_ceil(cols as usize) as i32 * btn_h;
                let hint_y = (H as f32 * s) as i32 - (26.0 * s) as i32;
                assert!(
                    bottom as f32 + 4.0 * s <= hint_y as f32,
                    "{lang:?} @{s}x：内容底 {bottom} 压到页脚提示 {hint_y}（{cols} 列）"
                );
            }
        }
    }

    /// 布局中的行顺序：预览条 → 工具组头+槽位 → 编辑组头+槽位 → 颜色组头+槽位 → 输出组头+槽位 → 文件组头+槽位。
    #[test]
    fn toolbar_rows_cover_all_slots_in_order() {
        let l = layout(Section::Toolbar, 1.0);
        let ids: Vec<RowId> = l
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Row(r) => Some(r.id),
                _ => None,
            })
            .collect();
        let mut want = vec![RowId::ToolbarPreview];
        for g in [
            ToolbarGroup::Tools,
            ToolbarGroup::Edit,
            ToolbarGroup::Colors,
            ToolbarGroup::Output,
            ToolbarGroup::File,
        ] {
            want.push(RowId::ToolbarGroup(g));
            want.extend(g.slots().iter().map(|s| RowId::Toolbar(*s)));
        }
        assert_eq!(ids, want, "工具栏页行顺序应与并排版式一致");
    }
}

#[cfg(test)]
mod tests {
    use crate::settings::panel::controls::*;

    /// 快捷键页两列（ADR 0041：标签左、键帽右）：同一视觉行最多两项，且每组只排自己的项。
    #[test]
    fn hotkeys_use_two_columns() {
        for s in [1.0f32, 1.5, 2.0] {
            for g in KeyGroup::ALL {
                let l = layout_with(Section::Hotkeys, s, g);
                let mut ys: std::collections::BTreeMap<i32, usize> = std::collections::BTreeMap::new();
                let mut n = 0;
                for item in &l.items {
                    let Item::Row(r) = item else { continue };
                    if r.kind == RowKind::KeyCap {
                        n += 1;
                        *ys.entry(r.rect.y).or_insert(0) += 1;
                    }
                }
                let want = rows_of(g).count();
                assert_eq!(n, want, "@{s}x {:?} 组应有 {want} 项", g);
                assert!(ys.values().all(|&c| c <= 2), "@{s}x {:?} 同一行不应超过两项", g);
                assert!(ys.len() <= 6, "@{s}x {:?} 行数应受控：{}", g, ys.len());
            }
        }
    }

    /// 保存页的两个子页签（issue #313）：保存 / 预设水印，都在固定高内且行集合正确。
    #[test]
    fn save_page_has_two_sub_tabs_and_watermark_rows_fit() {
        // 子页签写「预设水印」而不是「水印」：与工具栏水印工具区分
        assert_eq!(SaveTab::Watermark.title(), K::WaterPresetTab.text());
        for s in [1.0f32, 1.5, 2.0] {
            // 新文案「预设水印」更长：子页签不重叠、不越出面板（与 `tabs_sit_in_one_row` 同口径）
            let l0 = layout_full(Section::Save, s, KeyGroup::Capture, SaveTab::Save);
            let tab_items: Vec<&Tab> = l0
                .items
                .iter()
                .filter_map(|it| match it {
                    Item::Tab(t) => Some(t),
                    _ => None,
                })
                .collect();
            assert_eq!(
                tab_items.iter().map(|t| t.id).collect::<Vec<_>>(),
                SaveTab::ALL.iter().map(|t| TabId::Save(*t)).collect::<Vec<_>>(),
                "@{s}x 保存页应有两个子页签"
            );
            for w in tab_items.windows(2) {
                assert!(
                    w[0].rect.x + w[0].rect.w <= w[1].rect.x,
                    "@{s}x 子页签重叠：{:?} / {:?}",
                    w[0].rect,
                    w[1].rect
                );
            }
            let nav_w = (NAV_W as f32 * s) as i32;
            let right = (W as f32 * s) as i32;
            for t in &tab_items {
                assert!(t.rect.x >= nav_w, "@{s}x 子页签应在导航栏右侧：{:?}", t.rect);
                assert!(t.rect.x + t.rect.w <= right, "@{s}x 子页签越出面板：{:?}", t.rect);
            }
            for tab in SaveTab::ALL {
                let l = layout_full(Section::Save, s, KeyGroup::Capture, tab);
                assert!(l.height <= (H as f32 * s) as i32, "@{s}x Save/{tab:?} 内容超过固定高");
                if tab == SaveTab::Watermark {
                    let rows: Vec<RowId> = l
                        .items
                        .iter()
                        .filter_map(|it| match it {
                            Item::Row(r) => Some(r.id),
                            _ => None,
                        })
                        .collect();
                    assert_eq!(
                        rows,
                        vec![
                            RowId::WaterTopLeft,
                            RowId::WaterTopRight,
                            RowId::WaterBottomLeft,
                            RowId::WaterBottomRight,
                            RowId::WaterFont,
                            RowId::WaterColor,
                            RowId::WaterBgAlpha,
                            RowId::WaterHint,
                        ]
                    );
                }
            }
        }
    }

    /// 子页签（ADR 0041）：三个页签同在一行、互不重叠、向右递增，且都落在内容区内。
    #[test]
    fn tabs_sit_in_one_row() {
        for s in [1.0f32, 1.5, 2.0] {
            let l = layout(Section::Hotkeys, s);
            let tabs: Vec<&Tab> = l
                .items
                .iter()
                .filter_map(|it| match it {
                    Item::Tab(t) => Some(t),
                    _ => None,
                })
                .collect();
            assert_eq!(tabs.len(), KeyGroup::ALL.len(), "@{s}x 应有三个子页签");
            assert_eq!(
                tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
                KeyGroup::ALL.iter().map(|g| TabId::Key(*g)).collect::<Vec<_>>(),
                "@{s}x 页签顺序应与 ALL 一致"
            );
            let h = (TAB_H as f32 * s) as i32;
            assert!(tabs.iter().all(|t| t.rect.h == h), "@{s}x 页签高度应一致");
            assert!(tabs.iter().all(|t| t.rect.y == tabs[0].rect.y), "@{s}x 应同一行");
            for w in tabs.windows(2) {
                assert!(
                    w[0].rect.x + w[0].rect.w <= w[1].rect.x,
                    "@{s}x 页签重叠：{:?} / {:?}",
                    w[0].rect,
                    w[1].rect
                );
            }
            let nav_w = (NAV_W as f32 * s) as i32;
            let right = (W as f32 * s) as i32;
            for t in &tabs {
                assert!(t.rect.x >= nav_w, "@{s}x 页签应在导航栏右侧：{:?}", t.rect);
                assert!(t.rect.x + t.rect.w <= right, "@{s}x 页签越出面板：{:?}", t.rect);
            }
        }
    }

    /// 分组完整性（ADR 0041）：三组合集必须恰好盖住 `KEY_ROWS`，且一行只属一组。
    /// 漏归组的新行会在面板上直接消失（改表忘填 group 的静默错）。
    #[test]
    fn every_key_row_belongs_to_exactly_one_group() {
        let mut seen: Vec<RowId> = Vec::new();
        for g in KeyGroup::ALL {
            for spec in rows_of(g) {
                assert!(!seen.contains(&spec.id), "{:?} 同时出现在多个组里", spec.id);
                seen.push(spec.id);
            }
        }
        assert_eq!(seen.len(), KEY_ROWS.len(), "有行没归组（或归了不存在的组）");
        for spec in &KEY_ROWS {
            assert!(seen.contains(&spec.id), "{:?} 没有被任何子页签收录", spec.id);
        }
    }

    /// 快捷键单元格（ADR 0041）：标签左、键帽右，两者同一行；键帽框垂直居中且不高出单元格。
    #[test]
    fn keycap_label_and_caps_side_by_side() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let l = layout(Section::Hotkeys, scale);
            for item in &l.items {
                let Item::Row(r) = item else { continue };
                if r.kind != RowKind::KeyCap {
                    continue;
                }
                let top_gap = r.control.y - r.rect.y;
                let bottom_gap = r.rect.y + r.rect.h - (r.control.y + r.control.h);
                assert!((top_gap - bottom_gap).abs() <= 2, "{:?} @{scale}x 键帽应垂直居中", r.id);
                assert!(r.control.h <= r.rect.h, "{:?} @{scale}x 键帽不应高出单元格", r.id);
                assert!(r.control.x > r.rect.x, "{:?} @{scale}x 键帽应在标签右侧", r.id);
            }
        }
    }

    /// 底部两行（全部恢复默认 / 提示）**固定在右下角**（ADR 0041）：
    /// 三组行数不同（2/3/6 行），但两行的 y 必须完全一致——否则切页签时会上下跳。
    #[test]
    fn hotkey_footer_is_pinned_across_groups() {
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            let mut seen: Vec<((i32, i32), (i32, i32))> = Vec::new();
            for g in KeyGroup::ALL {
                let l = layout_with(Section::Hotkeys, s, g);
                let mut btn = None;
                let mut hint = None;
                for item in &l.items {
                    let Item::Row(r) = item else { continue };
                    match r.id {
                        RowId::ResetKeys => btn = Some((r.rect.x, r.rect.y)),
                        RowId::Widenote => hint = Some((r.rect.x, r.rect.y)),
                        _ => {}
                    }
                }
                let (btn, hint) = (btn.expect("应有全部恢复默认"), hint.expect("应有提示行"));
                // 右对齐到内容区右缘、贴底部（两行 + 下边距）
                assert_eq!(btn.0 + 0, hint.0, "@{s}x 两行应同一左缘（整行行）");
                assert_eq!(btn.0, (NAV_W as f32 * s) as i32, "@{s}x 底块应占整行宽度");
                let row_h = (ROW_H as f32 * s) as i32;
                assert_eq!(hint.1, btn.1 + row_h, "@{s}x 提示行应在按钮下方一行");
                let bottom = hint.1 + row_h;
                assert!(bottom <= (H as f32 * s) as i32, "@{s}x 底块超出面板：{bottom}");
                assert!(
                    bottom >= (H as f32 * s) as i32 - (PAD as f32 * s) as i32 - 2,
                    "@{s}x 底块应贴底而不是跟着内容走：{bottom}"
                );
                seen.push((btn, hint));
            }
            for w in seen.windows(2) {
                assert_eq!(w[0], w[1], "@{s}x 切组后底块位置变了：{:?} vs {:?}", w[0], w[1]);
            }
        }
    }
}

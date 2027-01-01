#[cfg(test)]
mod tests {
    use crate::settings::panel::controls::*;

    #[test]
    fn each_section_has_its_rows() {
        for sec in Section::ALL {
            let l = layout(sec, 1.0);
            let rows: Vec<_> = l
                .items
                .iter()
                .filter_map(|i| match i {
                    Item::Row(r) => Some(r.id),
                    _ => None,
                })
                .collect();
            let expected = match sec {
                Section::General => vec![
                    // UI 重设计：两个分组标题 + 单列卡片（启动与操作 / 截图行为 / 底部日志与配置路径）
                    RowId::TitleGeneralStartup,
                    RowId::Autostart,
                    RowId::ConfirmCancel,
                    RowId::Lang,
                    RowId::TitleGeneralCapture,
                    RowId::WindowSnap,
                    RowId::ControlSnap,
                    RowId::ColorPicker,
                    RowId::KeyHints,
                    RowId::DoubleClick,
                    RowId::PinPosCenter,
                    RowId::OpenLogFolder,
                    RowId::ConfigPath,
                ],
                Section::Hotkeys => {
                    // 子页签当前组（默认「截图」）的键帽 + 底部两行
                    let mut want: Vec<RowId> = rows_of(KeyGroup::Capture).map(|s| s.id).collect();
                    // UI 重设计：底部提示在左、按钮在右同一行，行顺序是提示在前
                    want.push(RowId::Widenote);
                    want.push(RowId::ResetKeys);
                    want
                }
                Section::Save => vec![
                    RowId::SaveNotify,
                    RowId::SaveCopy,
                    RowId::QuickDir,
                    RowId::QuickName,
                    RowId::QuickFormat,
                    RowId::QuickOnExist,
                    RowId::QuickPreview,
                    RowId::SaveOpenFolder,
                    RowId::VarHelp,
                ],
                Section::Appearance => vec![
                    // UI 重设计：两个分组小标题（纯展示、不可点）
                    RowId::TitleTheme,
                    RowId::ThemeFollow,
                    RowId::ThemeLight,
                    RowId::ThemeDark,
                    RowId::TitleScale,
                    RowId::UiScaleAuto,
                    RowId::UiScale100,
                    RowId::UiScale125,
                    RowId::UiScale150,
                    RowId::UiScale175,
                    RowId::UiScale200,
                ],
                Section::About => vec![
                    RowId::About,
                    RowId::Homepage,
                    RowId::Repo,
                    RowId::Licenses,
                    RowId::CheckUpdate,
                    RowId::AutoCheckUpdate,
                    RowId::Reward,
                ],
                Section::Toolbar => {
                    // UI 重设计：预览条 + 组头 + 组内每枚图标按钮。
                    // 版式顺序按设计稿：工具 / 编辑满行，颜色与输出并排（组头在前），文件最后。
                    let mut rows = vec![RowId::ToolbarPreview];
                    for g in [
                        ToolbarGroup::Tools,
                        ToolbarGroup::Edit,
                        ToolbarGroup::Colors,
                        ToolbarGroup::Output,
                        ToolbarGroup::File,
                    ] {
                        rows.push(RowId::ToolbarGroup(g));
                        rows.extend(g.slots().iter().map(|s| RowId::Toolbar(*s)));
                    }
                    rows
                }
            };
            assert_eq!(rows, expected, "节 {sec:?} 行集合错误");
        }
    }

    /// 快捷键行（ADR 0041：标签左、键帽右）：键帽框固定宽、清除按钮在框外侧不压键帽；
    /// 标签在框左且不与键帽重叠。
    #[test]
    fn keycap_rows_have_clear_button() {
        for scale in [1.0f32, 1.5, 2.0] {
            for g in KeyGroup::ALL {
                let l = layout_with(Section::Hotkeys, scale, g);
                for item in &l.items {
                    let Item::Row(r) = item else { continue };
                    if r.kind == RowKind::KeyCap {
                        assert!(r.clear.w > 0 && r.clear.h > 0, "{:?} 应有清除按钮", r.id);
                        assert!(
                            r.control.x + r.control.w <= r.clear.x,
                            "@{scale}x {:?} 键帽框不应与清除按钮重叠",
                            r.id
                        );
                        assert!(r.clear.x + r.clear.w <= r.rect.x + r.rect.w, "清除按钮越出单元格");
                        // 标签区：从单元格左内缘到键帽框左缘，必须放得下真实字宽
                        let spec = crate::render::text::FontSpec::new(16.0 * scale);
                        let (lw, _) = crate::render::text::measure(r.label, &spec);
                        let avail = (r.control.x - (r.rect.x + r.label_pad)) as f32;
                        assert!(lw <= avail, "@{scale}x「{}」宽 {lw}px，超过标签区 {avail}px", r.label);
                    } else {
                        assert_eq!(r.clear.w, 0, "{:?} 非键帽行不应有清除按钮", r.id);
                    }
                }
            }
        }
    }

    /// 任意缩放下键帽框都能装下最长的组合键文本（`Shift+F1`）与捕获提示（`按下新键…`）。
    #[test]
    fn keycap_keeps_usable_width_at_any_scale() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let spec = crate::render::text::FontSpec::new(16.0 * scale);
            let need = ["Shift+F1", "按下新键…"]
                .iter()
                .map(|t| crate::render::text::measure(t, &spec).0)
                .fold(0.0f32, f32::max);
            let l = layout(Section::Hotkeys, scale);
            for item in &l.items {
                if let Item::Row(r) = item
                    && r.kind == RowKind::KeyCap
                {
                    assert!(
                        r.control.w as f32 >= need + 8.0 * scale,
                        "{:?} 在 {scale}x 下键帽过窄：{} < {need}",
                        r.id,
                        r.control.w
                    );
                    assert!(r.clear.w >= 20, "{:?} 在 {scale}x 下清除按钮过小", r.id);
                }
            }
        }
    }
}

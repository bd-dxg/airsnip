#[cfg(test)]
mod tests {
    use crate::settings::panel::controls::*;

    #[test]
    fn layout_has_nav_and_rows() {
        let l = layout(Section::General, 1.0);
        let nav: Vec<_> = l
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Nav(s) => Some(*s),
                _ => None,
            })
            .collect();
        assert_eq!(nav, Section::ALL);
        let rows: Vec<_> = l
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Row(r) => Some(r.id),
                _ => None,
            })
            .collect();
        assert!(rows.contains(&RowId::Autostart));
        assert!(rows.contains(&RowId::Lang));
        assert!(l.height > 0);
    }

    /// 桌面窗口比例：任何分类页的内容都不得把窗口撑高（宽必须大于高），
    /// 行数最多的快捷键页（三列排布后 6 行 + 2 行）也必须落在固定高内。
    #[test]
    fn panel_stays_landscape_for_every_section() {
        for s in [1.0f32, 1.5, 2.0] {
            for sec in Section::ALL {
                let l = layout(sec, s);
                assert!(
                    l.height <= (H as f32 * s) as i32,
                    "{sec:?} @{s}x 内容 {} 超过固定高",
                    l.height
                );
                assert!(
                    l.height < (W as f32 * s) as i32,
                    "{sec:?} @{s}x 变成高 ≥ 宽：{} vs {}",
                    l.height,
                    (W as f32 * s) as i32
                );
            }
            assert_eq!(
                layout(Section::Hotkeys, s).height,
                (H as f32 * s) as i32,
                "@{s}x 快捷键页应落在固定高内"
            );
        }
    }

    #[test]
    fn rows_do_not_overlap_nav() {
        let l = layout(Section::Hotkeys, 1.0);
        for item in &l.items {
            if let Item::Row(r) = item {
                assert!(r.rect.x >= NAV_W, "内容行不得进入导航区：{r:?}");
            }
        }
    }

    /// 通用页的标签必须横得下（含新增的「长截图日志（不含密码，可删）」）：
    /// 标准行的标签区 = 从 `rect.x + label_pad` 到控件区左缘，超了会和右侧控件叠在一起。
    #[test]
    fn general_labels_fit_before_controls() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let spec = crate::render::text::FontSpec::new(16.0 * scale);
            let l = layout(Section::General, scale);
            let mut avail = 0i32;
            for item in &l.items {
                let Item::Row(r) = item else { continue };
                // 分组小标题是纯展示行（无控件区），不参与「标签不压控件」检查
                if r.kind == RowKind::GroupTitle {
                    continue;
                }
                let (lw, _) = crate::render::text::measure(r.label, &spec);
                let w = r.control.x - (r.rect.x + r.label_pad);
                assert!(lw <= w as f32, "@{scale}x「{}」宽 {lw}px，超过标签区 {w}px", r.label);
                // 配置文件路径是撑到内容区右缘的宽行（ADR 0067），不能当作标准行的标签区宽度
                if r.id != RowId::ConfigPath {
                    avail = w;
                }
            }
            // 开关行文案随状态变（ADR 0036）：动态写法同样要放得下
            for text in ["贴图位置·屏幕中间", "双击选区空白·贴到屏幕"] {
                let (lw, _) = crate::render::text::measure(text, &spec);
                assert!(lw <= avail as f32, "@{scale}x 动态文案「{text}」超过标签区 {avail}px");
            }
        }
    }

    #[test]
    fn about_reward_row_is_taller_than_standard() {
        let l = layout(Section::About, 1.0);
        let reward = l
            .items
            .iter()
            .find_map(|i| match i {
                Item::Row(r) if r.id == RowId::Reward => Some(r),
                _ => None,
            })
            .expect("关于页应有支持项目行");
        assert_eq!(reward.rect.h, QR_ROW_H, "赞赏码行高度应为 QR_ROW_H");
        assert_eq!(reward.control.h, QR_ROW_H, "控件区高度应与行一致");
    }

    /// 「工具栏」页图标按钮必须容得下按钮文字（15px，居中不溢出）。
    /// 用真实字体量宽，改标签或改列数时能当场报错；每档缩放都查（按钮宽是整除，
    /// 余数随缩放变化，1.0 下放得下不等于 1.5 下也放得下）。
    #[test]
    fn toolbar_buttons_fit_labels() {
        let total = crate::settings::ToolbarSlot::all().count();
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let l = layout(Section::Toolbar, scale);
            let mut cells = 0;
            for item in &l.items {
                let Item::Row(r) = item else { continue };
                let RowId::Toolbar(slot) = r.id else { continue };
                cells += 1;
                let spec = crate::render::text::FontSpec::new(15.0 * scale);
                let (label_w, _) = crate::render::text::measure(slot.label(), &spec);
                let avail =
                    r.rect.w as f32 - 2.0 * (crate::settings::panel::controls::toolbar_layout::BTN_PAD as f32 * scale);
                assert!(
                    label_w <= avail,
                    "@{scale}x 「{}」宽 {label_w}px，超过按钮可用宽度 {avail}px",
                    slot.label()
                );
                assert!(
                    r.rect.w > 0 && r.rect.h > 0,
                    "@{scale}x 「{}」按钮尺寸非法",
                    slot.label()
                );
            }
            assert_eq!(cells, total, "@{scale}x 每个元素都应有图标按钮");
        }
    }

    #[test]
    fn window_is_wider_than_tall() {
        for sec in Section::ALL {
            let l = layout(sec, 1.0);
            assert!(W > l.height, "{sec:?} 窗口应横向（宽 {W} vs 高 {}）", l.height);
        }
    }

    #[test]
    fn rows_fit_inside_window_at_any_scale() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let w = (W as f32 * scale) as i32;
            for sec in Section::ALL {
                let l = layout(sec, scale);
                for item in &l.items {
                    if let Item::Row(r) = item {
                        assert!(r.rect.x + r.rect.w <= w, "{sec:?} 行超出右边界");
                        assert!(r.rect.y + r.rect.h <= l.height, "{sec:?} 行超出下边界");
                        if matches!(r.kind, RowKind::GroupTitle | RowKind::ToolbarPreview) {
                            // 分组小标题与工具栏预览条是纯展示行：`control` / `hover` 按约定是空矩形
                            // （不参与命中），但 `rect` 本身必须在内容区内且非空。
                            // 之前只把它从 `control` 断言里摘出去、不补自己的断言，
                            // 等于把这行从检查范围里放走了。
                            assert!(r.rect.w > 0 && r.rect.h > 0, "{:?} @{scale}x 纯展示行尺寸非法", r.id);
                            assert!(
                                r.rect.x >= (NAV_W as f32 * scale) as i32,
                                "{:?} @{scale}x 纯展示行应落在内容区内",
                                r.id
                            );
                            assert!(
                                r.control.w == 0 && r.control.h == 0,
                                "{:?} @{scale}x 纯展示行不应有控件区（会拦点击）",
                                r.id
                            );
                            assert!(
                                r.hover.w == 0 && r.hover.h == 0,
                                "{:?} @{scale}x 纯展示行不应有悬停区",
                                r.id
                            );
                        } else {
                            assert!(r.control.x >= r.rect.x, "{:?} @{scale}x 控件区应在行内", r.id);
                        }
                    }
                }
            }
        }
    }
}

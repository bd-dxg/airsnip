// SPDX-License-Identifier: GPL-3.0-only
//! 设置面板离屏渲染测试（ADR 0041）· 通用页 / 关于页 / 保存页：每行都要真有墨。
//!
//! 从 `render_tests.rs` 拆出（超 300 行）：公共工具在 `render_util`。

use super::render_util::{ink_of, paint, panel_for_test};
use crate::settings::panel::controls::{Item, KeyGroup, RowKind, Section};

/// 长截图日志那一行（SYS-9 / ADR 0046）渲染过一遍：标签与按钮都得有墨。
/// 「新加一行但忘了画」是 `RowKind` 分支漏掉的典型症状（整行空白）。
#[test]
fn general_page_paints_log_folder_row() {
    use crate::overlay::geometry::SelRect;
    use crate::settings::panel::controls::RowId;
    for theme in [crate::theme::Theme::Light, crate::theme::Theme::Dark] {
        let panel = panel_for_test(Section::General, theme, KeyGroup::Capture);
        let (pm, layout) = paint(&panel);
        let bg = panel.palette.bg;
        let row = layout
            .items
            .iter()
            .find_map(|it| match it {
                Item::Row(r) if r.id == RowId::OpenLogFolder => Some(r),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{theme:?} 通用页应有「打开日志文件夹」行"));
        let label_rect = SelRect {
            x: row.rect.x + row.label_pad,
            y: row.rect.y,
            w: row.control.x - (row.rect.x + row.label_pad),
            h: row.rect.h,
        };
        assert!(
            ink_of(&pm, label_rect, bg) > 10,
            "{theme:?} 日志行标签没画出来：{label_rect:?}"
        );
        let btn = crate::settings::panel::buttons::button_rect(&panel, row);
        assert!(
            ink_of(&pm, btn, bg) > 10,
            "{theme:?}「打开日志文件夹」按钮没画出来：{btn:?}"
        );
    }
}

/// 通用页「配置文件位置」行（ADR 0067）渲染过一遍：左侧标签与右侧路径值都得有墨。
/// 与日志行同一道守门：漏画 `RowKind` 分支会整行空白。
#[test]
fn general_page_paints_config_path_row() {
    use crate::overlay::geometry::SelRect;
    use crate::settings::panel::controls::RowId;
    for theme in [crate::theme::Theme::Light, crate::theme::Theme::Dark] {
        let panel = panel_for_test(Section::General, theme, KeyGroup::Capture);
        let (pm, layout) = paint(&panel);
        let bg = panel.palette.bg;
        let row = layout
            .items
            .iter()
            .find_map(|it| match it {
                Item::Row(r) if r.id == RowId::ConfigPath => Some(r),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{theme:?} 通用页应有「配置文件位置」行"));
        let label_rect = SelRect {
            x: row.rect.x + row.label_pad,
            y: row.rect.y,
            w: row.control.x - (row.rect.x + row.label_pad),
            h: row.rect.h,
        };
        assert!(
            ink_of(&pm, label_rect, bg) > 10,
            "{theme:?} 配置路径行标签没画出来：{label_rect:?}"
        );
        assert!(
            ink_of(&pm, row.control, bg) > 10,
            "{theme:?} 配置路径值没画出来：{:?}",
            row.control
        );
    }
}

/// 关于页的「官网」行（唯一官方下载渠道）渲染过一遍：左侧标签与右侧域名链接都得有墨。
/// 回归背景：关于页是第二高的页（520 里用了 516），新加一行若算错高度会让它落到
/// 固定窗口底缘外——几何测试看得见、真界面被裁掉。
#[test]
fn about_page_paints_homepage_row() {
    use crate::overlay::geometry::SelRect;
    use crate::settings::panel::controls::RowId;
    for theme in [crate::theme::Theme::Light, crate::theme::Theme::Dark] {
        let panel = panel_for_test(Section::About, theme, KeyGroup::Capture);
        let (pm, layout) = paint(&panel);
        let bg = panel.palette.bg;
        let row = layout
            .items
            .iter()
            .find_map(|it| match it {
                Item::Row(r) if r.id == RowId::Homepage => Some(r),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{theme:?} 关于页应有「官网」行"));
        let label_rect = SelRect {
            x: row.rect.x + row.label_pad,
            y: row.rect.y,
            w: row.control.x - (row.rect.x + row.label_pad),
            h: row.rect.h,
        };
        assert!(
            ink_of(&pm, label_rect, bg) > 10,
            "{theme:?} 「官网」标签没画出来：{label_rect:?}"
        );
        assert!(
            ink_of(&pm, row.control, bg) > 10,
            "{theme:?} 官网域名链接没画出来：{:?}",
            row.control
        );
    }
}

/// 工具栏页（UI 重设计）渲染过一遍：顶部预览条、第一组组头与第一枚图标按钮都得有墨。
/// 预览条与按钮是新 `RowKind` 分支，漏画会整块空白。
#[test]
fn toolbar_page_paints_preview_groups_and_buttons() {
    use crate::overlay::geometry::SelRect;
    use crate::settings::panel::controls::RowId;
    for theme in [crate::theme::Theme::Light, crate::theme::Theme::Dark] {
        let panel = panel_for_test(Section::Toolbar, theme, KeyGroup::Capture);
        let (pm, layout) = paint(&panel);
        let bg = panel.palette.bg;
        let row_of = |want: RowId| {
            layout
                .items
                .iter()
                .find_map(|it| match it {
                    Item::Row(r) if r.id == want => Some(r),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{theme:?} 工具栏页应有 {want:?} 行"))
        };
        let preview = row_of(RowId::ToolbarPreview);
        assert!(
            ink_of(&pm, preview.rect, bg) > 30,
            "{theme:?} 预览条没画出来：{:?}",
            preview.rect
        );
        let group = layout
            .items
            .iter()
            .find_map(|it| match it {
                Item::Row(r) if r.kind == RowKind::Group => Some(r.rect),
                _ => None,
            })
            .expect("工具栏页应有分组组头");
        assert!(ink_of(&pm, group, bg) > 10, "{theme:?} 组头（勾选框 + 组名）没画出来");
        let slot = crate::settings::ToolbarSlot::all()
            .map(RowId::Toolbar)
            .map(|id| row_of(id).rect)
            .next()
            .expect("工具栏页应有图标按钮");
        assert!(ink_of(&pm, slot, bg) > 30, "{theme:?} 第一枚图标按钮没画出来：{slot:?}");
        // 按钮常态就有卡片底色（不是只能靠悬停才看出背景）：按钮内左侧空白处像素与面板底不同
        let probe = pm
            .pixel((slot.x + 4) as u32, (slot.y + slot.h / 2) as u32)
            .expect("按钮内像素");
        assert!(
            (probe.red(), probe.green(), probe.blue()) != (bg[0], bg[1], bg[2]),
            "{theme:?} 工具栏按钮常态应有底色（与面板底 {} 相同了）",
            bg[0]
        );
        // 整页底部提示常显：所有按钮之下也得有墨（页脚提示区）
        let hint = SelRect {
            x: crate::settings::panel::controls::NAV_W + crate::settings::panel::controls::PAD,
            y: layout.height - 26,
            w: 500,
            h: 22,
        };
        assert!(ink_of(&pm, hint, bg) > 10, "{theme:?} 工具栏页脚提示没画出来");
    }
}

/// 保存页渲染过一遍（OUT-2 / ADR 0041）：**文件名输入框**里有模板文本、
/// **保存位置**行有目录文本、**预览**行有完整路径——三者都必须真有墨迹。
#[test]
fn save_page_paints_dir_name_and_preview() {
    use crate::settings::panel::controls::RowId;
    for theme in [crate::theme::Theme::Light, crate::theme::Theme::Dark] {
        let panel = panel_for_test(Section::Save, theme, KeyGroup::Capture);
        let (pm, layout) = paint(&panel);
        let bg = panel.palette.bg;
        let control_of = |want: RowId| {
            layout
                .items
                .iter()
                .find_map(|it| match it {
                    Item::Row(r) if r.id == want => Some(r.control),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{want:?} 行不存在"))
        };
        let name_box = control_of(RowId::QuickName);
        assert!(
            ink_of(&pm, name_box, bg) > 50,
            "{theme:?} 文件名框里看不到模板文本：{name_box:?}"
        );
        let dir_box = control_of(RowId::QuickDir);
        assert!(
            ink_of(&pm, dir_box, bg) > 20,
            "{theme:?} 保存位置行看不到目录：{dir_box:?}"
        );
        let preview_box = control_of(RowId::QuickPreview);
        assert!(
            ink_of(&pm, preview_box, bg) > 20,
            "{theme:?} 预览行看不到路径：{preview_box:?}"
        );
    }
}

/// 通用页的「语言」行（I18N-1 / ADR 0047）必须真的画出下拉胶囊与当前语言名。
/// 回归背景：这一行原来是最右侧的只读文字，改成 `RowKind::Select` 后，
/// `savepage::draw` 的 match 漏了它 —— 整行右侧空白，几何测试却全绿。
#[test]
fn general_page_paints_language_select() {
    use crate::settings::panel::controls::RowId;
    for theme in [crate::theme::Theme::Light, crate::theme::Theme::Dark] {
        let panel = panel_for_test(Section::General, theme, KeyGroup::Capture);
        let (pm, layout) = paint(&panel);
        let bg = panel.palette.bg;
        let row = layout
            .items
            .iter()
            .find_map(|it| match it {
                Item::Row(r) if r.id == RowId::Lang => Some(r),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{theme:?} 通用页应有「语言」行"));
        assert_eq!(row.kind, RowKind::Select, "语言行应走下拉");
        assert!(
            ink_of(&pm, row.control, bg) > 30,
            "{theme:?} 语言行右侧空白：控件区没画出下拉（{:?}）",
            row.control
        );
    }
}

/// 关于页的「启动时自动检查」行（SYS-7 / ADR 0061，issue #282）改成三档下拉后
/// 必须真的画出下拉胶囊（同为 `RowKind::Select`，容易像语言行那样漏接 `savepage::draw`）。
#[test]
fn about_page_paints_update_mode_select() {
    use crate::settings::panel::controls::RowId;
    for theme in [crate::theme::Theme::Light, crate::theme::Theme::Dark] {
        let panel = panel_for_test(Section::About, theme, KeyGroup::Capture);
        let (pm, layout) = paint(&panel);
        let bg = panel.palette.bg;
        let row = layout
            .items
            .iter()
            .find_map(|it| match it {
                Item::Row(r) if r.id == RowId::AutoCheckUpdate => Some(r),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{theme:?} 关于页应有更新模式行"));
        assert_eq!(row.kind, RowKind::Select, "更新模式行应走下拉");
        assert!(
            ink_of(&pm, row.control, bg) > 30,
            "{theme:?} 更新模式行右侧空白：控件区没画出下拉（{:?}）",
            row.control
        );
    }
}

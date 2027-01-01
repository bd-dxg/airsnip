// SPDX-License-Identifier: GPL-3.0-only
//! 内容行的分派绘制（M3 / EDT-16 / OUT-2 / UI 重设计）：把一行按 `RowKind` 交给
//! 各自的控件绘制函数，另含开关文案跟随状态、关于行与右对齐文本这些小工具。
//!
//! 从 `draw` 拆出：那边只保留「整体构图 + 导航 / 页签」，这里只管「一行怎么画」。

use tiny_skia::Pixmap;

use crate::i18n::SettingsKey as K;
use crate::overlay::shape::rounded_rect;
use crate::render::text as dwrite;

use super::Panel;
use super::controls::{Row, RowId, RowKind};

/// 绘制一行：悬停底色 + 标签 + 右侧控件。
pub(super) fn draw_row(pixmap: &mut Pixmap, panel: &Panel, row: &Row, idx: usize) {
    let p = panel.palette;
    let s = panel.scale;
    let hovered = panel.hover == Some(idx);
    // 悬停底色：圆角矩形，比内容外扩 `HOVER_PAD`，四周留出余量（不再紧贴控件）。
    // 按钮行不高亮整行（否则是一条长条），改由按钮自身高亮（见 `buttons::draw_button`）；
    // 「关于」行亦然——整行只有一个「我要反馈」按钮可点。
    // 卡片 / 分段行各自画高亮（卡片描边、分段胶囊），不走整行底色。
    if hovered
        && !matches!(row.kind, RowKind::Button | RowKind::About | RowKind::Segments)
        && !matches!(row.id, RowId::Toolbar(_))
    {
        rounded_rect(pixmap, row.hover, (6.0 * s) as f32, p.row_hover, None);
    }
    let size = 16.0 * s;
    let lx = row.rect.x as f32 + row.label_pad as f32;
    // 支持项目块与组头的标签由各自的绘制函数负责，此处不重复绘制
    // `Widenote`（快捷键页的提示行）：`draw_readonly` 会把它按设计稿左对齐画完整长文案，
    // 这里再画一次 `row.label`（两个字「提示」）就会与它重叠
    if !matches!(
        row.kind,
        RowKind::Qr | RowKind::Group | RowKind::GroupTitle | RowKind::Segments | RowKind::ToolbarPreview
    ) && row.id != RowId::Widenote
        && !matches!(row.id, RowId::Toolbar(_))
    {
        // 快捷键单元格（ADR 0041）：标签左、键帽右并排，垂直居中
        let ly = row.rect.y as f32 + (row.rect.h as f32 - size * 1.2) / 2.0;
        // 开关行文案跟状态走（ADR 0036）：关闭态写默认行为，开启态写被打开的那个行为，
        // 否则用户看不出「开」到底是哪个含义。
        let label = toggle_label(row.id, &panel.config).unwrap_or(row.label);
        draw_text(pixmap, lx, ly, label, size, p.text);
    }
    match row.kind {
        // UI 重设计：工具栏元素按钮（图标+文字方块）用专用绘制，其余开关仍画胶囊
        RowKind::Toggle => {
            if matches!(row.id, RowId::Toolbar(_)) {
                super::toolbar_page::draw_slot(pixmap, panel, row, hovered);
            } else {
                super::widgets::draw_toggle(pixmap, panel, row);
            }
        }
        RowKind::Group => super::toolbar_page::draw_group(pixmap, panel, row, hovered),
        RowKind::KeyCap => super::keycap::draw(pixmap, panel, row, hovered),
        RowKind::Radio => {
            // 主题三选在外观页改成了预览卡片（UI 重设计），其余单选仍画圆圈
            if matches!(row.id, RowId::ThemeFollow | RowId::ThemeLight | RowId::ThemeDark) {
                super::theme_card::draw_theme_card(pixmap, panel, row, hovered);
            } else {
                super::widgets::draw_radio(pixmap, panel, row);
            }
        }
        RowKind::Readonly => super::widgets::draw_readonly(pixmap, panel, row),
        RowKind::About => draw_about(pixmap, panel, row, hovered),
        RowKind::Link => super::link::draw_link(pixmap, panel, row),
        RowKind::Button => super::buttons::draw_button(pixmap, panel, row, hovered),
        RowKind::Qr => super::reward::draw_block(pixmap, panel, row),
        // OUT-2 / ADR 0041：路径模板输入框、格式 / 同名下拉、预览行
        RowKind::TextInput => super::textbox::draw(pixmap, panel, row),
        RowKind::Select => super::savepage::draw(pixmap, panel, row),
        RowKind::Slider => super::waterpage::draw_slider(pixmap, panel, row),
        // UI 重设计：分组小标题与分段按钮
        RowKind::GroupTitle => super::page_controls::draw_group_title(pixmap, panel, row),
        RowKind::Segments => super::page_controls::draw_segment(pixmap, panel, row, hovered),
        // UI 重设计：工具栏页顶部预览条
        RowKind::ToolbarPreview => super::toolbar_page::draw_preview(pixmap, panel, row),
    }
}

/// 开关行的标签随状态变化（ADR 0036）：两行开关的「开」和「关」各是一种具体行为，
/// 只写一半（如固定写「…·贴到屏幕」）用户不知道关掉是什么意思。
/// 返回 `None` 表示该行文案是静态的（用 `Row::label`）。
pub(super) fn toggle_label(id: RowId, cfg: &crate::settings::Config) -> Option<&'static str> {
    match id {
        RowId::PinPosCenter => Some(match cfg.pin_position {
            crate::settings::PinPosition::Center => K::GeneralPinCenter.text(),
            crate::settings::PinPosition::Original => K::GeneralPinOriginal.text(),
        }),
        RowId::DoubleClick => Some(match cfg.double_click_action {
            crate::settings::DoubleClickAction::Pin => K::GeneralDoubleClickPin.text(),
            crate::settings::DoubleClickAction::Copy => K::GeneralDoubleClickCopy.text(),
        }),
        _ => None,
    }
}

/// 关于行：右侧版本与许可（测试包则显示测试信息，ADR 0065），再右侧是「我要反馈」按钮（SYS-8）。
fn draw_about(pixmap: &mut Pixmap, panel: &Panel, row: &Row, hovered: bool) {
    let text = match crate::app::test_build::is_test() {
        true => crate::i18n::t_with(
            crate::i18n::Key::Settings(K::AboutTestBuild),
            &[
                ("version", env!("CARGO_PKG_VERSION")),
                ("tag", crate::app::test_build::tag().unwrap_or("")),
                ("expire", crate::app::test_build::expire().unwrap_or("")),
            ],
        ),
        false => format!("v{} · GPL-3.0", env!("CARGO_PKG_VERSION")),
    };
    let btn = super::buttons::about_button_rect(panel, row);
    let size = 16.0 * panel.scale;
    let (w, _) = dwrite::measure(&text, &dwrite::FontSpec::new(size));
    // 版本文字右对齐到按钮左缘前，给按钮留 12px 间距
    let x = btn.x as f32 - 12.0 * panel.scale - w;
    let y = row.rect.y as f32 + (row.rect.h as f32 - size * 1.2) / 2.0;
    draw_text(pixmap, x, y, &text, size, panel.palette.text_dim);
    super::buttons::draw_about_button(pixmap, panel, row, hovered);
}

/// 右侧对齐的说明文本（只读行 / 关于行共用）。
pub(super) fn draw_right_text(pixmap: &mut Pixmap, panel: &Panel, row: &Row, text: &str) {
    let size = 16.0 * panel.scale;
    let (w, _) = dwrite::measure(text, &dwrite::FontSpec::new(size));
    let x = row.control.x + row.control.w as i32 - w as i32;
    let y = row.rect.y as f32 + (row.rect.h as f32 - size * 1.2) / 2.0;
    draw_text(pixmap, x as f32, y, text, size, panel.palette.text_dim);
}

/// 经 DirectWrite 栅格化文本（位置为左上角物理像素）；其他绘制模块共用。
pub(super) fn draw_text(pixmap: &mut Pixmap, x: f32, y: f32, text: &str, size: f32, color: [u8; 4]) {
    let spec = dwrite::FontSpec::new(size);
    dwrite::draw(
        pixmap,
        crate::editor::Point::new(x, y),
        text,
        &spec,
        color,
        tiny_skia::Transform::identity(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Config, DoubleClickAction, PinPosition};

    /// ADR 0036：行内开关的文案必须跟状态走——关闭态写默认行为、开启态写被打开的那个行为，
    /// 否则用户只能看到一半含义（「·贴到屏幕」关掉是什么？）。
    #[test]
    fn toggle_labels_follow_state() {
        let mut cfg = Config::default();
        assert_eq!(toggle_label(RowId::PinPosCenter, &cfg), Some("贴图位置·截图原位置"));
        cfg.pin_position = PinPosition::Center;
        assert_eq!(toggle_label(RowId::PinPosCenter, &cfg), Some("贴图位置·屏幕中间"));

        let mut cfg = Config::default();
        assert_eq!(toggle_label(RowId::DoubleClick, &cfg), Some("双击选区空白·复制截图"));
        cfg.double_click_action = DoubleClickAction::Pin;
        assert_eq!(toggle_label(RowId::DoubleClick, &cfg), Some("双击选区空白·贴到屏幕"));

        // 其余行（开机自启 / 连按两次退出 / 工具栏元素 / 窗口吸附 …）保持静态文案：
        // 窗口吸附只有一个含义（开 = 吸、关 = 不吸），不像「贴图位置」那样两端各是一种行为
        for id in [
            RowId::Autostart,
            RowId::ConfirmCancel,
            RowId::AutoCheckUpdate,
            RowId::WindowSnap,
        ] {
            assert_eq!(toggle_label(id, &Config::default()), None, "{id:?} 不应有动态文案");
        }
    }
}

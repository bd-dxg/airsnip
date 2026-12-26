// SPDX-License-Identifier: GPL-3.0-only
//! 使用多列网格的两页布局（ADR 0068 / issue #325）：通用页的开关网格 + 三行整行、
//! 外观页的主题三选与界面缩放网格。网格引擎（量宽列数 / 缓存 / 填格）在 `grid`。

use crate::i18n::SettingsKey as K;
use crate::render::text::{self, FontSpec};

use super::{Grid, GridSpec, Item, ROW_H, RowId, RowKind, grid_rows, mk_row, mk_row_wide};

/// 通用页（ADR 0068 / issue #325）：8 个开关排成多列网格（保持原来自上而下的开关顺序、
/// 行主序填充；动态文案的两态都参与量宽），语言下拉 / 长截图日志按钮 / 配置文件位置
/// 三行仍各占整行，排在网格之后。
pub(super) fn general_rows(items: &mut Vec<Item>, y0: i32, s: f32) {
    // 贴图位置与双击动作两行文案随开关状态变（ADR 0036，`draw::toggle_label`），
    // 这里写默认（关）态文案作兼底，两态都参与量宽。
    let toggles = [
        GridSpec {
            id: RowId::Autostart,
            kind: RowKind::Toggle,
            label: K::GeneralAutostart.text(),
            alt: None,
        },
        GridSpec {
            id: RowId::ConfirmCancel,
            kind: RowKind::Toggle,
            label: K::GeneralConfirmCancel.text(),
            alt: None,
        },
        GridSpec {
            id: RowId::PinPosCenter,
            kind: RowKind::Toggle,
            label: K::GeneralPinOriginal.text(),
            alt: Some(K::GeneralPinCenter.text()),
        },
        GridSpec {
            id: RowId::DoubleClick,
            kind: RowKind::Toggle,
            label: K::GeneralDoubleClickCopy.text(),
            alt: Some(K::GeneralDoubleClickPin.text()),
        },
        GridSpec {
            id: RowId::WindowSnap,
            kind: RowKind::Toggle,
            label: K::GeneralWindowSnap.text(),
            alt: None,
        },
        GridSpec {
            id: RowId::ControlSnap,
            kind: RowKind::Toggle,
            label: K::GeneralControlSnap.text(),
            alt: None,
        },
        GridSpec {
            id: RowId::KeyHints,
            kind: RowKind::Toggle,
            label: K::GeneralKeyHints.text(),
            alt: None,
        },
        GridSpec {
            id: RowId::ColorPicker,
            kind: RowKind::Toggle,
            label: K::GeneralColorPicker.text(),
            alt: None,
        },
    ];
    let mut y = grid_rows(
        items,
        &Grid {
            tag: "general-toggles",
            specs: &toggles,
        },
        y0,
        s,
    );
    let row_h = (ROW_H as f32 * s) as i32;
    // 界面语言（I18N-1 / ADR 0047）：一行真下拉，选项 = 跟随系统 + 四门语言。
    items.push(Item::Row(mk_row(
        RowId::Lang,
        RowKind::Select,
        K::GeneralLanguage.text(),
        y,
        s,
    )));
    y += row_h;
    // 长截图日志（SYS-9 / ADR 0046，issue #200）：日志常开，只给把文件取出来的入口；
    // 标签兼写隐私边界（不含密码 / 可删）。
    items.push(Item::Row(mk_row(
        RowId::OpenLogFolder,
        RowKind::Button,
        K::GeneralOpenLogFolder.text(),
        y,
        s,
    )));
    y += row_h;
    // 配置文件位置（ADR 0067）：只读宽行，右侧显示当前实际路径，撑到内容区右缘
    let path_label = K::GeneralConfigPath.text();
    let spec = FontSpec::new(16.0 * s);
    let (lw, _) = text::measure(path_label, &spec);
    items.push(Item::Row(mk_row_wide(
        RowId::ConfigPath,
        RowKind::Readonly,
        path_label,
        lw,
        y,
        s,
    )));
}

/// 外观页（ADR 0068 / issue #325）：主题三选一行、界面缩放六项按同一规则网格两行，
/// 不新增分组标题。
pub(super) fn appearance_rows(items: &mut Vec<Item>, y0: i32, s: f32) {
    let themes = [
        GridSpec {
            id: RowId::ThemeFollow,
            kind: RowKind::Radio,
            label: K::ThemeFollowSystem.text(),
            alt: None,
        },
        GridSpec {
            id: RowId::ThemeLight,
            kind: RowKind::Radio,
            label: K::ThemeLight.text(),
            alt: None,
        },
        GridSpec {
            id: RowId::ThemeDark,
            kind: RowKind::Radio,
            label: K::ThemeDark.text(),
            alt: None,
        },
    ];
    let y = grid_rows(
        items,
        &Grid {
            tag: "appearance-themes",
            specs: &themes,
        },
        y0,
        s,
    );
    let scales: Vec<GridSpec> = crate::settings::UiScale::ALL
        .iter()
        .map(|m| GridSpec {
            id: super::ui_scale_row(*m),
            kind: RowKind::Radio,
            label: m.title(),
            alt: None,
        })
        .collect();
    grid_rows(
        items,
        &Grid {
            tag: "appearance-scales",
            specs: &scales,
        },
        y,
        s,
    );
}

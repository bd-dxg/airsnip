// SPDX-License-Identifier: GPL-3.0-only
//! 配置枚举：双击动作、主题、贴图位置、文件命名、界面缩放。

use serde::{Deserialize, Serialize};

use crate::i18n::SettingsKey as K;

/// 双击选区空白的动作（ADR 0036，设置面板「通用」页）。
/// 默认复制（= 加这个开关之前的行为）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DoubleClickAction {
    /// 复制选区并关闭覆盖层（`DoubleClickAction::default()`）。
    #[default]
    #[serde(rename = "copy")]
    Copy,
    /// 把选区贴到屏幕（与贴图键 `F3` 同一条路径）。
    #[serde(rename = "pin")]
    Pin,
}

/// 主题设置：跟随系统 / 浅色 / 深色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeSetting {
    #[default]
    #[serde(rename = "follow")]
    Follow,
    #[serde(rename = "light")]
    Light,
    #[serde(rename = "dark")]
    Dark,
}

/// 贴图初始位置（M2b）：编辑器内贴选区（PIN-1）时显示在截图原位置或屏幕中央；
/// 剪贴板贴图（PIN-2）无「原位置」，始终居中。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PinPosition {
    /// 在截图选区原位置显示（默认）。
    #[default]
    #[serde(rename = "original")]
    Original,
    /// 在虚拟屏中央显示。
    #[serde(rename = "center")]
    Center,
}

/// 保存文件名模板（OUT-2）：保存对话框预填的文件名，可在设置面板选择。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NameStyle {
    /// `airsnip-20241231-235959`（日期 + 时间，默认）。
    #[default]
    #[serde(rename = "datetime")]
    DateTime,
    /// `1735689599123`（Unix 毫秒时间戳）。
    #[serde(rename = "timestamp")]
    Timestamp,
    /// `airsnip-20241231`（仅日期）。
    #[serde(rename = "date")]
    Date,
}

impl NameStyle {
    /// **已退役**（ADR 0041 起快速保存的名字由 `[quick_save] name` 模板决定）——无调用点，
    /// 仅保留作迁移追溯。三条文案刻意不迁入语言表（不会显示给任何用户），
    /// 行尾 `i18n:keep` 就是给 `scripts/check-i18n.ps1` 看的。
    pub fn title(self) -> &'static str {
        match self {
            NameStyle::DateTime => "日期 + 时间",          // i18n:keep
            NameStyle::Timestamp => "时间戳（Unix 毫秒）", // i18n:keep
            NameStyle::Date => "仅日期",                   // i18n:keep
        }
    }
}

/// 覆盖层界面缩放（CAP-5）：自动 / 固定百分比。
/// 只影响截图工具栏、手柄、尺寸提示与光标，不影响标注内容（线宽、字号）与导出结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UiScale {
    /// 按显示器 DPI 与物理分辨率自动（默认）。
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "100")]
    P100,
    #[serde(rename = "125")]
    P125,
    #[serde(rename = "150")]
    P150,
    #[serde(rename = "175")]
    P175,
    #[serde(rename = "200")]
    P200,
}

impl UiScale {
    pub const ALL: [UiScale; 6] = [
        UiScale::Auto,
        UiScale::P100,
        UiScale::P125,
        UiScale::P150,
        UiScale::P175,
        UiScale::P200,
    ];

    /// 设置面板行标签。
    pub fn title(self) -> &'static str {
        match self {
            UiScale::Auto => K::ScaleAuto.text(),
            UiScale::P100 => K::Scale100.text(),
            UiScale::P125 => K::Scale125.text(),
            UiScale::P150 => K::Scale150.text(),
            UiScale::P175 => K::Scale175.text(),
            UiScale::P200 => K::Scale200.text(),
        }
    }

    /// 纯倍率文字（不带「界面缩放·」前缀）。诊断文本用它：
    /// 那是另一条文案链，不该从面板标签里 `trim_start_matches` 抠值（一改语言就失效）。
    pub fn value_label(self) -> String {
        match self.factor() {
            Some(f) => format!("{}%", (f * 100.0) as i32),
            None => K::ScaleAutoValue.text().to_string(),
        }
    }

    /// 固定倍率；`Auto` 返回 None（由 `Ui::resolve` 按显示器算）。
    pub fn factor(self) -> Option<f32> {
        match self {
            UiScale::Auto => None,
            UiScale::P100 => Some(1.0),
            UiScale::P125 => Some(1.25),
            UiScale::P150 => Some(1.5),
            UiScale::P175 => Some(1.75),
            UiScale::P200 => Some(2.0),
        }
    }
}

/// 更新模式（SYS-7 / ADR 0061，设置面板「关于」页下拉）：
/// 关闭（不自动检查）/ 仅检查并提示（默认）/ 后台静默更新。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub enum UpdateMode {
    #[default]
    #[serde(rename = "silent")]
    Silent,
    /// 启动后检查，发现新版本弹托盘气泡提示（引入静默更新前的行为；旧配置迁移到这里）。
    #[serde(rename = "notify")]
    Notify,
    /// 不自动检查，只能从关于页手动检查。
    #[serde(rename = "off")]
    Off,
}

impl UpdateMode {
    /// 下拉选项顺序：关闭 / 仅提示 / 静默更新。
    pub const ALL: [UpdateMode; 3] = [UpdateMode::Off, UpdateMode::Notify, UpdateMode::Silent];

    /// 面板下拉里的显示文案。
    pub fn title(self) -> &'static str {
        use crate::i18n::SettingsKey as K;
        match self {
            UpdateMode::Off => K::UpdateModeOff.text(),
            UpdateMode::Notify => K::UpdateModeNotify.text(),
            UpdateMode::Silent => K::UpdateModeSilent.text(),
        }
    }

    /// 配置里落盘的稳定字符串。
    pub fn key(self) -> &'static str {
        match self {
            UpdateMode::Off => "off",
            UpdateMode::Notify => "notify",
            UpdateMode::Silent => "silent",
        }
    }

    /// 旧配置的 `auto_check_update = bool` → 三档（true → Notify，false → Off）。
    pub fn from_legacy(auto_check: bool) -> Self {
        if auto_check {
            UpdateMode::Notify
        } else {
            UpdateMode::Off
        }
    }

    /// 容错解析：未知值回落到默认 `Silent`。
    pub fn from_config(raw: &str) -> Self {
        match raw {
            "off" => UpdateMode::Off,
            "notify" => UpdateMode::Notify,
            _ => UpdateMode::Silent,
        }
    }

    /// 是否在启动后自动检查（Off 除外）。
    pub fn checks(self) -> bool {
        !matches!(self, UpdateMode::Off)
    }

    /// 是否后台静默下载并安装。
    pub fn is_silent(self) -> bool {
        matches!(self, UpdateMode::Silent)
    }
}

/// `update_mode` 的容错反序列化：配置里缺字段或值非法都回落到默认 `Silent`，不抛错。
pub(super) fn de_update_mode<'de, D>(d: D) -> Result<UpdateMode, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(d)?;
    Ok(raw.as_deref().map(UpdateMode::from_config).unwrap_or_default())
}

/// 保存相关运行时偏好（OUT-2）：文件名模板 + 上次格式 + 上次目录。
/// 截图开始时从配置快照后传入覆盖层线程（`HWND` 不可跨线程，值可以）。
#[derive(Debug, Clone, Default)]
pub struct SavePrefs {
    /// 保存文件名模板。
    pub name_style: NameStyle,
    /// 快速保存的文件名模板（OUT-2 / ADR 0041）：另存为对话框的文件名预填也从它取。
    pub name_template: Option<String>,
    /// 上次保存的格式扩展名（下次对话框默认选中该格式）。
    pub last_ext: Option<String>,
    /// 上次保存的目录（下次对话框初始位置；目录已不存在时回退默认目录）。
    pub last_dir: Option<String>,
    /// 快速保存配置快照（ADR 0041 / 0070）：长截图状态条的「快存」与完成时的落盘都按它走，
    /// 与覆盖层 `Alt+S` 共用同一份设置。
    pub quick: crate::settings::QuickSaveConfig,
}

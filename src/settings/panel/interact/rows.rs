// SPDX-License-Identifier: GPL-3.0-only
//! 行点击的动作分发（SYS-2/7/8/9、CAP-5/6、OUT-2/3、EDT-16/18/19、ADR 0036/0037/0039/0041/0046）。

use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK};

use crate::app::message_box;
use crate::settings::{GroupState, ThemeSetting};

use super::Panel;
use crate::settings::panel::controls::{RowId, ui_scale_of};

impl Panel {
    /// 点中一行之后按 ID 分发动作（导航 / 子页签 / 快捷键行 / 保存页已在上层处理）。
    pub(super) fn click_row(&mut self, id: RowId) {
        match id {
            // 连按两次退出（OUT-3，issue #120）：下次截图生效
            RowId::ConfirmCancel => {
                self.end_capture();
                self.config.confirm_cancel = !self.config.confirm_cancel;
                self.config_dirty = true;
            }
            RowId::Autostart => self.toggle_autostart(),
            RowId::ThemeFollow => {
                self.end_capture();
                self.set_theme(ThemeSetting::Follow);
            }
            RowId::ThemeLight => {
                self.end_capture();
                self.set_theme(ThemeSetting::Light);
            }
            RowId::ThemeDark => {
                self.end_capture();
                self.set_theme(ThemeSetting::Dark);
            }
            // 界面缩放（CAP-5）：改工作副本 + 立即按新倍率重排面板（ADR 0016），
            // 选完当场就能看到效果（调用方随后 fit_window + 重绘）
            id if ui_scale_of(id).is_some() => {
                self.end_capture();
                if let Some(m) = ui_scale_of(id)
                    && self.config.ui_scale != m
                {
                    self.config.ui_scale = m;
                    self.scale = crate::overlay::ui::Ui::resolve(m).scale();
                    // 重排后行位置全变：旧悬停行失效（鼠标不动时不会收到新的 WM_MOUSEMOVE）
                    self.hover = None;
                    self.nav_hover = None;
                    self.config_dirty = true;
                }
            }
            // 贴图位置（M2b）：一行开关，开 = 居中、关 = 原位置。
            // 两者都立即写回（不等关面板），这样面板开着时按 F1 截图就是新行为。
            RowId::PinPosCenter => {
                self.end_capture();
                self.config.pin_position = match self.config.pin_position {
                    crate::settings::PinPosition::Center => crate::settings::PinPosition::Original,
                    crate::settings::PinPosition::Original => crate::settings::PinPosition::Center,
                };
                self.config_dirty = true;
            }
            // 双击选区空白的动作（ADR 0036）：开 = 贴图，关 = 复制；同样立即写回
            RowId::DoubleClick => {
                self.end_capture();
                self.config.double_click_action = match self.config.double_click_action {
                    crate::settings::DoubleClickAction::Copy => crate::settings::DoubleClickAction::Pin,
                    crate::settings::DoubleClickAction::Pin => crate::settings::DoubleClickAction::Copy,
                };
                self.config_dirty = true;
            }
            // 窗口吸附（CAP-6 / ADR 0037，issue #62）：下次截图生效（与双击动作、贴图位置同一写回路径）
            RowId::WindowSnap => {
                self.end_capture();
                self.config.window_snap = !self.config.window_snap;
                self.config_dirty = true;
            }
            // 控件级捕捉（ADR 0039）：同样立即写回
            RowId::ControlSnap => {
                self.end_capture();
                self.config.control_snap = !self.config.control_snap;
                self.config_dirty = true;
            }
            // 首屏快捷键提示（ADR 0057 / issue #271）：纯视觉偏好，下次截图生效
            RowId::KeyHints => {
                self.end_capture();
                self.config.key_hints = !self.config.key_hints;
                self.config_dirty = true;
            }
            // 屏幕吸色（issue #281）：纯视觉偏好，下次截图生效
            RowId::ColorPicker => {
                self.end_capture();
                self.config.color_picker = !self.config.color_picker;
                self.config_dirty = true;
            }
            // 打开日志文件夹（SYS-9 / ADR 0046，issue #200）：日志常开，这里只负责
            // 把文件取出来。`log_dir` 保证目录存在，不必像「保存」页那样先判存在再提示。
            RowId::OpenLogFolder => {
                self.end_capture();
                crate::output::quick::open_folder(&crate::longshot::debug::log_dir());
            }
            // 官网（关于页）：用浏览器打开，落实「唯一官方下载渠道」
            RowId::Homepage => {
                self.end_capture();
                crate::app::open::url(crate::app::open::HOMEPAGE_URL);
            }
            // 项目主页（关于页）：用浏览器打开
            RowId::Repo => {
                self.end_capture();
                crate::app::open::url(crate::app::open::REPO_URL);
            }
            // 第三方组件声明（M5）：用浏览器打开仓库中的 THIRD-PARTY.md
            RowId::Licenses => {
                self.end_capture();
                crate::app::open::url(crate::app::open::THIRD_PARTY_URL);
            }
            // 我要反馈（SYS-8）：复制系统信息 + 轻通知，2 秒后打开新建 issue 页
            RowId::CopyInfo => {
                self.end_capture();
                self.start_feedback();
            }
            // 检查更新（SYS-7）：无待装更新则检查，已有则下载并安装
            RowId::CheckUpdate => {
                self.end_capture();
                self.start_update();
            }
            // 启动时自动检查开关（SYS-7）
            RowId::AutoCheckUpdate => {
                self.end_capture();
                self.config.auto_check_update = !self.config.auto_check_update;
                self.config_dirty = true;
            }
            // 工具栏元素显隐（EDT-16）：纯视觉偏好，只影响绘制，不动快捷键与输出
            RowId::Toolbar(slot) => {
                self.end_capture();
                let on = !self.config.toolbar.visible(slot);
                self.config.toolbar.set_visible(slot, on);
                self.config_dirty = true;
            }
            // 组头（EDT-16）：部分可见或全隐 → 全显；已全显 → 全隐
            RowId::ToolbarGroup(group) => {
                self.end_capture();
                let on = self.config.toolbar.group_state(group) != GroupState::All;
                self.config.toolbar.set_group_visible(group, on);
                self.config_dirty = true;
            }
            _ => self.end_capture(),
        }
    }

    /// 开机自启开关（SYS-4 / ADR 0048）：写回的是**回读到的真实状态**，两个方向都要报。
    fn toggle_autostart(&mut self) {
        self.end_capture();
        let next = !self.autostart_state.shows_enabled();
        // 返回的是回读到的**真实状态**，不是「schtasks 是否返回 0」：
        // 被安全软件立刻禁用 / 路径写错都会在这里暴露（issue #242）
        self.autostart_state = crate::app::autostart::set_autostart(next);
        // **两个方向都要报**，而且文案不同：只写「开失败要提示」的话，
        // 关不掉时开关还是亮着、却不给反馈，用户以为关掉了（审查 P1）。
        // 也不共用一条文案——「想开没开成」与「想关没关掉」说反了会误导。
        if self.autostart_state.shows_enabled() != next {
            let key = if next {
                crate::i18n::SettingsKey::AutostartNotApplied
            } else {
                crate::i18n::SettingsKey::AutostartStillEnabled
            };
            message_box(
                Some(self.hwnd),
                &crate::i18n::fill(key.text(), &[("reason", &self.autostart_state.describe())]),
                MB_OK | MB_ICONWARNING,
            );
            // 模态框关掉后系统不会自动重绘面板：开关的新样子得靠这一下
            // （否则它停在旧状态，直到别的动作触发重绘）
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(self.hwnd), None, false);
            }
        }
    }
}

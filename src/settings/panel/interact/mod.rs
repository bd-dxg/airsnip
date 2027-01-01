// SPDX-License-Identifier: GPL-3.0-only
//! 设置面板鼠标交互（M3）：悬停/点击、窗口自适应。
//! 键盘捕获见 `keys`，行点击的动作分发见 `rows`，窗口过程与绘制见 `wnd` 与 `draw`，
//! 消息循环见 `super::run`。

mod keys;
mod rows;

use crate::overlay::geometry::in_rect;
use crate::settings::ThemeSetting;
use crate::theme::{self};

use super::Panel;
use super::controls::{Item, NAV_H, RowId, RowKind, Section};
use super::keycap::Zone;

impl Panel {
    /// 命中：导航区 → (分类, None)；内容区 → (None, 行下标)。
    /// 子页签不算行（它有自己的悬停状态 `tab_hover`）。
    pub(super) fn hover_at(&self, x: i32, y: i32) -> (Option<Section>, Option<usize>) {
        // 通知覆盖区域不报行悬停：否则通知下面的行会跟着亮（SYS-8）
        if super::copyinfo::is_over(self, x, y) {
            return (None, None);
        }
        if x < self.nav_w() {
            let nh = (NAV_H as f32 * self.scale) as i32;
            return (Section::ALL.get((y / nh.max(1)) as usize).copied(), None);
        }
        (None, self.hit_line(x, y).map(|(i, _, _)| i))
    }

    /// 命中的子页签（ADR 0041 / issue #313）：快捷键页或保存页顶部那一排。
    pub(super) fn hit_tab(&self, x: i32, y: i32) -> Option<super::controls::TabId> {
        self.layout().items.iter().find_map(|it| match it {
            Item::Tab(t) if in_rect(t.rect, x, y) => Some(t.id),
            _ => None,
        })
    }

    /// 命中当前节的内容行：返回 (行下标, 控件 ID, 行内区域)。
    fn hit_line(&self, x: i32, y: i32) -> Option<(usize, RowId, Zone)> {
        let layout = self.layout();
        let mut idx = 0usize;
        for item in &layout.items {
            if let Item::Row(r) = item {
                if in_rect(r.rect, x, y) {
                    // 分组小标题与工具栏预览条是纯展示行（UI 重设计）：不可点，也不该拦住
                    // 鼠标下面的其它东西。它们的 rect 横跨整个内容区，
                    // 不排除的话会变成一个看不见的点击死角。
                    if matches!(r.kind, RowKind::GroupTitle | RowKind::ToolbarPreview) {
                        return None;
                    }
                    // 按钮行只有按钮本身可点：点在「恢复默认 / 版本更新」按钮外的同一行算点空白
                    // （绘制上该行也不高亮），否则按钮外一大片区域都会触发它。
                    if r.kind == RowKind::Button && !in_rect(super::buttons::button_rect(self, r), x, y) {
                        return None;
                    }
                    // 「关于」行同理：整行只有「我要反馈」按钮可点（SYS-8）；命中它时按
                    // `RowId::CopyInfo` 返回，让点击逻辑落到反馈动作上（行的 ID 仍是 About）
                    let id = if r.kind == RowKind::About {
                        if !in_rect(super::buttons::about_button_rect(self, r), x, y) {
                            return None;
                        }
                        RowId::CopyInfo
                    } else {
                        r.id
                    };
                    // 清除按钮在控件区内部，必须先判，否则会被当成键帽进捕获（SYS-2）
                    let zone = if in_rect(r.clear, x, y) {
                        Zone::Clear
                    } else if in_rect(r.control, x, y) {
                        Zone::Control
                    } else {
                        Zone::Label
                    };
                    return Some((idx, id, zone));
                }
                idx += 1;
            }
        }
        None
    }

    pub(super) fn on_click(&mut self, x: i32, y: i32) {
        // 「我要反馈」通知先命中：点其中按钮打开反馈页，点其它位置只吞掉（SYS-8）
        if super::copyinfo::on_click(self, x, y) {
            return;
        }
        // 下拉列表展开时：点击**只**用于选项或关闭，不穿透到其它控件（OUT-2 / ADR 0041）
        if self.open_select.is_some() {
            super::savepage::on_list_click(self, x, y);
            return;
        }
        // 变量说明浮层展开时：任意点击先收起它，并吞掉这次点击（防止误触后面的控件）
        if self.var_help {
            self.var_help = false;
            return;
        }
        // 文本编辑中：任何点击先提交（输入框外点击 = 结束编辑）
        super::textbox::commit(self);
        // 左侧导航：切换分类
        if x < self.nav_w() {
            let nh = (NAV_H as f32 * self.scale) as i32;
            if let Some(sec) = Section::ALL.get((y / nh.max(1)) as usize).copied() {
                self.section = sec;
                self.capturing = None;
                self.hover = None;
            }
            return;
        }
        // 子页签（ADR 0041 / issue #313）：切换当前组 / 当前保存子页；切页先结束捕获与编辑
        if let Some(tab) = self.hit_tab(x, y) {
            super::textbox::commit(self);
            match tab {
                super::controls::TabId::Key(group) => {
                    if self.hotkey_group != group {
                        self.end_capture();
                        self.hotkey_group = group;
                        self.hover = None;
                        self.tab_hover = Some(tab);
                    }
                }
                super::controls::TabId::Save(st) => {
                    if self.save_tab != st {
                        self.end_capture();
                        self.save_tab = st;
                        self.hover = None;
                        self.tab_hover = Some(tab);
                    }
                }
            }
            return;
        }
        let Some((_, id, zone)) = self.hit_line(x, y) else {
            // 点空白处退出捕获态
            self.capturing = None;
            return;
        };
        // 快捷键行（SYS-2）：点键帽进捕获、点右侧清除按钮直接清空
        if super::keycap::is_key_row(id) {
            match zone {
                Zone::Clear => self.clear_key(id),
                Zone::Control => {
                    self.end_capture();
                    self.begin_capture(id);
                }
                Zone::Label => self.end_capture(),
            }
            return;
        }
        // 一键恢复默认（SYS-2，快捷键页底部）
        if id == RowId::ResetKeys {
            self.reset_keys();
            return;
        }
        // 「保存」页的新控件（OUT-2 / ADR 0041）与「水印」子页控件（issue #313）
        if super::savepage::on_click(self, id) {
            return;
        }
        if super::waterpage::on_click(self, id, x) {
            return;
        }
        self.click_row(id);
    }

    /// 修改主题并即时刷新面板配色（含系统标题栏）。
    fn set_theme(&mut self, t: ThemeSetting) {
        if self.config.theme == t {
            return;
        }
        self.config.theme = t;
        self.config_dirty = true;
        let resolved = theme::resolve(t);
        self.palette = theme::palette(resolved);
        super::window::apply_dark_titlebar(self.hwnd, resolved == theme::Theme::Dark);
    }
}

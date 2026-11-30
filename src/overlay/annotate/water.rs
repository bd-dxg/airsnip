// SPDX-License-Identifier: GPL-3.0-only
//! 水印第二行的工具栏动作（EDT-23）：文字 / 图片、单个 / 平铺、换图，以及只做展示的透明度格。
//! 从 `annotate` 拆出，让该文件守在单文件 300 行硬限内。

use super::super::toolbar;

impl super::super::Overlay {
    /// 处理水印第二行的动作；返回是否已处理（调用方据此跳过通用 match）。
    pub(super) fn apply_water_action(&mut self, action: toolbar::Action) -> bool {
        match action {
            toolbar::Action::WaterKind(k) => self.set_water_kind(k),
            toolbar::Action::WaterTile(tile) => {
                // 点当前项不做事：白推一次撤销会让 Ctrl+Z 看上去没反应
                if self.water.tile != tile {
                    self.toggle_water_tile();
                }
            }
            toolbar::Action::WaterPickImage => {
                self.water_pick_image();
            }
            // 透明度格子只展示数值（靠选中水印后滚轮调），点击不做事
            toolbar::Action::WaterOpacity => {}
            _ => return false,
        }
        true
    }
}

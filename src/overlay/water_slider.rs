// SPDX-License-Identifier: GPL-3.0-only
//! 水印滑杆的拖动（EDT-23）：第二行「透明度 / 间距」轨道上的按下、跟手与归档。
//!
//! 滑杆直接铺在工具栏第二行（早先点数值展开的二级面板已删除，用户反馈「多藏了一层」）。
//! 与取色面板同一套语义：拖动中只改对象 / 运行时默认值并重绘滑杆与对象自身区域，
//! 松手比较是否真的变了，变了才进撤销栈（没变不白推一步 Ctrl+Z）。
//!
//! 目标优先级同工具栏其余控件：选中水印对象 > 运行时默认值（`Overlay::water_row`）。

use crate::editor::{Kind, water};

use super::geometry::{SelRect, expand_rect, union_rect};
use super::toolbar::Action;

/// 拖的是哪一条滑杆。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Slider {
    Alpha,
    Gap,
}

impl Slider {
    /// 对应的工具栏动作（命中区 / 重绘区域都按它查）。
    fn action(self) -> Action {
        match self {
            Slider::Alpha => Action::WaterAlpha,
            Slider::Gap => Action::WaterGap,
        }
    }
}

/// 拖动中的状态。
pub(super) struct Drag {
    slider: Slider,
    /// 已为选中水印开了一次撤销快照（松手归档）。
    edit: bool,
    /// 按下前的（透明度, 间距）：松手比较是否真的变了。
    before: (f32, f32),
}

impl super::Overlay {
    /// 动作 → 滑块（不是滑杆时 `None`）。
    pub(super) fn slider_of(action: Action) -> Option<Slider> {
        match action {
            Action::WaterAlpha => Some(Slider::Alpha),
            Action::WaterGap => Some(Slider::Gap),
            _ => None,
        }
    }

    /// 按下滑杆：先把目标值同步进运行时默认值（选中一个 30% 的旧水印时从 30% 起算，
    /// 而不是从上次的默认值突然跳过去），有选中水印就开一次撤销快照，再跳到按下位置。
    pub(super) fn begin_water_slider(&mut self, slider: Slider, x: i32) {
        let (_, _, alpha, gap) = self.water_row();
        self.water.alpha = alpha;
        self.water.gap = gap;
        let edit = self.selected.is_some();
        if edit {
            self.doc.begin();
            // 平铺水印铺满整个选区：拖动中降分辨率预览（同旋转手柄），否则 4K 平铺下
            // 每帧都要重画整片、手感远不到 60 帧（用户反馈）。松手后立即全质量重绘。
            crate::render::set_low_res_preview(true);
        }
        self.water_drag = Some(Drag {
            slider,
            edit,
            before: (alpha, gap),
        });
        self.drag_water_slider(x);
    }

    /// 拖动中：按 `x` 在轨道上的比例设值并跟手重绘（不写历史）。
    /// 返回是否处于拖动中（调用方据此吞掉后续鼠标事件）。
    pub(super) fn drag_water_slider(&mut self, x: i32) -> bool {
        let Some(drag) = self.water_drag.as_ref() else {
            return false;
        };
        let slider = drag.slider;
        let Some(track) = self.track_rect(slider.action()) else {
            return false;
        };
        let ratio = if track.w <= 1 {
            0.0
        } else {
            ((x - track.x) as f32 / (track.w - 1) as f32).clamp(0.0, 1.0)
        };
        match slider {
            Slider::Alpha => {
                let (lo, hi) = crate::editor::ALPHA_RANGE;
                self.water.alpha = lo + (hi - lo) * ratio;
            }
            // 间距不取整：用户要求无级（早先的 0.05 台阶）
            Slider::Gap => {
                let (lo, hi) = water::TILE_GAP_RANGE;
                self.water.gap = lo + (hi - lo) * ratio;
            }
        }
        self.apply_water_values();
        if let Some(r) = self.slider_rect(slider) {
            self.repaint(expand_rect(r, 2));
        }
        true
    }

    /// 松手：把这一拖归档成一步撤销（值没变就不留历史），并拿回全质量画面。
    /// 返回是否处于拖动中（调用方据此吞掉松开事件）。
    pub(super) fn end_water_slider(&mut self) -> bool {
        let Some(drag) = self.water_drag.take() else {
            return false;
        };
        if drag.edit {
            let changed = (self.water.alpha, self.water.gap) != drag.before;
            self.doc.commit(changed);
            // 拖动期间是低分辨率预览：松手后必须整片重绘一次，否则屏上留着那张糊图
            crate::render::set_low_res_preview(false);
            if let Some(d) = self.selected_clip() {
                self.repaint(expand_rect(d, 4));
            }
        }
        if let Some(r) = self.slider_rect(drag.slider) {
            self.repaint(expand_rect(r, 2));
        }
        true
    }

    /// 把运行时值落到「选中水印」上并只重绘它自己的脏区（拖动中每帧调用）。
    fn apply_water_values(&mut self) {
        let (alpha, gap) = (self.water.alpha, self.water.gap);
        let Some(i) = self.selected else {
            return;
        };
        let before = self.selected_clip();
        {
            let Some(obj) = self.doc.objects_mut().get_mut(i) else {
                return;
            };
            let Kind::Watermark { alpha: a, gap: g, .. } = &mut obj.kind else {
                return;
            };
            *a = alpha;
            *g = gap;
        }
        if let Some(d) = union_rect(before, self.selected_clip()) {
            self.repaint(expand_rect(d, 4));
        }
    }

    /// 动作对应的轨道命中矩形（布局时放进 `hits` 的就是它）。
    fn track_rect(&self, action: Action) -> Option<SelRect> {
        self.bar
            .as_ref()?
            .hits
            .iter()
            .find(|(_, a)| *a == action)
            .map(|(r, _)| *r)
    }

    /// 一条滑杆的整个绘制区域（轨道 + 标签 + 数值）：拖动时只重绘这一块，不整条工具栏重画。
    fn slider_rect(&self, slider: Slider) -> Option<SelRect> {
        self.bar.as_ref()?.water_slider_rect(slider.action())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 只有两条滑杆走「按下即拖」，其余水印动作仍交给 `apply_action`。
    #[test]
    fn only_sliders_start_a_drag() {
        assert_eq!(
            super::super::Overlay::slider_of(Action::WaterAlpha),
            Some(Slider::Alpha)
        );
        assert_eq!(super::super::Overlay::slider_of(Action::WaterGap), Some(Slider::Gap));
        assert_eq!(super::super::Overlay::slider_of(Action::WaterTile(true)), None);
        assert_eq!(super::super::Overlay::slider_of(Action::Undo), None);
    }
}

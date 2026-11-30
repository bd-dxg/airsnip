// SPDX-License-Identifier: GPL-3.0-only
//! 滚轮调整（EDT-4/EDT-5/EDT-7）：悬停对象上时连续调整该对象的线宽 / 模糊半径 / 字号，
//! 悬停空白时只改下一次绘制的默认值（`Ctrl` 3 倍步进）。
//! 命中用整块命中（`pick::hit_object`）：与「画还是拖」无关，不参与 ADR 0023 的通道分流。
//! 从 `pick` 拆出：那里是命中测试，这里是属性调整。

use crate::editor::Kind;

use super::geometry::{expand_rect, union_rect};

impl super::Overlay {
    /// 鼠标滚轮（EDT-7/EDT-4）：悬停在线条/矩形边框 / 模糊区域 / 文本上时，
    /// 滚轮连续调整线宽、模糊半径或字号（Ctrl 3 倍步进）；无悬停对象时调整当前工具默认值。
    /// `sx`/`sy` 为屏幕坐标，需减虚拟屏幕原点转覆盖层坐标。
    pub(super) fn on_mouse_wheel(&mut self, sx: i32, sy: i32, delta: i16, ctrl: bool) {
        let (x, y) = (sx - self.capture.origin_x, sy - self.capture.origin_y);
        let step = if ctrl { 3.0 } else { 1.0 } * if delta > 0 { 1.0 } else { -1.0 };
        // 文本输入中：滚轮调整输入字号（EDT-4）
        if let Some(edit) = self.text_edit.as_mut() {
            edit.font_size = (edit.font_size + step).clamp(10.0, 96.0);
            self.font_size = edit.font_size;
            self.repaint_text_edit();
            return;
        }
        if let Some(i) = self.hit_object(x, y) {
            self.adjust_object(i, step);
            return;
        }
        // 空白处滚动：只改默认值，供下一次绘制沿用。
        // 移动态（ADR 0036）没有待用工具，滚轮不调整任何东西——否则改掉的是用户看不见的值。
        let Some(tool) = self.mode.tool() else {
            return;
        };
        match tool {
            // 描边类工具（含直线 / 椭圆 / 手绘，EDT-13/14/15）：线宽连续可调
            crate::editor::Tool::Rect
            | crate::editor::Tool::Arrow
            | crate::editor::Tool::Line
            | crate::editor::Tool::Ellipse
            | crate::editor::Tool::Freehand => {
                self.line_width = (self.line_width + step).clamp(1.0, 32.0);
            }
            crate::editor::Tool::Text => {
                self.font_size = (self.font_size + step).clamp(10.0, 96.0);
            }
            crate::editor::Tool::Blur => self.blur_radius = (self.blur_radius + step).clamp(4.0, 64.0),
            // EDT-12：序号徽标随字号缩放
            crate::editor::Tool::Number => {
                let r = crate::editor::FONT_SIZE_RANGE;
                self.number_font_size = (self.number_font_size + step).clamp(r.0, r.1);
            }
            crate::editor::Tool::Highlight | crate::editor::Tool::Glow => {}
            // EDT-23 水印：滚轮只调透明度（字号由框高定，没有可调的连续值）
            crate::editor::Tool::Watermark => {
                let r = crate::editor::ALPHA_RANGE;
                self.water.alpha = (self.water.alpha + step * crate::editor::ALPHA_STEP / 3.0).clamp(r.0, r.1);
            }
        }
    }

    /// 调整指定对象的线宽 / 模糊半径 / 字号（差分入撤销栈），并同步全局默认值。
    fn adjust_object(&mut self, i: usize, step: f32) {
        let before = self.selected_clip();
        self.doc.begin();
        let changed = {
            let obj = &mut self.doc.objects_mut()[i];
            let changed = match &mut obj.kind {
                // 描边类工具（含直线 / 椭圆 / 手绘，EDT-13/14/15）：线宽连续可调
                Kind::Rect { .. }
                | Kind::Arrow { .. }
                | Kind::Line { .. }
                | Kind::Ellipse { .. }
                | Kind::Freehand { .. } => {
                    let w = (obj.style.width + step).clamp(1.0, 32.0);
                    let changed = (w - obj.style.width).abs() > 0.01;
                    if changed {
                        obj.style.width = w;
                        self.line_width = w;
                    }
                    changed
                }
                Kind::Blur { radius, .. } => {
                    let r = (*radius + step).clamp(4.0, 64.0);
                    let changed = (r - *radius).abs() > 0.01;
                    if changed {
                        *radius = r;
                        self.blur_radius = r;
                    }
                    changed
                }
                // 高亮/聚光：无可调属性
                Kind::Highlight { .. } | Kind::Glow { .. } => false,
                // EDT-12 序号标记：字号连续可调（徽标圆半径由 remeasure 重算）
                Kind::Number { font_size, .. } => {
                    let r = crate::editor::FONT_SIZE_RANGE;
                    let fs = (*font_size + step).clamp(r.0, r.1);
                    let changed = (*font_size - fs).abs() > 0.01;
                    if changed {
                        *font_size = fs;
                        self.number_font_size = fs;
                    }
                    changed
                }
                // 文本：字号连续可调，同步重建测量缓存（EDT-4）
                Kind::Text { font_size, .. } => {
                    let fs =
                        (*font_size + step).clamp(crate::editor::FONT_SIZE_RANGE.0, crate::editor::FONT_SIZE_RANGE.1);
                    let changed = (*font_size - fs).abs() > 0.01;
                    if changed {
                        *font_size = fs;
                        self.font_size = fs;
                    }
                    changed
                }
                // EDT-23 水印：滚轮 = 透明度（每格 5%，`Ctrl` 三倍步进与其它属性一致），
                // 同时写回运行时默认值——下次绘制沿用
                Kind::Watermark { alpha, .. } => {
                    let r = crate::editor::ALPHA_RANGE;
                    let next = (*alpha + step * crate::editor::ALPHA_STEP).clamp(r.0, r.1);
                    let changed = (*alpha - next).abs() > 1e-4;
                    if changed {
                        *alpha = next;
                        self.water.alpha = next;
                    }
                    changed
                }
            };
            // 非文本对象与未变字号下 remeasure 无操作
            if changed {
                crate::render::text::remeasure(&mut obj.kind);
            }
            changed
        };
        self.doc.commit(changed);
        if !changed {
            return;
        }
        let after = self.selected_clip();
        let dirty = union_rect(before, after);
        if let Some(d) = dirty {
            self.repaint(expand_rect(d, 4));
        }
        if let Some(bar) = &self.bar {
            // 撤销可用性与字号显示可能变化
            self.repaint(expand_rect(bar.rect, 2));
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! 绘制草稿（EDT-1/2/3）：在选区内拖拽时的临时对象与提交。
//! 文本工具不产生草稿（走输入状态机，见 `textinput`）。水印的草稿逻辑在同层的 `draft_water`。
//!
//! 分工：本文件起笔（按下时的草稿初值）、`update` 拖动中跟随、`commit` 松手提交与脏区。

mod commit;
mod update;

#[cfg(test)]
mod tests;

use crate::editor::{Badge, Kind, Object, Point, Tool};
use crate::render;

impl super::super::Overlay {
    /// 在选区内开始拖拽绘制标注（EDT-1/EDT-2）；文本工具转为点击放置（EDT-4）。
    /// 移动态（ADR 0036）不可绘制：调用方已按模式分流，这里再守一道，免得丢工具后默默画错东西。
    pub(super) fn start_draw(&mut self, x: i32, y: i32) {
        let p = Point::new(x as f32, y as f32);
        let Some(tool) = self.mode.tool() else {
            return;
        };
        let kind = match tool {
            Tool::Text => {
                self.begin_text_input(x, y);
                return;
            }
            Tool::Rect => Kind::Rect {
                a: p,
                b: p,
                // 圆角不再由工具栏开关控制：新建为直角，选中后拖内侧角的控制柄调（EDT-1）
                radius: 0.0,
                filled: self.filled,
            },
            Tool::Arrow => Kind::arrow(p, p),
            Tool::Highlight => Kind::Highlight {
                a: p,
                b: p,
                // 新建默认直角，选中后拖内侧角手柄调（EDT-1 同一套）
                corner: 0.0,
            },
            Tool::Blur => Kind::Blur {
                a: p,
                b: p,
                radius: self.blur_radius,
                corner: 0.0,
            },
            Tool::Glow => Kind::Glow {
                a: p,
                b: p,
                corner: 0.0,
            },
            // EDT-12 序号标记 / EDT-20 徽标：按下即在 p 处放徽标（tip 与圆心同点，拖动时才出现引线箭头）
            Tool::Number => {
                let mark = Badge::create(self.badge_mark, self.doc.objects());
                let font_size = self.number_font_size;
                Kind::Number {
                    center: p,
                    tip: p,
                    mark,
                    font_size,
                    radius: render::number_radius(font_size, mark),
                }
            }
            // EDT-13 直线：两端点同点，拖动时终点跟随
            Tool::Line => Kind::Line { from: p, to: p },
            // EDT-14 椭圆：外接矩形对角同点，拖动时更新 b；填充跟当前开关
            Tool::Ellipse => Kind::Ellipse {
                a: p,
                b: p,
                filled: self.filled,
            },
            // EDT-15 手绘：从按下点开始采样
            Tool::Freehand => Kind::Freehand {
                pts: std::sync::Arc::new(vec![p]),
            },
            // EDT-23 水印：内容取自运行时记忆；图片模式没图就不落对象（先让用户选图）
            Tool::Watermark => {
                let Some(content) = self.water_content() else {
                    return;
                };
                // 平铺的框 = 整个选区（不跟鼠标走），单个从按下点拖起
                super::draft_water::start(
                    content,
                    self.water.alpha,
                    self.water.tile,
                    self.water.tune,
                    self.water.gap,
                    p,
                    self.selection,
                )
            }
        };
        self.doc.begin();
        self.draft = Some(Object {
            kind,
            style: self.current_style(),
        });
        // 按下即需立即重绘的情形：
        // 聚光灯——进入暗化态（选区其余区域变暗、本区域亮）；
        // 序号标记——徽标应随按下立刻出现，不等鼠标移动；
        // 平铺**图片**水印——框已定为整个选区，按下就该看到铺满的效果（不等鼠标动）。
        // 平铺**文字**水印**不在此列**：松手后马上进文字输入，按下先画一遍旧内容只会让用户
        // 看到「先一屏水印、再冒出一个输入框」两次刷新（整屏重绘 2560×1440 约 20ms，很显眼）。
        let instant = matches!(tool, Tool::Glow | Tool::Number)
            || (tool == Tool::Watermark && self.water.tile && self.water.kind == crate::editor::WaterKind::Image);
        if instant && let Some(sel) = self.selection {
            self.repaint(sel);
        }
    }
}
